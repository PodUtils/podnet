//! A file that moves to a private directory before its check and its removal
//! (T-911).
//!
//! Other programs can write in the directory of the file, so a name there can
//! change between two steps. Each name is resolved one time: the steps go
//! through the descriptors of the two directories.

use std::ffi::{CStr, CString, OsStr};
use std::io::{Error, ErrorKind, Result};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

/// A file in its private directory `PATH.<random>.del`.
pub(super) struct Aside {
    /// The directory of the file, and the name of the file there.
    parent: OwnedFd,
    file: CString,
    /// The private directory. Its name in `parent` is the name of the moved
    /// file in it too: no other file can have that name.
    dir: OwnedFd,
    name: CString,
    /// The place of the moved file, for a text.
    pub(super) place: PathBuf,
}

fn done(rc: libc::c_int) -> Result<()> {
    match rc {
        0 => Ok(()),
        _ => Err(Error::last_os_error()),
    }
}

fn open_at(dir: libc::c_int, name: &CStr, flags: libc::c_int) -> Result<OwnedFd> {
    // SAFETY: the name ends with NUL; `openat` makes no file with these flags.
    let fd = unsafe { libc::openat(dir, name.as_ptr(), flags | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn c_name(name: &OsStr) -> Result<CString> {
    Ok(CString::new(name.as_bytes())?)
}

impl Aside {
    /// Move the file `path`. An error leaves the file at `path`.
    pub(super) fn take(path: &Path) -> Result<Aside> {
        let last = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(|e| Error::other(format!("no OS entropy: {e}")))?;
        let mut text = last.to_owned();
        text.push(format!(".{:016x}.del", u64::from_ne_bytes(random)));
        let place = parent.join(&text).join(&text);
        let (file, name) = (c_name(last)?, c_name(&text)?);

        let directory = libc::O_PATH | libc::O_DIRECTORY;
        let parent = open_at(libc::AT_FDCWD, &c_name(parent.as_os_str())?, directory)?;
        // SAFETY: an open directory and a name that ends with NUL.
        done(unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) })?;
        let dir = open_at(parent.as_raw_fd(), &name, directory | libc::O_NOFOLLOW)?;
        // A directory that another user put at the name is not private.
        let owner = std::fs::File::from(dir.try_clone()?).metadata()?.uid();
        if owner != pod_warp::files::this_uid() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "another user replaced the private directory",
            ));
        }
        let aside = Aside {
            parent,
            file,
            dir,
            name,
            place,
        };
        // SAFETY: two open directories and two names that end with NUL.
        let moved = done(unsafe {
            libc::renameat(
                aside.parent.as_raw_fd(),
                aside.file.as_ptr(),
                aside.dir.as_raw_fd(),
                aside.name.as_ptr(),
            )
        });
        if let Err(err) = moved {
            aside.remove_dir();
            return Err(err);
        }
        Ok(aside)
    }

    /// The bytes of the moved file, at most `most`. A link is followed: its
    /// target starts at the old directory of the link.
    pub(super) fn read(&self, most: u64) -> Result<Vec<u8>> {
        // With no wait for a FIFO.
        let flags = libc::O_RDONLY | libc::O_NONBLOCK;
        let own = open_at(self.dir.as_raw_fd(), &self.name, flags | libc::O_NOFOLLOW);
        let file = match own {
            Err(err) if err.raw_os_error() == Some(libc::ELOOP) => {
                open_at(self.parent.as_raw_fd(), &self.target()?, flags)?
            }
            other => other?,
        };
        let file = std::fs::File::from(file);
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
        }
        pod_core::files::read_up_to(&file, &meta, most)
    }

    /// The target of the moved link.
    fn target(&self) -> Result<CString> {
        let mut text = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: the buffer has the length that the call gets.
        let n = unsafe {
            libc::readlinkat(
                self.dir.as_raw_fd(),
                self.name.as_ptr(),
                text.as_mut_ptr().cast(),
                text.len(),
            )
        };
        let n = usize::try_from(n).map_err(|_| Error::last_os_error())?;
        // A target that fills the buffer can be cut short.
        if n == text.len() {
            return Err(Error::from_raw_os_error(libc::ENAMETOOLONG));
        }
        text.truncate(n);
        c_name(&std::ffi::OsString::from_vec(text))
    }

    /// Remove the moved file and the directory.
    pub(super) fn remove(self) -> Result<()> {
        // SAFETY: an open directory and a name that ends with NUL.
        done(unsafe { libc::unlinkat(self.dir.as_raw_fd(), self.name.as_ptr(), 0) })?;
        self.remove_dir();
        Ok(())
    }

    /// Put the file back. A link never replaces a file: when the old name is
    /// taken again, this is an error, and the file stays at [`Aside::place`].
    pub(super) fn put_back(self) -> Result<()> {
        // SAFETY: two open directories and two names that end with NUL.
        done(unsafe {
            libc::linkat(
                self.dir.as_raw_fd(),
                self.name.as_ptr(),
                self.parent.as_raw_fd(),
                self.file.as_ptr(),
                0,
            )
        })?;
        self.remove()
    }

    /// Remove the empty directory. A directory that is not empty stays.
    fn remove_dir(&self) {
        // SAFETY: an open directory and a name that ends with NUL.
        let gone = done(unsafe {
            libc::unlinkat(
                self.parent.as_raw_fd(),
                self.name.as_ptr(),
                libc::AT_REMOVEDIR,
            )
        });
        if let Err(err) = gone {
            tracing::debug!(error = %err, "the private directory stays");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another program moves the private directory and puts its own there, with
    /// a file of the same name.
    #[test]
    fn a_replaced_directory_changes_no_step() {
        for back in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("warp.json");
            std::fs::write(&path, "ours").unwrap();
            let aside = Aside::take(&path).unwrap();
            assert!(!path.exists());
            let (place, private) = (aside.place.clone(), aside.place.parent().unwrap());
            assert_eq!(std::fs::metadata(private).unwrap().mode() & 0o777, 0o700);
            let elsewhere = dir.path().join("elsewhere");
            std::fs::rename(private, &elsewhere).unwrap();
            std::fs::create_dir(private).unwrap();
            std::fs::write(&place, "theirs").unwrap();

            assert_eq!(aside.read(64).unwrap(), b"ours");
            match back {
                false => aside.remove().unwrap(),
                true => aside.put_back().unwrap(),
            }
            assert_eq!(std::fs::read(&place).unwrap(), b"theirs");
            assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
            assert_eq!(std::fs::read(&path).ok(), back.then(|| b"ours".to_vec()));
        }
    }

    /// A newer file at the old name stays, and so does the moved one.
    #[test]
    fn a_file_goes_back_only_to_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("warp.json");
        std::fs::write(&path, "first").unwrap();
        let aside = Aside::take(&path).unwrap();
        std::fs::write(&path, "second").unwrap();
        let place = aside.place.clone();
        let err = aside.put_back().unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read(&place).unwrap(), b"first");
    }
}
