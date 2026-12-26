//! The HTTP/2 edge leg through a WebSocket-to-TCP relay
//! (`--transport relay`), and the relay client of the process, over
//! `pod-relay` of PodUtils/podcrates.
//!
//! Some hosts reach the internet only through an HTTPS proxy on port 443,
//! and the proxy does not carry port 7844 of the edge. A relay on port 443
//! (a Cloudflare Worker, for example `tcp.ssh.relay.ajam.dev`) takes a
//! WebSocket at `/connect/{ip}/{port}` and opens TCP to that address. podnet
//! sends the TLS of the HTTP/2 leg (SNI `h2.cftunnel.com`, the edge roots)
//! in the WebSocket, so the relay sees only TLS bytes. The tunnel token does
//! not go to the relay.
//!
//! The token of the relay comes from [`TOKEN_VARIABLE`], or `pod-relay`
//! mints one with `POST /v1/mint`. It goes only in the `X-Relay-Token`
//! header (not in the URL), and no log or error has it. `pod-relay` keeps a
//! minted token and the pool of the relay in the state directory (none with
//! `PODNET_STATE_DIR=none`), tries the hosts of a list in turn, and mints
//! again once for a refused token.
//!
//! Limits of the relay that apply to an edge connection:
//!
//! * TCP only: no QUIC leg.
//! * IPv4 only: the relay has no IPv6 egress.
//! * The relay can end a session after 180 s with no payload (a limit of
//!   the relay, not of podnet). The PING of the HTTP/2
//!   leg (each 30 s) is payload.
//! * A session ends at the byte cap advertised in `/relays.json` (default
//!   64 MiB fallback when unadvertised, up to 1 GiB or uncapped on relays that
//!   advertise a higher `max_session_bytes`) or after 12 h. podnet connects a
//!   replacement before that: at the active byte budget or `SESSION_AGE` the
//!   old connection takes no new stream, and its open streams go on until they
//!   end. When a middlebox strips `Upgrade: websocket` (e.g. `HTTP 426`),
//!   `pod-relay` falls back automatically to the Split-HTTP transport
//!   (`/s/<sid>`), or immediately when `split+https://` / `?transport=split`
//!   is given.

use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{bail, Result};
use pod_relay::cache::Cache;
use pod_relay::rank_path::PathNote;
use pod_relay::relay::{LiveList, RelayList};
use pod_relay::{Context, Names, Settings};

use crate::net::BoxedIo;

pub use budget::{
    budget_from_env, parse_budget, parse_flag as parse_budget_flag, session_budget,
    set_session_budget, BUDGET_FLAG, BUDGET_VARIABLE, MIN_BUDGET,
};

mod budget;
pub(crate) mod observe;
pub(crate) mod sample;
pub(crate) mod writer;
pub use sample::confirm_at_stop_within;

pub use crate::services::default_relay;
pub use pod_relay::RelayBudget;
/// The environment variable with the relay URL.
pub const RELAY_VARIABLE: &str = "PODNET_RELAY";
/// The environment variable with a token for the relay.
pub const TOKEN_VARIABLE: &str = "PODNET_RELAY_TOKEN";
/// The default bytes (both directions, TLS included) after which podnet
/// replaces an edge connection through a relay whose pool document does not
/// advertise a higher `max_session_bytes`.
pub const SESSION_BYTES: u64 = pod_relay::relay::SESSION_BYTE_BUDGET;
/// The age after which podnet replaces an edge connection through the relay.
/// The relay ends a session after 12 h.
pub const SESSION_AGE: Duration = pod_relay::relay::SESSION_TIME_BUDGET;

static RELAY: OnceLock<Relay> = OnceLock::new();

/// Use `relay` for each HTTP/2 edge connection of this process.
pub fn set(relay: Relay) {
    let _ = RELAY.set(relay);
}

/// The relay of this process, when `--transport relay` is in use.
pub fn active() -> Option<&'static Relay> {
    RELAY.get()
}

/// The relay client of this process: podnet's way out (the egress layer and
/// its TLS context), the state directory as the cache of the tokens and of
/// the pool, and podnet's names. One for each process: the sessions share
/// its tokens, its gates and its record of failures.
pub fn context() -> &'static Context {
    static CONTEXT: OnceLock<Context> = OnceLock::new();
    CONTEXT.get_or_init(|| {
        let cache = match crate::state::state_dir() {
            Ok(Some(dir)) => Cache::in_dirs(vec![dir]),
            _ => Cache::none(),
        };
        context_in(cache)
    })
}

/// [`context`] for the relay leg of the tunnel. A clone shares the state
/// of the run: the limits in use, the tokens.
pub fn shared() -> Arc<Context> {
    Arc::new(context().clone())
}

/// A relay client in the way out of this process, with `cache` for the
/// tokens, the pool and the record of failures.
fn context_in(cache: Cache) -> Context {
    let way = pod_ws::Way::new(
        crate::trust::context().clone(),
        crate::egress::egress(None),
        format!("podnet/{}", env!("CARGO_PKG_VERSION")),
    )
    .with_records(crate::egress::resolver());
    // The choice of proxy is read once for the process (`egress::way`), the
    // dial takes it, and `proxy_of` gives it for port 443: an open proves
    // the egress of a relay on port 443 (T-869).
    Context::new(way, cache)
        .with_settings(settings(None, false))
        .with_proxy_of(Arc::new(|host| crate::egress::proxy_for(host, 443)))
        .with_fixed_proxy(Some(443))
}

/// podnet's settings of the relay client: the token that the user gave,
/// and the session budget of the user ([`session_budget`], T-682). Each
/// caller of the context reads the budget: the relay leg that podnet meters
/// and the HTTP/2 edge leg of `pod-cloudflare`.
fn settings(token: Option<String>, prefer_split: bool) -> Settings {
    let names = Names {
        app: "podnet".into(),
        token: TOKEN_VARIABLE.into(),
        cache_dir: "PODNET_STATE_DIR".into(),
        ..Names::default()
    };
    Settings {
        token,
        session_budget: session_budget(),
        prefer_split,
        // A host of the pool whose recent opens are much faster goes before
        // a proven or a preferred host that is slow from here (T-869).
        adaptive_order: true,
        names,
        ..Settings::default()
    }
}

/// The time after which the relay in use ends a session: its own
/// `max_session_ms`, else the 12 h of the default relay.
pub(crate) fn session_cap() -> std::time::Duration {
    let cap = pod_relay::relay::session_time_cap();
    let own = context().in_use().max_session_ms.filter(|ms| *ms > 0);
    own.map_or(cap, |ms| std::time::Duration::from_millis(ms).min(cap))
}

/// Count the bytes of `io` against the budget of one session through the
/// relay in use: spent at its bytes or at its age. A MASQUE session through
/// the relay is replaced when it is spent (the owner ruling of 2026-11-04).
/// The session budget of the user ([`session_budget`]) can lower the bytes.
pub fn meter(io: BoxedIo) -> (BoxedIo, RelayBudget) {
    meter_in(context(), io)
}

/// [`meter`] under the limits that the relay of `ctx` published in its pool
/// document and under the session budget of its settings (T-681, T-682):
/// the budget is less than the constants when the caps of the relay or the
/// budget of the user are less, and never more.
fn meter_in(ctx: &Context, io: BoxedIo) -> (BoxedIo, RelayBudget) {
    let (io, budget) = RelayBudget::meter_for(ctx, io);
    (Box::new(io), budget)
}

/// A WebSocket-to-TCP relay: the hosts of a list, or the default host and
/// the alternates of its pool. A connect tries the first host first, and
/// the next one when it does not open in time or fails (`pod-relay`).
#[derive(Clone)]
pub struct Relay {
    /// The hosts that the user named, or the default host and its pool,
    /// read again when the pool file changed (`pod_relay::relay::LiveList`).
    list: LiveList,
    /// Plain `http://` to a relay on the loopback (the tests).
    plain: bool,
    ctx: Context,
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay")
            .field("url", &self.url())
            .field("token", &"<redacted>")
            .finish()
    }
}

/// The hosts of `url` (a comma list), whether they are plain, and whether any
/// host requested Split-HTTP (`split+https://`, `split+http://`, or
/// `?transport=split`).
fn parse(url: &str) -> Result<(Vec<pod_relay::Relay>, bool, bool)> {
    let items: Vec<&str> = url
        .split(',')
        .map(str::trim)
        .filter(|i| !i.is_empty())
        .collect();
    let Some(first) = items.first() else {
        bail!("the relay URL is empty; for example {}", default_relay());
    };
    let plain_of = |item: &str| {
        let bare = item.strip_prefix("split+").unwrap_or(item);
        bare.starts_with("http://") || bare.starts_with("ws://")
    };
    let plain = plain_of(first);
    if items.iter().any(|item| plain_of(item) != plain) {
        bail!("the relay list {url:?} has http:// and https:// hosts: give one scheme");
    }
    let mut hosts: Vec<pod_relay::Relay> = Vec::new();
    let mut prefer_split = false;
    for item in items {
        let (relay, split) = pod_relay::split_http::parse_relay_with_transport(item)
            .map_err(|e| anyhow::anyhow!(e))?;
        prefer_split |= split;
        if !hosts.contains(&relay) {
            hosts.push(relay);
        }
    }
    Ok((hosts, plain, prefer_split))
}

/// The URL of `relay`: an IPv6 address in brackets, and the port when it is
/// not the default of the scheme.
fn url_of(relay: &pod_relay::Relay, plain: bool) -> String {
    let (scheme, default) = if plain { ("http", 80) } else { ("https", 443) };
    let host = pod_relay::relay::url_host(&relay.host);
    if relay.port == default {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:{}", relay.port)
    }
}

/// The context of the process, cloned with `token` and/or `prefer_split`
/// without mutating the global [`context`].
fn context_with(token: Option<String>, prefer_split: bool) -> Context {
    let token = token.filter(|t| !t.trim().is_empty());
    if token.is_some() || prefer_split {
        context()
            .clone()
            .with_settings(settings(token, prefer_split))
    } else {
        context().clone()
    }
}

fn with_prefer_split(ctx: Context, prefer_split: bool) -> Context {
    if prefer_split && !ctx.settings.prefer_split {
        let mut s = (*ctx.settings).clone();
        s.prefer_split = true;
        ctx.with_settings(s)
    } else {
        ctx
    }
}

impl Relay {
    /// A relay at `url` (`https://host[:port]`, `wss://`, `split+https://`,
    /// or `?transport=split`; a comma list of hosts). Plain `http://`, `ws://`,
    /// or `split+http://` is taken only for a loopback host (tests). `token`
    /// is used as it is; with no token, podnet mints one. The default relay
    /// takes the alternates of its pool.
    pub fn new(url: &str, token: Option<String>) -> Result<Self> {
        Self::new_in(url, context_with(token, false))
    }

    /// [`Relay::new`] with the relay client `ctx`. The default relay reads
    /// its pool from the cache of `ctx` at each connect, when the pool file
    /// changed (T-680).
    fn new_in(url: &str, ctx: Context) -> Result<Self> {
        let (hosts, plain, prefer_split) = parse(url)?;
        let ctx = with_prefer_split(ctx, prefer_split);
        let default = pod_relay::Relay {
            host: pod_relay::default_relay_host().to_string(),
            port: 443,
        };
        let list = if !plain && hosts == [default] {
            LiveList::select(None, None, &ctx.cache).map_err(|e| anyhow::anyhow!(e))?
        } else {
            LiveList::fixed(RelayList {
                hosts,
                explicit: true,
            })
        };
        Ok(Self { list, plain, ctx })
    }

    /// The relay of `url` with only its own host (no alternates): for the
    /// reverse mode and for tests.
    pub fn single(url: &str, token: Option<String>) -> Result<Self> {
        let (hosts, plain, prefer_split) = parse(url)?;
        if hosts.len() != 1 {
            bail!("the relay URL {url:?} names more than one host");
        }
        Ok(Self {
            list: LiveList::fixed(RelayList {
                hosts,
                explicit: true,
            }),
            plain,
            ctx: context_with(token, prefer_split),
        })
    }

    /// The relay of `url`, else of [`RELAY_VARIABLE`], else [`default_relay`],
    /// with the token of [`TOKEN_VARIABLE`].
    pub fn from_env(url: Option<&str>) -> Result<Self> {
        let from_env = std::env::var(RELAY_VARIABLE)
            .ok()
            .filter(|v| !v.trim().is_empty());
        let url = url.map(str::to_string).or(from_env);
        Self::new(
            url.as_deref().unwrap_or(default_relay()),
            std::env::var(TOKEN_VARIABLE).ok(),
        )
    }

    /// The URLs of the hosts, the first host first: for the default
    /// relay, its pool as the cache holds it now.
    pub fn urls(&self) -> Vec<String> {
        self.hosts()
            .hosts
            .iter()
            .map(|h| url_of(h, self.plain))
            .collect()
    }

    /// The host and the port of each of [`Relay::urls`].
    pub(crate) fn host_ports(&self) -> Vec<(String, u16)> {
        let hosts = self.hosts().hosts;
        hosts.into_iter().map(|h| (h.host, h.port)).collect()
    }

    /// The TCP port of the relay.
    pub fn port(&self) -> u16 {
        self.list.first().port
    }

    /// The host of the relay.
    pub fn host(&self) -> &str {
        &self.list.first().host
    }

    /// The base URL of the first host, with no token.
    pub fn url(&self) -> String {
        url_of(self.list.first(), self.plain)
    }

    /// The first host, as `pod-relay` names it.
    pub(crate) fn primary(&self) -> &pod_relay::Relay {
        self.list.first()
    }

    /// The hosts that the next connect tries (T-680).
    fn hosts(&self) -> RelayList {
        self.list.current(&self.ctx.cache)
    }

    /// The context of the calls to this relay.
    pub(crate) fn ctx(&self) -> &Context {
        &self.ctx
    }

    /// The wire of a socket of the reverse road to this relay.
    pub(crate) fn wire(&self) -> pod_relay::reverse::Wire {
        if self.plain {
            pod_relay::reverse::Wire::PlainLoopback
        } else {
            pod_relay::reverse::Wire::Tls
        }
    }

    /// A byte stream to `target` through the relay: the hosts in turn
    /// (`pod-relay`). The open takes at most `timeout`, and not less than
    /// the time of one step of `pod-relay` (a mint, an upgrade).
    pub async fn connect(&self, target: SocketAddr, timeout: Duration) -> Result<BoxedIo> {
        self.connect_noted(target, timeout).await.map(|(io, _)| io)
    }

    /// [`Relay::connect`], and the note of the stream for the order of the
    /// relay hosts by the data path (T-869): the host and the egress that
    /// the connection took, as `pod-relay` proved it; none for no proxy or
    /// an egress that changed during the open.
    pub(crate) async fn connect_noted(
        &self,
        target: SocketAddr,
        timeout: Duration,
    ) -> Result<(BoxedIo, Option<PathNote>)> {
        if target.is_ipv6() {
            bail!("the relay has no IPv6 egress; {target} is IPv6");
        }
        self.open(&target.ip().to_string(), target.port(), timeout)
            .await
            .map_err(|refused| refused.error)
    }

    /// [`Relay::connect`] to a name: the relay resolves it (T-965). A name
    /// that the path of the road does not take is an error before the open.
    pub async fn connect_name(
        &self,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> std::result::Result<BoxedIo, NotOpened> {
        self.open(host, port, timeout).await.map(|(io, _)| io)
    }

    /// Open `/connect/HOST/PORT` at the hosts in turn.
    async fn open(
        &self,
        host: &str,
        port: u16,
        timeout: Duration,
    ) -> std::result::Result<(BoxedIo, Option<PathNote>), NotOpened> {
        let path = pod_relay::relay::forward_path(host, port).map_err(|e| NotOpened {
            error: anyhow::anyhow!(e),
            of_target: true,
        })?;
        let shown = format!("{host}:{port}");
        let trust = crate::trust::ech_trust();
        let relays = self.hosts();
        let request = pod_relay::Request {
            ctx: &self.ctx,
            relays: &relays,
            path: &path,
            trust: &trust,
            target: &shown,
            rounds: 1,
            failover: pod_relay::failover::Mode::default(),
        };
        let url = self.url();
        let mut notes = |note: &str| tracing::info!(relay = %url, "{note}");
        let limit = timeout.max(pod_relay::open::CONNECT_TIMEOUT);
        let open = async {
            if self.plain {
                pod_relay::split_http::open_stream_on_loopback(&request, &mut notes).await
            } else {
                pod_relay::split_http::open_stream(&request, &mut notes).await
            }
        };
        let opened = tokio::time::timeout(limit, open)
            .await
            .map_err(|_| NotOpened {
                error: anyhow::anyhow!(
                    "the relay {url}: no session to {shown} in {} s",
                    limit.as_secs()
                ),
                of_target: false,
            })?
            .map_err(|failure| NotOpened {
                error: anyhow::anyhow!("the relay {url}: {}", said_once(&failure.lines(&shown))),
                of_target: (failure.attempts.iter()).any(|t| refuses_the_target(&t.error, host)),
            })?;
        // The pool URL does not name the host that carries the session.
        tracing::info!(
            relay = %url,
            host = %pod_relay::token::relay_name(&opened.relay),
            transport = ?opened.transport,
            "the relay session opened"
        );
        let name = pod_relay::token::relay_name(&opened.relay);
        let note = PathNote::of_open(&self.ctx.cache, &name, opened.egress.as_deref());
        Ok((Box::new(opened.io), note))
    }
}

/// A session that the relay did not open.
#[derive(Debug)]
pub struct NotOpened {
    pub error: anyhow::Error,
    /// The relay answered, and the target is the cause: another form of the
    /// target can help. False for a relay that is not reached, a refused
    /// token and a limit of the relay.
    pub of_target: bool,
}

/// Whether an answer of the relay is about the target (T-965): a status of
/// the forward road for a target that is bad, refused or not reached. The
/// words tell a refused target (403) from a refused token or a spent budget
/// (403 too). A page of a proxy on the way is no answer of the relay.
fn refuses_the_target(error: &pod_relay::open::OpenError, host: &str) -> bool {
    let pod_relay::open::OpenError::Connect { error, .. } = error else {
        return false;
    };
    let pod_ws::ConnectError::Refused { status, body, .. } = error else {
        return false;
    };
    let words = body.to_ascii_lowercase();
    let words = words.replace(&host.to_ascii_lowercase(), "");
    let of_the_caller = ["token", "quota", "limit", "budget", "spent"];
    matches!(status, 400 | 403 | 404 | 502 | 504)
        && !of_the_caller.iter().any(|word| words.contains(word))
        && !pod_relay::way_refusal::upgrade_refused(error)
}

/// The lines of a failed open in one phrase, each cause once (GitHub #738):
/// the hosts that failed with the same words are named together, as
/// `host-a, host-b: cause`. A line with no host stays as it is.
fn said_once(lines: &[String]) -> String {
    let mut groups: Vec<(Vec<&str>, &str)> = Vec::new();
    for line in lines {
        let (host, cause) = match line.split_once(": ") {
            Some((host, cause)) if !host.is_empty() && !host.contains(' ') => (Some(host), cause),
            _ => (None, line.as_str()),
        };
        match groups.iter_mut().find(|(_, said)| *said == cause) {
            Some((hosts, _)) => {
                if let Some(host) = host.filter(|h| !hosts.contains(h)) {
                    hosts.push(host);
                }
            }
            None => groups.push((host.into_iter().collect(), cause)),
        }
    }
    let phrase = |(hosts, cause): &(Vec<&str>, &str)| match hosts[..] {
        [] => cause.to_string(),
        _ => format!("{}: {cause}", hosts.join(", ")),
    };
    groups.iter().map(phrase).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod relay_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_urls_keep_the_scheme_and_the_port() {
        let relay = Relay::new("https://tcp.ssh.relay.ajam.dev/", None).unwrap();
        assert_eq!(relay.url(), "https://tcp.ssh.relay.ajam.dev");
        assert!(relay.urls().len() > 1, "the default relay takes its pool");
        let relay = Relay::new("wss://relay.example:8443", Some("t".into())).unwrap();
        assert_eq!(
            (relay.url(), relay.port()),
            ("https://relay.example:8443".into(), 8443)
        );
        let relay = Relay::new("http://127.0.0.1:9", None).unwrap();
        assert_eq!(relay.url(), "http://127.0.0.1:9");
        assert_eq!(relay.wire(), pod_relay::reverse::Wire::PlainLoopback);
        let relay = Relay::single("https://[2001:db8::1]:8443", None).unwrap();
        assert_eq!(
            (relay.host(), relay.url()),
            ("2001:db8::1", "https://[2001:db8::1]:8443".into())
        );
        for bad in [
            "",
            " , ",
            "http://relay.example",
            "https://a.example,http://127.0.0.1:9",
        ] {
            assert!(Relay::new(bad, None).is_err(), "{bad}");
        }
        assert!(Relay::single("https://a.example,https://b.example", None).is_err());
    }

    #[test]
    fn the_token_is_not_in_debug_or_url() {
        let relay = Relay::new(default_relay(), Some("ephm1.secret".into())).unwrap();
        assert!(!format!("{relay:?}").contains("secret"));
        assert!(!relay.url().contains("secret"));
    }

    #[test]
    fn split_transport_is_isolated_to_the_relay_context() {
        let split = Relay::new("split+https://relay.example:8443", None).unwrap();
        assert_eq!(split.url(), "https://relay.example:8443");
        assert!(split.ctx().settings.prefer_split);
        let query = Relay::new("https://relay.example?transport=split", None).unwrap();
        assert!(query.ctx().settings.prefer_split);
        let plain = Relay::new("split+http://127.0.0.1:9", None).unwrap();
        assert!(plain.plain);
        assert!(plain.ctx().settings.prefer_split);
        let ws = Relay::new("https://relay.example", None).unwrap();
        assert!(!ws.ctx().settings.prefer_split);
        assert!(!context().settings.prefer_split);
        assert!(Relay::new("https://relay.example?foo=bar", None).is_err());
    }
}
