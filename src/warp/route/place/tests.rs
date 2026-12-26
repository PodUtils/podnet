//! The decision on a tree that stands for `/proc`, `/run` and `/etc`.

use std::os::unix::fs::symlink;

use super::*;

const HOST: &str = "net:[1]";
const OWN: &str = "net:[2]";
const SOCKET: &str = "io.systemd.Resolve";

struct World {
    dir: tempfile::TempDir,
}

impl World {
    /// This process has the network namespace `own`, and the `/etc` and the
    /// `/run` of PID 1. The resolver file is a link, as systemd makes it.
    fn new(own: &str) -> World {
        let world = World {
            dir: crate::test_host::private_dir().unwrap(),
        };
        for dir in [
            "proc/self/ns",
            "proc/self/net",
            "proc/1/ns",
            "etc",
            "run/resolve",
        ] {
            std::fs::create_dir_all(world.at(dir)).unwrap();
        }
        symlink(own, world.at("proc/self/ns/net")).unwrap();
        symlink(HOST, world.at("proc/1/ns/net")).unwrap();
        symlink("/", world.at("proc/1/root")).unwrap();
        symlink(FIRST_PIDS, world.at("proc/self/ns/pid")).unwrap();
        std::fs::create_dir_all(world.at("proc/1/net")).unwrap();
        world.write("proc/self/net/dev", "");
        match own == HOST {
            true => std::fs::hard_link(world.at("proc/self/net/dev"), world.at("proc/1/net/dev"))
                .unwrap(),
            false => world.write("proc/1/net/dev", ""),
        }
        world.write(
            "proc/self/net/unix",
            "Num RefCount Protocol Flags Type St Inode Path\n",
        );
        world.write("run/resolve/stub.conf", "nameserver 127.0.0.53\n");
        symlink("../run/resolve/stub.conf", world.at("etc/resolv.conf")).unwrap();
        world
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.at(name).parent().unwrap()).unwrap();
        std::fs::write(self.at(name), text).unwrap();
    }

    /// PID 1 sees another tree, which has at the paths of this one a file of
    /// its own for each of `names`, and the same one for `shared`.
    fn host_has(&self, names: &[&str], shared: &[&str]) {
        let root = self.at("host");
        let inside = |name: &str| root.join(self.at(name).strip_prefix("/").unwrap());
        for name in names {
            std::fs::create_dir_all(inside(name).parent().unwrap()).unwrap();
            std::fs::write(inside(name), "nameserver 127.0.0.53\n").unwrap();
        }
        for name in shared {
            std::fs::create_dir_all(inside(name).parent().unwrap()).unwrap();
            // Up to the directory of the world, which has `host` in it.
            let up = self.at(name).parent().unwrap().components().count();
            let link: PathBuf = std::iter::repeat_n("..", up).collect();
            symlink(link.join(name), inside(name)).unwrap();
        }
        std::fs::remove_file(self.at("proc/1/root")).unwrap();
        symlink(&root, self.at("proc/1/root")).unwrap();
    }

    fn place(&self) -> Place {
        Place::find(&Sources {
            proc: self.at("proc"),
            resolved: self.at("run/resolve"),
            resolv: self.at("etc/resolv.conf"),
        })
    }

    fn list(&self, flags: &str, socket: &Path) {
        let line = format!(
            "0000: 00000002 0 {flags} 0001 01 194 {}\n",
            socket.display()
        );
        self.write("proc/self/net/unix", &line);
    }
}

#[test]
fn resolved_is_used_only_in_its_own_network_namespace() {
    for own in [HOST, OWN] {
        let world = World::new(own);
        // The run directory is there in each namespace of the host.
        assert!(!world.place().resolved, "{own}");
        // The socket of another program is no proof.
        world.list(LISTENS, &world.at("run/resolve-other/socket"));
        assert!(!world.place().resolved, "{own}");
        // The connection of a client that came into the namespace is none.
        world.list("00000000", &world.at("run/resolve").join(SOCKET));
        assert!(!world.place().resolved, "{own}, a client");
        world.list(LISTENS, &world.at("run/resolve").join(SOCKET));
        assert!(world.place().resolved, "{own}");
        std::fs::remove_dir_all(world.at("run/resolve")).unwrap();
        assert!(!world.place().resolved, "{own}, with no resolved");
    }
    // A version with no socket: its process tells the namespace.
    let world = World::new(OWN);
    world.write("proc/70/comm", "systemd-resolve\n");
    assert!(!world.place().resolved, "its namespace cannot be read");
    world.write("proc/70/ns/x", "");
    symlink(HOST, world.at("proc/70/ns/net")).unwrap();
    assert!(!world.place().resolved, "the namespace of the host");
    std::fs::remove_file(world.at("proc/70/ns/net")).unwrap();
    symlink(OWN, world.at("proc/70/ns/net")).unwrap();
    assert!(world.place().resolved);
}

#[test]
fn the_file_of_the_host_stays() {
    // The namespace of PID 1: the host itself, or a container.
    let world = World::new(HOST);
    let host = File {
        path: world.at("etc/resolv.conf"),
        record: "resolv".into(),
    };
    assert_eq!(world.place().file, Ok(host));
    // `unshare --net`: the same /etc, as a link, a file, a link to nothing
    // and no file.
    let world = World::new(OWN);
    let resolv = world.at("etc/resolv.conf");
    assert_eq!(world.place().file, Err(OF_THE_HOST));
    std::fs::remove_file(world.at("run/resolve/stub.conf")).unwrap();
    assert_eq!(world.place().file, Err(OF_THE_HOST));
    std::fs::remove_file(&resolv).unwrap();
    assert_eq!(world.place().file, Err(OF_THE_HOST));
    std::fs::write(&resolv, "nameserver 192.0.2.1\n").unwrap();
    assert_eq!(world.place().file, Err(OF_THE_HOST));
    // PID 1 cannot be read: its files, or its namespace.
    std::fs::remove_file(world.at("proc/1/root")).unwrap();
    assert_eq!(world.place().file, Err(NO_PROOF));
    std::fs::remove_file(world.at("proc/1/ns/net")).unwrap();
    assert_eq!(world.place().file, Err(NO_PROOF));
    // A sandbox with a PID 1 of its own (`unshare --net --pid`), over the file
    // that the systemd-resolved of the host writes.
    let world = World::new(HOST);
    std::fs::remove_file(world.at("proc/self/ns/pid")).unwrap();
    symlink("pid:[7]", world.at("proc/self/ns/pid")).unwrap();
    assert_eq!(world.place().file, Err(OF_THE_HOST));
    // With a systemd-resolved of its own, or a file of its own (Docker), it is
    // a container.
    world.list(LISTENS, &world.at("run/resolve").join(SOCKET));
    assert!(world.place().file.is_ok());
    world.list("00000000", Path::new("/"));
    std::fs::remove_file(world.at("etc/resolv.conf")).unwrap();
    std::fs::write(world.at("etc/resolv.conf"), "nameserver 192.0.2.1\n").unwrap();
    assert!(world.place().file.is_ok());
}

/// Root in a container has no right to read the namespace of a PID 1 of
/// another user.
#[test]
fn a_pid_1_that_cannot_be_inspected_is_compared_by_its_network_files() {
    for (own, file) in [(HOST, true), (OWN, false)] {
        let world = World::new(own);
        for name in ["proc/1/ns/net", "proc/1/root"] {
            std::fs::remove_file(world.at(name)).unwrap();
        }
        assert_eq!(world.place().file.is_ok(), file, "{own}");
        std::fs::remove_file(world.at("proc/1/net/dev")).unwrap();
        assert_eq!(world.place().file, Err(NO_PROOF), "{own}, no file");
    }
}

#[test]
fn the_file_of_the_namespace_is_changed_where_it_is() {
    // `ip netns exec` with /etc/netns/NAME/resolv.conf: /etc is the one of the
    // host, and the file at the end of the link is not. The link is absolute:
    // the kernel would follow the one of PID 1 from the root of this process.
    // (`tests/warp_tun/names.rs` has a relative one, on real mounts.)
    let world = World::new(OWN);
    std::fs::remove_file(world.at("etc/resolv.conf")).unwrap();
    symlink(
        world.at("run/resolve/stub.conf"),
        world.at("etc/resolv.conf"),
    )
    .unwrap();
    world.host_has(&["run/resolve/stub.conf"], &["etc"]);
    let file = world.place().file.unwrap();
    assert_eq!(file.path, world.at("run/resolve/stub.conf"));
    assert_ne!(file.record, "resolv", "a record of its own");
    // This /run is an own one: a change by a rename gives the file a new
    // inode, and the record keeps its name.
    world.write("run/resolve/new", "nameserver 1.1.1.1\n");
    std::fs::rename(world.at("run/resolve/new"), &file.path).unwrap();
    assert_eq!(world.place().file, Ok(file));
    // A root of its own: the file is replaced in its own directory, also when
    // it is a link to a file that both have.
    for shared in [&[][..], &["run"]] {
        let world = World::new(OWN);
        world.host_has(&["etc/resolv.conf"], shared);
        assert_eq!(
            world.place().file.unwrap().path,
            world.at("etc/resolv.conf"),
            "{shared:?}"
        );
    }
    // A root of its own with the file of the host bound into it.
    let world = World::new(OWN);
    std::fs::remove_file(world.at("etc/resolv.conf")).unwrap();
    std::fs::write(world.at("etc/resolv.conf"), "nameserver 192.0.2.1\n").unwrap();
    world.host_has(&[], &["etc/resolv.conf"]);
    assert_eq!(world.place().file, Err(OF_THE_HOST), "a bound file");
}
