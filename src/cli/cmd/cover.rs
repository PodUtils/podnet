//! `podnet cover`: the TLS listener that answers as a static site until a
//! client proves that it holds the key (T-369, GitHub #491).

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use clap::Args;

use podnet::cover::{self, Config};
use podnet::exit::{self, Fault};

#[derive(Args, Debug)]
pub(crate) struct CoverArgs {
    /// The address of the listener. Give a loopback address unless other
    /// hosts must reach the cover.
    #[arg(long, value_name = "ADDR")]
    listen: SocketAddr,
    /// The directory of the cover site: index.html, its assets, robots.txt
    /// and 404.html. A tree with no index.html exits 78.
    #[arg(long, value_name = "DIR")]
    site: PathBuf,
    /// The cover script, the TOML of a measurement. Keys: date
    /// ("YYYY-MM-DD"), cover_version, seed, [[record_size]] (min, max,
    /// count), [[timing]] (micros, jitter_micros, count) and [split] (min,
    /// max); docs/link.md, "The cover script", gives an example. A missing
    /// script, key or value exits 78 at load and names the key
    #[arg(long, value_name = "FILE")]
    script: PathBuf,
    /// The certificate chain of the site, in PEM.
    #[arg(long, value_name = "FILE")]
    cert: PathBuf,
    /// The P-256 key of the certificate, in PEM. A file of this user with
    /// mode 0600: another mode, another owner or a symbolic link exits 71.
    #[arg(long, value_name = "FILE")]
    key: PathBuf,
    /// The key of the switch: 64 hexadecimal characters. Both ends hold it.
    /// A file of this user with mode 0600, as --key.
    #[arg(long, value_name = "FILE")]
    switch_key: PathBuf,
    /// The target of an authenticated session, HOST:PORT.
    #[arg(long, value_name = "HOST:PORT")]
    to: String,
    /// The name of the site, for the routing of the handshake's name. An
    /// unknown name gets the default site's own 404 page. Without it, the
    /// site answers each name.
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// The value of the `Server` header. The default is `nginx`. A value
    /// that names this project is refused.
    #[arg(long, value_name = "VALUE")]
    server: Option<String>,
    /// Carry a page load and a session over one connection: the page
    /// completes first and both lanes share one budget (MUX-1 and MUX-2).
    #[arg(long)]
    mux: bool,
    #[command(flatten)]
    pub(crate) detach: crate::cli::opts::InstanceDetachArgs,
}

fn config_fault(text: String) -> anyhow::Error {
    exit::fault(Fault::Config, anyhow!(text))
}

fn read(path: &PathBuf, what: &str) -> Result<Vec<u8>> {
    std::fs::read(path)
        .map_err(|e| config_fault(format!("{what} {}: {e}", path.display())))
        .with_context(|| what.to_string())
}

/// The most bytes of a secret file of cover: a PEM key or 64 hex digits.
const SECRET_MOST: u64 = 64 * 1024;

/// The bytes of the secret file `path` of the flag `flag` (GitHub #924):
/// as the key of the link, a symbolic link, a file of another user, a file
/// open to other users or a file with a hard link exits 71
/// (`pod_core::files::read_secret`). A file that is not there exits 78, as
/// each other file of cover that cannot be used.
fn read_secret(path: &PathBuf, flag: &str) -> Result<Vec<u8>> {
    if let Err(e) = std::fs::symlink_metadata(path) {
        return Err(config_fault(format!("{flag} {}: {e}", path.display())));
    }
    pod_core::files::read_secret(path, SECRET_MOST)
        .map_err(|why| exit::fault(Fault::OsError, anyhow!("{flag}: {why}")))
}

/// `podnet cover`.
pub(crate) async fn cover(args: CoverArgs) -> Result<()> {
    let cert = read(&args.cert, "the certificate")?;
    let key = read_secret(&args.key, "--key")?;
    let switch_text = String::from_utf8(read_secret(&args.switch_key, "--switch-key")?)
        .map_err(|_| config_fault("the switch key is not text".into()))?;
    let switch_key = cover::key_from_hex(&switch_text)?;
    let config = Config {
        site: args
            .site
            .to_str()
            .ok_or_else(|| config_fault("the site path is not UTF-8".into()))?
            .to_string(),
        name: args.name.clone(),
        script: args
            .script
            .to_str()
            .ok_or_else(|| config_fault("the script path is not UTF-8".into()))?
            .to_string(),
        switch_key,
        target: args.to.clone(),
        server: args.server.clone(),
        mux: args.mux,
    };
    let cover = cover::Cover::load(config)?;
    println!(
        "cover     {}  site {}  script dated {} (cover {})  target {}  mux {}",
        args.listen,
        args.site.display(),
        cover.script().date,
        cover.script().cover_version,
        args.to,
        if args.mux { "on" } else { "off" }
    );
    // GitHub #923: a stop signal ends the listener cleanly (exit 0), as
    // each other server command.
    tokio::select! {
        ran = cover::run(args.listen, cert, key, std::sync::Arc::new(cover), |addr| {
            podnet::detach::ready(serde_json::json!({ "listen": format!("tcp://{addr}") }));
        }) => ran,
        _ = crate::cli::signals::shutdown_signal() => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    /// GitHub #924: a secret of cover that other users can open, or that is
    /// a symbolic link, exits 71 and names its flag; a private file reads;
    /// a missing file stays 78.
    #[test]
    fn a_secret_of_cover_that_is_open_or_a_link_exits_71() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("private");
        std::fs::write(&private, "k").unwrap();
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o600)).unwrap();
        let open = dir.path().join("open");
        std::fs::write(&open, "k").unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o666)).unwrap();
        let readable = dir.path().join("readable");
        std::fs::write(&readable, "k").unwrap();
        std::fs::set_permissions(&readable, std::fs::Permissions::from_mode(0o644)).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&private, &link).unwrap();
        let missing = dir.path().join("missing");
        for flag in ["--key", "--switch-key"] {
            for (path, want) in [
                (&private, None),
                (&open, Some(71)),
                (&readable, Some(71)),
                (&link, Some(71)),
                (&missing, Some(78)),
            ] {
                match (read_secret(path, flag), want) {
                    (Ok(bytes), None) => assert_eq!(bytes, b"k"),
                    (Err(err), Some(code)) => {
                        assert_eq!(exit::code_of(&err), code, "{flag} {path:?}: {err:#}");
                        assert!(format!("{err:#}").starts_with(flag), "{err:#}");
                    }
                    (got, want) => panic!("{flag} {path:?}: {got:?}, want {want:?}"),
                }
            }
        }
    }
}
