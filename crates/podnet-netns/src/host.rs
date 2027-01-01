//! The host that a client or a guest gives as text, with the one reader of
//! `pod_core::deny` ([`parse_host`]). A proxy, a resolver and a URL reader take more
//! than one spelling of an address (`10.1`, `0x0a010203`, `0177.0.0.1`), and a rule
//! sees only the spelling that it knows. So an address goes on as an address, and
//! a host that two readers can read in two ways is refused.

use std::net::{IpAddr, Ipv4Addr};

use pod_core::deny::parse_host;
pub use pod_core::deny::Host;
use pod_core::{Class, Failure, Stage, Target};

/// The host in `text`. The brackets of an IPv6 address are optional: SOCKS5 gives
/// it without them, and the reader of a CONNECT takes them away.
pub fn read(text: &str) -> Result<Host, Failure> {
    let host = match text.contains(':') && !text.starts_with('[') {
        true => parse_host(&format!("[{text}]")),
        false => parse_host(text),
    };
    host.map_err(|e| Failure::new(Stage::Connect, Class::Policy, format!("no such host: {e}")))
}

/// True when `text` is a name, and no address in any spelling.
pub fn is_name(text: &str) -> bool {
    matches!(read(text), Ok(Host::Name(_)))
}

/// The target of `text` and `port`. A name keeps its spelling.
pub fn target(text: &str, port: u16) -> Result<Target, Failure> {
    Ok(match read(text)? {
        Host::Ip(ip) => Target::Addr((ip, port).into()),
        Host::Name(_) => Target::Name {
            host: text.to_string(),
            port,
        },
    })
}

/// The address that another reader takes `text` for, when [`read`] refuses it: the
/// forms of `inet_aton` (`10.1`, `0x7f.1`, `0177.0.0.1`), brackets, percent-encoding,
/// and full-width digits and dots. Only for the words of an error.
pub fn other_spelling(text: &str) -> Option<IpAddr> {
    if read(text).is_ok() {
        return None;
    }
    let mut plain = String::new();
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        plain.push(match c {
            '%' => {
                let code: String = rest.by_ref().take(2).collect();
                char::from(u8::from_str_radix(&code, 16).ok()?)
            }
            '\u{ff10}'..='\u{ff19}' => char::from(b'0' + (c as u32 - 0xff10) as u8),
            '\u{3002}' | '\u{ff0e}' | '\u{ff61}' => '.',
            c => c,
        });
    }
    let plain = plain.trim_start_matches('[').trim_end_matches([']', '.']);
    plain.parse().ok().or_else(|| aton(plain).map(IpAddr::V4))
}

/// The address of `text` as `inet_aton` reads it: one to four numbers, decimal,
/// octal (`0`) or hex (`0x`), and the last one has the bits that are left.
fn aton(text: &str) -> Option<Ipv4Addr> {
    let number = |part: &str| {
        let lower = part.to_ascii_lowercase();
        let (digits, radix) = match (lower.strip_prefix("0x"), lower.strip_prefix('0')) {
            (Some(hex), _) => (hex, 16),
            (None, Some(octal)) if !octal.is_empty() => (octal, 8),
            _ => (&*lower, 10),
        };
        let plain = digits.chars().all(|c| c.is_digit(radix));
        plain.then(|| u32::from_str_radix(digits, radix).ok())?
    };
    let parts: Vec<u32> = text.split('.').map(number).collect::<Option<_>>()?;
    let (last, first) = parts.split_last()?;
    if first.len() > 3 || first.iter().any(|part| *part > 255) {
        return None;
    }
    let left = 32 - 8 * first.len() as u32;
    if u64::from(*last) >> left != 0 {
        return None;
    }
    let high = first
        .iter()
        .fold(0u64, |all, part| all << 8 | u64::from(*part));
    Some(Ipv4Addr::from((high << left) as u32 | last))
}

/// Refuse a rule `KIND:VALUE` that names an address in a spelling that no flow has
/// ([`other_spelling`]): it would never match. The error has the right rule.
pub fn check_rule(spec: &str) -> Result<(), String> {
    let (host, right): (&str, Box<dyn Fn(IpAddr) -> String>) = match spec.split_once(':') {
        Some(("domain", name)) => (
            name.strip_prefix('.').unwrap_or(name),
            Box::new(|ip| format!("cidr:{ip}/{}", if ip.is_ipv4() { 32 } else { 128 })),
        ),
        Some(("tcp", at)) => {
            let Some((host, port)) = at.rsplit_once(':') else {
                return Ok(());
            };
            let right = move |ip: IpAddr| match ip {
                IpAddr::V4(ip) => format!("tcp:{ip}:{port}"),
                IpAddr::V6(ip) => format!("tcp:[{ip}]:{port}"),
            };
            (host, Box::new(right))
        }
        Some(("cidr", net)) if !net.starts_with('@') => {
            let (host, prefix) = net.split_once('/').unwrap_or((net, "32"));
            // The reader of a net takes an address in brackets.
            let bare = host.trim_start_matches('[').trim_end_matches(']');
            (bare, Box::new(move |ip| format!("cidr:{ip}/{prefix}")))
        }
        _ => return Ok(()),
    };
    match other_spelling(host) {
        None => Ok(()),
        Some(ip) => Err(format!(
            "{spec}: {host} is another spelling of the address {ip}, and the rule would never match; write {}",
            right(ip)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule, and the address and the right rule of the error. `None`: it loads.
    #[test]
    fn a_rule_with_another_spelling_is_refused_with_the_right_one() {
        let rows = [
            (
                "tcp:10.1:443",
                Some("10.0.0.1, and the rule would never match; write tcp:10.0.0.1:443"),
            ),
            (
                "tcp:010.1.2.3:22",
                Some("8.1.2.3, and the rule would never match; write tcp:8.1.2.3:22"),
            ),
            (
                "domain:127.1",
                Some("127.0.0.1, and the rule would never match; write cidr:127.0.0.1/32"),
            ),
            ("domain:.127.1", Some("write cidr:127.0.0.1/32")),
            ("domain:0x0A010203", Some("write cidr:10.1.2.3/32")),
            ("domain:167838211", Some("write cidr:10.1.2.3/32")),
            ("domain:10.1.515", Some("write cidr:10.1.2.3/32")),
            ("domain:[10.1.2.3]", Some("write cidr:10.1.2.3/32")),
            ("domain:10%2e1.2.3", Some("write cidr:10.1.2.3/32")),
            ("domain:10.1.2.3..", Some("write cidr:10.1.2.3/32")),
            (
                "domain:\u{ff11}\u{ff10}\u{3002}1.2.3",
                Some("write cidr:10.1.2.3/32"),
            ),
            ("cidr:0177.0.0.1/8", Some("write cidr:127.0.0.1/8")),
            ("cidr:0x7f000001", Some("write cidr:127.0.0.1/32")),
            ("domain:10.1.2.3", None),
            ("domain:.10.1.2.3", None),
            ("domain:10.1.2.3.", None),
            ("tcp:10.1.2.3:443", None),
            ("tcp:10.1.2.3.:443", None),
            ("tcp:[::1]:443", None),
            ("tcp:[::ffff:10.1.2.3]:443", None),
            ("cidr:10.0.0.0/8", None),
            ("cidr:10.1.2.3", None),
            ("cidr:[10.1.2.3]/8", None),
            ("cidr:fc00::/7", None),
            ("cidr:@/etc/10.1", None),
            ("port:443", None),
            ("port:1-1023", None),
            ("domain:.example.com", None),
            ("domain:my_db", None),
            ("domain:*.example", None),
            ("domain:b\u{fc}cher.example", None),
            ("domain:host.123", None),
            ("domain:1.2.3.4.5", None),
            ("domain:256.1.1.1", None),
            ("domain:0xg", None),
            ("tcp:db.example:5432", None),
        ];
        for (spec, want) in rows {
            match (check_rule(spec), want) {
                (Ok(()), None) => {}
                (Err(e), Some(want)) => assert!(e.ends_with(want), "{e}"),
                (got, _) => panic!("{spec}: {got:?}"),
            }
        }
    }

    /// Each spelling of an address that `inet_aton`, `inet_pton` or a URL reader
    /// takes is the address or a refusal, never a name.
    #[test]
    fn a_spelling_of_an_address_is_no_name() {
        let addresses = [
            ("10.1.2.3", "10.1.2.3"),
            ("10.1.2.3.", "10.1.2.3"),
            ("::1", "::1"),
            ("[::1]", "::1"),
            ("fe80::1", "fe80::1"),
            ("::ffff:10.1.2.3", "::ffff:10.1.2.3"),
            ("[::FFFF:A01:203]", "::ffff:10.1.2.3"),
            ("64:ff9b::10.1.2.3", "64:ff9b::a01:203"),
        ];
        for (text, ip) in addresses {
            let want = Target::Addr((ip.parse::<std::net::IpAddr>().unwrap(), 443).into());
            assert_eq!(target(text, 443).unwrap(), want, "{text}");
            assert!(!is_name(text), "{text}");
        }
        for text in [
            "",
            ".",
            "10.1",
            "167838211",
            "0x0a010203",
            "0X0A010203",
            "0xa.1.2.0x3",
            "0177.0.0.1",
            "010.1.2.3",
            "127.1.",
            "10.1.2.3..",
            "10..1",
            "a.0x",
            "a.1",
            "\u{ff11}\u{ff10}.1.2.3",
            "10\u{3002}1\u{3002}2\u{3002}3",
            "\u{2460}0.1.2.3",
            "b\u{fc}cher.example",
            " 10.1.2.3",
            "10.1.2.3 ",
            "10.1.2.3\n",
            "10.1.2.3\0",
            "10.1.2.3\0.example",
            "10.1.2.3\t",
            "10%2e1%2e2%2e3",
            "10.1.2.3%00",
            "fe80::1%eth0",
            "[fe80::1%25eth0]",
            "[10.1.2.3]",
            "10.1.515",
            "127.1",
            "0x7f.1",
            "2130706433",
            "\u{661}\u{660}.1.2.3",
            "10.1.2.\u{b3}",
            "10\u{ff0e}1\u{ff0e}2\u{ff0e}3",
            "10\u{ff61}1\u{ff61}2\u{ff61}3",
            "10.1.2.%33",
            "10.1.2.3%0",
            "10.1.2.3%eth0",
            "10.1.2.3,",
            "10.1.2.+3",
            "10.1.2.3\u{ad}",
            "10.1.2.3\u{200b}",
            "10.1.2.3\u{fffd}",
            "[::1",
            "u@10.1.2.3",
            "10.1.2.3/x",
            "10.1.2.3?x",
            "10.1.2.3#x",
            "10.1.2.3\\x",
        ] {
            let e = target(text, 443).expect_err(text);
            assert_eq!(e.class, Class::Policy, "{text:?}");
            assert!(!is_name(text), "{text:?}");
        }
    }

    /// The names that programs use stay names, as they were written.
    #[test]
    fn a_name_stays_a_name() {
        let long = format!("{}.example", "a".repeat(63));
        let longest = [
            &*"a".repeat(63),
            &*"b".repeat(63),
            &*"c".repeat(63),
            &*"d".repeat(61),
        ];
        let longest = longest.join(".");
        for text in [
            "example.com",
            "Example.COM",
            "example.com.",
            "localhost",
            "db",
            "my_service",
            "_dmarc.example.com",
            "_acme-challenge.example.com",
            "xn--bcher-kva.example",
            "xn--p1ai",
            "1e100.net",
            "0x7f.example",
            "10.1.2.3.example",
            "1.0.0.127.in-addr.arpa",
            "3com.com",
            "a1",
            "x0x1",
            "0xg",
            "a--b.example",
            "-a.example",
            "a-.example",
            "printer.local",
            "git.corp.internal",
            "169-254-169-254.example",
            &long,
            &longest,
        ] {
            let want = Target::Name {
                host: text.to_string(),
                port: 1,
            };
            assert_eq!(target(text, 1).unwrap(), want, "{text}");
        }
    }
}
