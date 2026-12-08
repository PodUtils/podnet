//! The row `local` of `podnet doctor` (T-635): what this host has, read
//! with no packet. The addresses of the interfaces (no loopback and no
//! link-local address), the default routes of IPv4 and IPv6, and the
//! nameservers of `/etc/resolv.conf` (the parser of
//! `pod_hostprobe::net::resolv`). The row `proxy` gives the proxies.
//! Each run of the doctor has the row; `--offline` has the local rows only.

use std::net::IpAddr;

use serde_json::{json, Value};

/// The file of the system resolver.
pub use pod_hostprobe::net::RESOLV_CONF;

/// The local census of this host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Local {
    pub addresses: Vec<IpAddr>,
    pub default_v4: bool,
    pub default_v6: bool,
    /// The nameservers of `/etc/resolv.conf`, in its order.
    pub resolvers: Vec<String>,
    /// Why the resolvers are not known, when the file does not read.
    pub resolv_error: Option<String>,
    /// The `nameserver` lines with no address that parses.
    pub resolv_invalid: usize,
    /// Why the census is not known, when its read did not end in the time
    /// limit of `--quick` (T-651).
    pub unknown: Option<String>,
}

impl Local {
    /// The fields of `--json`.
    pub fn json(&self) -> Value {
        json!({
            "addresses": self.addresses.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            "default_route": { "ipv4": self.default_v4, "ipv6": self.default_v6 },
            "resolvers": self.resolvers,
            "detail": self.detail(),
        })
    }

    /// The row of a census that did not end in the time limit of `--quick`.
    pub(super) fn late(reason: &str) -> Local {
        Local {
            unknown: Some(reason.to_string()),
            ..Local::default()
        }
    }

    /// One line of words.
    pub fn detail(&self) -> String {
        if let Some(why) = &self.unknown {
            return format!("unknown: {why}");
        }
        let yes = |b: bool| if b { "yes" } else { "no" };
        let addresses = match self.addresses.len() {
            0 => "none".to_string(),
            _ => self
                .addresses
                .iter()
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
                .join(", "),
        };
        let mut resolvers = match (&self.resolv_error, self.resolvers.is_empty()) {
            (Some(why), _) => format!("unknown ({RESOLV_CONF}: {why})"),
            (None, true) => format!("none in {RESOLV_CONF}"),
            (None, false) => self.resolvers.join(", "),
        };
        if self.resolv_error.is_none() && self.resolv_invalid > 0 {
            let n = self.resolv_invalid;
            let lines = if n == 1 { "line" } else { "lines" };
            resolvers.push_str(&format!(" ({n} nameserver {lines} with no address)"));
        }
        format!(
            "addresses {addresses}; default route ipv4 {}, ipv6 {}; resolvers {resolvers}",
            yes(self.default_v4),
            yes(self.default_v6)
        )
    }

    /// The line of the text report.
    pub fn line(&self) -> String {
        format!("local  {}\n", self.detail())
    }
}

/// Read the census of this host. It sends no packet.
pub(super) fn local() -> Local {
    let (resolv, resolv_error) = match std::fs::read_to_string(RESOLV_CONF) {
        Ok(text) => (pod_hostprobe::net::resolv(&text), None),
        Err(e) => (Default::default(), Some(e.to_string())),
    };
    Local {
        addresses: crate::transfer::connect::addresses(),
        default_v4: crate::resolve::has_default_route(false),
        default_v6: crate::resolve::has_default_route(true),
        resolvers: nameservers(&resolv),
        resolv_invalid: resolv.invalid,
        resolv_error,
        unknown: None,
    }
}

/// Each `nameserver` address of a resolver file, in its order, with the
/// zone of a link-local IPv6 address (`fe80::1%eth0`).
fn nameservers(resolv: &pod_hostprobe::net::Resolv) -> Vec<String> {
    resolv.nameservers.iter().map(ToString::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-635, T-811: the nameservers of a resolver file (the parser of
    // pod-hostprobe), with comments, options, a zone and lines with no
    // address, and the words of the row.
    #[test]
    fn the_census_reads_the_nameservers_of_the_file() {
        let table: [(&str, &[&str], usize, &str); 5] = [
            ("", &[], 0, "resolvers none in /etc/resolv.conf"),
            (
                "# nameserver 9.9.9.9\nsearch lan\n",
                &[],
                0,
                "resolvers none in /etc/resolv.conf",
            ),
            (
                "nameserver 10.0.0.2\noptions ndots:1\nnameserver  fd00::53\n",
                &["10.0.0.2", "fd00::53"],
                0,
                "resolvers 10.0.0.2, fd00::53",
            ),
            (
                "nameserver\nnameserver 127.0.0.53 # local\n",
                &["127.0.0.53"],
                1,
                "resolvers 127.0.0.53 (1 nameserver line with no address)",
            ),
            (
                "nameserver fe80::1%eth0\nnameserver bogus\nnameserver 10.0.0.2%eth0\n",
                &["fe80::1%eth0"],
                2,
                "resolvers fe80::1%eth0 (2 nameserver lines with no address)",
            ),
        ];
        for (text, want, invalid, words) in table {
            let resolv = pod_hostprobe::net::resolv(text);
            assert_eq!(nameservers(&resolv), want, "{text:?}");
            assert_eq!(resolv.invalid, invalid, "{text:?}");
            let row = Local {
                resolvers: nameservers(&resolv),
                resolv_invalid: resolv.invalid,
                ..Local::default()
            };
            assert!(row.detail().ends_with(words), "{}", row.detail());
        }
        let row = Local {
            resolv_error: Some("No such file or directory".into()),
            ..Local::default()
        };
        assert!(
            row.detail().contains("resolvers unknown"),
            "{}",
            row.detail()
        );
        assert_eq!(row.json()["default_route"]["ipv6"], false);
        assert!(row.line().starts_with("local  addresses none;"));
    }
}
