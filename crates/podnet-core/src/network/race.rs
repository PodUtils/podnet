//! `Race`: staggered attempts over several ways (T-058). The first way
//! that connects wins; each other connection is closed. The race of the
//! tunnel legs uses the same function ([`crate::race::race`]).

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::{
    Addressing, BoxFuture, Class, Connected, Datagrams, Dial, Failure, Stage, Target, Way,
};
use crate::race::{race, Failover};

/// Staggered attempts over several ways.
pub struct Race {
    ways: Vec<Way>,
    stagger: Duration,
}

impl Race {
    /// Start the attempt of `ways[0]`; start the next one when the one
    /// before has not connected after `stagger`, or at once when it fails.
    /// Each way must dial a destination; a race needs one way or more.
    pub fn new(ways: Vec<Way>, stagger: Duration) -> Result<Race, Failure> {
        admit(&ways, "a race")?;
        Ok(Race { ways, stagger })
    }

    /// The ways, in their order.
    pub fn ways(&self) -> &[Way] {
        &self.ways
    }
}

impl Dial for Race {
    fn label(&self) -> String {
        format!("race({})", labels(&self.ways))
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(first(
            &self.ways,
            Failover::Staggered(self.stagger),
            target,
            deadline,
            false,
        ))
    }

    fn dial_http<'a>(
        &'a self,
        target: &'a Target,
        deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(first(
            &self.ways,
            Failover::Staggered(self.stagger),
            target,
            deadline,
            true,
        ))
    }

    /// True when one way or more sends the name: the caller then sends the
    /// name, and a way that does not send it resolves the name itself.
    fn names_inside(&self) -> bool {
        self.ways.iter().any(|w| w.dial.names_inside())
    }

    /// True when one way or more can carry UDP.
    fn carries_udp(&self) -> bool {
        self.ways.iter().any(|w| w.dial.carries_udp())
    }

    /// The datagrams of the first way that gives them, in the order of the
    /// ways.
    fn datagrams<'a>(&'a self) -> BoxFuture<'a, Result<Arc<dyn Datagrams>, Failure>> {
        Box::pin(first_datagrams(&self.ways))
    }

    /// The flow to `target` through the first way that gives it.
    fn datagrams_to<'a>(
        &'a self,
        target: &'a Target,
    ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure>> {
        Box::pin(first_datagrams_to(&self.ways, Some(target)))
    }
}

/// Refuse an empty list and a way that meets a peer: `what` dials a
/// destination.
pub(super) fn admit(ways: &[Way], what: &str) -> Result<(), Failure> {
    if ways.is_empty() {
        return Err(Failure::new(
            Stage::Connect,
            Class::Usage,
            format!("{what} needs one way or more"),
        ));
    }
    Addressing::Destination.admit(ways)
}

/// The labels of `ways`, with `, ` between them.
pub(super) fn labels(ways: &[Way]) -> String {
    ways.iter().map(Way::label).collect::<Vec<_>>().join(", ")
}

/// The first refusal of a policy ([`Class::Policy`]) in a race: it ends
/// the whole race.
#[derive(Default)]
struct Refused(std::sync::Mutex<Option<(Stage, String)>>);

impl Refused {
    fn note(&self, label: String, failure: &Failure) {
        if failure.class == Class::Policy {
            let mut first = self.0.lock().unwrap_or_else(|e| e.into_inner());
            first.get_or_insert((failure.stage, format!("{label}: {}", failure.chain())));
        }
    }

    fn failure(&self) -> Option<Failure> {
        let first = self.0.lock().unwrap_or_else(|e| e.into_inner());
        first
            .as_ref()
            .map(|(stage, text)| Failure::new(*stage, Class::Policy, text.clone()))
    }
}

/// The first connection of `ways` in a race of the `mode`; the other
/// connections are closed. With `http`, each way dials with
/// [`Dial::dial_http`]. A refusal of a policy by one way ends the race: no
/// way starts after it, and a connection of another way is closed.
pub(super) async fn first(
    ways: &[Way],
    mode: Failover,
    target: &Target,
    deadline: Instant,
    http: bool,
) -> Result<Connected, Failure> {
    let refused = Refused::default();
    let attempts: Vec<BoxFuture<'_, Result<Connected, Failure>>> = ways
        .iter()
        .map(|way| {
            let refused = &refused;
            let attempt: BoxFuture<'_, Result<Connected, Failure>> = Box::pin(async move {
                if let Some(failure) = refused.failure() {
                    return Err(failure);
                }
                let done = if http {
                    way.dial.dial_http(target, deadline).await
                } else {
                    way.dial.dial(target, deadline).await
                };
                if let Err(e) = &done {
                    refused.note(way.label(), e);
                }
                done
            });
            attempt
        })
        .collect();
    let close =
        |_, conn: Connected| -> BoxFuture<'static, ()> { Box::pin(async move { drop(conn) }) };
    let raced = race(attempts, mode, close).await;
    if let Some(failure) = refused.failure() {
        return Err(failure);
    }
    match raced {
        Ok(won) => {
            tracing::debug!(way = %ways[won.index].label(), after = ?won.after, %target, "a way won");
            Ok(won.value)
        }
        Err(failures) => {
            let failures = failures
                .into_iter()
                .map(|(i, f)| (i, anyhow::Error::from(f)))
                .collect();
            Err(combine(ways, target, failures))
        }
    }
}

/// One failure for the failures of each way: the class of each, when they
/// agree, else `unavailable`; the stage of the first one; the text of
/// each, with the label of its way.
pub(super) fn combine(
    ways: &[Way],
    target: &Target,
    failures: Vec<(usize, anyhow::Error)>,
) -> Failure {
    let parts: Vec<(Stage, Class, String)> = failures
        .iter()
        .map(|(i, e)| {
            let label = ways.get(*i).map(Way::label).unwrap_or_default();
            match e.downcast_ref::<Failure>() {
                Some(f) => (f.stage, f.class, format!("{label}: {}", f.chain())),
                None => (
                    Stage::Connect,
                    Class::Unavailable,
                    format!("{label}: {e:#}"),
                ),
            }
        })
        .collect();
    let stage = parts.first().map_or(Stage::Connect, |p| p.0);
    let class = match parts.first() {
        Some(p) if parts.iter().all(|q| q.1 == p.1) => p.1,
        _ => Class::Unavailable,
    };
    let texts: Vec<String> = parts.into_iter().map(|p| p.2).collect();
    Failure::new(
        stage,
        class,
        format!("no way reached {target}: {}", texts.join("; ")),
    )
}

/// The datagrams of the first way of `ways` that gives them. A way that
/// carries no UDP is not tried. A refusal of a policy ([`Class::Policy`])
/// ends the search: no way after it is tried.
pub(super) async fn first_datagrams(ways: &[Way]) -> Result<Arc<dyn Datagrams>, Failure> {
    Ok(first_datagrams_to(ways, None).await?.0)
}

/// [`first_datagrams`] for a flow to `target` ([`Dial::datagrams_to`]):
/// the way that gives the socket resolves a name. With no target, the
/// addresses are none. A name goes to one way only: a way that carries no
/// UDP is passed before the name leaves, but a way that fails after it got
/// the name (its lookup can have asked a resolver) ends the open with its
/// failure. An address goes on to the next way.
pub(super) async fn first_datagrams_to(
    ways: &[Way],
    target: Option<&Target>,
) -> Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure> {
    let named = matches!(target, Some(Target::Name { .. }));
    let mut texts = Vec::new();
    let mut classes = Vec::new();
    for way in ways {
        // A way that carries no UDP is not tried.
        let (now, text) = match way.dial.carries_udp() {
            false => (Class::Unsupported, "carries no UDP".to_string()),
            true => match open(way, target).await {
                Ok(opened) => return Ok(opened),
                Err(e) if e.class == Class::Policy || named => {
                    let text = format!("{}: {}", way.label(), e.chain());
                    return Err(Failure::new(e.stage, e.class, text));
                }
                Err(e) => (e.class, e.chain()),
            },
        };
        classes.push(now);
        texts.push(format!("{}: {text}", way.label()));
    }
    Err(Failure::new(
        Stage::Connect,
        datagrams_class(&classes),
        format!("no way carries UDP: {}", texts.join("; ")),
    ))
}

async fn open(
    way: &Way,
    target: Option<&Target>,
) -> Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure> {
    match target {
        Some(target) => way.dial.datagrams_to(target).await,
        None => Ok((way.dial.datagrams().await?, Vec::new())),
    }
}

/// The class of the failure of UDP over several ways, from the class of
/// each: the class of all when they agree; `Unavailable` (for now) when one
/// way or more failed for now (`Unavailable`, `TempFail`, `Timeout`), so a
/// later open can work; else a class that lasts: `Unsupported` when a way
/// carries no UDP, else the first class.
pub(super) fn datagrams_class(classes: &[Class]) -> Class {
    let first = classes.first().copied().unwrap_or(Class::Unavailable);
    if classes.iter().all(|c| *c == first) {
        return first;
    }
    let temporary = |c: &Class| matches!(c, Class::Unavailable | Class::TempFail | Class::Timeout);
    if classes.iter().any(temporary) {
        return Class::Unavailable;
    }
    if classes.contains(&Class::Unsupported) {
        return Class::Unsupported;
    }
    first
}

#[cfg(test)]
mod tests {
    use super::super::fakes::{carrier, log, seen, soon, Fake};
    use super::*;

    fn target() -> Target {
        Target::new("example.test", 443)
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_way_to_connect_wins_and_the_stagger_starts_the_next() {
        let log = log();
        let race = Race::new(
            vec![
                Fake::up("slow", &log).after(Duration::from_secs(10)).way(),
                Fake::up("fast", &log).after(Duration::from_secs(1)).way(),
            ],
            Duration::from_secs(2),
        )
        .unwrap();
        let start = Instant::now();
        let conn = race.dial(&target(), soon()).await.unwrap();
        assert_eq!(carrier(conn).await, "fast");
        assert_eq!(
            start.elapsed(),
            Duration::from_secs(3),
            "the stagger, then the dial"
        );
        assert_eq!(seen(&log), ["slow", "fast"]);
        assert_eq!(race.label(), "race(slow, fast)");
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_starts_the_next_way_at_once() {
        let log = log();
        let race = Race::new(
            vec![Fake::down("down", &log).way(), Fake::up("up", &log).way()],
            Duration::from_secs(2),
        )
        .unwrap();
        let start = Instant::now();
        let conn = race.dial(&target(), soon()).await.unwrap();
        assert_eq!(carrier(conn).await, "up");
        assert_eq!(start.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn the_way_before_wins_when_it_connects_inside_the_stagger() {
        let log = log();
        let race = Race::new(
            vec![
                Fake::up("first", &log).after(Duration::from_secs(1)).way(),
                Fake::up("second", &log).way(),
            ],
            Duration::from_secs(2),
        )
        .unwrap();
        let conn = race.dial(&target(), soon()).await.unwrap();
        assert_eq!(carrier(conn).await, "first");
        assert_eq!(seen(&log), ["first"], "the second way never started");
    }

    #[tokio::test]
    async fn each_failure_is_in_the_one_error_line() {
        let log = log();
        let race = Race::new(
            vec![Fake::down("a", &log).way(), Fake::down("b", &log).way()],
            Duration::from_secs(2),
        )
        .unwrap();
        let err = race
            .dial(&target(), soon())
            .await
            .expect_err("each way fails");
        assert_eq!((err.stage, err.class), (Stage::Connect, Class::Unavailable));
        assert_eq!(
            err.text(),
            "no way reached example.test:443: a: a failed; b: b failed"
        );
        let err = race.datagrams().await.expect_err("no UDP");
        assert!(err.text().starts_with("no way carries UDP: a: "), "{err}");
    }

    #[test]
    fn a_race_refuses_a_peer_way_and_an_empty_list() {
        let log = log();
        let peer = Way::peer(Arc::new(Fake::up("wormhole", &log)));
        let err = Race::new(vec![Fake::up("direct", &log).way(), peer], Duration::ZERO)
            .err()
            .expect("a peer way");
        assert_eq!(err.class, Class::Usage);
        assert!(err.text().starts_with("wormhole meets a peer"), "{err}");
        let err = Race::new(Vec::new(), Duration::ZERO).err().expect("no way");
        assert_eq!(err.text(), "a race needs one way or more");
    }

    /// A way that resolves a name for UDP: it notes each name in `log`,
    /// then opens a socket to its own address (192.0.2.N), or fails after
    /// the lookup.
    struct Named {
        label: &'static str,
        n: u8,
        udp: bool,
        opens: bool,
        log: super::super::fakes::Log,
    }

    impl Dial for Named {
        fn label(&self) -> String {
            self.label.into()
        }

        fn dial<'a>(
            &'a self,
            _: &'a Target,
            _: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            Box::pin(async move { Err(Failure::new(Stage::Connect, Class::Unavailable, "no TCP")) })
        }

        fn carries_udp(&self) -> bool {
            self.udp
        }

        fn datagrams_to<'a>(
            &'a self,
            target: &'a Target,
        ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<std::net::SocketAddr>), Failure>>
        {
            Box::pin(async move {
                if let Target::Name { host, .. } = target {
                    let asked = format!("{} asked {host}", self.label);
                    self.log.lock().unwrap().push(asked);
                }
                if !self.opens {
                    let text = format!("{} failed after the lookup", self.label);
                    return Err(Failure::new(Stage::Dns, Class::Unavailable, text));
                }
                let pipe = Arc::new(super::super::fakes::Pipe::default());
                let addr = std::net::SocketAddr::from(([192, 0, 2, self.n], 443));
                Ok((pipe as Arc<dyn Datagrams>, vec![addr]))
            })
        }
    }

    /// One row of [`a_name_for_udp_goes_to_one_way_only`].
    type Row<'a> = (bool, bool, &'a Target, Result<u8, Class>, &'a [&'a str]);

    /// E38 #2: a name for UDP goes to one way only, in a race and in a
    /// failover. A way that carries no UDP is passed before the name
    /// leaves; a way that fails after its lookup ends the open with its
    /// failure, and the next way never sees the name. An address goes on
    /// to the next way.
    #[tokio::test]
    async fn a_name_for_udp_goes_to_one_way_only() {
        let name = Target::new("quic.test", 443);
        let addr = Target::Addr("198.51.100.7:443".parse().unwrap());
        // The first way `a` (carries UDP, opens), the target, the way that
        // gives the socket (its N) or the class of the failure, and the
        // names that the ways got.
        let rows: [Row<'_>; 4] = [
            (
                true,
                false,
                &name,
                Err(Class::Unavailable),
                &["a asked quic.test"],
            ),
            (false, true, &name, Ok(2), &["b asked quic.test"]),
            (true, false, &addr, Ok(2), &[]),
            (true, true, &name, Ok(1), &["a asked quic.test"]),
        ];
        for (udp, opens, target, want, asked) in rows {
            for kind in ["race", "failover"] {
                let log = log();
                let way = |label, n, udp, opens| {
                    let log = log.clone();
                    Way::destination(Arc::new(Named {
                        label,
                        n,
                        udp,
                        opens,
                        log,
                    }))
                };
                let ways = vec![way("a", 1, udp, opens), way("b", 2, true, true)];
                let dial: Arc<dyn Dial> = match kind {
                    "race" => Arc::new(Race::new(ways, Duration::from_secs(2)).unwrap()),
                    _ => Arc::new(super::super::Failover::new(ways).unwrap()),
                };
                let what = format!("{kind}, {target}, a: udp {udp}, opens {opens}");
                let got = dial.datagrams_to(target).await;
                let got = got.map(|(_, addrs)| addrs[0].ip()).map_err(|e| e.class);
                let want = want.map(|n| std::net::IpAddr::from([192, 0, 2, n]));
                assert_eq!(got, want, "{what}");
                assert_eq!(seen(&log), asked, "{what}");
            }
        }
    }

    #[test]
    fn a_race_sends_the_name_when_one_way_sends_it() {
        let log = log();
        let mut socks = Fake::up("socks5h", &log);
        socks.names_inside = true;
        let race = Race::new(
            vec![Fake::up("direct", &log).way(), socks.way()],
            Duration::ZERO,
        )
        .unwrap();
        assert!(race.names_inside());
    }
}
