//! The resolver that `warp tun --default-route` changes is the one of its own
//! network namespace.
//!
//! The test makes a host of its own: a namespace of PIDs, whose PID 1 is this
//! binary, with its own `/etc` and `/run`, a socket of systemd-resolved, and a
//! `resolvectl` that writes down its arguments. podnet runs in a second
//! network namespace of that host. So a fault does not reach the machine.

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use super::*;

const STAGE: &str = "PODNET_TEST_NAMES";
const SOCKET: &str = "/run/systemd/resolve/io.systemd.Resolve";
const LINK: &str = "../run/systemd/resolve/stub-resolv.conf";
const STUB: &str = "nameserver 127.0.0.53\n";
const OWN: &str = "nameserver 192.0.2.53\n";

/// This binary with this test, after `lead`.
fn again(lead: &str, stage: &str, dir: &Path) -> bool {
    let test = "names::the_resolver_of_another_namespace_stays";
    let exe = std::env::current_exe().unwrap();
    let script = format!(
        "{lead} {} --exact {test} --ignored --nocapture",
        exe.display()
    );
    let mut command = Command::new("sh");
    command.args(["-c", &script]).env(STAGE, stage);
    command.env("PODNET_TEST_DIR", dir);
    command.status().unwrap().success()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs root, unshare, ip and /dev/net/tun (sudo)"]
async fn the_resolver_of_another_namespace_stays() {
    let dir = std::env::var_os("PODNET_TEST_DIR").map(PathBuf::from);
    match std::env::var(STAGE).as_deref() {
        Ok("host") => host(&dir.unwrap()),
        Ok(stage) => namespace(stage, &dir.unwrap()).await,
        Err(_) => {
            // SAFETY: geteuid() has no precondition.
            let root = unsafe { libc::geteuid() } == 0;
            let lead = "unshare --net --mount --pid --fork --mount-proc";
            if !root || sh(&format!("test -c /dev/net/tun && {lead} true")).is_none() {
                eprintln!("skip: no root, no /dev/net/tun or no namespaces");
                return;
            }
            let dir = test_host::private_dir().unwrap();
            assert!(again(lead, "host", dir.path()), "see the lines before");
        }
    }
}

/// The nameservers that podnet writes.
fn servers() -> Vec<String> {
    let servers = podnet::warp::route::nameservers();
    servers.iter().map(ToString::to_string).collect()
}

/// PID 1 of the host of the test.
fn host(dir: &Path) {
    let at = dir.display();
    sh(&format!(
        "cp -a /etc {at}/etc && mount --bind {at}/etc /etc && mount -t tmpfs tmpfs /run \
         && mkdir -p /run/systemd/resolve {at}/bin && ln -sfn {LINK} /etc/resolv.conf"
    ))
    .expect("an own /etc and /run");
    std::fs::write("/run/systemd/resolve/stub-resolv.conf", STUB).unwrap();
    let program = dir.join("bin/resolvectl");
    let script = format!("#!/bin/sh\necho \"$@\" >> {at}/asked\n");
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{at}/bin:{}", std::env::var("PATH").unwrap());
    std::env::set_var("PATH", path);
    let _resolved = std::os::unix::net::UnixListener::bind(SOCKET).unwrap();
    std::fs::write(dir.join("own.conf"), OWN).unwrap();
    // `unshare --net`: the /etc of the host. `ip netns exec`: a file of the
    // namespace over the one of the host.
    // The sandbox has a PID 1 of its own.
    let sandbox = "unshare --net --pid --fork --mount-proc";
    assert!(again(sandbox, "sandbox", dir), "a sandbox");
    assert!(again("unshare --net", "shared", dir), "the shared /etc");
    let over = format!("mount --bind {at}/own.conf /etc/resolv.conf");
    let lead = format!("{over} && exec");
    let script = format!("unshare --net --mount sh -c '{lead} \"$@\"' sh");
    assert!(again(&script, "own", dir), "the file of the namespace");
    // Another /run, with the /etc of the host.
    let script = script.replace(
        &over,
        &format!(
            "mount -t tmpfs tmpfs /run && mkdir -p /run/systemd/resolve \
             && cp {at}/own.conf /run/systemd/resolve/stub-resolv.conf"
        ),
    );
    assert!(again(&script, "run", dir), "the /run of the namespace");
}

/// podnet in the network namespace.
async fn namespace(stage: &str, dir: &Path) {
    sh(
        "ip link set lo up && ip link add uplink type dummy && ip link set uplink up \
        && ip addr add 192.0.2.2/24 dev uplink \
        && ip route add default via 192.0.2.1 dev uplink",
    )
    .unwrap();
    let (_api, served, edge, _network) = world().await;
    let host = Host::at(&served);
    let door = edge.addr.to_string();
    let args = ["tun", "--name", "warp-tun", "--default-route"];
    // The file as PID 1 sees it, and as this namespace does.
    let of_host = || {
        let link = std::fs::read_link("/proc/1/root/etc/resolv.conf").unwrap();
        let text = std::fs::read_to_string("/proc/1/root/run/systemd/resolve/stub-resolv.conf");
        (link.display().to_string(), text.unwrap())
    };
    let untouched = (LINK.to_string(), STUB.to_string());
    let here = || std::fs::read_to_string("/etc/resolv.conf").unwrap();
    let asked = || std::fs::read_to_string(dir.join("asked")).unwrap_or_default();
    let sessions = std::cell::Cell::new(0);
    let run = async |stop: &str, look: &dyn Fn(&str)| {
        let mut child = host.start(&door, &args);
        sessions.set(sessions.get() + 1);
        first_packet(&edge, sessions.get()).await;
        look(&host.log());
        assert_eq!(of_host(), untouched, "{stage}: the file of the host");
        sh(&format!("kill -{stop} {}", child.0.id())).unwrap();
        child.0.wait().unwrap();
        assert_eq!(of_host(), untouched, "{stage}: after the end");
    };
    let down = |lead: &str| {
        let command = host.podnet(&door, &["down"]);
        let program = command.get_program().to_owned();
        let status = Command::new("sh")
            .args(["-c", &format!("{lead} \"$@\""), "sh"])
            .arg(program)
            .args(command.get_args())
            .envs(command.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .stdout(Stdio::null())
            .status();
        status.unwrap();
    };
    if stage == "shared" || stage == "sandbox" {
        // A program of the namespace speaks to the resolver of the host: the
        // kernel lists its connection here, with the path of the socket.
        let _client = std::os::unix::net::UnixStream::connect(SOCKET).unwrap();
        // With resolvectl, and with none.
        for with in [true, false] {
            if stage == "sandbox" && !with {
                assert_eq!(asked(), "", "the resolver of the host was asked");
                return;
            }
            if !with {
                std::fs::remove_file(dir.join("bin/resolvectl")).unwrap();
            }
            for stop in ["TERM", "KILL"] {
                let look = |log: &str| {
                    assert_eq!(here(), STUB);
                    let line = "podnet: dns      no resolver was changed";
                    assert!(log.contains(line), "{log}");
                    assert!(log.contains("/etc/netns/NAME/resolv.conf"), "{log}");
                };
                run(stop, &look).await;
            }
        }
        // `warp up --tun` shows the line, and its document says it.
        let up = host.podnet(&door, &["up", "--tun"]).output().unwrap();
        let (doc, told) = (
            String::from_utf8_lossy(&up.stdout),
            String::from_utf8_lossy(&up.stderr),
        );
        assert!(doc.contains(r#""dns":"unchanged""#), "{doc}{told}");
        assert!(
            told.contains("podnet: dns      no resolver was changed"),
            "{told}"
        );
        first_packet(&edge, sessions.get() + 1).await;
        down("exec");
        assert_eq!(of_host(), untouched);
        assert_eq!(asked(), "", "the resolver of the host was asked");
        // A resolved of this namespace.
        sh(&format!(
            "printf '#!/bin/sh\\necho \"$@\" >> {0}/asked\\n' > {0}/bin/resolvectl \
             && chmod 755 {0}/bin/resolvectl && rm {SOCKET}",
            dir.display()
        ))
        .unwrap();
        let _resolved = std::os::unix::net::UnixListener::bind(SOCKET).unwrap();
        let servers = servers().join(" ");
        let wanted =
            format!("dns podnet0 {servers}\ndomain podnet0 ~.\ndefault-route podnet0 yes\n");
        sessions.set(sessions.get() + 1);
        let look = |log: &str| {
            assert!(log.contains("podnet: dns      resolved"), "{log}");
            assert_eq!(asked(), wanted);
        };
        run("TERM", &look).await;
        assert_eq!(asked(), format!("{wanted}revert podnet0\n"));
        std::fs::remove_file(dir.join("asked")).unwrap();
        return;
    }
    let lines: String = servers()
        .iter()
        .map(|s| format!("nameserver {s}\n"))
        .collect();
    let written = || assert!(here().ends_with(&lines), "{}", here());
    run("TERM", &|_| written()).await;
    assert_eq!(here(), OWN, "a stop puts it back");
    run("KILL", &|_| written()).await;
    written();
    // `warp down` on the host does not take the record of this namespace; here
    // it puts the file back.
    down("exec nsenter --target 1 --net --mount");
    assert_eq!(of_host(), untouched);
    written();
    down("exec");
    assert_eq!(here(), OWN, "warp down puts it back");
    // So does the next start, which has the original again at its end.
    run("KILL", &|_| written()).await;
    run("TERM", &|_| written()).await;
    assert_eq!(here(), OWN, "the next run puts it back");
    assert_eq!(asked(), "", "the resolver of the host was asked");
}
