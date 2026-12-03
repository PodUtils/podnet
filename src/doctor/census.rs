//! The row `local` of `podnet doctor` (T-635): what this host has, read
//! with no packet. The addresses of the interfaces (no loopback and no
//! link-local address), the default routes of IPv4 and IPv6, and the
//! nameservers of `/etc/resolv.conf`. The row `proxy` gives the proxies.
//! Each run of the doctor has the row; `--offline` has the local rows only.

use std::net::IpAddr;

use serde_json::{json, Value};

/// The file of the system resolver.
pub const RESOLV_CONF: &str = "/etc/resolv.conf";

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
        let resolvers = match (&self.resolv_error, self.resolvers.is_empty()) {
            (Some(why), _) => format!("unknown ({RESOLV_CONF}: {why})"),
            (None, true) => format!("none in {RESOLV_CONF}"),
            (None, false) => self.resolvers.join(", "),
        };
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
    let (resolvers, resolv_error) = match std::fs::read_to_string(RESOLV_CONF) {
        Ok(text) => (nameservers(&text), None),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };
    Local {
        addresses: crate::transfer::connect::addresses(),
        default_v4: crate::resolve::has_default_route(false),
        default_v6: crate::resolve::has_default_route(true),
        resolvers,
        resolv_error,
        unknown: None,
    }
}

/// Each `nameserver` of the text of a resolver file, in its order.
pub fn nameservers(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            (words.next()? == "nameserver")
                .then(|| words.next().map(str::to_string))
                .flatten()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-635: the nameservers of a resolver file, with comments, options and
    // a line with no address.
    #[test]
    fn the_census_reads_the_nameservers_of_the_file() {
        let table: [(&str, &[&str]); 4] = [
            ("", &[]),
            ("# nameserver 9.9.9.9\nsearch lan\n", &[]),
            (
                "nameserver 10.0.0.2\noptions ndots:1\nnameserver  fd00::53\n",
                &["10.0.0.2", "fd00::53"],
            ),
            (
                "nameserver\nnameserver 127.0.0.53 # local\n",
                &["127.0.0.53"],
            ),
        ];
        for (text, want) in table {
            assert_eq!(nameservers(text), want, "{text:?}");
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
