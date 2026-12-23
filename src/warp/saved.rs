//! A saved device for a command that registers none (T-911, GitHub #1047).
//!
//! `WarpClient::register_or_load` finishes a device whose enrolment did not
//! end, and registers a new one when the service no longer has it. That is
//! wrong for a command about the saved device.
//!
//! The lock of the file (`PATH.lock`) is the lock of a registration. Each
//! function here reads, and writes or removes, the file while it holds the
//! lock, so a device of another command is not lost.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use pod_core::Dial;
use pod_warp::files::Held;

use super::{failed, foreign, register, Device, WarpClient, Warped as _};
use crate::exit::{fault, Fault, ResultExt as _};

mod aside;

/// The most bytes of a file of a device.
const MAX_FILE: u64 = 64 * 1024;

/// How a device went from the service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removed {
    /// The service removed it now.
    Deleted,
    /// 404: the service has no such device.
    Gone,
    /// 401: the service refused the token. The device can be there, and this
    /// file can no longer manage it.
    Refused,
}

impl Removed {
    /// What the service said of the device.
    pub fn says(self) -> &'static str {
        match self {
            Removed::Deleted => "the device is deleted",
            Removed::Gone => "the service has no such device",
            Removed::Refused => "the service refused the credentials (401)",
        }
    }
}

/// The part of an identity file that these commands read.
#[derive(serde::Deserialize)]
struct Record {
    device: Device,
    /// Present while the enrolment has not finished.
    #[serde(default)]
    state: Option<String>,
}

fn bytes_of(path: &Path) -> Result<Vec<u8>> {
    // A FIFO is refused, not waited on.
    pod_core::files::read_public(path, MAX_FILE)
        .with_context(|| format!("reading the WARP identity from {}", path.display()))
        .fault(Fault::Config)
}

fn record_of(path: &Path, bytes: &[u8]) -> Result<Record> {
    serde_json::from_slice(bytes)
        .with_context(|| format!("reading the WARP identity from {}", path.display()))
        .fault(Fault::Config)
}

/// No identity file is no input (66), GitHub #731.
pub fn missing(path: &Path) -> anyhow::Error {
    fault(
        Fault::NoInput,
        anyhow::anyhow!(
            "no WARP identity at {}; run podnet warp register first",
            path.display()
        ),
    )
}

pub(super) async fn lock(path: &Path) -> Result<Held> {
    pod_warp::files::lock(path, pod_warp::store::LOCK_WAIT)
        .await
        .warped()
}

/// podnet writes nothing to a file of another user, and makes no lock there.
pub(super) fn refuse_foreign(path: &Path, what: &str) -> Result<()> {
    match foreign::owner(path) {
        None => Ok(()),
        Some(uid) => Err(fault(
            Fault::OsError,
            anyhow::anyhow!(
                "{} belongs to user {uid}: podnet {what} only an identity of its own user",
                path.display()
            ),
        )),
    }
}

/// The saved, enrolled device of an identity file.
pub struct Saved {
    pub client: WarpClient,
    path: PathBuf,
    /// The file as it was read.
    was: Vec<u8>,
}

/// Open the identity file `path`. This registers and enrols nothing: a record
/// that `register_or_load` finishes or replaces is an error (78). Gives the
/// lock too, or `None` for a file of another user.
pub async fn open(path: &Path, carrier: Option<Arc<dyn Dial>>) -> Result<(Saved, Option<Held>)> {
    let held = match foreign::owner(path) {
        None => Some(lock(path).await?),
        Some(_) => None,
    };
    if !crate::state::exists(path).fault(Fault::Config)? {
        return Err(missing(path));
    }
    pod_warp::files::check_private(path, foreign::identity_file(path).foreign)
        .warped()
        .map_err(|e| foreign::hint(e, path))?;
    let was = bytes_of(path)?;
    let record = record_of(path, &was)?;
    if record.state.is_some() || record.device.tunnel_type != "masque" {
        return Err(fault(
            Fault::Config,
            anyhow::anyhow!(
                "the WARP device in {} is not enrolled; podnet warp register finishes it, or registers a new one when the service no longer has it",
                path.display()
            ),
        ));
    }
    let client = WarpClient::load(path)?.with_carrier(carrier);
    foreign::warn(path);
    let saved = Saved {
        client,
        path: path.to_path_buf(),
        was,
    };
    Ok((saved, held))
}

impl Saved {
    /// Write the device record that the service gave, and give `None`. A file
    /// that another command changed or removed since [`open`], and a file of
    /// another user, stay as they are: this gives the reason. The caller does
    /// not hold the lock: a slow service must not hold a registration.
    pub async fn save_unless_changed(&self) -> Result<Option<&'static str>> {
        if foreign::owner(&self.path).is_some() {
            return Ok(Some("the file belongs to another user"));
        }
        let _held = lock(&self.path).await?;
        let same = match pod_core::files::read_public(&self.path, MAX_FILE) {
            Ok(now) => now == self.was,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("reading {}", self.path.display()))
                    .fault(Fault::Config)
            }
        };
        if !same {
            return Ok(Some("another command changed the file"));
        }
        self.client.save(&self.path).map(|()| None)
    }

    /// Make a new key, enrol it and save it. The caller holds the lock of
    /// [`open`]: the old key stops working, so the new one must be kept.
    pub async fn rotate(&mut self, _held: &Option<Held>) -> Result<()> {
        refuse_foreign(&self.path, "rotates the key of")?;
        self.client.rotate_key().await?;
        self.client.save(&self.path)
    }
}

/// Remove the device of the identity file `path` from the service, then the
/// file. This registers and enrols nothing. Gives the id of the device.
pub async fn delete(path: &Path, carrier: Option<&Arc<dyn Dial>>) -> Result<(String, Removed)> {
    refuse_foreign(path, "deletes")?;
    let _held = lock(path).await?;
    if !crate::state::exists(path).fault(Fault::Config)? {
        return Err(missing(path));
    }
    pod_warp::files::check_private(path, pod_warp::Foreign::Refuse).warped()?;
    let device = record_of(path, &bytes_of(path)?)?.device;
    let removed = delete_device(&super::api_with_carrier(None, carrier)?, &device).await?;
    remove_file(path, &device.id, removed)?;
    Ok((device.id, removed))
}

/// `DELETE /reg/{id}`. 404 and 401 end the use of the device too.
pub(super) async fn delete_device(api: &pod_warp::Api, device: &Device) -> Result<Removed> {
    // The service also answers 401 to a request with no token.
    if device.id.is_empty() || device.token.is_empty() {
        return Err(fault(
            Fault::Config,
            anyhow::anyhow!("the saved WARP device has no id or no token"),
        ));
    }
    match register::delete_device(api, &device.id, &device.token).await {
        Ok(()) => Ok(Removed::Deleted),
        Err(err) => match pod_warp::api::api_status(&err) {
            Some(404) => Ok(Removed::Gone),
            Some(401) => Ok(Removed::Refused),
            _ => Err(failed(err)),
        },
    }
}

/// Remove the file of the device `id`, which the service no longer has. The
/// caller holds the lock. A program that takes no lock can put another file at
/// `path` at any time. So the file moves to a new private directory first, and
/// the check and the removal are of the moved file. A file with another device
/// goes back, and never over a newer one.
pub(super) fn remove_file(path: &Path, id: &str, removed: Removed) -> Result<()> {
    let says = removed.says();
    let stays = |at: &Path| {
        format!(
            "device {id}: {says}, but its file {} stays; remove it",
            at.display()
        )
    };
    let moved = aside::Aside::take(path)
        .with_context(|| stays(path))
        .fault(Fault::OsError)?;
    let place = moved.place.clone();
    let now = moved.read(MAX_FILE).ok();
    let now = now.and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok());
    if now.is_some_and(|now| now.device.id == id) {
        // A link of the user goes, not its target.
        return moved
            .remove()
            .with_context(|| stays(&place))
            .fault(Fault::OsError);
    }
    let at = match moved.put_back() {
        Ok(()) => path,
        Err(_) => &place,
    };
    Err(fault(
        Fault::OsError,
        anyhow::anyhow!(
            "device {id}: {says}, but another program replaced {}; the file that replaced it is kept at {}",
            path.display(),
            at.display()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, id: &str) {
        let record = serde_json::json!({ "device": {
            "id": id, "account": {"id": "acc"}, "config": {"client_id": "AQID"},
        }});
        super::super::write_private(path, record.to_string().as_bytes()).unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).unwrap();
        let name = |e: std::io::Result<std::fs::DirEntry>| e.unwrap().file_name();
        let mut names: Vec<_> = entries.map(|e| name(e).into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn only_the_file_of_the_deleted_device_goes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("warp.json");
        put(&path, "a");
        remove_file(&path, "a", Removed::Deleted).unwrap();
        assert!(names(dir.path()).is_empty());

        // Another program put the device b, or a file that is no record.
        for record in [true, false] {
            match record {
                true => put(&path, "b"),
                false => std::fs::write(&path, "no record").unwrap(),
            }
            let other = std::fs::read(&path).unwrap();
            let err = remove_file(&path, "a", Removed::Gone).unwrap_err();
            assert_eq!(crate::exit::code_of(&err), crate::exit::OS_ERROR);
            assert!(format!("{err:#}").contains("another program"), "{err:#}");
            assert_eq!(names(dir.path()), ["warp.json"]);
            assert_eq!(std::fs::read(&path).unwrap(), other);
        }
    }

    /// A link of the user goes, and its target stays.
    #[cfg(unix)]
    #[test]
    fn a_link_to_the_file_of_the_deleted_device_goes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("warp.json");
        put(&dir.path().join("real.json"), "a");
        std::os::unix::fs::symlink("real.json", &path).unwrap();
        remove_file(&path, "a", Removed::Deleted).unwrap();
        assert_eq!(names(dir.path()), ["real.json"]);
    }

    /// A file that is no longer the one that the client read stays.
    #[tokio::test]
    async fn a_changed_file_is_not_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("warp.json");
        let device: Device = serde_json::from_value(serde_json::json!({
            "id": "a", "tunnel_type": "masque", "account": {"id": "acc"},
            "config": {"client_id": "AQID"},
        }))
        .unwrap();
        let identity = super::super::Identity::generate().unwrap();
        WarpClient::from_parts(device, identity)
            .save(&path)
            .unwrap();
        let (saved, held) = open(&path, None).await.unwrap();
        drop(held);
        assert_eq!(saved.save_unless_changed().await.unwrap(), None);
        put(&path, "b");
        let before = std::fs::read(&path).unwrap();
        assert!(saved.save_unless_changed().await.unwrap().is_some());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_file(&path).unwrap();
        assert!(saved.save_unless_changed().await.unwrap().is_some());
        assert!(!path.exists());
        // An error of the read is an error: a directory is no identity file.
        std::fs::create_dir(&path).unwrap();
        assert!(saved.save_unless_changed().await.is_err());
    }
}
