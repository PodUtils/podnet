//! The proof of `net doctor`, and the policy of this crate through the
//! hooks of `pod-netstack`. The tests of the stack itself are in
//! `pod-netstack` (PodUtils/podcrates), with their names.

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::dns::Resolver;
use crate::policy::Acl;

#[test]
fn proof_completes() {
    let report = loopback_proof();
    assert!(report.passed(), "{}", report.render());
    assert!(
        report.link_layer == "in-process loopback",
        "the loopback proof must say which link it ran over: {:?}",
        report.link_layer
    );
    assert!(report.bytes_received > 20);
    assert!(report.render().contains("PROOF"));
    // Issue 53: the teardown ran.
    assert_eq!(report.server_exchange_state, "ESTABLISHED");
    assert_eq!(report.server_state, "CLOSED", "{}", report.render());
    assert!(
        matches!(report.client_state.as_str(), "TIME-WAIT" | "CLOSED"),
        "{}",
        report.render()
    );
    assert!(report.render().contains("states after the teardown"));
}

#[tokio::test]
async fn async_loopback_round_trip() {
    let (request_len, response) = loopback_round_trip().await.unwrap();
    assert_eq!(request_len, 23);
    let text = String::from_utf8_lossy(&response);
    assert!(text.contains("200 OK"), "{text:?}");
    assert!(text.contains("GET /hello"), "{text:?}");
}

/// The resolver of this crate is the UDP service at the gateway.
#[tokio::test]
async fn virtual_dns_answers_at_the_gateway() {
    use crate::dns::{build_query, parse_answers, TYPE_A};
    let resolver = Arc::new(Resolver::new().with("web", "10.66.0.2".parse().unwrap()));
    let config = StackConfig {
        gateway_service: Some(resolver),
        ..StackConfig::default()
    };
    let mut net = NetStack::loopback_with(config);
    let mut client = net
        .bind_udp(VirtAddr::new(net::LOCAL_IP, 40053))
        .await
        .unwrap();
    let gateway = VirtAddr::new("10.66.0.1".parse().unwrap(), 53);
    let query = build_query(0x1234, "web", TYPE_A).unwrap();
    client.send_to(&query, gateway).await.unwrap();
    let mut buffer = [0u8; 512];
    let (n, from) = tokio::time::timeout(Duration::from_secs(2), client.recv_from(&mut buffer))
        .await
        .expect("dns timed out")
        .unwrap();
    assert_eq!(VirtAddr::from(from), gateway);
    assert_eq!(
        parse_answers(&buffer[..n]).unwrap(),
        vec!["10.66.0.2".parse::<IpAddr>().unwrap()]
    );
    net.shutdown().await;
}

/// The ACL of this crate is the admit of the stack.
#[tokio::test]
async fn acl_refuses_connections() {
    let acl = Acl::default_deny();
    let config = StackConfig {
        admit: Some(Arc::new(acl)),
        ..StackConfig::default()
    };
    let mut net = NetStack::loopback_with(config);
    let err = net
        .connect(VirtAddr::new(net::LOCAL_IP, 8080))
        .await
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(net.stats().refused, 1);
    net.shutdown().await;
}

/// The first window of a connection, at the scale of the buffer, is never
/// past the end of the buffer. The size stays near the one that was asked.
#[test]
fn a_window_is_never_larger_than_its_buffer() {
    let mut sizes: Vec<usize> = (14..=24).map(|n| 1 << n).collect();
    sizes.extend([1, 36_000, 65_535, 65_537, 144_000, 262_080, 1_048_320]);
    sizes.extend((0..4096).map(|n| 16_384 + n * 4099));
    for asked in sizes {
        let buffer = window_buffer(asked);
        let bits = usize::BITS - buffer.leading_zeros();
        let first = buffer.min(65_535) << bits.saturating_sub(16);
        assert!(first <= buffer, "{asked}: a window of {first} for {buffer}");
        assert!(buffer >= asked - asked / 65_536, "{asked}: {buffer}");
        assert!(buffer <= asked * 2, "{asked}: {buffer}");
        assert_eq!(window_buffer(buffer), buffer, "{asked}");
    }
}
