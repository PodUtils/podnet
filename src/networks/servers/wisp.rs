//! A Wisp server as a network: `wisp:wss://HOST[:PORT]/PATH` (T-127).
//!
//! Many TCP streams go over one WebSocket to the server, by the Wisp
//! protocol of Mercury Workshop (versions 1 and 2). The server dials the
//! target of each stream. podnet has no code of this road: it is `wisp` of
//! `pod-egress`.
//!
//! * `wisp:wss://HOST[:PORT]/PATH` (TLS, default port 443),
//!   `wisp:ws://HOST[:PORT]/PATH` (no TLS, default port 80),
//!   `wisp:HOST[:PORT]/PATH` (the same as `wss://`), and the form of a
//!   forwarder template, `wisp+wss://` and `wisp+ws://`. The URL takes no
//!   user and no password. `wisp:PORT` is still the SOCKS5 hop of a host
//!   named `wisp`.
//! * The password of Wisp version 2 (T-642) is a setting, not a part of the
//!   spec: `PODNET_WISP_LOGIN_FILE` (a file whose one line is
//!   `USER:PASSWORD`) or `PODNET_WISP_LOGIN` (the same line). It goes to a
//!   server that lists the password extension, over `wss://` alone or to the
//!   loopback. With none, a server that requires a password refuses at `up`.
//! * `up` opens the connection (the WebSocket and the opening of Wisp). The
//!   road is `wisp::Reopening` of `pod-egress` (T-640): a dial that finds the
//!   connection ended opens a new one.

use std::error::Error as _;
use std::sync::Arc;

use pod_egress::wisp::{AtEnd, Connect, Login, Reopening, WispError};
use pod_tls::Trust;
use pod_ws::url::WsUrl;

use super::super::secret::{self, Get};
use super::super::usage;
use super::STEP;
use crate::network::{BoxFuture, Connected, Dial, Failure, Link, Target, Way};

/// The variable of the file of the login: one line `USER:PASSWORD`.
pub const LOGIN_FILE_VARIABLE: &str = "PODNET_WISP_LOGIN_FILE";
/// The variable of the login. The file is the better choice.
pub const LOGIN_VARIABLE: &str = "PODNET_WISP_LOGIN";

/// A server that a spec names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::networks) struct Spec {
    pub(in crate::networks) url: WsUrl,
}

impl Spec {
    /// `wisp:wss://HOST[:PORT]/PATH`, with no query.
    pub(in crate::networks) fn label(&self) -> String {
        format!("wisp:{}", self.url.shown())
    }

    /// The host that the network must reach first.
    pub(in crate::networks) fn target(&self) -> Target {
        Target::new(&self.url.host, self.url.port)
    }
}

/// The URL of a Wisp spec: the text after `wisp:`, or after `wisp+`.
fn url_text(spec: &str) -> Option<&str> {
    let lower = spec.get(..7).unwrap_or(spec).to_ascii_lowercase();
    if lower.starts_with("wisp+ws") {
        return Some(&spec[5..]);
    }
    spec.strip_prefix("wisp:")
}

/// True when `spec` is a Wisp spec. `wisp:PORT` is the SOCKS5 hop of a host
/// named `wisp`, as it was.
pub(super) fn is_wisp(spec: &str) -> bool {
    url_text(spec).is_some_and(|rest| rest.parse::<u16>().is_err())
}

/// Parse `spec`. The error names the spec with no path and no query.
pub(super) fn parse(spec: &str) -> Result<Spec, Failure> {
    let shown = secret::bare(spec);
    let rest = url_text(spec).unwrap_or(spec);
    if rest.is_empty() {
        return Err(usage(format!(
            "{shown}: give the server, wisp:wss://HOST[:PORT]/PATH"
        )));
    }
    let url = if rest.contains("://") {
        rest.to_string()
    } else {
        format!("wss://{}", rest.trim_start_matches("//"))
    };
    WsUrl::parse(&url)
        .map(|url| Spec { url })
        .map_err(|why| usage(format!("{shown}: {why}")))
}

/// The login of the settings, and the form that gave it.
pub(in crate::networks) struct Given {
    login: Option<Login>,
    form: &'static str,
}

/// Read the login with `get`, for the router network `name`. No login is
/// none. A bad line, and a login over `ws://` to a host that is not the
/// loopback, are usage faults that name the variable, never the password.
pub(super) fn settings(get: Get<'_>, name: Option<&str>, spec: &Spec) -> Result<Given, Failure> {
    let vars = [LOGIN_FILE_VARIABLE, LOGIN_VARIABLE];
    let suffix = secret::suffix_of(name, get, &vars);
    let file_var = format!("{LOGIN_FILE_VARIABLE}{suffix}");
    let value_var = format!("{LOGIN_VARIABLE}{suffix}");
    let Some(given) = secret::read(get, &file_var, &value_var)? else {
        return Ok(Given {
            login: None,
            form: "none",
        });
    };
    let variable = &given.variable;
    let login = Login::parse(given.text.trim_end_matches(['\n', '\r']))
        .map_err(|why| usage(format!("{variable}: {why}")))?;
    if !spec.url.tls && !pod_proxy::env::is_loopback(&spec.url.host) {
        return Err(usage(format!(
            "{variable}: a Wisp password goes over wss:// alone, or to this host; {} is ws://",
            spec.label()
        )));
    }
    Ok(Given {
        login: Some(login),
        form: given.form.word(),
    })
}

/// The words of the server (its message of the day) go to the log.
fn note() -> pod_egress::Note {
    Arc::new(|event: pod_core::Event| match event.level {
        pod_core::Level::Info => tracing::info!(kind = event.kind, "{}", event.text),
        pod_core::Level::Warn => tracing::warn!(kind = event.kind, "{}", event.text),
    })
}

/// Bring the network up through `way`: the connection to the server and the
/// opening of Wisp prove its reach, its certificate, its protocol and the
/// login.
pub(super) async fn up(
    spec: &Spec,
    given: Given,
    way: pod_ws::Way,
    trust: Trust,
) -> Result<Link, Failure> {
    let label = spec.label();
    let connect = Connect {
        way,
        trust,
        timeout: STEP,
        note: note(),
        login: given.login,
    };
    // A pipe: the target may still answer after the end of input.
    let road = Reopening::connect(spec.url.clone(), connect, AtEnd::AfterPeer)
        .await
        .map_err(|e| of_connection(&label, e.into()))?;
    let opened = road.opened();
    let status = serde_json::json!({
        "scheme": "wisp",
        "spec": label,
        "tls": spec.url.tls,
        "version": opened.as_ref().map(|o| format!("{}.{}", o.version.0, o.version.1)),
        "confirms": opened.as_ref().map(|o| o.confirm),
        "login": given.form,
    });
    let dial = Named {
        label,
        road: Arc::new(road),
    };
    Ok(Link::new(Some(Way::destination(Arc::new(dial)))).with_status(status))
}

/// `failure` in podnet's words when it is a fault of the connection (the
/// dial, the upgrade, the opening, the CLOSE of stream 0):
/// `LABEL: the Wisp server: ...`. A fault of one stream stays as it is.
fn of_connection(label: &str, failure: Failure) -> Failure {
    let cause = failure.source().and_then(|e| e.downcast_ref::<WispError>());
    match cause {
        Some(e @ (WispError::Connect(_) | WispError::Opening(_) | WispError::Refused(_))) => {
            let (stage, class) = e.stage_and_class();
            let text = format!("{label}: the Wisp server: {}", failure.text());
            Failure::caused(stage, class, text, e.clone())
        }
        _ => failure,
    }
}

/// The road of `pod-egress` under the label of the spec, with podnet's
/// words for a fault of the connection.
struct Named {
    label: String,
    road: Arc<Reopening>,
}

impl Dial for Named {
    fn label(&self) -> String {
        self.label.clone()
    }

    fn proxy_label(&self, target: &Target) -> Option<String> {
        self.road.proxy_label(target)
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            pod_core::Dial::dial(self.road.as_ref(), target, deadline)
                .await
                .map_err(|e| of_connection(&self.label, e))
        })
    }

    fn names_inside(&self) -> bool {
        true
    }
}
