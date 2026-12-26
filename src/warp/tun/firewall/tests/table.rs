//! The table of flows: its limit, its times and its count.

use super::*;

/// A flood from outside takes no place. In a full table, an open connection
/// stays, and the flow with the longest idle time goes.
#[test]
fn a_full_table_keeps_the_open_connections() {
    let fw = Firewall::with_limit(vec!["tcp:99".parse().unwrap()], own(), 32);
    let syn = |port| OUT4(TCP, &tcp(port, 443, SYN));
    let answer = |port, flags| IN4(TCP, &tcp(443, port, flags));
    let open =
        |port, now| fw.outbound_at(&syn(port), now) && fw.inbound_at(&answer(port, SYN_ACK), now);
    let ask = |port, now| fw.outbound_at(&OUT4(UDP, &udp(port, 53)), now);
    let answered = |port, now| fw.inbound_at(&IN4(UDP, &udp(53, port)), now);
    assert!(open(1, 0) && open(2, 0));
    // From outside: 10000 connections to a closed and to an open port, with
    // the answers of the host.
    for n in 0..10_000u16 {
        let source = [100, 100, (n >> 8) as u8, n as u8];
        fw.inbound_at(&v4(source, HOST4, TCP, &tcp(9, 80, SYN)), 0);
        fw.inbound_at(&v4(source, HOST4, UDP, &udp(9, 80)), 0);
        assert!(fw.inbound_at(&v4(source, HOST4, TCP, &tcp(9, 99, SYN)), 0));
        assert!(fw.outbound_at(&v4(HOST4, source, TCP, &tcp(99, 9, SYN_ACK)), 0));
    }
    assert_eq!(fw.refused().inbound(), 20_000);
    // One new flow after the other, at each load: each one gets a place, and
    // the connections of the second 0 stay.
    for n in 0..1000u16 {
        let now = u32::from(n / 10);
        assert!(ask(1000 + n, now) && answered(1000 + n, now), "flow {n}");
    }
    assert!(!answered(1000, 99), "the oldest one went");
    assert!(
        answered(1999, 99) && answered(1990, 99),
        "the last ones stay"
    );
    assert!(open(3, 99), "a new connection gets a place too");
    // Each place is an open connection: a new flow waits, also in the next
    // second, and no connection goes.
    for port in 4..=32 {
        assert!(open(port, 100), "connection {port}");
    }
    for now in [100, 100, 101] {
        assert!(!ask(7, now) && !answered(7, now));
    }
    assert_eq!(fw.refused().full, 3);
    assert!((1..=32).all(|port| fw.inbound_at(&answer(port, ACK), 101)));
    // An open port needs no place. A connection that ends gives its place.
    assert!(fw.inbound_at(&IN4(TCP, &tcp(9, 99, SYN)), 101));
    assert!(fw.inbound_at(&answer(5, RST), 101));
    assert!(
        !ask(7, 101),
        "a sweep with no place is not done again in its second"
    );
    assert!(ask(7, 102) && answered(7, 102));
    assert!(!fw.inbound_at(&answer(5, ACK), 102));
}

/// What a sweep takes, beside the longest idle time: each flow that is no open
/// connection and is over its short time, all of them at one time.
#[test]
fn a_sweep_takes_each_flow_over_its_short_time() {
    type Make = fn(&Firewall, u16, u32);
    let question: Make = |fw, port, now| {
        assert!(fw.outbound_at(&OUT4(UDP, &udp(port, 53)), now));
    };
    let answer: Make = |fw, port, now| {
        assert!(fw.outbound_at(&OUT4(UDP, &udp(port, 53)), now));
        assert!(fw.inbound_at(&IN4(UDP, &udp(53, port)), now));
    };
    let closed: Make = |fw, port, now| {
        assert!(fw.outbound_at(&OUT4(TCP, &tcp(port, 443, SYN)), now));
        assert!(fw.inbound_at(&IN4(TCP, &tcp(443, port, SYN_ACK)), now));
        assert!(fw.outbound_at(&OUT4(TCP, &tcp(port, 443, FIN)), now));
        assert!(fw.inbound_at(&IN4(TCP, &tcp(443, port, FIN)), now));
    };
    for (name, make, time) in [
        ("no answer", question, 10),
        ("answered", answer, 30),
        ("closed", closed, 5),
    ] {
        for (age, stay) in [(time, 14), (time + 1, 0)] {
            let fw = Firewall::with_limit(vec![], own(), 32);
            for port in 1..=16 {
                make(&fw, port, 100 - age);
            }
            for port in 101..=116 {
                question(&fw, port, 100);
            }
            question(&fw, 200, 100);
            let state = fw.lock();
            let old = state.flows.ports().filter(|port| *port <= 16).count();
            assert_eq!(old, stay, "{name}, {age} s old");
        }
    }
}

/// 200 questions of DNS in a second, for 10 min: the table never fills, and a
/// new connection always gets a place.
#[test]
fn a_normal_load_does_not_fill_the_table() {
    let fw = firewall(&[]);
    for n in 0..120_000u32 {
        let (now, port) = (n / 200, (n % 60_000 + 1000) as u16);
        let server = [9, 9, (n / 60_000) as u8, 9];
        assert!(
            fw.outbound_at(&v4(HOST4, server, UDP, &udp(port, 53)), now),
            "{now} s"
        );
        assert!(
            fw.inbound_at(&v4(server, HOST4, UDP, &udp(53, port)), now),
            "{now} s"
        );
    }
    assert!(fw.outbound_at(&OUT4(TCP, &tcp(9, 22, SYN)), 600));
    assert_eq!(fw.refused().full, 0);
}

/// A flow that is over begins as a new one: its old state is gone.
#[test]
fn a_flow_that_is_over_begins_again() {
    let out = |f| Out(OUT4(TCP, &tcp(50000, 443, f)));
    let packet = |f| IN4(TCP, &tcp(443, 50000, f));
    play(
        "after a day",
        &[],
        vec![
            out(SYN),
            In(packet(SYN_ACK)),
            Wait(24 * 3600 + 1),
            Drop(packet(ACK)),
            out(ACK),
            // With no answer it has the time of a new flow.
            Wait(131),
            Drop(packet(ACK)),
        ],
    );
}

/// The count of the open connections, for a planned renewal of the session.
#[test]
fn the_open_connections_are_counted_on_both_sides() {
    let fw = firewall(&["tcp:22"]);
    let out = |s, d, f| fw.outbound_at(&OUT4(TCP, &tcp(s, d, f)), 0);
    let inp = |s, d, f| fw.inbound_at(&IN4(TCP, &tcp(s, d, f)), 0);
    out(50000, 443, SYN);
    inp(9, 22, SYN);
    out(22, 9, SYN_ACK);
    assert_eq!(fw.open_tcp_at(0), 0, "no connection is open yet");
    inp(443, 50000, SYN_ACK);
    assert_eq!(fw.open_tcp_at(0), 1);
    inp(9, 22, ACK);
    assert_eq!(fw.open_tcp_at(0), 2);
    inp(443, 50000, RST);
    assert_eq!(fw.open_tcp_at(0), 1);
    out(22, 9, FIN);
    assert_eq!(fw.open_tcp_at(0), 1, "one direction is still open");
    // Its other end can be dead: it counts for 5 min, and its packets pass
    // for the time of an open connection.
    assert_eq!(fw.open_tcp_at(300), 1);
    assert_eq!(fw.open_tcp_at(301), 0);
    inp(9, 22, FIN);
    assert_eq!(fw.open_tcp_at(0), 0);
    // The host closes, and its peer is dead.
    out(50001, 443, SYN);
    inp(443, 50001, SYN_ACK);
    out(50001, 443, FIN);
    assert_eq!((fw.open_tcp_at(300), fw.open_tcp_at(301)), (1, 0));
    // An open connection with no packet for a day is over.
    out(50002, 443, SYN);
    inp(443, 50002, SYN_ACK);
    let day = 24 * 3600;
    assert_eq!((fw.open_tcp_at(day), fw.open_tcp_at(day + 1)), (1, 0));
    assert!(fw.inbound_at(&IN4(TCP, &tcp(443, 50001, ACK)), 7200));
}
