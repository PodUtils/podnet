//! What an error says to a program: a word of a closed list, the same for each
//! way that was tried, and when to try again. [`crate::exit::tell`] gives it to an
//! error, and [`crate::exit::told_of`] reads it.

/// The part of an error for a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// The word of the cause.
    pub reason: &'static str,
    /// Whether the session had started: bytes can be at the other end.
    pub started: bool,
    /// The sides of the command that had a byte before the failure: `stdin`, `stdout`.
    pub moved: Vec<&'static str>,
    /// Each way that was tried.
    pub ways: Vec<WayTold>,
    /// The seconds that a service asks to wait.
    pub retry_after_s: Option<u64>,
}

/// One way that was tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayTold {
    /// The kind of the way (`relay`, `derp`).
    pub way: &'static str,
    /// Its server, with no secret.
    pub server: String,
    /// The word of its cause.
    pub reason: &'static str,
}

impl Told {
    /// What `err` names, else the word of its exit code. An error that names nothing
    /// does not say that no session had started.
    pub fn of(err: &anyhow::Error) -> Told {
        use crate::exit;
        let code = exit::code_of(err);
        let mut told = exit::told_of(err).cloned().unwrap_or_else(|| {
            Told::new(match code {
                exit::USAGE => "usage",
                exit::NO_INPUT => "no_input",
                exit::OS_ERROR => "os_error",
                exit::NO_PERM => "key_refused",
                exit::CONFIG => "config",
                exit::TIMEOUT => "timeout",
                _ => "failed",
            })
        });
        if code == exit::NO_HOST {
            told.reason = "no_network";
        }
        told
    }

    /// The word `reason` alone, before the start of a session.
    pub fn new(reason: &'static str) -> Told {
        Told {
            reason,
            started: false,
            moved: Vec::new(),
            ways: Vec::new(),
            retry_after_s: None,
        }
    }
}
