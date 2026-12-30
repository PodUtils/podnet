//! The part of a pair that its operator gets: the name, the relay, the
//! connect token, the end, and whether the node runs the resumable layer. It
//! travels as a file of mode 0600 (`relay pair --operator-file`, `relay
//! connect --pair-file`), or as the text of the connect token, which carries
//! the statement of the layer as a mark before the token.
//!
//! The mark is for the operator only. The relay gets the bare token.

use std::path::Path;

use anyhow::Result;
use pod_relay::pair::OperatorPart;

use super::pairfile::{bad_content, private_text, relay_url, why_of, Words};
use super::Pair;
use crate::exit::{fault, Fault};

const PART: Words = Words {
    missing: Fault::NoInput,
    make: "podnet relay pair --operator-file PATH writes it on the host of the node",
    private: "the file holds a token: chmod 600 it",
    again: "get the file of relay pair --operator-file again",
};

/// The part of an operator from a file.
pub struct Operator {
    /// The name of the pair.
    pub name: String,
    /// The base URL of the relay of the pair.
    pub relay: String,
    /// The end of the pair, in milliseconds since the epoch.
    pub expires: u64,
    /// What the pair states about its node ([`Pair::layer`]).
    pub layer: Option<bool>,
    inner: OperatorPart,
}

impl Operator {
    /// The bare connect token, for the relay.
    pub fn connect_token(&self) -> &str {
        self.inner.connect_token()
    }
}

/// Read the part of an operator from `path`, with the checks of the pair
/// file: a file that is missing is 66; a symlink, a file of another user, a
/// file that others can read, a large file and a file that is no part are
/// 78. A whole pair file has the fields of the part too.
pub fn read_operator_file(path: &Path) -> Result<Operator> {
    let text = private_text(path, &PART)?;
    let inner = pod_relay::pair::read_operator_file(path)
        .map_err(|e| bad_content(path, &why_of(e), &PART))?;
    Ok(Operator {
        name: inner.name.clone(),
        relay: relay_url(path, &text, &PART)?,
        expires: u64::try_from(inner.expires_ms).unwrap_or(0),
        layer: inner.layered,
        inner,
    })
}

/// Refuse the place of a new operator file before the relay makes a pair for
/// it. A path that exists is 64 with no `replace`; with it, the path must be
/// a regular file of this user (else 78). A directory that cannot be written
/// is 71.
pub fn check_operator_file(path: &Path, replace: bool) -> Result<()> {
    use std::os::unix::fs::MetadataExt as _;
    let shown = path.display();
    match std::fs::symlink_metadata(path) {
        Ok(_) if !replace => return Err(exists(path)),
        // SAFETY: geteuid has no preconditions.
        Ok(meta) if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } => {
            return Err(fault(
                Fault::Config,
                anyhow::anyhow!("--operator-file {shown}: --replace takes the place of a regular file of this user only"),
            ))
        }
        _ => {}
    }
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    crate::state::writable(dir).map_err(|e| {
        fault(
            Fault::OsError,
            e.context(format!("--operator-file {shown}")),
        )
    })
}

fn exists(path: &Path) -> anyhow::Error {
    fault(
        Fault::Usage,
        anyhow::anyhow!(
            "--operator-file {}: the file exists; give a new path, or --replace",
            path.display()
        ),
    )
}

/// Write the part of the operator of `pair` to `path`, with mode 0600. The
/// place has the rules of [`check_operator_file`]. With `replace`, a rename
/// puts the new file in the place of the old one.
pub fn write_operator_file(pair: &Pair, path: &Path, replace: bool) -> Result<()> {
    check_operator_file(path, replace)?;
    let failed = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::AlreadyExists => exists(path),
        _ => fault(
            Fault::OsError,
            anyhow::anyhow!("--operator-file {}: {e}", path.display()),
        ),
    };
    if !replace {
        return pod_relay::pair::write_operator_file(path, &pair.inner).map_err(failed);
    }
    let new = crate::state::temp_name(path);
    pod_relay::pair::write_operator_file(&new, &pair.inner)
        .and_then(|()| std::fs::rename(&new, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&new);
            failed(e)
        })
}

/// The bare connect token of `text`, a token as a person copies it, and what
/// its mark states about the node ([`Pair::layer`]; `None` for a bare
/// token). A mark that this version does not know exits 78. No error holds a
/// part of `text`.
pub fn read_token(text: &str) -> Result<(String, Option<bool>)> {
    match pod_relay::pair::read_token_text(text) {
        Ok((token, layer)) => Ok((token.to_string(), layer)),
        // Each mark has a `+`. The relay judges the shape of a bare token.
        Err(_) if !text.contains('+') => Ok((text.to_string(), None)),
        Err(why) => Err(fault(Fault::Config, anyhow::anyhow!(why))),
    }
}

/// Hide the connect token of `text` in each log, report and error: the text
/// and the token after its mark.
pub fn hide_token(text: &str) {
    crate::report::hide(text);
    if let Some((_, token)) = text.rsplit_once('+') {
        crate::report::hide(token);
    }
}

#[cfg(test)]
mod tests {
    use super::super::pairfile::tests::written;
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt as _};

    const TOKEN: &str = "testonlyconnect0123456789";

    fn mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The part goes to a private file and comes back with each statement.
    /// A path that exists stays, except a regular file of this user with
    /// `replace`.
    #[test]
    fn the_part_of_an_operator_travels_as_a_private_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut pair = written(&dir.path().join("relay"), "a", 5);
        for (states, text) in [
            (None, "testonly-c"),
            (Some(false), "testonly-c"),
            (Some(true), "layer1+testonly-c"),
        ] {
            if let Some(layer) = states {
                pair.state_layer(layer);
            }
            assert_eq!(pair.connect_token_text(), text, "{states:?}");
            let path = dir.path().join(format!("{states:?}.json"));
            write_operator_file(&pair, &path, false).unwrap();
            let bits = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(bits & 0o7777, 0o600);
            let raw = std::fs::read_to_string(&path).unwrap();
            assert!(!raw.contains("testonly-n") && !raw.contains("testonly-s"));
            let part = read_operator_file(&path).unwrap();
            assert_eq!(
                (part.name.as_str(), part.connect_token(), part.expires),
                ("a", "testonly-c", 5)
            );
            assert_eq!(
                (part.relay.as_str(), part.layer),
                ("https://relay.example", states)
            );
        }
        let old = dir.path().join("old.json");
        std::fs::write(&old, "old").unwrap();
        mode(&old, 0o644);
        let link = dir.path().join("link.json");
        symlink(&old, &link).unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        for (path, replace, code) in [
            (&old, false, 64),
            (&link, false, 64),
            (&link, true, 78),
            (&sub, true, 78),
            (&dir.path().join("none/x.json"), false, 71),
        ] {
            let err = write_operator_file(&pair, path, replace).unwrap_err();
            assert_eq!(crate::exit::code_of(&err), code, "{path:?}: {err:#}");
            assert_eq!(std::fs::read_to_string(&old).unwrap(), "old", "{path:?}");
        }
        write_operator_file(&pair, &old, true).unwrap();
        let bits = std::fs::metadata(&old).unwrap().permissions().mode();
        assert_eq!(
            bits & 0o7777,
            0o600,
            "the mode of the old file does not stay"
        );
        assert_eq!(read_operator_file(&old).unwrap().layer, Some(true));
        let left = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, 7, "no temporary file stays");
    }

    /// Each file that is not a private part is refused, and no error shows
    /// the token.
    #[test]
    fn a_bad_operator_file_names_its_cause() {
        let dir = tempfile::tempdir().unwrap();
        let good = format!(
            r#"{{"relay":"relay.example","name":"a","connect_token":"{TOKEN}","expires":5}}"#
        );
        let cases: [(&str, String, u32, &str); 5] = [
            ("open", good.clone(), 0o644, "chmod 600"),
            (
                "broken",
                "{broken".into(),
                0o600,
                "holds no operator's part",
            ),
            (
                "token",
                good.replace(TOKEN, "a b"),
                0o600,
                "no usable connect token",
            ),
            (
                "relay",
                good.replace("relay.example", ""),
                0o600,
                "names no relay",
            ),
            ("large", " ".repeat(70 * 1024), 0o600, "larger"),
        ];
        for (name, body, bits, words) in cases {
            let path = dir.path().join(name);
            std::fs::write(&path, body).unwrap();
            mode(&path, bits);
            let err = read_operator_file(&path).err().expect(name);
            let text = format!("{err:#}");
            assert_eq!(crate::exit::code_of(&err), 78, "{name}: {text}");
            assert!(text.contains(words), "{name}: {text}");
            assert!(!text.contains(TOKEN), "{name}: {text}");
        }
        let path = dir.path().join("good");
        std::fs::write(&path, &good).unwrap();
        mode(&path, 0o600);
        assert_eq!(read_operator_file(&path).unwrap().layer, None);
        let link = dir.path().join("link");
        symlink(&path, &link).unwrap();
        for (path, code) in [
            (link, 78),
            (dir.path().into(), 78),
            (dir.path().join("no"), 66),
        ] {
            let err = read_operator_file(&path).err().unwrap();
            assert_eq!(crate::exit::code_of(&err), code, "{path:?}: {err:#}");
        }
    }

    #[test]
    fn a_token_is_bare_or_marked_and_an_unknown_mark_exits_78() {
        for (text, token, layer) in [
            (TOKEN.to_string(), TOKEN, None),
            ("t".to_string(), "t", None),
            (format!("layer1+{TOKEN}"), TOKEN, Some(true)),
        ] {
            assert_eq!(read_token(&text).unwrap(), (token.to_string(), layer));
        }
        for mark in ["layer2+", "layer+", "layer1+layer1+", "other+ "] {
            let err = read_token(&format!("{mark}{TOKEN}")).unwrap_err();
            let text = format!("{err:#}");
            assert_eq!(crate::exit::code_of(&err), 78, "{mark}: {text}");
            assert!(!text.contains(TOKEN), "{mark}: {text}");
        }
    }

    /// The two forms of a token are hidden, also the bare one alone.
    #[test]
    fn a_marked_token_is_hidden_in_both_forms() {
        hide_token("layer7+testonlyhiddentoken");
        let line = crate::report::mask("a testonlyhiddentoken b layer7+testonlyhiddentoken c");
        assert_eq!(line, "a <hidden> b <hidden> c");
    }
}
