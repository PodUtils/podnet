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
pub const MIN_BUDGET: u64 = 1 << 20;

/// The budget of the flag; 0 when the flag is not given.
static FLAG: AtomicU64 = AtomicU64::new(0);

/// A size in bytes: digits, then no unit, `B`, `KiB`, `MiB` or `GiB` (in
/// any case, a space before the unit is allowed). At least [`MIN_BUDGET`].
pub fn parse_budget(text: &str) -> Result<u64, String> {
    let given = text.trim();
    let split = given
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(given.len());
    let (digits, unit) = given.split_at(split);
    let shape = || {
        format!("{text:?} is not a size: give bytes, or a number with KiB, MiB or GiB (for example 32MiB)")
    };
    let shift = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 0,
        "kib" => 10,
        "mib" => 20,
        "gib" => 30,
        _ => return Err(shape()),
    };
    if digits.is_empty() {
        return Err(shape());
    }
    let bytes = digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(1 << shift))
        .ok_or_else(|| format!("{text:?} is too large"))?;
    if bytes < MIN_BUDGET {
        return Err(format!("{text:?} is less than 1 MiB: give 1MiB or more"));
    }
    Ok(bytes)
}

/// [`parse_budget`] of the flag: the line names the flag.
pub fn parse_flag(text: &str) -> anyhow::Result<u64> {
    parse_budget(text).map_err(|why| anyhow::anyhow!("{BUDGET_FLAG}: {why}"))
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
        Some(text) => parse_budget(text)
            .map(Some)
            .map_err(|why| anyhow::anyhow!("{BUDGET_VARIABLE}: {why}")),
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
    /// names the setting for each class of bad value.
    #[test]
    fn a_budget_parses_or_names_the_setting() {
        type Want = Result<Option<u64>, &'static str>;
        let rows: &[(Option<&str>, Want)] = &[
            (None, Ok(None)),
            (Some(""), Ok(None)),
            (Some("  "), Ok(None)),
            (Some("1048576"), Ok(Some(1 << 20))),
            (Some("32MiB"), Ok(Some(32 << 20))),
            (Some(" 32 mib "), Ok(Some(32 << 20))),
            (Some("2048KiB"), Ok(Some(2 << 20))),
            (Some("1GiB"), Ok(Some(1 << 30))),
            (Some("5000000B"), Ok(Some(5_000_000))),
            (Some("1023KiB"), Err("is less than 1 MiB")),
            (Some("0"), Err("is less than 1 MiB")),
            (Some("32MB"), Err("is not a size")),
            (Some("MiB"), Err("is not a size")),
            (Some("-5MiB"), Err("is not a size")),
            (Some("1.5MiB"), Err("is not a size")),
            (Some("lots"), Err("is not a size")),
            (Some("99999999999999999999"), Err("is too large")),
            (Some("17179869184GiB"), Err("is too large")),
        ];
        for (value, want) in rows {
            let got = budget_of(*value).map_err(|e| e.to_string());
            match (want, &got) {
                (Ok(bytes), Ok(got)) => assert_eq!(got, bytes, "{value:?}"),
                (Err(words), Err(line)) => {
                    assert!(line.starts_with(BUDGET_VARIABLE), "{value:?}: {line}");
                    assert!(line.contains(words), "{value:?}: {line}");
                    assert_eq!(line.lines().count(), 1, "{line}");
                }
                _ => panic!("{value:?}: {got:?}, not {want:?}"),
            }
        }
        let flag = parse_flag("1KiB").unwrap_err().to_string();
        assert!(flag.starts_with("--relay-budget: "), "{flag}");
    }
}
