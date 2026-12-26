//! The routes and the resolver of `podnet warp tun --default-route` (issue
//! 77): `pod-warp`'s routes over the routes of the host, with podnet's
//! resolvers, its marker of the resolver file and its state directory.
//!
//! * Host routes through the gateway of the default route for each
//!   address that the MASQUE connection uses (the proxy, the front door,
//!   the relay), so that the connection does not go into the tunnel.
//! * Default routes on the TUN: `0.0.0.0/1` and `128.0.0.0/1`, and
//!   `::/1` and `8000::/1`. They go away while the session is down, so
//!   that traffic fails fast.
//! * DNS: `resolvectl` on the TUN when systemd-resolved serves this network
//!   namespace, else its resolver file with 1.1.1.1 and 1.0.0.1 (a copy is
//!   kept). The resolver of another namespace stays ([`place`]).
//!
//! [`Routes`] puts each change back when it is dropped.

use anyhow::Result;

use super::Warped as _;

pub use pod_warp::route::{
    nameservers_of_service, parse_entries, parse_entries6, parse_route_table, plan_exempt,
    plan_exempt6, Entry, Entry6, Exempt, Exempt6, Gateway,
};

pub mod place;

/// The resolver file of the host: its record and its lock in podnet's
/// state directory, and podnet's marker.
pub mod resolv {
    use anyhow::Result;

    pub use pod_warp::route::resolv::{replace_file, set_file, undo, Dns, Paths, RESOLV};

    use super::place::{File, Place, Sources};

    /// The first line of the resolver file that podnet writes.
    pub const MARKER: &str = "# podnet warp tun --default-route: DNS through WARP";

    /// The resolver file `file` and its record in the state directory (else
    /// the run directory), with podnet's marker.
    pub fn paths(file: &File) -> Result<Paths> {
        let dir = match crate::state::state_dir()? {
            Some(dir) => dir,
            None => crate::instances::run_dir()?,
        };
        Ok(paths_in(file, &dir))
    }

    pub(super) fn paths_in(file: &File, dir: &std::path::Path) -> Paths {
        Paths {
            resolv: file.path.clone(),
            record: dir.join(format!("{}.record.json", file.record)),
            lock: dir.join(format!("{}.lock", file.record)),
            marker: MARKER.into(),
        }
    }

    /// Restore a record of a process that ended, when no live tun holds the
    /// lock.
    pub fn reconcile(paths: &Paths) -> Result<()> {
        pod_warp::route::resolv::reconcile(paths).map_err(super::super::failed)
    }

    /// Restore the resolver file that a killed process left; a failure is a
    /// message. A namespace can have the file of the host, which an older
    /// podnet changed: it is restored too. The record of a file that this
    /// namespace does not see stays.
    pub fn reconcile_system() {
        let file = Place::find(&Sources::system()).file;
        if let Err(err) = reconcile_place(file, &paths) {
            eprintln!("podnet: the resolver file is not restored: {err:#}");
        }
    }

    /// A record of another file than the one of `paths` is not for it: a
    /// restore would write the other file. It gets another name.
    fn set_aside(paths: &Paths) -> Result<()> {
        let Ok(text) = std::fs::read_to_string(&paths.record) else {
            return Ok(());
        };
        let record: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let of = record["path"].as_str().map(std::path::Path::new);
        if of.is_none_or(|of| of == paths.resolv) {
            return Ok(());
        }
        let aside = paths.record.with_extension("old");
        std::fs::rename(&paths.record, &aside)?;
        eprintln!(
            "podnet: a record of {} is not for {}; it is now {}",
            of.unwrap_or(std::path::Path::new("")).display(),
            paths.resolv.display(),
            aside.display()
        );
        Ok(())
    }

    pub(super) fn reconcile_place(
        file: Result<File, &'static str>,
        paths: &dyn Fn(&File) -> Result<Paths>,
    ) -> Result<()> {
        if let Ok(file) = file {
            let paths = paths(&file)?;
            set_aside(&paths)?;
            return reconcile(&paths);
        }
        let shared = File {
            path: RESOLV.into(),
            record: "resolv".into(),
        };
        let paths = paths(&shared)?;
        let text = std::fs::read_to_string(&paths.resolv).unwrap_or_default();
        match text.starts_with(&paths.marker) {
            true => reconcile(&paths),
            false => Ok(()),
        }
    }
}

/// The nameservers of `--default-route`: the UDP resolvers of `--resolver`
/// on port 53 (at most 3; issue 145), else 1.1.1.1 and 1.0.0.1.
pub fn nameservers() -> Vec<std::net::IpAddr> {
    pod_warp::route::nameservers(&super::proxy::resolver_list())
}

/// What a TUN changed for the names of its network namespace.
#[derive(Debug)]
enum Names {
    /// systemd-resolved has the servers on the TUN.
    Resolved,
    File(resolv::Dns, std::path::PathBuf),
    Unchanged(&'static str),
}

/// Run `resolvectl` with `args`. Whether it worked.
fn resolvectl(args: &[&str]) -> bool {
    let status = std::process::Command::new("resolvectl").args(args).status();
    status.is_ok_and(|s| s.success())
}

impl Names {
    /// Give `servers` to the resolver of this network namespace. `place` says
    /// what podnet can change.
    fn set(tun: &str, servers: &[std::net::IpAddr], place: &place::Place) -> Result<Names> {
        let names: Vec<String> = servers.iter().map(|s| s.to_string()).collect();
        let mut args = vec!["dns", tun];
        args.extend(names.iter().map(String::as_str));
        if place.resolved && resolvectl(&args) {
            resolvectl(&["domain", tun, "~."]);
            resolvectl(&["default-route", tun, "yes"]);
            return Ok(Names::Resolved);
        }
        let file = match &place.file {
            Ok(file) => file,
            Err(why) => return Ok(Names::Unchanged(why)),
        };
        let text = pod_warp::route::resolv_text(resolv::MARKER, servers);
        let dns = resolv::set_file(&resolv::paths(file)?, &text).warped()?;
        Ok(Names::File(dns, file.path.clone()))
    }
}

/// The routes and the resolver of `--default-route`; dropped, it puts each
/// change back.
#[derive(Debug)]
pub struct Routes {
    routes: pod_warp::route::Routes,
    tun: String,
    names: Names,
}

impl Routes {
    /// Add a host route for each address of `required` and `optional` that
    /// the default routes of the TUN would capture, and set the resolver of
    /// this network namespace. The default routes come with [`Routes::up`].
    /// An address of `required` with no route is an error; one of `optional`
    /// is skipped.
    pub fn setup(
        tun: &str,
        required: Vec<std::net::IpAddr>,
        optional: Vec<std::net::IpAddr>,
        ipv6: bool,
    ) -> Result<Self> {
        let tables = pod_warp::route::Tables::system();
        let routes =
            pod_warp::route::Routes::setup(tun, required, optional, ipv6, &tables).warped()?;
        // A killed run can have left its file.
        resolv::reconcile_system();
        let place = place::Place::find(&place::Sources::system());
        let names = Names::set(tun, &nameservers(), &place)?;
        Ok(Routes {
            routes,
            tun: tun.to_string(),
            names,
        })
    }

    /// The addresses that have a host route outside the tunnel.
    pub fn exempted(&self) -> Vec<std::net::IpAddr> {
        self.routes.exempted()
    }

    /// The resolver that podnet changed, for the ready document: `resolved`,
    /// the path of a file, or `unchanged`.
    pub fn resolver(&self) -> String {
        match &self.names {
            Names::Resolved => "resolved".into(),
            Names::File(_, path) => path.display().to_string(),
            Names::Unchanged(_) => "unchanged".into(),
        }
    }

    /// Why the names of this namespace do not go through the TUN, and what the
    /// user has to do. `None`: they do.
    pub fn no_names(&self) -> Option<String> {
        let Names::Unchanged(why) = &self.names else {
            return None;
        };
        let hint = match *why == place::NO_PROOF {
            true => "write `nameserver 1.1.1.1` to /etc/resolv.conf when it is the file of this container only",
            false => "write `nameserver 1.1.1.1` to /etc/netns/NAME/resolv.conf, and start podnet and each program with `ip netns exec NAME`",
        };
        Some(format!(
            "no resolver was changed: {why}. For names here: {hint}; or give the address (curl --resolve)"
        ))
    }

    /// The default routes on the TUN (the session is up).
    pub fn up(&mut self) -> Result<()> {
        self.routes.up().warped()
    }

    /// No default routes on the TUN (the session is down: traffic fails
    /// fast).
    pub fn down(&mut self) {
        self.routes.down()
    }
}

impl Drop for Routes {
    fn drop(&mut self) {
        self.routes.down();
        match &self.names {
            Names::Resolved => {
                resolvectl(&["revert", &self.tun]);
            }
            Names::File(resolv::Dns::File { paths, .. }, _) => resolv::undo(paths),
            Names::File(resolv::Dns::Resolved, _) | Names::Unchanged(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::place::File;
    use super::resolv::{paths_in, reconcile_place, MARKER};

    /// After a kill, the file of a namespace comes back in this namespace, and
    /// a `warp down` in another one does not take its record.
    #[test]
    fn each_resolver_file_has_its_own_record() {
        let dir = crate::test_host::private_dir().unwrap();
        let file = |name: &str| File {
            path: dir.path().join(name),
            record: name.into(),
        };
        let paths = |file: &File| Ok(paths_in(file, dir.path()));
        let (host, own) = (file("resolv"), file("resolv-1-2"));
        for file in [&host, &own] {
            std::fs::write(&file.path, format!("{}\n", file.record)).unwrap();
        }
        // The killed run: the record and the changed file stay.
        let changed = format!("{MARKER}\nnameserver 1.1.1.1\n");
        let paths_of_own = paths_in(&own, dir.path());
        super::resolv::set_file(&paths_of_own, &changed).unwrap();
        let text = |file: &File| std::fs::read_to_string(&file.path).unwrap();
        assert_eq!(text(&own), changed);
        reconcile_place(Ok(host.clone()), &paths).unwrap();
        assert_eq!((text(&host).as_str(), text(&own)), ("resolv\n", changed));
        reconcile_place(Ok(own.clone()), &paths).unwrap();
        assert_eq!(text(&own), "resolv-1-2\n");
        assert!(!paths_of_own.record.exists());
    }

    /// A record of another file is not applied, and not lost.
    #[test]
    fn the_record_of_another_file_is_set_aside() {
        let dir = crate::test_host::private_dir().unwrap();
        let file = |name: &str| File {
            path: dir.path().join(name),
            record: "resolv-1-2".into(),
        };
        let paths = |file: &File| Ok(paths_in(file, dir.path()));
        let (old, new) = (file("old"), file("new"));
        let changed = format!("{MARKER}\n");
        std::fs::write(&old.path, "nameserver 192.0.2.1\n").unwrap();
        super::resolv::set_file(&paths_in(&old, dir.path()), &changed).unwrap();
        std::fs::write(&old.path, "nameserver 192.0.2.2\n").unwrap();
        std::fs::write(&new.path, &changed).unwrap();
        reconcile_place(Ok(new.clone()), &paths).unwrap();
        let text = |file: &File| std::fs::read_to_string(&file.path).unwrap();
        assert_eq!(
            (text(&old).as_str(), text(&new)),
            ("nameserver 192.0.2.2\n", changed)
        );
        assert!(dir.path().join("resolv-1-2.record.old").exists());
    }

    /// In a namespace with the file of the host, the record of the host stays
    /// until its file has the marker of podnet.
    #[test]
    fn a_shared_file_is_restored_only_with_the_marker() {
        let dir = crate::test_host::private_dir().unwrap();
        let path = dir.path().join("resolv.conf");
        let paths = |file: &File| {
            assert_eq!(file.record, "resolv", "the record of the host");
            let mut paths = paths_in(file, dir.path());
            paths.resolv = path.clone();
            Ok(paths)
        };
        let shared = || reconcile_place(Err(super::place::OF_THE_HOST), &paths).unwrap();
        std::fs::write(&path, "nameserver 192.0.2.1\n").unwrap();
        let host = paths(&File {
            path: path.clone(),
            record: "resolv".into(),
        });
        let host = host.unwrap();
        super::resolv::set_file(&host, &format!("{MARKER}\n")).unwrap();
        std::fs::write(&path, "nameserver 192.0.2.2\n").unwrap();
        shared();
        assert!(host.record.exists(), "the record is not of this file");
        std::fs::write(&path, format!("{MARKER}\n")).unwrap();
        shared();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "nameserver 192.0.2.1\n");
    }
}
