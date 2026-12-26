//! T-992: the egress policy of the process decides for the target of each
//! network, not only for the far end of the network itself. The policy of this
//! process allows 127.0.0.1 alone, so each network comes up and reaches its
//! far end.

mod test_host;

use std::net::TcpListener;
use std::time::Duration;

use podnet::network::{Class, Ctx, Network as _, Target};
use podnet::policy::{self, Policy};

const POLICY: &str = r#"{"default":"refuse","rules":[
  {"name":"loopback","host":"127.0.0.1","action":"direct"}
]}"#;

/// True when somebody connected to `listener`.
fn connected(listener: &TcpListener) -> bool {
    listener.set_nonblocking(true).unwrap();
    listener.accept().is_ok()
}

#[tokio::test]
async fn each_network_asks_the_policy_for_its_target() {
    test_host::need_loopback!();
    policy::install(Policy::parse(POLICY).unwrap());
    // A relay on the loopback takes no minted token. This is the one test of
    // the process.
    std::env::set_var("PODNET_RELAY_TOKEN", "not-a-secret");
    let far = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = far.local_addr().unwrap().port();
    let proxy = format!("127.0.0.1:{port}");
    // The network, and true when a dial of an allowed target reaches `far`
    // over TCP.
    let rows = [
        ("direct".to_string(), true),
        ("process".into(), true),
        (format!("http://{proxy}"), true),
        (format!("socks5h://{proxy}"), true),
        (format!("socks5://{proxy}"), true),
        (format!("relay:http://{proxy}"), true),
        ("tailscale:/nonexistent/podnet-test.sock".into(), false),
    ];
    for (spec, reaches) in rows {
        let network = podnet::networks::parse(&spec).unwrap();
        let ctx = Ctx::default();
        let up = tokio::time::timeout(Duration::from_secs(10), network.up(&ctx));
        let link = up.await.expect("up in time");
        let link = link.unwrap_or_else(|e| panic!("{spec}: {e:#}"));
        let dial = &link.way.as_ref().unwrap().dial;
        let soon = || tokio::time::Instant::now() + Duration::from_millis(500);
        while connected(&far) {}

        let named = Target::new("secret.example", 443);
        let refused = "no rule matches secret.example:443";
        for result in [
            dial.dial(&named, soon()).await,
            dial.dial_http(&named, soon()).await,
            dial.dial_addrs("secret.example", &[([127, 0, 0, 1], 443).into()], soon())
                .await,
        ] {
            let e = result.expect_err(&spec);
            assert!(e.text().contains(refused), "{spec}: {e}");
            assert_eq!(e.class, Class::Unavailable, "{spec}");
        }
        let Err(e) = dial.datagrams_to(&named).await else {
            panic!("{spec}: UDP goes to a refused target");
        };
        assert_eq!(e.class, Class::Policy, "{spec}: {e}");
        assert!(
            !connected(&far),
            "{spec}: a connection for a refused target"
        );

        let allowed = Target::new("127.0.0.1", port);
        let result = dial.dial(&allowed, soon()).await;
        let text = result.map_or_else(|e| e.text().to_string(), |_| String::new());
        assert!(!text.contains("no rule matches"), "{spec}: {text}");
        assert_eq!(connected(&far), reaches, "{spec}: {text}");
    }
}
