//! T-906 (GitHub #1043): a stop signal to `podnet warp run` goes to the
//! program one time. podnet waits for the program and exits with its status,
//! and the program does not stay.
//!
//! Each row runs `warp run` through the stand-in API and edge of
//! `tests/warp_stand_in.rs`, on each backend that this host can run. The
//! command line of the program has a tag of its own. The test finds the host
//! pid of the program by this exact command line in `/proc`, and signals no
//! other process of the pod. A host with no backend skips.

use std::collections::VecDeque;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use libc::{SIGHUP, SIGINT, SIGTERM};

use super::test_host;
use super::through_the_edge::{warp_cmd, world_and_edge};

/// The program waits.
const WAITS: &str = "while :; do sleep 0.1; done";
/// The program leaves a process that runs longer than the test waits for
/// podnet.
const LEAVES_ONE: &str = "sleep 20 >/dev/null 2>&1 & while :; do sleep 0.1; done";
/// The program ends at SIGTERM with its own code, after some work.
const CLEANS_UP: &str = "trap 'sleep 0.3; exit 7' TERM; while :; do sleep 0.1; done";
/// The program ignores SIGTERM.
const IGNORES: &str = "trap '' TERM; while :; do sleep 0.1; done";
/// The program runs for 1 s, and exits with 10 and the count of SIGINT.
const COUNTS: &str = "n=0; i=0; trap 'n=$((n+1))' INT; \
     while [ $i -lt 10 ]; do sleep 0.1; i=$((i+1)); done; exit $((10+n))";

/// How the stop comes.
#[derive(Clone, Copy, Debug)]
enum Stop {
    /// Each signal, after a wait in ms, when the program runs.
    Sent(&'static [(i32, u64)]),
    /// SIGTERM to podnet, then to its process group, as `timeout` does.
    Group,
    /// Ctrl-C on the terminal of podnet, when the program runs.
    CtrlC,
    /// The terminal of podnet closes, when the program runs.
    Hangup,
    /// SIGTERM, this time after the start of podnet.
    Early(Duration),
    /// Two times SIGTERM, 1.2 s apart, while the start of the program waits
    /// for a file with a lease.
    Stalled(File),
}

/// The file with the lease.
#[derive(Clone, Copy, Debug)]
enum File {
    /// The interpreter of a script. pod-hold reads it before its fork.
    Interpreter,
    /// The loader of an ELF program. Only the `execve` opens it.
    Loader,
}

/// What the host of podnet lacks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Host {
    Full,
    /// `pidfd_open` and `pidfd_send_signal` give ENOSYS.
    NoPidfd,
    /// The parent of podnet ignores SIGCHLD.
    IgnoresChildren,
    /// The set-up of the TUN of netns-raw fails: `auto` takes the next backend.
    TunFails,
}

struct Row {
    name: String,
    argv: Vec<String>,
    ready: PathBuf,
    log: PathBuf,
    command: Command,
    terminal: Option<OwnedFd>,
    /// The interpreter of the program, with a lease ([`lease`]).
    lease: Option<std::fs::File>,
    stop: Stop,
    /// The exit code of podnet.
    code: i32,
    /// The program, or its child before the `execve`, stays.
    stays: bool,
}

/// The backends that `podnet pod doctor` finds on this host, and netns-raw
/// when this host can make its namespace.
fn backends() -> Vec<&'static str> {
    let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
        .args(["pod", "doctor", "--json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let mut found: Vec<&'static str> = [("netns", "backend_netns"), ("seccomp", "backend_seccomp")]
        .into_iter()
        .filter(|(_, key)| report[*key] == serde_json::Value::Bool(true))
        .map(|(name, _)| name)
        .collect();
    if podnet_netns::raw::available() {
        found.push("netns-raw");
    }
    found
}

/// One process, by its pidfd: a signal cannot reach a later process that has
/// the same pid.
struct Pinned(OwnedFd);

impl Pinned {
    fn new(pid: i32) -> Option<Pinned> {
        // SAFETY: pidfd_open gives a new descriptor, which nothing else owns.
        unsafe {
            let fd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32;
            (fd >= 0).then(|| Pinned(OwnedFd::from_raw_fd(fd)))
        }
    }

    fn send(&self, signal: i32) {
        let none = std::ptr::null::<libc::siginfo_t>();
        // SAFETY: a descriptor that lives, and no siginfo.
        unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.0.as_raw_fd(),
                signal,
                none,
                0,
            )
        };
    }
}

/// `/proc` is of the PID namespace of this test. Else its numbers are of other
/// processes here, and a signal by such a number can reach any of them. `NSpid`
/// has the pid of this process in each namespace from the one of `/proc` down
/// to its own: one number says that they are the same.
fn proc_is_ours() -> bool {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let pids = status.lines().find_map(|line| line.strip_prefix("NSpid:"));
    pids.is_some_and(|pids| pids.trim() == std::process::id().to_string())
}

/// The program whose command line is `argv`. The second look proves that the
/// descriptor is of that program.
fn program_of(argv: &[String]) -> Option<Pinned> {
    if !proc_is_ours() {
        return None;
    }
    let pid = pid_of(argv)?;
    let pinned = Pinned::new(pid)?;
    (pid_of(argv) == Some(pid)).then_some(pinned)
}

/// The host pid of the process whose command line is `argv`; no zombie has a
/// command line.
fn pid_of(argv: &[String]) -> Option<i32> {
    let mut want = argv.join("\0").into_bytes();
    want.push(0);
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .find(|pid| std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| c == want))
}

/// Wait at most `limit` for `done`.
fn wait_for<T>(limit: Duration, mut done: impl FnMut() -> Option<T>) -> Option<T> {
    let until = Instant::now() + limit;
    loop {
        let got = done();
        if got.is_some() || Instant::now() >= until {
            return got;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// In the child before its `execve`: make the host of the row.
fn limit_host(host: Host, terminal: bool, group: bool) -> std::io::Result<()> {
    // SAFETY: system calls on values that live.
    unsafe {
        if terminal && (libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0) {
            return Err(std::io::Error::last_os_error());
        }
        if group && libc::setpgid(0, 0) < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if host == Host::IgnoresChildren {
            libc::signal(libc::SIGCHLD, libc::SIG_IGN);
        }
        if host != Host::NoPidfd {
            return Ok(());
        }
        let op = |code: u32, jt, jf, k| libc::sock_filter {
            code: code as u16,
            jt,
            jf,
            k,
        };
        let equal = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
        let give = libc::BPF_RET | libc::BPF_K;
        let mut filter = [
            // The number of the call is at offset 0.
            op(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0, 0),
            op(equal, 1, 0, libc::SYS_pidfd_open as u32),
            op(equal, 0, 1, libc::SYS_pidfd_send_signal as u32),
            op(give, 0, 0, libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32),
            op(give, 0, 0, libc::SECCOMP_RET_ALLOW),
        ];
        let program = libc::sock_fprog {
            len: filter.len() as u16,
            filter: filter.as_mut_ptr(),
        };
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) != 0
        {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// A new terminal: the side of the test and the side of podnet.
fn terminal() -> (OwnedFd, OwnedFd) {
    // CLOEXEC from the open: a program of another test must not keep the
    // terminal open.
    let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
    let mut name = [0 as libc::c_char; 64];
    // SAFETY: a buffer with its length; each descriptor is new, and nothing
    // else owns it.
    unsafe {
        let ours = libc::posix_openpt(flags);
        assert!(ours >= 0, "ptmx: {}", std::io::Error::last_os_error());
        let ours = OwnedFd::from_raw_fd(ours);
        let fd = ours.as_raw_fd();
        assert_eq!(libc::grantpt(fd), 0);
        assert_eq!(libc::unlockpt(fd), 0);
        assert_eq!(libc::ptsname_r(fd, name.as_mut_ptr(), name.len()), 0);
        let theirs = libc::open(name.as_ptr(), flags);
        assert!(theirs >= 0, "pts: {}", std::io::Error::last_os_error());
        (ours, OwnedFd::from_raw_fd(theirs))
    }
}

/// Take a write lease on the file at `path`: each open of it, also by an
/// `execve`, waits until the lease ends (`/proc/sys/fs/lease-break-time`,
/// 45 s). None on a file system with no lease.
fn lease(path: &std::path::Path) -> Option<std::fs::File> {
    let file = std::fs::File::open(path).unwrap();
    let fd = file.as_raw_fd();
    // `F_SETSIG` of asm-generic/fcntl.h, which the libc crate does not have.
    const F_SETSIG: libc::c_int = 10;
    // SAFETY: a descriptor that lives. SIGURG, which has no effect, takes the
    // place of the SIGIO of a break.
    let got = unsafe {
        libc::fcntl(fd, F_SETSIG, libc::SIGURG) == 0
            && libc::fcntl(fd, libc::F_SETLEASE, libc::F_WRLCK) == 0
    };
    got.then_some(file)
}

/// A program in `dir` whose start waits for a file with a lease. None when
/// this host cannot make it.
fn stalled(dir: &std::path::Path, file: File) -> Option<(PathBuf, std::fs::File)> {
    use std::os::unix::fs::PermissionsExt as _;
    // A short name: it takes the place of the loader in the ELF file.
    let (program, leased) = (dir.join("p"), dir.join("l"));
    std::fs::copy("/bin/sh", &leased).unwrap();
    let name = leased.to_str()?;
    let bytes = match file {
        File::Interpreter => format!("#!{name}\n").into_bytes(),
        File::Loader => {
            let mut elf = std::fs::read("/bin/sh").unwrap();
            let (at, len) = (0..elf.len()).find_map(|at| {
                let rest = elf[at..].strip_prefix(b"/lib")?;
                let len = 4 + rest.iter().take(60).position(|b| *b == 0)?;
                let loader = elf[at..at + len].windows(4).any(|w| w == b"/ld-");
                (loader && len >= name.len()).then_some((at, len))
            })?;
            elf[at..at + len].fill(0);
            elf[at..at + name.len()].copy_from_slice(name.as_bytes());
            elf
        }
    };
    std::fs::write(&program, bytes).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Some((program, lease(&leased)?))
}

/// Another process waits for the lease of `file`.
fn waits_for(file: &std::fs::File) -> bool {
    // SAFETY: a descriptor that lives.
    unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLEASE) != libc::F_WRLCK }
}

/// Run `row`. Gives the time from the start of podnet to the program, and
/// the fault of the row.
fn run(mut row: Row) -> (Duration, Option<String>) {
    let started = Instant::now();
    let mut podnet = row.command.spawn().unwrap();
    let pid = podnet.id() as i32;
    // This test has not reaped podnet yet, so the pid is of podnet.
    let pinned = Pinned::new(pid).expect("a pidfd of podnet");
    let send = |signal| pinned.send(signal);
    let mut faults = Vec::new();
    let mut took = Duration::ZERO;
    if let Stop::Early(at) = row.stop {
        std::thread::sleep(at.saturating_sub(started.elapsed()));
        send(SIGTERM);
    } else if let Some(file) = &row.lease {
        let stalled = wait_for(Duration::from_secs(40), || waits_for(file).then_some(()));
        if stalled.is_none() {
            faults.push("the start of the program does not wait".to_string());
        }
        send(SIGTERM);
        std::thread::sleep(Duration::from_millis(1200));
        send(SIGTERM);
    } else {
        let runs = wait_for(Duration::from_secs(40), || match podnet.try_wait() {
            Ok(None) => row.ready.exists().then_some(true),
            _ => Some(false),
        });
        took = started.elapsed();
        if runs != Some(true) || pid_of(&row.argv).is_none() {
            faults.push("the program did not start".to_string());
        }
        match row.stop {
            Stop::Sent(signals) => {
                for (signal, after) in signals {
                    std::thread::sleep(Duration::from_millis(*after));
                    send(*signal);
                }
            }
            Stop::Group => {
                send(SIGTERM);
                // The program did not start: podnet can be reaped, and its
                // group can be of another process.
                if faults.is_empty() {
                    // SAFETY: the group of podnet, which is not reaped; the
                    // program is in it.
                    unsafe { libc::kill(-pid, SIGTERM) };
                }
            }
            Stop::Hangup => drop(row.terminal.take()),
            Stop::CtrlC | Stop::Early(_) | Stop::Stalled(_) => {
                let fd = row.terminal.as_ref().unwrap().as_raw_fd();
                // SAFETY: one byte to a descriptor that lives.
                unsafe { libc::write(fd, [3u8].as_ptr().cast(), 1) };
            }
        }
    }
    match wait_for(Duration::from_secs(8), || podnet.try_wait().unwrap()) {
        None => faults.push("podnet did not exit in 8 s".to_string()),
        Some(status) => {
            use std::os::unix::process::ExitStatusExt as _;
            // As a shell gives it.
            let code = status.code().or(status.signal().map(|n| 128 + n));
            if code != Some(row.code) {
                faults.push(format!("podnet ended with {status}, not {}", row.code));
            }
        }
    }
    // A program that the stop reached is gone within this time.
    let gone = wait_for(Duration::from_millis(300), || {
        pid_of(&row.argv).is_none().then_some(())
    });
    if gone.is_none() != row.stays {
        faults.push(format!("the program stays: {}", gone.is_none()));
    }
    // `auto` can take more than one backend: the program starts one time.
    let starts = std::fs::read_to_string(&row.ready).unwrap_or_default();
    if starts.lines().count() > 1 {
        faults.push(format!(
            "the program started {} times",
            starts.lines().count()
        ));
    }
    if let Some(program) = program_of(&row.argv) {
        program.send(libc::SIGKILL);
    }
    let _ = podnet.kill();
    let _ = podnet.wait();
    let said = std::fs::read_to_string(&row.log).unwrap_or_default();
    let fault =
        (!faults.is_empty()).then(|| format!("{}: {}\n{said}", row.name, faults.join("; ")));
    (took, fault)
}

#[tokio::test(flavor = "multi_thread")]
async fn warp_stand_in_run_gives_a_stop_signal_to_the_program() {
    test_host::need_loopback!();
    if !proc_is_ours() {
        eprintln!(
            "skipping, /proc is of another PID namespace: this test finds its programs there"
        );
        return;
    }
    let backends = backends();
    if backends.is_empty() {
        eprintln!("skipping, this host can run no backend of warp run");
        return;
    }
    let (world, edge) = world_and_edge().await;
    let addr = edge.addr;
    let faults = tokio::task::spawn_blocking(move || {
        let dir = crate::test_host::private_dir().unwrap();
        let mut count = 0;
        let mut row = |options: &[&str], backend: &str, script: &str, stop, code, host| {
            count += 1;
            let ready = dir.path().join(format!("{count}.ready"));
            let log = dir.path().join(format!("{count}.log"));
            // The path of the ready file is the tag of the command line. The
            // trap is there before the file.
            let script = match script.split_once("while") {
                Some((before, after)) => {
                    format!("{before}echo start >> {}; while{after}", ready.display())
                }
                None => unreachable!("each program waits"),
            };
            let mut argv = ["sh", "-c", &script].map(String::from).to_vec();
            let mut leased = None;
            if let Stop::Stalled(file) = stop {
                let place = dir.path().join(count.to_string());
                podnet::state::make_dirs(&place).unwrap();
                let (program, file) = stalled(&place, file)?;
                argv = vec![program.to_str().unwrap().to_string()];
                leased = Some(file);
            }
            let mut args = options.to_vec();
            args.extend(["run", "--backend", backend, "--"]);
            args.extend(argv.iter().map(String::as_str));
            let mut command = warp_cmd(&world, addr, &args);
            if leased.is_some() {
                // A child before its `execve` has the command line of podnet.
                argv = std::iter::once(command.get_program())
                    .chain(command.get_args())
                    .map(|arg| arg.to_str().unwrap().to_string())
                    .collect();
            }
            let on_terminal = matches!(stop, Stop::CtrlC | Stop::Hangup);
            let group = matches!(stop, Stop::Group);
            let terminal = on_terminal.then(terminal).map(|(ours, theirs)| {
                command.stdin(theirs);
                ours
            });
            command
                .stdout(Stdio::null())
                .stderr(std::fs::File::create(&log).unwrap());
            if host == Host::TunFails {
                command.env("PODNET_TEST_TUN_FAILS", "1");
            }
            // SAFETY: `limit_host` makes system calls only.
            unsafe { command.pre_exec(move || limit_host(host, on_terminal, group)) };
            Some(Row {
                name: format!("{backend} {options:?} {stop:?} {host:?}"),
                argv,
                ready,
                log,
                command,
                terminal,
                lease: leased,
                stop,
                code,
                // T-912: pod-hold does not tell the child of a start that hangs.
                stays: host == Host::IgnoresChildren
                    || backend == "seccomp" && matches!(stop, Stop::Stalled(File::Loader)),
            })
        };
        let mut faults = Vec::new();
        let mut rows = VecDeque::new();
        // The default backend with more than one lane.
        let term = Stop::Sent(&[(SIGTERM, 0)]);
        rows.extend(row(&["--lanes", "2"], "auto", WAITS, term, 143, Host::Full));
        if backends.iter().any(|backend| *backend != "netns-raw") {
            rows.extend(row(&[], "auto", WAITS, term, 143, Host::TunFails));
            rows.extend(row(&[], "auto", COUNTS, Stop::CtrlC, 11, Host::TunFails));
        }
        for backend in backends {
            // Alone: this row makes the identity, and gives the time of a start.
            let first = row(&[], backend, WAITS, term, 143, Host::Full).unwrap();
            let (start, fault) = run(first);
            faults.extend(fault);
            let table: [(&str, Stop, i32, Host); 11] = [
                // A process that the program leaves does not hold podnet.
                (LEAVES_ONE, term, 143, Host::Full),
                (WAITS, Stop::Sent(&[(SIGINT, 0)]), 130, Host::Full),
                (WAITS, Stop::Sent(&[(SIGHUP, 0)]), 129, Host::Full),
                // The program gives the code. The second signal is the same
                // stop: `timeout` sends two.
                (
                    CLEANS_UP,
                    Stop::Sent(&[(SIGTERM, 0), (SIGTERM, 20)]),
                    7,
                    Host::Full,
                ),
                // A later stop ends a program that ignores the first.
                (
                    IGNORES,
                    Stop::Sent(&[(SIGTERM, 0), (SIGTERM, 1200)]),
                    137,
                    Host::Full,
                ),
                (CLEANS_UP, Stop::Group, 7, Host::Full),
                // The program has one SIGINT, from the terminal.
                (COUNTS, Stop::CtrlC, 11, Host::Full),
                // The kernel gives the hangup to podnet only.
                (WAITS, Stop::Hangup, 129, Host::Full),
                (WAITS, term, 143, Host::NoPidfd),
                (
                    IGNORES,
                    Stop::Sent(&[(SIGTERM, 0), (SIGTERM, 1200)]),
                    137,
                    Host::NoPidfd,
                ),
                // No guard can start: podnet ends at once.
                (WAITS, term, 143, Host::IgnoresChildren),
            ];
            for (script, stop, code, host) in table {
                // The probe of this backend waits for a child: on such a
                // host podnet refuses the backend (exit 3).
                if host == Host::IgnoresChildren && backend == "netns" {
                    continue;
                }
                rows.extend(row(&[], backend, script, stop, code, host));
            }
            // A stop around the fork of the program.
            for before in [80, 50, 35, 25, 18, 12, 8, 5, 3, 1] {
                let at = Stop::Early(start.saturating_sub(Duration::from_millis(before)));
                rows.extend(row(&[], backend, WAITS, at, 143, Host::Full));
            }
            for file in [File::Interpreter, File::Loader] {
                match row(&[], backend, WAITS, Stop::Stalled(file), 143, Host::Full) {
                    Some(row) => rows.push_back(row),
                    None => eprintln!("skipping {file:?}: no lease or no loader name"),
                }
            }
        }
        let rows = Mutex::new(rows);
        let found = Mutex::new(faults);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| loop {
                    let Some(row) = rows.lock().unwrap().pop_front() else {
                        return;
                    };
                    let (_, fault) = run(row);
                    found.lock().unwrap().extend(fault);
                });
            }
        });
        found.into_inner().unwrap()
    })
    .await
    .unwrap();
    drop(edge);
    assert!(
        faults.is_empty(),
        "{} rows:\n{}",
        faults.len(),
        faults.join("\n")
    );
}
