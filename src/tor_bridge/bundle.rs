//! The official Tor Expert Bundle: the `tor` client, `lyrebird` with
//! WebTunnel and `meek_lite`, and the OpenSSL and libevent libraries that
//! `tor` loads.
//!
//! Podnet downloads the bundle of `dist.torproject.org` through the proxy of
//! the host and checks its pinned SHA-256. The bundle needs no account, no
//! service and no second host. Podnet extracts only the files that the
//! bridge uses and keeps them in the state directory (`tor/16.0.4`), mode
//! 0700. `--tor-dir` or `PODNET_TOR_DIR` gives an existing directory instead.

use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Context as _, Result};
use sha2::{Digest as _, Sha256};

use crate::exit::Fault;

/// The version of the Tor Expert Bundle that podnet installs.
pub const VERSION: &str = "16.0.4";
/// The base URL of the Tor Expert Bundles of this version.
const BASE: &str = "https://dist.torproject.org/torbrowser/16.0.4";
/// The largest bundle that podnet reads.
const MAX_BUNDLE: usize = 64 << 20;
/// The time limit of the download.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

/// The pinned SHA-256 of the official Expert Bundle for each architecture.
fn bundle_sha256(arch: &str) -> Option<(&'static str, &'static str)> {
    match arch {
        "x86_64" => Some((
            "x86_64",
            "a5ac5838df392c793e98170ff86b4de01d85e9ac11a6471e5c8b6b60c83fc6c7",
        )),
        "aarch64" => Some((
            "aarch64",
            "e0d3c391e5e94a9052e2a88c3d37548923b6f4a1b6011645d399a0ee7932ce98",
        )),
        _ => None,
    }
}

/// The files that podnet extracts from the bundle, with their mode.
const FILES: &[(&str, u32)] = &[
    ("tor/tor", 0o700),
    ("tor/pluggable_transports/lyrebird", 0o700),
    ("tor/libevent-2.1.so.7", 0o700),
    ("tor/libssl.so.3", 0o700),
    ("tor/libcrypto.so.3", 0o700),
];

/// The paths of one installed Tor client.
#[derive(Debug, Clone)]
pub struct Tools {
    pub tor: PathBuf,
    pub lyrebird: PathBuf,
    pub lib_dir: PathBuf,
}

/// The directory of a directory of the Tor Expert Bundle, or of its inner
/// `tor` directory.
pub fn find_in(dir: &Path) -> Option<Tools> {
    let is_file = |path: &Path| path.is_file();
    // The root of the extracted bundle: tor/tor, tor/pluggable_transports/lyrebird.
    if is_file(&dir.join("tor/tor")) && is_file(&dir.join("tor/pluggable_transports/lyrebird")) {
        return Some(Tools {
            tor: dir.join("tor/tor"),
            lyrebird: dir.join("tor/pluggable_transports/lyrebird"),
            lib_dir: dir.join("tor"),
        });
    }
    // The inner tor directory: tor, pluggable_transports/lyrebird.
    if is_file(&dir.join("tor")) && is_file(&dir.join("pluggable_transports/lyrebird")) {
        return Some(Tools {
            tor: dir.join("tor"),
            lyrebird: dir.join("pluggable_transports/lyrebird"),
            lib_dir: dir.to_path_buf(),
        });
    }
    // A flat directory: tor and lyrebird.
    if is_file(&dir.join("tor")) && is_file(&dir.join("lyrebird")) {
        return Some(Tools {
            tor: dir.join("tor"),
            lyrebird: dir.join("lyrebird"),
            lib_dir: dir.to_path_buf(),
        });
    }
    None
}

/// The directory of the cached bundle of this version in the state
/// directory, or in the runtime directory when there is no state directory.
fn cache_root(state: Option<&Path>, run_dir: &Path) -> PathBuf {
    match state {
        Some(state) => state.join("tor").join(VERSION),
        None => run_dir.join("bundle"),
    }
}

/// The Tor tools of `dir_override` (`--tor-dir`), else the cached bundle,
/// else the official bundle downloaded and verified now.
pub async fn ensure(
    dir_override: Option<&Path>,
    client: &pod_proxy::Client,
    state: Option<&Path>,
    run_dir: &Path,
) -> Result<Tools> {
    if let Some(dir) = dir_override {
        return find_in(dir).ok_or_else(|| {
            crate::exit::fault(
                Fault::Config,
                anyhow!(
                    "--tor-dir {} has no Tor Expert Bundle (tor/tor and tor/pluggable_transports/lyrebird)",
                    dir.display()
                ),
            )
        });
    }
    let root = cache_root(state, run_dir);
    if let Some(tools) = find_in(&root) {
        return Ok(tools);
    }
    if let Some(parent) = root.parent() {
        crate::state::prepare(parent).map_err(|err| super::faulted(err, Fault::OsError))?;
    }
    if root.exists() {
        let _ = std::fs::remove_dir_all(&root);
    }
    let (arch, sha) = bundle_sha256(std::env::consts::ARCH).ok_or_else(|| {
        crate::exit::fault(
            Fault::Config,
            anyhow!(
                "--tor has no Tor Expert Bundle for the architecture {}",
                std::env::consts::ARCH
            ),
        )
    })?;
    let url = format!("{BASE}/tor-expert-bundle-linux-{arch}-{VERSION}.tar.gz");
    tracing::info!(url = %url, "downloading the Tor Expert Bundle");
    let request = pod_proxy::client::Request::new("GET", url.clone())
        .header("Accept", "application/octet-stream")
        .timeout(DOWNLOAD_TIMEOUT)
        .max_body(MAX_BUNDLE)
        .redirects(3);
    let response = client.send(request).await.map_err(|failure| {
        crate::exit::fault(
            Fault::Unavailable,
            anyhow!("GET {url}: {}", crate::exit::text_of(&failure)),
        )
    })?;
    if response.status != 200 {
        return Err(crate::exit::fault(
            Fault::Unavailable,
            anyhow!(
                "GET {url}: HTTP {}: {}",
                response.status,
                response.body_text(200)
            ),
        ));
    }
    let digest = hex(&Sha256::digest(&response.body));
    if digest != sha {
        return Err(crate::exit::fault(
            Fault::Unavailable,
            anyhow!("the Tor Expert Bundle {VERSION} has SHA-256 {digest}, not the pinned {sha}"),
        ));
    }
    let extracted =
        extract(&response.body, &root).map_err(|err| super::faulted(err, Fault::OsError))?;
    find_in(&extracted).ok_or_else(|| {
        crate::exit::fault(
            Fault::Unavailable,
            anyhow!("the Tor Expert Bundle {VERSION} has no tor or lyrebird"),
        )
    })
}

/// Extract the files of [`FILES`] from the `.tar.gz` bytes to a private
/// temporary directory beside `root`, then move it to `root`.
fn extract(bytes: &[u8], root: &Path) -> Result<PathBuf> {
    let parent = root
        .parent()
        .ok_or_else(|| anyhow!("{} has no parent directory", root.display()))?;
    let temp = crate::state::temp::new_temp_dir(parent, ".tor-bundle-")?;
    let decoder = flate2::read::GzDecoder::new(bytes);
    let mut archive = tar::Archive::new(decoder);
    for entry in archive.entries().context("reading the Tor Expert Bundle")? {
        let mut entry = entry.context("reading a file of the Tor Expert Bundle")?;
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let Some((relative, mode)) = FILES.iter().find(|(name, _)| *name == path) else {
            continue;
        };
        let dest = temp.join(relative);
        if let Some(dir) = dest.parent() {
            if let Err(err) = crate::state::prepare(dir) {
                let _ = std::fs::remove_dir_all(&temp);
                return Err(err);
            }
        }
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(*mode)
            .open(&dest)
        {
            Ok(file) => file,
            Err(err) => {
                let _ = std::fs::remove_dir_all(&temp);
                return Err(anyhow!("writing {}: {err}", dest.display()));
            }
        };
        if let Err(err) = std::io::copy(&mut entry, &mut file).and_then(|_| file.flush()) {
            let _ = std::fs::remove_dir_all(&temp);
            return Err(anyhow!("writing {}: {err}", dest.display()));
        }
        drop(file);
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(*mode));
    }
    match std::fs::rename(&temp, root) {
        Ok(()) => Ok(root.to_path_buf()),
        Err(_) if root.exists() => {
            let _ = std::fs::remove_dir_all(&temp);
            Ok(root.to_path_buf())
        }
        Err(err) => {
            let _ = std::fs::remove_dir_all(&temp);
            Err(anyhow!(
                "moving {} to {}: {err}",
                temp.display(),
                root.display()
            ))
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt as _;

    #[test]
    fn the_bundle_of_each_architecture() {
        assert!(bundle_sha256("x86_64").is_some());
        assert!(bundle_sha256("aarch64").is_some());
        assert!(bundle_sha256("riscv64").is_none());
    }

    #[test]
    fn the_layouts_of_an_existing_directory() {
        let base = std::env::temp_dir().join(format!(
            "podnet-tor-bundle-test-{}",
            crate::state::temp::nonce()
        ));
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&base)
            .unwrap();
        let root = base.join("root");
        std::fs::create_dir_all(root.join("tor/pluggable_transports")).unwrap();
        std::fs::write(root.join("tor/tor"), b"x").unwrap();
        std::fs::write(root.join("tor/pluggable_transports/lyrebird"), b"x").unwrap();
        let tools = find_in(&root).unwrap();
        assert!(tools.tor.ends_with("tor/tor"));
        assert_eq!(tools.lib_dir, root.join("tor"));
        let inner = root.join("tor");
        let tools = find_in(&inner).unwrap();
        assert_eq!(tools.tor, inner.join("tor"));
        assert_eq!(tools.lyrebird, inner.join("pluggable_transports/lyrebird"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_hex_of_a_hash() {
        assert_eq!(hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
    }
}
