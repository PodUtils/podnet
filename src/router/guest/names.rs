//! The table of the fake addresses of a guest, kept over a restart of the
//! router (with `state_dir`). A guest keeps an address longer than the router
//! runs: in its cache, in an open program. So a name keeps its address, and an
//! address never goes to another name.
//!
//! Two files in `state_dir/names.d`, for each guest:
//!
//! * `KEY.names`: one line `ADDRESS NAME CHECK` for each name. CHECK is a hash
//!   of the guest, the address and the name: a torn or damaged line, or a line
//!   of another guest, is not used.
//! * `KEY.mark`: the end of the addresses that the router can have given. The
//!   router gives an address only when the mark on the disk is after it. The
//!   next start goes on from the mark, so an address whose line was lost (a
//!   SIGKILL, a full disk) gets no second name. It has no name, and the policy
//!   refuses it. The lock on this file is the lock of the table.
//!
//! KEY is a hash of the name, the wire and the net of the guest: a guest that
//! is renamed or a second guest has a table of its own.
//!
//! No query waits for the disk ([`Saver`]). The mark is [`BLOCK`] addresses
//! ahead. When the disk stands still for longer than that, or it refuses the
//! mark, a new name gets an address of the last part of the pool ([`SPARE`]).
//! No mark covers this part: a hash of the name chooses the address, and only
//! a lost line and two names with one hash can give it to another name.
//!
//! A table that cannot be opened (a lock, a full disk) is tried again until it
//! opens. Until then, the names get addresses of the last part, then of the
//! part after the mark, from its end.
//!
//! What a SIGKILL loses is what the thread did not write yet. The system has
//! each write after that. No write waits for the platter: a power cut also ends
//! the guests of the host, which are the ones that hold the addresses.

use std::fs::File;
use std::io::{Seek as _, SeekFrom, Write as _};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{bail, Context as _, Result};
use podnet_core::report::say;
use podnet_core::saver::Saver;
use podnet_netns::fakedns::{address_at, index_of, Allot, FakeDns, POOL};

use super::GuestConfig;
use crate::router::user_rules::{short_hash, Keep};

/// The addresses at the end of the pool that the mark does not cover.
const SPARE: u32 = 16 * 1024;
/// The addresses that the mark covers.
const KEPT: u32 = POOL - SPARE;
/// The place of the first address of a new table. A router with no table
/// (`v0.4.0-beta.29`, or no `state_dir`) gives addresses from the start of the
/// pool, and a guest can still hold them. They must get no other name.
const FIRST: u32 = 8 * 1024;
/// The addresses between the last given address and a new mark. A start
/// after a SIGKILL skips at most this number.
const BLOCK: u32 = 64;
/// The most bytes of the file of the names.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// The time that the first new name of a run waits for its mark on the disk.
/// Only one name waits.
const FIRST_MARK: Duration = Duration::from_millis(20);
/// The time that a start waits for the lock of the table: the guest that had
/// it ends at this moment.
const LOCK_LIMIT: Duration = Duration::from_millis(500);

const NAMES_HEAD: &str = "podnet-fake-names 1";
const MARK_HEAD: &str = "podnet-fake-mark 1 ";

/// What the thread of the disk does next.
#[derive(Default)]
struct Work {
    /// The names of a new file, in place of the old one.
    rewrite: Option<Vec<(Ipv4Addr, String)>>,
    names: Vec<(Ipv4Addr, String)>,
    mark: Option<u32>,
}

/// The files of the table. Only the thread of the disk uses them.
struct Files {
    names_path: PathBuf,
    names: Option<File>,
    /// The bytes of the file of the names, up to its last whole line.
    bytes: u64,
    /// A part of a line can be after `bytes`.
    torn: bool,
    mark: File,
    /// The guest, for the check of a line.
    guest: String,
    /// The file that says which guest it is, when it is not there yet.
    who: Option<(PathBuf, String)>,
    /// What the disk refused; the next try takes it.
    left: Work,
    /// The log has the fault of the disk.
    told: bool,
    /// The log has the largest size.
    big: bool,
}

/// What the thread of the disk says to the queries.
#[derive(Default)]
struct Disk {
    /// The addresses before this place can go to a name.
    mark: AtomicU32,
}

/// The addresses of the new names of one guest.
struct Table {
    next: u32,
    /// The mark that the thread of the disk got last.
    asked: u32,
    /// A new name asked for a mark in this run.
    begun: bool,
    /// The log has the end of the pool.
    full: bool,
    disk: Arc<Disk>,
    /// `None`: no file keeps the table now.
    saver: Option<Saver<Work>>,
    closed: bool,
    /// The tries to open the table, while no file keeps it.
    waits: Option<Waits>,
}

/// A table that did not open.
struct Waits {
    /// The table, when a later try opened it.
    opened: Arc<Mutex<Option<Opened>>>,
    /// The thread that tries.
    _tries: Saver<()>,
    /// The names that got an address of the last part.
    names: Vec<(Ipv4Addr, String)>,
    /// The end of the free places from `floor` on, below the last part.
    top: u32,
    /// No run gave a place from here on with a mark.
    floor: u32,
}

/// An open table and the names that it has.
type Opened = (Loaded, Vec<(Ipv4Addr, String)>);

/// The end of a kept table: the last names and the exact mark go to the disk,
/// and the lock goes.
pub struct Closer(Arc<Mutex<Table>>);

/// The [`Allot`] of the table: the [`Closer`] shares it.
struct Shared(Arc<Mutex<Table>>);

impl Allot for Shared {
    fn allot(&mut self, name: &str, used: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .allot(name, used)
    }
}

impl Table {
    fn allot(&mut self, name: &str, used: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr> {
        self.adopt();
        if let Some(ip) = self.kept(name, used) {
            return Some(ip);
        }
        if let Some(ip) = spare(name, used) {
            if let Some(waits) = &mut self.waits {
                waits.names.push((ip, name.to_string()));
            } else if let Some(saver) = self.saver.as_ref().filter(|_| !self.closed) {
                saver.push(|work| work.names.push((ip, name.to_string())));
            }
            return Some(ip);
        }
        let ip = self.waits.as_mut().and_then(|waits| waits.last(used));
        if ip.is_none() && !std::mem::replace(&mut self.full, true) {
            say("route  each fake address of a guest has a name: a new name gets SERVFAIL. For a new table, stop the guest and give it another name");
        }
        ip
    }

    /// Go on with the table that a later try opened.
    fn adopt(&mut self) {
        let Some(waits) = &self.waits else { return };
        let opened = waits
            .opened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some((loaded, has)) = opened else { return };
        let given = self.waits.take().map(|w| w.names).unwrap_or_default();
        *self = loaded.start();
        // The file keeps what it has: an address stays with its first name.
        let ips: std::collections::HashSet<_> = has.iter().map(|(ip, _)| *ip).collect();
        let names: std::collections::HashSet<_> = has.iter().map(|(_, name)| name).collect();
        let new = given
            .into_iter()
            .filter(|(ip, name)| !ips.contains(ip) && !names.contains(name));
        if let Some(saver) = &self.saver {
            saver.push(|work| work.names.extend(new));
        }
    }

    /// The next address before the mark.
    fn kept(&mut self, name: &str, used: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr> {
        let saver = self.saver.as_ref().filter(|_| !self.closed)?;
        // An address that this run gave before the table opened.
        while self.next < KEPT && address_at(self.next).is_some_and(used) {
            self.next += 1;
        }
        let low = self.asked.saturating_sub(self.next) <= BLOCK / 2;
        let mark = (low && self.next < KEPT && self.asked < KEPT).then(|| {
            self.asked = (self.next + BLOCK).min(KEPT);
            self.asked
        });
        let ready = |table: &Table| table.next < table.disk.mark.load(Ordering::Acquire);
        if !std::mem::replace(&mut self.begun, true) {
            saver.push(|work| work.mark = mark.or(work.mark));
            let end = Instant::now() + FIRST_MARK;
            while !ready(self) && !saver.idle() && Instant::now() < end {
                std::thread::sleep(Duration::from_micros(100));
            }
        }
        let ip = ready(self).then(|| address_at(self.next)).flatten();
        if ip.is_some() {
            self.next += 1;
        }
        if ip.is_some() || mark.is_some() {
            saver.push(|work| {
                work.names.extend(ip.map(|ip| (ip, name.to_string())));
                work.mark = mark.or(work.mark);
            });
        }
        ip
    }
}

impl Waits {
    /// The last free address below the last part.
    fn last(&mut self, used: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr> {
        while self.top > self.floor {
            self.top -= 1;
            let ip = address_at(self.top)?;
            if !used(ip) {
                return Some(ip);
            }
        }
        None
    }
}

/// An address of the last part of the pool for `name`: its hash chooses the
/// place, so the name has the same one in most runs.
fn spare(name: &str, used: &dyn Fn(Ipv4Addr) -> bool) -> Option<Ipv4Addr> {
    let hash = short_hash(&[name.as_bytes()], 4);
    let first = u32::from_str_radix(&hash, 16).unwrap_or(0) % SPARE;
    (0..SPARE)
        .filter_map(|n| address_at(KEPT + (first + n) % SPARE))
        .find(|ip| !used(*ip))
}

impl Closer {
    /// Give no kept address after this, and write what is left. It does not
    /// wait.
    pub fn close(&self) {
        let mut table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if std::mem::replace(&mut table.closed, true) {
            return;
        }
        table.waits = None;
        if let Some(saver) = &table.saver {
            // No address after `next` was given: the next start skips none.
            saver.push(|work| work.mark = Some(table.next));
        }
    }

    /// True when the disk has all.
    pub fn done(&self) -> bool {
        let table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        table.saver.as_ref().is_none_or(|saver| saver.idle())
    }
}

impl Drop for Closer {
    fn drop(&mut self) {
        self.close();
    }
}

/// The name of the files of the guest of `config`, and the text that names
/// the guest in the check of a line.
fn key_of(config: &GuestConfig) -> (String, String) {
    let name = config.name.as_deref().unwrap_or("");
    let parts = [
        name.as_bytes(),
        config.wire.as_bytes(),
        config.net.as_bytes(),
    ];
    let hash = short_hash(&parts, 16);
    let shown = if name.is_empty() { "guest" } else { name };
    (format!("{shown}-{}", &hash[..16]), hash)
}

fn check_of(guest: &str, ip: Ipv4Addr, name: &str) -> String {
    short_hash(&[guest.as_bytes(), &ip.octets(), name.as_bytes()], 4)
}

fn line_of(guest: &str, ip: Ipv4Addr, name: &str) -> String {
    format!("{ip} {name} {}\n", check_of(guest, ip, name))
}

/// The fake-IP DNS of the guest of `config`. With a `state_dir`, its table
/// comes from the disk; a fault of the disk is a warning, not an error.
/// `what` names the guest in a log line.
pub fn open(what: &str, config: &GuestConfig, keep: &Keep) -> (FakeDns, Option<Closer>) {
    let Some(dir) = keep.dir("names.d").filter(|_| !keep.is_dry()) else {
        return (FakeDns::new(), None);
    };
    let (key, guest) = key_of(config);
    let mut notes = Vec::new();
    let mut names = Vec::new();
    let place = Place {
        text: format!("{what}: the fake addresses in {}", dir.join(&key).display()),
        dir,
        key,
        guest,
        who: [
            config.name.clone().unwrap_or_default(),
            config.wire.clone(),
            config.net.clone(),
        ],
    };
    let text = place.text.clone();
    let table = match Loaded::open(&place, &mut names, &mut notes) {
        Ok(loaded) => loaded.start(),
        Err(e) => {
            notes.push(format!(
                "the table is not open ({e:#}), and podnet tries again. Until then, a new name can get another address after a restart"
            ));
            place.wait()
        }
    };
    for note in notes {
        say(&format!("route  {text}: {note}"));
    }
    let table = Arc::new(Mutex::new(table));
    let dns = FakeDns::kept(names, Box::new(Shared(table.clone())));
    (dns, Some(Closer(table)))
}

/// Where the table of a guest is.
struct Place {
    dir: PathBuf,
    key: String,
    /// The guest, for the check of a line.
    guest: String,
    /// The name, the wire and the net of the guest.
    who: [String; 3],
    /// The start of a log line.
    text: String,
}

impl Place {
    fn file(&self, end: &str) -> PathBuf {
        self.dir.join(format!("{}.{end}", self.key))
    }

    /// A table with no file, and a thread that tries to open the file.
    fn wait(self) -> Table {
        let mark = File::open(self.file("mark"));
        let floor = match mark.as_ref().map(read_mark) {
            Ok(Some(mark)) => mark,
            // No table yet: no run gave an address with a mark.
            Err(_) if !self.dir.exists() => FIRST,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !self.file("names").exists() => {
                FIRST
            }
            _ => KEPT,
        };
        let opened: Arc<Mutex<Option<Opened>>> = Arc::default();
        let to = opened.clone();
        let tries = Saver::new(move |()| {
            let (mut names, mut notes) = (Vec::new(), Vec::new());
            let Ok(loaded) = Loaded::open(&self, &mut names, &mut notes) else {
                return false;
            };
            notes.push("the table is open now".into());
            for note in notes {
                say(&format!("route  {}: {note}", self.text));
            }
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some((loaded, names));
            true
        });
        tries.push(|()| ());
        Table {
            next: 0,
            asked: 0,
            begun: false,
            full: false,
            disk: Arc::default(),
            saver: None,
            closed: false,
            waits: Some(Waits {
                opened,
                _tries: tries,
                names: Vec::new(),
                top: KEPT,
                floor,
            }),
        }
    }

    /// The guest of another table that this guest probably was: it has the
    /// same name or the same wire. The files `KEY.guest` say it.
    fn was(&self) -> Option<[String; 3]> {
        let own = self.file("guest");
        std::fs::read_dir(&self.dir)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "guest") && *path != own)
            .take(4096)
            .filter_map(|path| {
                let bytes = pod_core::files::read_public(&path, 64 * 1024).ok()?;
                serde_json::from_slice::<[String; 3]>(&bytes).ok()
            })
            .find(|[name, wire, _]| {
                (!name.is_empty() && *name == self.who[0]) || *wire == self.who[1]
            })
    }
}

/// The files of a table that is open and locked.
struct Loaded {
    files: Files,
    next: u32,
    rewrite: Option<Vec<(Ipv4Addr, String)>>,
}

impl Loaded {
    fn open(
        place: &Place,
        names: &mut Vec<(Ipv4Addr, String)>,
        notes: &mut Vec<String>,
    ) -> Result<Loaded> {
        let names_path = place.file("names");
        // The lock is first: another table can still write its last names.
        let mark = open_mark(&place.dir, &place.key);
        // The names count also with no lock.
        let text = match pod_core::files::read_public(&names_path, MAX_BYTES + 4096) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                notes.push(format!("the names cannot be read ({e})"));
                Some(Vec::new())
            }
        };
        let there = text.is_some();
        let read = Read::of(&text.unwrap_or_default(), &place.guest);
        *names = read.names;
        let mark = mark?;

        let marked = names.iter().filter_map(|(ip, _)| index_of(*ip));
        let last = marked.filter(|index| *index < KEPT).max();
        let end = last.map_or(0, |last| last + 1);
        let next = match read_mark(&mark) {
            Some(mark) if mark >= end => mark,
            None if !there => {
                if let Some([name, wire, net]) = place.was() {
                    notes.push(format!("a new table starts, because the name, the wire or the net of the guest changed (before: name {name:?}, wire {wire}, net {net}). An address that the guest has from before can get another name: start the guest again"));
                }
                FIRST
            }
            // The mark is lost. The names say what is given, up to a block.
            _ if last.is_some() && !read.other => {
                notes.push("the mark is damaged: it is made again from the names".into());
                end + BLOCK
            }
            _ => {
                notes.push("the mark and the names are damaged: a new table starts in the middle of the pool, and an address after it can get another name".into());
                (KEPT / 2).max(end + BLOCK)
            }
        };
        let mut rewrite = !there;
        let (mut bytes, mut torn) = (read.whole, read.torn);
        if read.other && there {
            let aside = place.file("names.old");
            let _ = std::fs::rename(&names_path, &aside);
            notes.push(format!("the names are damaged or of another version: they are in {}, and a new table starts", aside.display()));
            rewrite = true;
            (bytes, torn) = (0, true);
        } else if read.bad > 0 {
            notes.push(format!("{} damaged lines are not used", read.bad));
            rewrite = true;
        }
        if read.bytes > MAX_BYTES / 4 * 3 {
            notes.push("the file is large: the older half of the names goes".into());
            // Only names before the mark: no other name gets their addresses.
            names.sort_by_key(|(ip, _)| *ip);
            let marked = |(ip, _): &&(Ipv4Addr, String)| index_of(*ip).is_some_and(|i| i < KEPT);
            let marked = names.iter().filter(marked).count();
            names.drain(..marked.min(names.len() / 2));
            rewrite = true;
        }
        Ok(Loaded {
            files: Files {
                names_path,
                names: None,
                bytes,
                torn,
                mark,
                guest: place.guest.clone(),
                who: (!place.file("guest").exists()).then(|| {
                    (
                        place.file("guest"),
                        serde_json::json!(place.who).to_string(),
                    )
                }),
                left: Work::default(),
                told: false,
                big: false,
            },
            next: next.min(KEPT),
            rewrite: rewrite.then(|| names.clone()),
        })
    }

    /// Start the thread of the disk. The first new name takes the first block.
    fn start(self) -> Table {
        let disk = Arc::new(Disk::default());
        let files = Mutex::new(self.files);
        let said = disk.clone();
        let saver = Saver::new(move |work: Work| {
            let mut files = files.lock().unwrap_or_else(PoisonError::into_inner);
            files.write(work, &said)
        });
        if self.rewrite.is_some() {
            saver.push(|work| {
                work.rewrite = self.rewrite;
                // The mark is first: names with no mark are a damaged table.
                work.mark = Some(self.next);
            });
        }
        Table {
            next: self.next,
            asked: self.next,
            begun: false,
            full: false,
            disk,
            saver: Some(saver),
            closed: false,
            waits: None,
        }
    }
}

/// The file of the mark, open and locked.
fn open_mark(dir: &Path, key: &str) -> Result<File> {
    podnet_core::state::make_dirs(dir).context("making the directory")?;
    let mark = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join(format!("{key}.mark")))
        .context("opening the mark")?;
    take_lock(&mark)?;
    Ok(mark)
}

/// The lock of the table, until [`Files`] ends.
fn take_lock(mark: &File) -> Result<()> {
    let end = Instant::now() + LOCK_LIMIT;
    loop {
        // SAFETY: flock() on a descriptor that `mark` holds open.
        if unsafe { libc::flock(mark.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::WouldBlock {
            return Err(e).context("the lock");
        }
        if Instant::now() >= end {
            bail!("another router has the table");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn read_mark(file: &File) -> Option<u32> {
    let mut bytes = [0u8; 64];
    let n = file.read_at(&mut bytes, 0).ok()?;
    let rest = std::str::from_utf8(&bytes[..n])
        .ok()?
        .strip_prefix(MARK_HEAD)?;
    let (mark, check) = rest.strip_suffix('\n')?.split_once(' ')?;
    (check == short_hash(&[mark.as_bytes()], 4))
        .then(|| mark.parse().ok())
        .flatten()
        .filter(|mark| *mark <= KEPT)
}

/// A name of a query can hold each byte. One that does not fit in a line has
/// no address after a restart.
fn fits(name: &str) -> bool {
    name.bytes().all(|b| b.is_ascii_graphic())
}

fn mark_line(mark: u32) -> String {
    let mark = format!("{mark:08}");
    format!("{MARK_HEAD}{mark} {}\n", short_hash(&[mark.as_bytes()], 4))
}

/// What a file of names holds.
struct Read {
    names: Vec<(Ipv4Addr, String)>,
    /// The lines that are damaged, or of another guest.
    bad: usize,
    /// The first line is not the one of this version.
    other: bool,
    /// The file ends with a part of a line.
    torn: bool,
    bytes: u64,
    /// The bytes up to the last whole line.
    whole: u64,
}

impl Read {
    fn of(bytes: &[u8], guest: &str) -> Read {
        let whole = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        let mut lines = bytes[..whole].split(|b| *b == b'\n');
        let other = lines.next() != Some(NAMES_HEAD.as_bytes());
        let mut read = Read {
            names: Vec::new(),
            bad: 0,
            other,
            torn: whole < bytes.len(),
            bytes: bytes.len() as u64,
            whole: whole as u64,
        };
        if other {
            return read;
        }
        for line in lines.filter(|line| !line.is_empty()) {
            let name = std::str::from_utf8(line).ok().and_then(|line| {
                let mut words = line.split(' ');
                let (ip, name, check) = (words.next()?, words.next()?, words.next()?);
                let ip: Ipv4Addr = ip.parse().ok()?;
                (words.next().is_none() && check == check_of(guest, ip, name))
                    .then(|| (ip, name.to_string()))
            });
            match name {
                Some(name) => read.names.push(name),
                None => read.bad += 1,
            }
        }
        read
    }
}

impl Drop for Files {
    /// A child that another thread started can have a copy of the descriptor
    /// for a moment. The close alone would leave the lock with it.
    fn drop(&mut self) {
        // SAFETY: flock() on a descriptor that `mark` holds open.
        unsafe { libc::flock(self.mark.as_raw_fd(), libc::LOCK_UN) };
    }
}

impl Files {
    /// Write `work` and what is left of the work before it. False when the
    /// disk refused a part, which is then left for the next try.
    fn write(&mut self, work: Work, disk: &Disk) -> bool {
        self.left.names.extend(work.names);
        self.left.rewrite = work.rewrite.or(self.left.rewrite.take());
        self.left.mark = work.mark.or(self.left.mark);
        if let Some(mark) = self.left.mark {
            let done = self
                .mark
                .write_all_at(mark_line(mark).as_bytes(), 0)
                .context("writing the mark");
            // The mark counts only when the disk has it.
            if done.is_ok() {
                self.left.mark = None;
                disk.mark.store(mark, Ordering::Release);
            }
            self.tell("the mark is not written", done);
        }
        if let Some(mut names) = self.left.rewrite.take() {
            names.append(&mut self.left.names);
            let done = self.rewrite(&names);
            if done.is_err() {
                self.left.rewrite = Some(names);
            }
            self.tell("the names are not written", done);
        }
        if let Some((path, who)) = &self.who {
            // It serves a warning only.
            if podnet_core::state::replace_file(path, who.as_bytes(), 0o600).is_ok() {
                self.who = None;
            }
        }
        let names = std::mem::take(&mut self.left.names);
        if !names.is_empty() {
            let done = self.append(&names);
            if done.is_err() {
                self.left.names = names;
            }
            self.tell("new names are not written", done);
        }
        let left = &self.left;
        left.mark.is_none() && left.rewrite.is_none() && left.names.is_empty()
    }

    /// One line for the first fault of the disk; a write that works again
    /// ends it.
    fn tell(&mut self, what: &str, done: Result<()>) {
        match done {
            Ok(()) => self.told = false,
            Err(e) if !self.told => {
                self.told = true;
                say(&format!(
                    "route  the fake addresses in {}: {what} ({e:#}); podnet tries again",
                    self.names_path.display()
                ));
            }
            Err(_) => {}
        }
    }

    fn rewrite(&mut self, names: &[(Ipv4Addr, String)]) -> Result<()> {
        let mut text = format!("{NAMES_HEAD}\n");
        for (ip, name) in names.iter().filter(|(_, name)| fits(name)) {
            text += &line_of(&self.guest, *ip, name);
        }
        podnet_core::state::replace_file(&self.names_path, text.as_bytes(), 0o600)?;
        (self.names, self.bytes, self.torn) = (None, text.len() as u64, false);
        Ok(())
    }

    fn append(&mut self, names: &[(Ipv4Addr, String)]) -> Result<()> {
        let mut text = String::new();
        if self.bytes == 0 {
            text = format!("{NAMES_HEAD}\n");
        }
        for (ip, name) in names.iter().filter(|(_, name)| fits(name)) {
            text += &line_of(&self.guest, *ip, name);
        }
        if self.bytes + text.len() as u64 > MAX_BYTES {
            // A new try does not help. The next start makes the file smaller.
            if !std::mem::replace(&mut self.big, true) {
                say(&format!("route  the fake addresses in {}: the file has its largest size, {MAX_BYTES} bytes: a new name is not kept over a restart", self.names_path.display()));
            }
            return Ok(());
        }
        let mut file = match self.names.take() {
            Some(file) => file,
            None => std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&self.names_path)?,
        };
        if self.torn {
            file.set_len(self.bytes)?;
            self.torn = false;
        }
        // At the end of the last whole line: a part of a line that a full
        // disk left is written over.
        file.seek(SeekFrom::Start(self.bytes))?;
        self.torn = true;
        file.write_all(text.as_bytes())?;
        self.torn = false;
        self.bytes += text.len() as u64;
        self.names = Some(file);
        Ok(())
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
