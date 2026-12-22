//! Whether the way of the process carries UDP (GitHub #746). A proxy
//! carries no UDP. The answer must hold for each destination, so it comes
//! from settings that send each destination direct: `--no-proxy`, or no
//! proxy variable and no tool's file at all. A proxy with `NO_PROXY`
//! exemptions, a variable that cannot be used, or a proxy for `http://`
//! alone, gives no UDP.

use pod_proxy::ProxyChoice as Choice;

use super::{way, Egress};

impl Egress {
    /// `None` when the datagrams of this way go direct for each
    /// destination; else the words of the refusal. The dialer in effect
    /// decides: the one of this way (a test), else the one of the process.
    pub(super) fn udp_refusal(&self) -> Option<String> {
        let refused = |label: String| Some(format!("the proxy {label} carries no UDP"));
        if let Some(proxy) = &self.via {
            return refused(proxy.label());
        }
        let dialer = self.own.as_deref().unwrap_or(&way().dialer);
        match &dialer.settings().proxy {
            Choice::Direct => None,
            Choice::Via(proxy) => refused(proxy.label()),
            Choice::FromEnvironment(env) => {
                let given = env.proxy.as_ref().or(env.http_proxy.as_ref());
                match given.map(|g| &g.value) {
                    None if env.skipped.is_empty() => None,
                    Some(Ok(proxy)) => refused(proxy.label()),
                    _ => Some(
                        "the proxy settings carry no UDP: a proxy variable cannot be used"
                            .to_string(),
                    ),
                }
            }
        }
    }
}
