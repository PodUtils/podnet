//! The check of a chain of hops before the start (T-710).
//!
//! A hop in front of another hop must be SOCKS5: the pod asks it to
//! CONNECT to the next hop. `direct` and a tailscale hop are the only hop.
//! The pod checks the chain of `-x` (and of `--egress`) before the program
//! starts: a chain that cannot work is a usage error (exit 64), not a
//! failure of each connect.

use anyhow::{bail, Result};

use super::{Proxy, ProxyKind};

/// The hop as the command line gives it, with no user and no password.
pub fn hop_as_given(proxy: &Proxy) -> String {
    match (&proxy.kind, &proxy.unix_path) {
        (ProxyKind::Direct, _) => "direct".to_string(),
        (ProxyKind::Tailscale, Some(path)) => format!("tailscale:{path}"),
        (ProxyKind::Socks5, Some(path)) => format!("socks5+unix:{path}"),
        (ProxyKind::Http, Some(path)) => format!("http+unix:{path}"),
        (ProxyKind::Socks5, None) => format!("socks5://{}", proxy.endpoint()),
        (ProxyKind::Http, None) => format!("http://{}", proxy.endpoint()),
        _ => proxy.shown(),
    }
}

/// `Ok` when the pod can dial through `chain`, else the one line of the
/// first hop that cannot be where it is.
pub fn check_chain(chain: &[Proxy]) -> Result<()> {
    if chain.len() < 2 {
        return Ok(());
    }
    for hop in chain {
        match hop.kind {
            ProxyKind::Direct => {
                bail!("direct cannot be chained with another hop; give direct alone")
            }
            ProxyKind::Tailscale => bail!(
                "the hop {} cannot be chained with another hop; give it alone",
                hop_as_given(hop)
            ),
            _ => {}
        }
    }
    for hop in &chain[..chain.len() - 1] {
        if hop.kind != ProxyKind::Socks5 {
            bail!(
                "the hop {} cannot come before another hop; put the https:// or http:// hop last, each hop before it is SOCKS5",
                hop_as_given(hop)
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-710: each order of the hops. `None`: the chain works; else a
    /// word of the line.
    #[test]
    fn a_hop_before_another_must_be_socks5() {
        let rows: &[(&[&str], Option<&str>)] = &[
            (&["https://localhost:18443"], None),
            (&["socks5://127.0.0.1:1", "https://localhost:18443"], None),
            (&["socks5://127.0.0.1:1", "http://127.0.0.1:2"], None),
            (&["socks5://127.0.0.1:1", "socks5h+unix:/s"], None),
            (
                &["https://u:p@localhost:18443", "socks5://127.0.0.1:1"],
                Some("the hop https://localhost:18443 cannot come before"),
            ),
            (
                &["http://127.0.0.1:2", "socks5://127.0.0.1:1"],
                Some("the hop http://127.0.0.1:2 cannot come before"),
            ),
            (
                &["http+unix:/h", "socks5://127.0.0.1:1"],
                Some("the hop http+unix:/h cannot come before"),
            ),
            (
                &[
                    "socks5://127.0.0.1:1",
                    "https://localhost:18443",
                    "socks5://127.0.0.1:3",
                ],
                Some("the hop https://localhost:18443 cannot come before"),
            ),
            (
                &["socks5://127.0.0.1:1", "direct"],
                Some("direct cannot be chained"),
            ),
            (
                &["tailscale:/ts.sock", "socks5://127.0.0.1:1"],
                Some("the hop tailscale:/ts.sock cannot be chained"),
            ),
        ];
        for (specs, want) in rows {
            let chain: Vec<Proxy> = specs.iter().map(|s| Proxy::parse(s).unwrap()).collect();
            let got = check_chain(&chain).err().map(|e| e.to_string());
            match (want, &got) {
                (None, None) => {}
                (Some(word), Some(line)) => {
                    assert!(line.contains(word), "{specs:?}: {line}");
                    assert!(!line.contains("u:p"), "{specs:?}: {line}");
                }
                _ => panic!("{specs:?}: want {want:?}, got {got:?}"),
            }
        }
    }
}
