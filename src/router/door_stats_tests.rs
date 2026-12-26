//! The tests of the counters and of the log line of a door.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;

/// A way that fails each dial with one text.
struct Fails(&'static str);

impl Dial for Fails {
    fn label(&self) -> String {
        "dead (http://127.0.0.1:1)".into()
    }

    fn dial<'a>(
        &'a self,
        _target: &'a Target,
        _deadline: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move { Err(Failure::new(Stage::Connect, Class::Refused, self.0)) })
    }
}

/// T-779 (GitHub #934): a failed dial of a door gives one line with the
/// door, the target, the way and the cause. A door writes at most one line
/// a second, and the next line counts the lines that it held back.
#[tokio::test]
async fn a_failed_dial_of_a_door_gives_one_line_a_second() {
    let target = Target::Addr("192.0.2.2:18082".parse().unwrap());
    let cause = "connect to proxy 127.0.0.1:1: connection refused";
    let door = Counting::new(Arc::new(Fails(cause)), Arc::new(DoorStats::default()))
        .logged("tcp://127.0.0.1:18191");
    let failure = door
        .dial(
            &target,
            tokio::time::Instant::now() + Duration::from_secs(5),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(failure.to_string(), cause);

    let log = FailLog::new("tcp://127.0.0.1:18191");
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    // (the time of the failure, the line or none)
    let rows: &[(Instant, Option<&str>)] = &[
        (ms(0), Some("")),
        (ms(10), None),
        (ms(999), None),
        (
            ms(1000),
            Some(" (and 2 more failed dials since the last line)"),
        ),
        (ms(1500), None),
        (
            ms(2100),
            Some(" (and 1 more failed dial since the last line)"),
        ),
        (ms(5000), Some("")),
    ];
    let want = |more: &str| {
        format!(
            "door tcp://127.0.0.1:18191 via dead (http://127.0.0.1:1): 192.0.2.2:18082: {cause}{more}"
        )
    };
    for (i, (at, line)) in rows.iter().enumerate() {
        let got = log.note(*at, &target, &door.label(), &failure);
        assert_eq!(got, line.map(want), "row {i}");
    }

    // A failure that names the target or the way: each word once.
    // (the text of the failure, the way, the line)
    let forms = [
        (
            "connecting to 192.0.2.2:18082: Connection refused",
            "direct",
            "door D via direct: connecting to 192.0.2.2:18082: Connection refused",
        ),
        (
            "192.0.2.2:18082 through the proxy http://127.0.0.1:1: could not reach the proxy",
            "http://127.0.0.1:1",
            "door D: 192.0.2.2:18082 through the proxy http://127.0.0.1:1: could not reach the proxy",
        ),
        (
            "a rule refuses the target",
            "rules",
            "door D via rules: 192.0.2.2:18082: a rule refuses the target",
        ),
    ];
    for (text, way, line) in forms {
        let failure = Failure::new(Stage::Connect, Class::Refused, text);
        let got = FailLog::new("D").note(t0, &target, way, &failure);
        assert_eq!(got.as_deref(), Some(line));
    }
}

/// A plain HTTP request reaches the HTTP form of the dial of its way (a way
/// that takes its proxy from `http_proxy`), and it counts as a flow.
#[tokio::test]
async fn a_door_keeps_the_http_form_of_a_dial() {
    struct Http;
    impl Dial for Http {
        fn label(&self) -> String {
            "http".into()
        }
        fn dial<'a>(
            &'a self,
            _: &'a Target,
            _: tokio::time::Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async { Err(Failure::new(Stage::Connect, Class::Usage, "not for HTTP")) })
        }
        fn dial_http<'a>(
            &'a self,
            _: &'a Target,
            _: tokio::time::Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async { Ok(Connected::new(Box::new(tokio::io::duplex(8).0))) })
        }
    }
    let stats = Arc::new(DoorStats::default());
    let door = Counting::new(Arc::new(Http), stats.clone());
    let target: Target = "example.com:80".parse().unwrap();
    let soon = tokio::time::Instant::now() + Duration::from_secs(5);
    let conn = door.dial_http(&target, soon).await.unwrap();
    assert_eq!((stats.flows(), stats.open()), (1, 1));
    drop(conn);
    assert_eq!(stats.open(), 0);
}
