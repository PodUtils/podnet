//! The steps of a refused bind of each carrier of `link listen` (GitHub #948).

/// GitHub #948: a refused bind of each family of carrier of `link
/// listen`, for each cause: the line of the carrier, `; ` and the step.
#[test]
fn a_refused_bind_of_each_carrier_names_its_cause_and_the_step() {
    use std::io::{Error, ErrorKind};
    let bind = |carrier: &str, at: &str, kind: ErrorKind| {
        let inner = anyhow::Error::new(Error::from(kind))
            .context(format!("the {carrier} carrier: bind {at}"));
        crate::exit::fault(crate::exit::Fault::Unavailable, inner)
    };
    let cases: [(&str, bool, &str, ErrorKind, &str); 8] = [
        (
            "quic",
            false,
            "127.0.0.1:81",
            ErrorKind::PermissionDenied,
            "a port below 1024 needs privilege",
        ),
        (
            "dns",
            false,
            "0.0.0.0:53",
            ErrorKind::PermissionDenied,
            "a port below 1024 needs privilege",
        ),
        (
            "udp",
            false,
            "127.0.0.1:7200",
            ErrorKind::PermissionDenied,
            "this host refuses the UDP listener",
        ),
        (
            "udp",
            false,
            "127.0.0.1:7200",
            ErrorKind::AddrInUse,
            "another process has this UDP port",
        ),
        (
            "poll",
            true,
            "127.0.0.1:81",
            ErrorKind::PermissionDenied,
            "a port below 1024 needs privilege",
        ),
        (
            "sse",
            true,
            "127.0.0.1:7200",
            ErrorKind::PermissionDenied,
            "this host refuses the TCP listener",
        ),
        (
            "chunked",
            true,
            "127.0.0.1:7200",
            ErrorKind::AddrInUse,
            "another process has this address",
        ),
        (
            "httppoll",
            true,
            "127.0.0.1:7200",
            ErrorKind::AddrNotAvailable,
            "no interface of this host",
        ),
    ];
    for (carrier, stream, at, kind, want) in cases {
        let err = super::carrier_bind_fault_of(stream, at, bind(carrier, at, kind));
        let text = crate::exit::text(&err);
        assert_eq!(
            crate::exit::code_of(&err),
            crate::exit::UNAVAILABLE,
            "{text}"
        );
        assert!(
            text.starts_with(&format!("the {carrier} carrier: bind {at}")),
            "{text}"
        );
        assert!(text.contains(want), "{carrier} {kind:?}: {text}");
        assert_eq!(text.matches(want).count(), 1, "{text}");
    }
    // Another class of error stays as it is.
    let usage = crate::exit::fault(crate::exit::Fault::Usage, anyhow::anyhow!("bad"));
    let text = crate::exit::text(&super::carrier_bind_fault_of(false, "x", usage));
    assert_eq!(text, "bad");
}
