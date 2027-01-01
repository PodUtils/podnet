//! podnet-core: the core layer of podnet: the process (`exit`, `rlimit`,
//! `report`), the files and the state (`state`, `yaml`), the network glue
//! (`net`, `trust`, `udp`, `connect`, `services`, `hop`), the network
//! types (`network`: a target, a dialer, datagrams, a network and its
//! link), and the supervisor of detached instances (`detach`, `instances`,
//! `autostart`).
//! The other crates of the workspace use it; it uses none of them. It is a
//! library of podnet, not a stable interface: use the crate `podnet`, which
//! gives each module at its old path (`podnet::exit`).

// The macros below are a copy of the macros of `src/lib.rs` of podnet
// (T-046). Each crate defines them at its root. One macro of this crate
// that defines them in the crate that calls it does not compile: a
// `macro_rules! println` that a macro makes is ambiguous with the
// `println!` of the prelude (E0659).

/// `println!`, `print!` and `eprintln!` that drop a failed write (issue
/// 74). The std macros panic when the write fails: a detached instance
/// writes to its log, and a full disk or a closed stream must not stop it.
/// A command that only prints keeps the default action of SIGPIPE.
macro_rules! println {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stdout(), $($arg)*);
    }};
}

#[allow(unused_macros)]
macro_rules! print {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::write!(::std::io::stdout(), $($arg)*);
    }};
}

macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stderr(), $($arg)*);
    }};
}

pub mod autostart;
pub mod build;
pub mod connect;
pub mod decisions;
pub mod detach;
pub mod exit;
pub mod hop;
pub mod instances;
pub mod metrics;
pub mod net;
pub mod network;
pub mod ports;
pub mod qr;
pub mod race;
pub mod report;
pub mod rlimit;
pub mod saver;
pub mod self_exe;
pub mod services;
pub mod state;
pub mod stdio;
pub mod system_unit;
pub mod told;
pub mod trust;
pub mod udp;
pub mod util;
pub mod yaml;
