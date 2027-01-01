//! The host that a client or a guest gives as text, with the one reader of
//! `pod_core::deny` ([`parse_host`]). A proxy, a resolver and a URL reader take more
//! than one spelling of an address (`10.1`, `0x0a010203`, `0177.0.0.1`), and a rule
//! sees only the spelling that it knows. So an address goes on as an address, and
//! a host that two readers can read in two ways is refused.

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

#[cfg(test)]
mod tests {
    use super::*;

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
