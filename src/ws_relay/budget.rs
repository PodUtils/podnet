//! The session budget of the user (T-681): `--relay-budget` or
//! [`BUDGET_VARIABLE`]. The value can only lower the budget of a session
//! through the relay: `pod_relay::relay::byte_budget` takes it under the
//! constant and under the cap that the relay publishes. It is the field
//! `session_budget` of the settings of the relay client (T-682), so each
//! caller of the context reads it: the relay leg that podnet meters (the
//! relay leg of WARP) and the HTTP/2 edge leg of `pod-cloudflare`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// The variable with the session budget of the user.
pub const BUDGET_VARIABLE: &str = "PODNET_RELAY_SESSION_BUDGET";

/// The flag with the session budget of the user.
pub const BUDGET_FLAG: &str = "--relay-budget";

/// The smallest budget: `pod-relay` ignores a smaller one.
pub const MIN_BUDGET: u64 = pod_relay::settings::MIN_SESSION_BUDGET;

/// The budget of the flag; 0 when the flag is not given.
static FLAG: AtomicU64 = AtomicU64::new(0);

/// A size in bytes under the rule of `pod-relay`
/// (`Settings::session_budget_check`, podcrates v0.91.0, T-3050): digits,
/// then no unit, or `k`, `m`, `g` or `t` (powers of 1024, also `KiB`,
/// `MiB`, `GiB`, `TiB` in any case). At least [`MIN_BUDGET`]. The line of a
/// refusal names `flag`. A space between the number and the unit is
/// allowed, as before the parser of the crate.
fn check(flag: &'static str, text: &str) -> Result<u64, String> {
    let given = text.trim();
    let split = given
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(given.len());
    let (digits, unit) = given.split_at(split);
    let joined = format!("{digits}{}", unit.trim_start());
    pod_relay::settings::Settings::session_budget_check(flag, &joined)
}

/// A size in bytes for the session budget (`check`). The line of a
/// refusal names the flag.
pub fn parse_budget(text: &str) -> Result<u64, String> {
    check(BUDGET_FLAG, text)
}

/// [`parse_budget`] of the flag: the line names the flag.
pub fn parse_flag(text: &str) -> anyhow::Result<u64> {
    parse_budget(text).map_err(|why| anyhow::anyhow!("{why}"))
}

/// Use `bytes` as the session budget of the user (the flag). It wins over
/// [`BUDGET_VARIABLE`].
pub fn set_session_budget(bytes: u64) {
    FLAG.store(bytes, Ordering::Relaxed);
}

/// The budget of [`BUDGET_VARIABLE`], `None` when it is not set or empty.
/// A bad value is an error that names the variable.
pub fn budget_from_env() -> anyhow::Result<Option<u64>> {
    budget_of(std::env::var(BUDGET_VARIABLE).ok().as_deref())
}

/// [`budget_from_env`] of the value `value` of the variable.
fn budget_of(value: Option<&str>) -> anyhow::Result<Option<u64>> {
    match value.filter(|v| !v.trim().is_empty()) {
        None => Ok(None),
        Some(text) => check(BUDGET_VARIABLE, text)
            .map(Some)
            .map_err(|why| anyhow::anyhow!("{why}")),
    }
}

/// The session budget of the user: the flag, else the variable. The
/// command line checks the variable before a command starts (exit 64); a
/// library caller with a bad value gets a warning and no budget of its own.
pub fn session_budget() -> Option<u64> {
    match FLAG.load(Ordering::Relaxed) {
        0 => {
            static ENV: OnceLock<Option<u64>> = OnceLock::new();
            *ENV.get_or_init(|| {
                budget_from_env().unwrap_or_else(|err| {
                    tracing::warn!("{err:#}; the relay budget of pod-relay stays");
                    None
                })
            })
        }
        bytes => Some(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each form of the setting: the sizes that parse, and one line that
    /// names the setting for each class of bad value (the words of
    /// `pod_core::number`).
    #[test]
    fn a_budget_parses_or_names_the_setting() {
        type Want = Result<Option<u64>, &'static str>;
        const LOW: &str = "a session needs at least 1 MiB";
        let rows: &[(Option<&str>, Want)] = &[
            (None, Ok(None)),
            (Some(""), Ok(None)),
            (Some("  "), Ok(None)),
            (Some("1048576"), Ok(Some(1 << 20))),
            (Some("32MiB"), Ok(Some(32 << 20))),
            (Some(" 32 mib "), Ok(Some(32 << 20))),
            (Some("2048KiB"), Ok(Some(2 << 20))),
            (Some("1GiB"), Ok(Some(1 << 30))),
            (Some("1g"), Ok(Some(1 << 30))),
            (Some("64m"), Ok(Some(64 << 20))),
            (Some("5000000B"), Ok(Some(5_000_000))),
            (Some("1023KiB"), Err(LOW)),
            (Some("0"), Err(LOW)),
            (Some("MiB"), Err("not \"MiB\"")),
            (Some("-5MiB"), Err("not \"-5MiB\"")),
            (Some("1.5MiB"), Err("not \"1.5MiB\"")),
            (Some("lots"), Err("not \"lots\"")),
            (Some("99999999999999999999"), Err("is too large")),
            (Some("17179869184GiB"), Err("is too large")),
        ];
        for (value, want) in rows {
            let got = budget_of(*value).map_err(|e| e.to_string());
            match (want, &got) {
                (Ok(bytes), Ok(got)) => assert_eq!(got, bytes, "{value:?}"),
                (Err(words), Err(line)) => {
                    let head =
                        format!("{BUDGET_VARIABLE} takes a size in bytes, with k, m, g or t");
                    assert!(line.starts_with(&head), "{value:?}: {line}");
                    assert!(line.contains(words), "{value:?}: {line}");
                    assert_eq!(line.lines().count(), 1, "{line}");
                }
                _ => panic!("{value:?}: {got:?}, not {want:?}"),
            }
        }
        let flag = parse_flag("1KiB").unwrap_err().to_string();
        assert!(
            flag.starts_with("--relay-budget takes a size in bytes"),
            "{flag}"
        );
        assert!(flag.ends_with(LOW), "{flag}");
    }

    /// Issue #1022: a user-owned relay (non-default deployment) that publishes
    /// `max_session_bytes: u64::MAX` (`UNLIMITED`) lifts the 60 MiB cap via
    /// `Limits::own`, while the default deployment keeps the 60 MiB cap.
    #[test]
    fn own_relay_with_unlimited_cap_lifts_sixty_mib_limit() {
        use pod_relay::pool::Limits;
        use pod_relay::relay::byte_budget_under;

        let own_limits = Limits {
            max_session_bytes: Some(u64::MAX),
            own: true,
            ..Limits::default()
        };
        assert_eq!(byte_budget_under(None, &own_limits), u64::MAX);

        // Default deployment (`own: false`) keeps the 60 MiB cap even if a
        // larger `max_session_bytes` is advertised.
        let default_limits = Limits {
            max_session_bytes: Some(u64::MAX),
            own: false,
            ..Limits::default()
        };
        assert_eq!(
            byte_budget_under(None, &default_limits),
            crate::ws_relay::SESSION_BYTES
        );
    }
}
