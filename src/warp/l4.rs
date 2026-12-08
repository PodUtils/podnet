//! The L4 door of `warp proxy --l4` (issue 140, T-002): `pod_warp::l4::L4`
//! of PodUtils/podcrates (PodUtils/podnet#804). Each TCP client is one
//! HTTP/3 `CONNECT` stream on one QUIC connection to the door; each new
//! connection opens the `cf-connect-ip` session of stream 0 first.
//!
//! The door takes an IP literal only. A name becomes its addresses by the
//! pins of `--resolve`, then by the resolvers of [`names`], each asked by
//! its address through the door itself: the host resolves no name. The door
//! carries no UDP, so each resolver is one over TLS.

use std::sync::Arc;

use anyhow::{anyhow, Result};
use pod_warp::proxy::names::Names;
use pod_warp::resolver::{Resolver, Resolvers};

pub use pod_warp::l4::{authority, connect_headers_form, Form, L4, OPEN_WAIT, PIPE_BUFFER};
pub use pod_warp::service::l4_sni;

use crate::exit::{self, Fault};

/// The variable of the form of the CONNECT request (`plain`, `extended` or
/// `header`; another value is a configuration error).
pub const FORM_VARIABLE: &str = "PODNET_WARP_L4_FORM";

/// The resolvers of the names of the door when no `--resolver` is set: DNS
/// over TLS to each address and port of the endpoints `dot` of
/// `cloudflare-dns` of `pod-services` (PodUtils/podnet#883 ask 3), checked by
/// the address in its certificate.
pub fn default_resolvers() -> Vec<Resolver> {
    let mut list = Vec::new();
    let Some(dns) = pod_services::get("cloudflare-dns") else {
        return list;
    };
    for addr in dns.endpoints_of("dot").flat_map(|e| e.socket_addrs()) {
        if let Ok(resolver) = Resolver::parse(&format!("tls://{addr}")) {
            if !list.contains(&resolver) {
                list.push(resolver);
            }
        }
    }
    list
}

/// The names of the door from the resolvers `given` (`--resolver`), else
/// [`default_resolvers`], with the TLS client `tls` and the pins of
/// `--resolve`. A resolver on UDP is a usage error (exit 64): the door
/// carries no UDP.
pub fn names_of(given: Vec<Resolver>, tls: Arc<rustls::ClientConfig>) -> Result<Names> {
    let list = if given.is_empty() {
        default_resolvers()
    } else {
        given
    };
    if let Some(udp) = list.iter().find(|r| matches!(r, Resolver::Udp(_))) {
        return Err(exit::fault(
            Fault::Usage,
            anyhow!(
                "warp proxy --l4: the resolver {udp} is on UDP, and the L4 door carries no UDP: \
                 give --resolver tls://IP[#NAME]"
            ),
        ));
    }
    if list.is_empty() {
        return Err(exit::fault(
            Fault::Config,
            anyhow!(
                "warp proxy --l4: no resolver of names over TLS: give --resolver tls://IP[#NAME]"
            ),
        ));
    }
    let mut resolvers = Resolvers::new(list);
    resolvers.tls = Some(tls);
    Ok(Names {
        resolvers,
        pins: Some(Arc::new(crate::resolve::pinned)),
    })
}

/// The names of the door of this process: the resolvers of `--resolver`
/// (or `PODNET_WARP_RESOLVERS`), else [`default_resolvers`].
pub fn names() -> Result<Names> {
    names_of(super::proxy::resolvers_given(), super::tls_client()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    // PodUtils/podnet#804 (T-002): the door asks its resolvers over TLS; a
    // resolver on UDP is refused before a connection, with exit 64.
    #[test]
    fn the_names_of_the_door_take_resolvers_over_tls_only() {
        crate::init_crypto();
        let tls = super::super::tls_client().unwrap();
        let parse = |specs: &[&str]| -> Vec<Resolver> {
            specs.iter().map(|s| Resolver::parse(s).unwrap()).collect()
        };
        let defaults = default_resolvers();
        assert!(!defaults.is_empty());
        assert!(defaults.iter().all(|r| matches!(r, Resolver::Tls { .. })));
        // T-798: the endpoints `dot` of `cloudflare-dns`, in their order.
        let shown: Vec<String> = defaults.iter().map(|r| r.to_string()).collect();
        assert_eq!(
            shown,
            [
                "tls://1.1.1.1:853",
                "tls://1.0.0.1:853",
                "tls://[2606:4700:4700::1111]:853",
                "tls://[2606:4700:4700::1001]:853"
            ]
        );
        type Case = (&'static str, &'static [&'static str], Option<&'static str>);
        let cases: &[Case] = &[
            ("no resolver: the defaults", &[], None),
            ("one over TLS", &["tls://9.9.9.9#dns.quad9.net"], None),
            (
                "one on UDP",
                &["9.9.9.9"],
                Some("the resolver 9.9.9.9:53 is on UDP"),
            ),
            (
                "TLS, then UDP",
                &["tls://1.1.1.1", "8.8.8.8:53"],
                Some("the resolver 8.8.8.8:53 is on UDP"),
            ),
        ];
        for &(what, specs, refused) in cases {
            match (names_of(parse(specs), tls.clone()), refused) {
                (Ok(names), None) => {
                    let want = if specs.is_empty() {
                        defaults.clone()
                    } else {
                        parse(specs)
                    };
                    assert_eq!(names.resolvers.list, want, "{what}");
                    assert!(names.resolvers.tls.is_some(), "{what}");
                    assert!(names.pins.is_some(), "{what}");
                }
                (Err(err), Some(words)) => {
                    assert_eq!(exit::code_of(&err), exit::USAGE, "{what}: {err:#}");
                    let line = format!("{err:#}");
                    assert!(line.contains(words), "{what}: {line}");
                    assert!(line.contains("tls://IP[#NAME]"), "{what}: {line}");
                }
                (got, _) => panic!(
                    "{what}: {:?}",
                    got.map(|_| ()).map_err(|e| format!("{e:#}"))
                ),
            }
        }
    }
}
