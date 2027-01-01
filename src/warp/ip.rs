//! The userspace stack over a WARP session: `pod-warp`'s `WarpNet`, with
//! podnet's flags and variables of the stack (`--cc`, `--lanes`,
//! `PODNET_WARP_TCP_BURST`, `PODNET_WARP_TCP_BUFFER`, `PODNET_WARP_LANES`,
//! `PODNET_WARP_NO_CHECK`) and the counters of the links of the process.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};

use anyhow::Result;

use super::pool::{resolve_lanes, OneLane, LANES_VARIABLE};
use super::Warped as _;

/// A live handle on the stack of a session: a `pod_core::Dial` with names
/// resolved inside the tunnel, and its UDP. A clone is a handle on the
/// same session.
pub type WarpStack = pod_warp::WarpNet;

pub use pod_warp::net::CongestionControl;

/// The MTU the tunnel carries. 1280 is the IPv6 minimum and what the WARP
/// client uses; anything larger is dropped by the front door.
pub const TUNNEL_MTU: usize = pod_warp::MTU;

/// The variable with the TCP window of the userspace stack, in segments of
/// the MTU, or `none` for no limit (issue 100). For a measurement.
pub const TCP_BURST_VARIABLE: &str = "PODNET_WARP_TCP_BURST";

/// The variable with the per-flow TCP send/receive buffer of the WARP stack
/// in bytes (64 KiB to 16 MiB; default: [`TCP_BUFFER`]).
pub const TCP_BUFFER_VARIABLE: &str = "PODNET_WARP_TCP_BUFFER";
/// The buffer when the variable is not there. Over a relay, one download needs more than
/// 512 KiB; more than 1 MiB gives no more speed. Only the pages with data take memory.
pub const TCP_BUFFER: usize = 1024 * 1024;
const MIN_TCP_BUFFER: usize = 64 * 1024;
const MAX_TCP_BUFFER: usize = 16 * 1024 * 1024;

/// The variable of the congestion controller of the TCP connections of the
/// stack (issue 134): `none` (the default), `reno` or `cubic`.
pub const CC_VARIABLE: &str = "PODNET_WARP_CC";

/// The variable that turns off the check of the data path of a new session
/// (issue 120).
pub const NO_CHECK_VARIABLE: &str = "PODNET_WARP_NO_CHECK";

static CC: OnceLock<CongestionControl> = OnceLock::new();
static LANES: AtomicUsize = AtomicUsize::new(0);

/// Set the WARP pool lane count of `--lanes` (`1..=16`; clap checks it).
/// Call it before [`check_lanes`].
pub fn set_lanes(n: usize) {
    LANES.store(n.clamp(1, super::pool::MAX_LANES), Ordering::Relaxed);
}

/// The lane count of `--lanes`, when it is given.
pub fn lanes_flag() -> Option<usize> {
    match LANES.load(Ordering::Relaxed) {
        0 => None,
        n => Some(n),
    }
}

/// The lane count of a `warp` command from `--lanes` (`flag`) and the value
/// of `PODNET_WARP_LANES` (`env`): `--lanes` goes first, and the variable
/// is then not read. A bad value of the variable is a configuration error
/// (exit 78).
pub fn lanes_of(flag: Option<usize>, env: Option<&str>) -> Result<usize> {
    resolve_lanes(None, flag, env, OneLane::No)
        .map_err(|msg| crate::exit::fault(crate::exit::Fault::Config, anyhow::anyhow!(msg)))
}

/// Check the lane count of this process before a session opens: `--lanes`
/// (after [`set_lanes`]), else `PODNET_WARP_LANES` (exit 78 on a bad value).
pub fn check_lanes() -> Result<()> {
    let env = std::env::var(LANES_VARIABLE).ok();
    lanes_of(lanes_flag(), env.as_deref()).map(drop)
}

/// Check the variables of the stack (`PODNET_WARP_TCP_BURST`,
/// `PODNET_WARP_TCP_BUFFER`) at the boundary of a client: a bad value is a
/// configuration error (exit 78), not a default. The lane count has its own
/// check, after the spec and `--lanes` (`pool::lanes_for`).
pub fn check_stack() -> Result<()> {
    check_tcp_burst()?;
    check_tcp_buffer()
}

/// Parse a byte size for `PODNET_WARP_TCP_BUFFER` (plain bytes or K/M suffix).
pub fn parse_tcp_buffer(raw: &str) -> Result<usize> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let (digits, mult) = if let Some(n) = lower
        .strip_suffix("mib")
        .or_else(|| lower.strip_suffix('m'))
    {
        (n.trim(), 1024usize * 1024)
    } else if let Some(n) = lower
        .strip_suffix("kib")
        .or_else(|| lower.strip_suffix('k'))
    {
        (n.trim(), 1024usize)
    } else {
        (lower.as_str(), 1usize)
    };
    let base: usize = digits.parse().map_err(|_| {
        crate::exit::fault(
            crate::exit::Fault::Config,
            anyhow::anyhow!(
                "{TCP_BUFFER_VARIABLE}: {trimmed:?} is not a byte size ({MIN_TCP_BUFFER}..={MAX_TCP_BUFFER})"
            ),
        )
    })?;
    let bytes = base.saturating_mul(mult);
    if !(MIN_TCP_BUFFER..=MAX_TCP_BUFFER).contains(&bytes) {
        return Err(crate::exit::fault(
            crate::exit::Fault::Config,
            anyhow::anyhow!(
                "{TCP_BUFFER_VARIABLE}: {bytes} is out of range ({MIN_TCP_BUFFER}..={MAX_TCP_BUFFER})"
            ),
        ));
    }
    Ok(bytes)
}

fn tcp_buffer() -> Result<usize> {
    match std::env::var(TCP_BUFFER_VARIABLE) {
        Ok(v) if !v.trim().is_empty() => parse_tcp_buffer(&v),
        _ => Ok(TCP_BUFFER),
    }
}

/// Check `PODNET_WARP_TCP_BUFFER` before opening a session (exit 78 on invalid value).
pub fn check_tcp_buffer() -> Result<()> {
    tcp_buffer().map(drop)
}

/// `none`, `reno` (RFC 5681) or `cubic` (RFC 9438). Another value is a
/// configuration error (exit 78).
pub fn parse_cc(value: &str) -> Result<CongestionControl> {
    pod_warp::net::parse_cc(value).map_err(|failure| {
        crate::exit::fault(
            crate::exit::Fault::Config,
            anyhow::anyhow!("--cc (or {CC_VARIABLE}): {}", failure.chain()),
        )
    })
}

/// Set the congestion controller of this process (`--cc`). A later call
/// does nothing.
pub fn set_cc(cc: CongestionControl) {
    if CC.set(cc).is_ok() {
        tracing::debug!(
            ?cc,
            "the congestion controller of the TCP connections of WARP"
        );
    }
}

/// The congestion controller: `--cc`, else [`CC_VARIABLE`], else none. A
/// bad variable is reported by [`check_cc`] before this is read.
fn cc() -> CongestionControl {
    if let Some(cc) = CC.get() {
        return *cc;
    }
    std::env::var(CC_VARIABLE)
        .ok()
        .and_then(|v| parse_cc(&v).ok())
        .unwrap_or(CongestionControl::None)
}

/// Check [`CC_VARIABLE`] before a command opens a session: a bad value is a
/// configuration error (exit 78).
pub fn check_cc() -> Result<()> {
    match std::env::var(CC_VARIABLE) {
        Ok(v) => parse_cc(&v).map(drop),
        Err(_) => Ok(()),
    }
}

/// The TCP window of [`TCP_BURST_VARIABLE`]: `None` for no limit.
fn tcp_burst() -> Result<Option<usize>> {
    let value = std::env::var(TCP_BURST_VARIABLE).ok();
    pod_warp::net::parse_tcp_burst(value.as_deref()).map_err(|failure| {
        crate::exit::fault(
            crate::exit::Fault::Config,
            anyhow::anyhow!("{TCP_BURST_VARIABLE}: {}", failure.chain()),
        )
    })
}

/// Check [`TCP_BURST_VARIABLE`] before a command opens a session (issue
/// 111): a bad value is a configuration error (exit 78).
pub fn check_tcp_burst() -> Result<()> {
    tcp_burst().map(drop)
}

/// The counters of the links of the WARP stacks of this process (issue
/// 134): each session adds to them.
static LINK_STATS: LazyLock<Arc<pod_warp::net::DeviceStats>> = LazyLock::new(Default::default);

/// The counters of the links of the WARP stacks of this process.
pub fn link_stats() -> pod_warp::net::DeviceStatsSnapshot {
    LINK_STATS.snapshot()
}

/// The check of the data path of a new session, with the resolvers of the
/// tunnel; none with [`NO_CHECK_VARIABLE`].
pub fn data_path_check() -> Option<pod_warp::DataPathCheck> {
    if std::env::var_os(NO_CHECK_VARIABLE).is_some_and(|v| !v.is_empty()) {
        tracing::debug!("{NO_CHECK_VARIABLE} is set: no check of the data path");
        return None;
    }
    Some(pod_warp::DataPathCheck::of(&super::proxy::resolvers()))
}

/// The settings of the stack of a session of this process.
pub fn net_settings() -> pod_warp::NetSettings {
    // Each command and each network checks the variables first
    // (`check_stack`). A caller that did not gets the default, with a
    // warning: never a silent change of the value.
    let tcp_buffer = tcp_buffer().unwrap_or_else(|err| {
        tracing::warn!(error = %format!("{err:#}"), "the default TCP buffer of WARP is used");
        pod_warp::net::TCP_BUFFER
    });
    let tcp_burst = tcp_burst().unwrap_or_else(|err| {
        tracing::warn!(error = %format!("{err:#}"), "the default TCP window of WARP is used");
        None
    });
    pod_warp::NetSettings {
        tcp_buffer: crate::vnet::stack::window_buffer(tcp_buffer),
        congestion_control: cc(),
        tcp_burst,
        link_stats: Some(LINK_STATS.clone()),
        check: data_path_check(),
        // One cache for the sessions of one device and its settings (the
        // lanes of one pool): an answer of another device or another
        // network can differ.
        dns_cache: Some(Arc::new(pod_warp::dns::DnsCache::new())),
        ..pod_warp::NetSettings::default()
    }
}

/// The stack over `session` with the addresses `v4` and `v6`, with the
/// settings of this process and no check of the data path.
pub fn start(
    session: pod_warp::MasqueSession,
    v4: Option<std::net::Ipv4Addr>,
    v6: Option<std::net::Ipv6Addr>,
) -> Result<WarpStack> {
    let settings = net_settings();
    WarpStack::start(session, v4, v6, &settings, super::report()).warped()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Issues 111 and 134: a bad value is a configuration error (exit 78).
    #[test]
    fn a_bad_value_of_the_stack_is_a_config_error() {
        let err = parse_cc("vegas").unwrap_err();
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG);
        assert!(format!("{err:#}").contains(CC_VARIABLE), "{err:#}");
        assert_eq!(parse_cc("Reno").unwrap(), CongestionControl::Reno);
    }

    // E13 finding 8: `--lanes` goes first and a bad variable is then not
    // read; a bad variable alone is a configuration error (exit 78).
    #[test]
    fn the_lane_count_of_a_command_and_its_exit_code() {
        for (flag, env, want) in [
            (None, None, Some(1)),
            (None, Some(""), Some(1)),
            (None, Some(" 3 "), Some(3)),
            (Some(2), Some("bad"), Some(2)),
            (Some(4), Some("17"), Some(4)),
            (None, Some("bad"), None),
            (None, Some("0"), None),
            (None, Some("17"), None),
        ] {
            match (lanes_of(flag, env), want) {
                (Ok(n), Some(want)) => assert_eq!(n, want, "{flag:?} {env:?}"),
                (Err(err), None) => {
                    assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG, "{env:?}");
                    assert!(format!("{err:#}").contains(LANES_VARIABLE), "{err:#}");
                }
                (got, want) => panic!("{flag:?} {env:?}: {got:?} for {want:?}"),
            }
        }
    }

    #[test]
    fn parse_tcp_buffer_checks_range_and_units() {
        assert_eq!(parse_tcp_buffer("512K").unwrap(), 512 * 1024);
        assert_eq!(parse_tcp_buffer("2M").unwrap(), 2 * 1024 * 1024);
        assert_eq!(parse_tcp_buffer("1048576").unwrap(), 1048576);
        assert!(parse_tcp_buffer("1024").is_err());
        assert!(parse_tcp_buffer("32M").is_err());
        assert!(parse_tcp_buffer("bad").is_err());
    }

    // T-414 (PodUtils/podnet#802 ask 1): the settings of podnet keep the
    // keepalive of `pod-warp` (5 s): an idle MASQUE session over HTTP/2 sends
    // a PING, so a proxy that ended it is found with no packet of a client.
    #[test]
    fn the_settings_keep_the_keepalive_of_an_idle_session() {
        let settings = net_settings();
        assert_eq!(settings.keepalive, pod_warp::net::KEEPALIVE);
        assert_eq!(settings.keepalive, std::time::Duration::from_secs(5));
    }
}
