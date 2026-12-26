use super::*;

/// What a failed connect says of the proxy, by its status and its target.
#[test]
fn a_refusal_of_the_target_says_that_the_proxy_lives() {
    let want: Target = "example.com:443".parse().unwrap();
    let refused = |status, target: &str| DialError::ProxyRefused {
        proxy: "p:1".into(),
        target: target.into(),
        status,
        reason: String::new(),
    };
    let own = "example.com:443";
    let gone = DialError::ProxyUnreachable {
        proxy: "p:1".into(),
        detail: "refused".into(),
    };
    let before = DialError::ProxyRefused {
        proxy: "before:1".into(),
        target: "192.0.2.7:443".into(),
        status: 403,
        reason: String::new(),
    };
    let unreached = DialError::Connect {
        target: "p:1".into(),
        detail: "refused".into(),
        cut: None,
        kind: None,
    };
    let resolve = |host: &str| DialError::Resolve {
        host: host.into(),
        detail: "no such name".into(),
        cause: None,
    };
    let late = |stage| DialError::Timeout {
        step: "the connect".into(),
        after: Duration::from_secs(5),
        stage,
    };
    for (error, says_so) in [
        (refused(403, own), Says::Lives),
        (refused(404, own), Says::Lives),
        (refused(407, own), Says::Down),
        (refused(408, own), Says::Nothing),
        (refused(429, own), Says::Nothing),
        (refused(502, own), Says::Nothing),
        (refused(503, own), Says::Down),
        (refused(504, own), Says::Nothing),
        (refused(400, own), Says::Lives),
        (refused(302, own), Says::Down),
        (refused(405, own), Says::Down),
        (refused(501, own), Says::Down),
        // An address of the name (`resolvers`), and the DNS server.
        (refused(403, "192.0.2.7:443"), Says::Lives),
        (refused(403, "[2001:db8::7]:443"), Says::Lives),
        (refused(502, "192.0.2.7:443"), Says::Nothing),
        (refused(503, "192.0.2.7:443"), Says::Down),
        (refused(403, "10.0.0.53:53"), Says::Nothing),
        // The proxy of the process refuses the address of this proxy.
        (before, Says::Down),
        (gone, Says::Down),
        (unreached, Says::Down),
        (resolve("proxy.test"), Says::Down),
        (resolve("example.com"), Says::Nothing),
        (late(Stage::Proxy), Says::Down),
        (late(Stage::Connect), Says::Nothing),
    ] {
        let text = error.to_string();
        let login = missed(&Failure::from(error.clone())) == ProbeResult::AuthExpired;
        assert_eq!(login, text.contains(": 407"), "{text}");
        let e = Failure::caused(Stage::Proxy, Class::Unavailable, "dial", error);
        assert_eq!(says(&e, &want, "p:1"), says_so, "{text}");
    }
    // T-1004: the same refusal of the DNS server, whose port is the one of the
    // target.
    let dns: Target = "example.com:53".parse().unwrap();
    let server = Failure::caused(
        Stage::Proxy,
        Class::Unavailable,
        "dial",
        refused(403, "10.0.0.53:53"),
    );
    assert_eq!(
        says(&server, &dns, "p:1"),
        Says::Lives,
        "an address of the name"
    );
    let lookup = crate::router::resolving::failed_lookup("example.com", &dns, server);
    assert_eq!(says(&lookup, &dns, "p:1"), Says::Nothing, "{lookup}");
    let plain = |stage, class| Failure::new(stage, class, "a line");
    for (e, says_so) in [
        (plain(Stage::Connect, Class::Timeout), Says::Down),
        (plain(Stage::Dns, Class::Timeout), Says::Nothing),
        (plain(Stage::Connect, Class::Unavailable), Says::Nothing),
    ] {
        assert_eq!(says(&e, &want, "p:1"), says_so, "{e:?}");
    }
    // The first connect: a time limit is no answer.
    for (e, answer) in [
        (Failure::from(refused(504, own)), true),
        (Failure::from(refused(503, own)), false),
        (Failure::from(late(Stage::Connect)), false),
        (plain(Stage::Dns, Class::Timeout), false),
        (plain(Stage::Dns, Class::NotFound), true),
    ] {
        assert_eq!(answered(&e, &want, "p:1"), answer, "{e:?}");
    }
}
