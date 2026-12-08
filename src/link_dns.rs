//! The DNS simplex carrier of the link (T-278, feature `dns`).
//!
//! `pod_link::dns` of PodUtils/podcrates does the work: the frames of the
//! link go up in base32 labels of query names under a zone and come down in
//! TXT answers, one way at a time. The selective-repeat ARQ of `pod-link`
//! runs over the queries, and TLS 1.3 (ALPN `podlink/1`) over the ARQ, each
//! side pinning the Ed25519 key of the other. The dialer starts at most 20
//! queries a second, 8 in flight, and polls when it has nothing to send.
//! This module is the glue:
//!
//! * [`carrier`] makes the carrier from the key of this install, the allow
//!   list, the zone of a listener (`--dns-zone`) and the server of a dialer
//!   (`--dns-server`, else the first `nameserver` of `/etc/resolv.conf`).
//! * [`listen`] runs an authoritative server for the zone on UDP `IP:PORT`.
//! * [`dial`] connects to `KEY@ZONE` through the server. It pins `KEY`.
//! * A refused key exits 77 ([`crate::link::carrier_fault`]).

use std::net::{IpAddr, SocketAddr, SocketAddrV6};

use anyhow::anyhow;
use pod_identity::PublicKey;
use pod_link::dns::Dns;
use pod_link::{CarrierError, CarrierErrorKind, Link, Settings};

use crate::exit::{self, Fault};
use crate::identity::{AllowList, Identity};
use crate::link::{carrier_fault, Door};
use crate::link_keyed::{dialed, listen_on, Tune};
use crate::link_probe::{self, Probe};
use crate::link_tcp::{key_of, keys, provider};

/// The resolver file of the host.
pub use pod_hostprobe::net::RESOLV_CONF;

/// The first `nameserver` of the text of a resolver file that has an
/// address, at port 53 (the parser of `pod_hostprobe::net::resolv`). The
/// zone of a link-local IPv6 address (`fe80::1%eth0`) becomes the scope of
/// the address: the index of the interface, or the number of the zone.
/// A zone that names no interface gives scope 0.
pub fn first_nameserver(text: &str) -> Option<SocketAddr> {
    let first = pod_hostprobe::net::resolv(text)
        .nameservers
        .into_iter()
        .next()?;
    Some(match (first.ip, first.zone) {
        (IpAddr::V6(ip), Some(zone)) => SocketAddr::V6(SocketAddrV6::new(ip, 53, 0, scope(&zone))),
        (ip, _) => SocketAddr::new(ip, 53),
    })
}

/// The scope of a zone: its number, else the index of the interface of
/// that name, else 0.
fn scope(zone: &str) -> u32 {
    if let Ok(n) = zone.parse() {
        return n;
    }
    let Ok(name) = std::ffi::CString::new(zone) else {
        return 0;
    };
    // SAFETY: `name` is a C string that lives through the call.
    unsafe { libc::if_nametoindex(name.as_ptr()) }
}

/// The carrier of this install: it presents the key of `me`, a listener
/// takes the clients of `allow` and serves the zone of `tune`, and a dial
/// sends its queries to the server of `tune`. Its ARQ has the settings of
/// the profile of `tune`.
pub fn carrier(me: &Identity, allow: &AllowList, tune: &Tune) -> Dns {
    let mut dns = Dns::new(provider(), key_of(me)).with_clients(keys(allow));
    if let Some(zone) = &tune.dns_zone {
        dns = dns.zone(zone.clone());
    }
    if let Some(server) = tune.dns_server {
        dns = dns.to(server);
    }
    // T-687: the ARQ of the carrier under the profile of `--link-profile`.
    dns.arq = dns.arq.for_profile(&tune.profile);
    dns
}

fn usage(text: &str) -> anyhow::Error {
    exit::fault(Fault::Usage, anyhow!("the dns carrier: {text}"))
}

/// Listen at `address` (`IP:PORT`, UDP) through `dns`: an authoritative
/// server for its zone. A carrier with no zone exits 64.
pub async fn listen(dns: &Dns, address: &str) -> anyhow::Result<Door> {
    if dns.zone.is_empty() {
        return Err(usage("give the zone of the listener with --dns-zone ZONE"));
    }
    listen_on(dns, address).await
}

/// Connect to `address` (`KEY@ZONE`) through `dns` as the dialer. With no
/// server in `dns`, the queries go to the first `nameserver` of
/// [`RESOLV_CONF`]; with none there, exit 64. The handshake pins `KEY`.
/// Then the key that the listener proved must be in `allow` (else exit 77).
pub async fn dial(
    dns: &Dns,
    allow: &AllowList,
    address: &str,
    settings: Settings,
) -> anyhow::Result<(Link, PublicKey)> {
    let (name, zone) = Dns::address(address).map_err(carrier_fault)?;
    let mut dns = dns.clone();
    let (server, source) = match dns.server {
        Some(server) => (server, Source::Flag),
        None => {
            let text = std::fs::read_to_string(RESOLV_CONF).unwrap_or_default();
            let server = first_nameserver(&text).ok_or_else(|| {
                usage(
                    "give the server with --dns-server IP:PORT (no nameserver in /etc/resolv.conf)",
                )
            })?;
            (server, Source::ResolvConf)
        }
    };
    dns = dns.to(server);
    pod_link::Carrier::available(&dns).map_err(carrier_fault)?;
    let connected = dns.connect(&zone, &name).await;
    dialed(
        connected.map_err(|e| named(e, &zone, server, source)),
        allow,
        settings,
    )
}

/// Where the server of a dial comes from.
#[derive(Debug, Clone, Copy)]
enum Source {
    /// `--dns-server`.
    Flag,
    /// The first `nameserver` of [`RESOLV_CONF`].
    ResolvConf,
}

/// GitHub #945: `pod-link` names the target of a dial `ZONE:53`, a host
/// that the dial does not contact. A handshake that took too long names
/// the zone and the server that got the queries, and the step. Exit 124
/// stays. Another error stays as it is: its source can hold a refused key.
fn named(e: CarrierError, zone: &str, server: SocketAddr, source: Source) -> CarrierError {
    let late = e.kind == CarrierErrorKind::Io(std::io::ErrorKind::TimedOut);
    let target = format!("{zone}:53");
    if !late || !e.text().contains(&target) {
        return e;
    }
    let (via, step) = match source {
        Source::Flag => (
            format!("{zone} through the DNS server {server} (--dns-server)"),
            "check that --dns-server names the listener (the IP:PORT of link listen --carrier dns) or a resolver that sends the zone to it",
        ),
        Source::ResolvConf => (
            format!("{zone} through the DNS server {server} (the first nameserver of {RESOLV_CONF})"),
            "that resolver must send the zone to the listener; else give the listener with --dns-server IP:PORT",
        ),
    };
    let text = e.text().replace(&target, &via);
    CarrierError::new(e.carrier, e.kind, format!("{text}: no answer came; {step}"))
}

/// The carrier for the registry: the facts (the cost class `highest`) and
/// the host check, no key of this install.
pub fn probe() -> Probe<Dns> {
    Probe::new(Dns::new(provider(), link_probe::key()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-811: the first nameserver with an address, at port 53; the zone
    /// of a link-local address is its scope.
    #[test]
    fn the_first_nameserver_of_the_resolver_file() {
        let lo = format!("[fe80::1%{}]:53", scope("lo"));
        for (text, want) in [
            (
                "# a comment\nsearch example\nnameserver fe80::1%7\nnameserver 10.0.0.2\n",
                Some("[fe80::1%7]:53"),
            ),
            ("nameserver fe80::1%lo\n", Some(lo.as_str())),
            ("nameserver fe80::1%no-such-link\n", Some("[fe80::1]:53")),
            ("nameserver 10.0.0.2\n", Some("10.0.0.2:53")),
            ("nameserver nope\nnameserver ::1\n", Some("[::1]:53")),
            ("; nameserver 10.0.0.9\nnameserver 10.0.0.2%eth0\n", None),
            ("nameserver nope\n", None),
            ("", None),
        ] {
            let want = want.map(|w| w.parse::<SocketAddr>().unwrap());
            assert_eq!(first_nameserver(text), want, "{text:?}");
        }
    }

    /// GitHub #945: the line of a dial names the server that got the
    /// queries, not `ZONE:53`; only a handshake that took too long changes.
    #[test]
    fn a_dns_dial_names_the_server_that_it_queried() {
        use std::io::ErrorKind;
        let server: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let late = || {
            CarrierError::new(
                "dns",
                CarrierErrorKind::Io(ErrorKind::TimedOut),
                "the handshake with t.example.com:53 took more than 20s",
            )
        };
        let other = || {
            CarrierError::new(
                "dns",
                CarrierErrorKind::Io(ErrorKind::InvalidData),
                "the listener at t.example.com:53 sent 9 where its acceptance goes",
            )
        };
        let cases: [(CarrierError, Source, &[&str], &[&str]); 3] = [
            (
                late(),
                Source::Flag,
                &[
                    "through the DNS server 127.0.0.1:1 (--dns-server)",
                    "took more than 20s",
                    "check that --dns-server names the listener",
                ],
                &["t.example.com:53"],
            ),
            (
                late(),
                Source::ResolvConf,
                &[
                    "127.0.0.1:1 (the first nameserver of /etc/resolv.conf)",
                    "give the listener with --dns-server",
                ],
                &["t.example.com:53"],
            ),
            (
                other(),
                Source::Flag,
                &["t.example.com:53 sent 9"],
                &["127.0.0.1:1"],
            ),
        ];
        for (e, source, has, lacks) in cases {
            let kind = e.kind;
            let got = named(e, "t.example.com", server, source);
            let text = got.to_string();
            assert_eq!(got.kind, kind, "{text}");
            assert!(text.starts_with("the dns carrier: "), "{text}");
            for want in has {
                assert!(text.contains(want), "{want}: {text}");
            }
            for not in lacks {
                assert!(!text.contains(not), "{not}: {text}");
            }
        }
    }
}
