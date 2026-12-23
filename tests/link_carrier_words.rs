//! The lines of `link dial` and `link listen` for the faults of a network
//! carrier, on each carrier that pins a key (`tcp`, `ws`, `h2`, `quic`,
//! `udp`): one line of podnet, the documented exit code, and the next step.
//!
//! * T-719 (GitHub #855): a key that a handshake refuses: the key once, no
//!   Debug form of the TLS error, and the step.
//! * T-717 (GitHub #853): a name that does not resolve: 68 and the step
//!   `--resolve HOST=IP`; a pin of `--resolve` applies to `quic` and `udp`.
//! * T-718 (GitHub #854): a closed port, or no route: 69 at once on `quic`
//!   and `udp`.
#![cfg(all(
    feature = "tcp",
    feature = "ws",
    feature = "h2",
    feature = "quic",
    feature = "udp"
))]

#[path = "test_host/mod.rs"]
mod test_host;

use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use podnet::exit::{self, code_of};
use podnet::identity::{self, AllowList, Identity};
use podnet::link::{Door, Link, Settings};
use podnet::link_keyed::{self, Tune};
use tokio::time::timeout;

/// The carriers that pin the key of each end.
const CARRIERS: [&str; 5] = ["tcp", "ws", "h2", "quic", "udp"];

/// The wait for the refusal at the listener: a carrier can cut a refused
/// peer and go on, with no error at the accept.
const QUIET: Duration = Duration::from_secs(5);

fn install(dir: &Path, name: &str) -> Identity {
    let sub = dir.join(name);
    podnet::state::make_dirs(&sub).unwrap();
    identity::create(&sub).unwrap()
}

fn list_of(keys: &[&Identity]) -> AllowList {
    let text: Vec<String> = keys.iter().map(|k| k.fingerprint()).collect();
    AllowList::parse(&text.join("\n")).unwrap()
}

/// The dial address of `carrier` for the key `key` at the door `door`.
fn address_of(carrier: &str, key: &str, door: &str) -> String {
    match carrier {
        "ws" => format!("{key}@wss://{door}/link"),
        "h2" => format!("{key}@https://{door}/link"),
        _ => format!("{key}@{door}"),
    }
}

async fn listen(carrier: &str, me: &Identity, allow: &AllowList) -> Door {
    let at = "127.0.0.1:0";
    match carrier {
        "tcp" => podnet::link_tcp::listen(&podnet::link_tcp::carrier(me, allow), at).await,
        "ws" => podnet::link_ws::listen(&podnet::link_ws::carrier(me, allow), at).await,
        "h2" => podnet::link_h2::listen(&podnet::link_h2::carrier(me, allow), at).await,
        name => link_keyed::listen(name, &Tune::default(), me, allow, at).await,
    }
    .unwrap()
}

async fn dial(
    carrier: &str,
    me: &Identity,
    allow: &AllowList,
    to: &str,
) -> anyhow::Result<(Link, pod_identity::PublicKey)> {
    let settings = Settings::default();
    match carrier {
        "tcp" => {
            let tcp = podnet::link_tcp::carrier(me, allow);
            podnet::link_tcp::dial(&tcp, allow, to, settings).await
        }
        "ws" => {
            let ws = podnet::link_ws::carrier(me, allow);
            podnet::link_ws::dial(&ws, allow, to, settings).await
        }
        "h2" => {
            let h2 = podnet::link_h2::carrier(me, allow);
            podnet::link_h2::dial(&h2, allow, to, settings).await
        }
        name => link_keyed::dial(name, &Tune::default(), me, allow, to, settings).await,
    }
}

/// The text of one error line of podnet for `e`.
fn line_of(e: &anyhow::Error) -> String {
    exit::text(e)
}

/// The rule of T-719 for one line: one line, the key `times` in any form,
/// no Debug form of the TLS error, and the step. A refusal of the key of
/// this end can name that key once (`pod-link` names it on some carriers).
fn check_key_line(
    row: &str,
    line: &str,
    key: &Identity,
    times: std::ops::RangeInclusive<usize>,
    step: &str,
) {
    assert!(!line.contains('\n'), "{row}: one line: {line}");
    for debug in [
        "Other(",
        "OtherError",
        "Unpinned(",
        "PublicKey(",
        "invalid peer certificate",
    ] {
        assert!(
            !line.contains(debug),
            "{row}: no Debug form {debug}: {line}"
        );
    }
    let public = key.public();
    let named = line.matches(&public.display_fingerprint()).count()
        + line.matches(&public.fingerprint()).count();
    assert!(
        times.contains(&named),
        "{row}: the key {named} times: {line}"
    );
    assert!(line.contains(step), "{row}: the step {step:?}: {line}");
}

/// T-719: a dialer that pins another key, and a dialer that the listener
/// does not allow. Each end gives one line of podnet with exit 77.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unpinned_key_gives_one_line_with_the_key_once() {
    test_host::need_loopback!();
    for carrier in CARRIERS {
        let dir = test_host::private_dir().unwrap();
        let (a, b, c) = (
            install(dir.path(), "a"),
            install(dir.path(), "b"),
            install(dir.path(), "c"),
        );
        // The dialer a pins the key of c; the listener b proves its own.
        let mut door = listen(carrier, &b, &list_of(&[&a])).await;
        let to = address_of(carrier, &c.fingerprint(), &door.address());
        let trusts = list_of(&[&b, &c]);
        let (dialed, accepted) = tokio::join!(
            dial(carrier, &a, &trusts, &to),
            timeout(QUIET, door.accept_peer(Settings::default()))
        );
        let Err(e) = dialed else {
            panic!("{carrier}: the dial is refused")
        };
        assert_eq!(code_of(&e), 77, "{carrier}: {e:#}");
        let row = format!("{carrier}, another key, the dialer");
        check_key_line(
            &row,
            &line_of(&e),
            &b,
            1..=1,
            "check the key of the address and --peer",
        );
        if let Ok(Err(e)) = accepted {
            assert_eq!(code_of(&e), 77, "{carrier}: {e:#}");
            let row = format!("{carrier}, another key, the listener");
            check_key_line(&row, &line_of(&e), &b, 0..=1, "the dialer pins another key");
        }

        // The dialer c is not in the allow list of the listener b.
        let to = address_of(carrier, &b.fingerprint(), &door.address());
        let trusts = list_of(&[&b]);
        let (dialed, accepted) = tokio::join!(
            dial(carrier, &c, &trusts, &to),
            timeout(QUIET, door.accept_peer(Settings::default()))
        );
        let Err(e) = dialed else {
            panic!("{carrier}: the dial is refused")
        };
        assert_eq!(code_of(&e), 77, "{carrier}: {e:#}");
        let row = format!("{carrier}, a stranger, the dialer");
        check_key_line(&row, &line_of(&e), &c, 0..=1, "allow list of the listener");
        if let Ok(Err(e)) = accepted {
            assert_eq!(code_of(&e), 77, "{carrier}: {e:#}");
            let row = format!("{carrier}, a stranger, the listener");
            check_key_line(
                &row,
                &line_of(&e),
                &c,
                1..=1,
                "add it to the file of --allow",
            );
        }
    }
}

/// `podnet link dial ADDRESS --carrier CARRIER --peer KEY --check` with the
/// key of a new install, `extra` before it (for example `unshare -rn`).
fn dial_cli(dir: &Path, carrier: &str, address: &str, key: &str, more: &[&str]) -> Output {
    let state = dir.join("state");
    if !state.exists() {
        podnet::state::make_dirs(&state).unwrap();
        identity::create(&state).unwrap();
    }
    let mut args = vec![
        "link",
        "dial",
        address,
        "--carrier",
        carrier,
        "--peer",
        key,
        "--check",
    ];
    args.extend_from_slice(more);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    cmd.args(&args)
        .env("PODNET_STATE_DIR", &state)
        .env("PODNET_RUN_DIR", dir.join("run"))
        .env("NO_PROXY", "*")
        .env_remove("RUST_LOG");
    cmd.output().unwrap()
}

fn stderr_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// T-717: a name that does not resolve exits 68 with the step of the
/// `dns` hop on each carrier; a pin of `--resolve` reaches `quic` and `udp`.
#[test]
fn a_name_that_does_not_resolve_exits_68_on_each_carrier() {
    let dir = test_host::private_dir().unwrap();
    let key = "A7OKQ32B-RNBOILBZ-UTODXLQ3-XJHBYTNZ-QMULS3RJ";
    for carrier in CARRIERS {
        let address = address_of(carrier, key, "nohost.invalid:19099");
        let out = dial_cli(dir.path(), carrier, &address, key, &[]);
        let err = stderr_of(&out);
        assert_eq!(out.status.code(), Some(68), "{carrier}: {err}");
        assert!(err.contains("nohost.invalid"), "{carrier}: {err}");
        assert!(
            err.contains("--resolve HOST=IP"),
            "{carrier}: the step: {err}"
        );
    }
    if test_host::loopback().is_err() {
        eprintln!("skipping the pins of --resolve: no loopback");
        return;
    }
    for carrier in ["quic", "udp"] {
        let port = closed_udp_port();
        let address = address_of(carrier, key, &format!("nohost.invalid:{port}"));
        let pin = ["--resolve", "nohost.invalid=127.0.0.1"];
        let out = dial_cli(dir.path(), carrier, &address, key, &pin);
        let err = stderr_of(&out);
        assert_eq!(
            out.status.code(),
            Some(69),
            "{carrier}: the pin applies: {err}"
        );
        // The line names the target of the command; the pin sent the dial
        // to the closed port of 127.0.0.1.
        assert!(
            err.contains("nohost.invalid") && err.contains("no listener answers"),
            "{carrier}: {err}"
        );
    }
}

/// A UDP port of the loopback with no socket on it.
fn closed_udp_port() -> u16 {
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().port()
}

/// T-718: a closed port and an address with no route end the dial of
/// `quic` and `udp` at once, with 69 and one line. The row with no route
/// runs in a new network namespace (`unshare -rn`, its loopback is down);
/// a host with no `unshare` skips it.
#[test]
fn a_closed_port_exits_69_at_once_on_the_udp_carriers() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let key = "A7OKQ32B-RNBOILBZ-UTODXLQ3-XJHBYTNZ-QMULS3RJ";
    let netns = Command::new("unshare")
        .args(["-rn", "true"])
        .output()
        .is_ok_and(|o| o.status.success());
    let bin = env!("CARGO_BIN_EXE_podnet");
    for carrier in ["quic", "udp"] {
        let rows: [(&str, bool, &str); 2] = [
            ("a closed port", true, "no listener answers"),
            ("no route", netns, "no route reaches"),
        ];
        for (row, runs, words) in rows {
            if !runs {
                eprintln!("skipping {carrier}, {row}: unshare -rn does not run here");
                continue;
            }
            let address = address_of(carrier, key, &format!("127.0.0.1:{}", closed_udp_port()));
            let started = Instant::now();
            let out = if row == "no route" {
                let state = dir.path().join("state");
                let mut cmd = Command::new("unshare");
                cmd.args(["-rn", bin, "link", "dial", &address, "--carrier", carrier])
                    .args(["--peer", key, "--check"])
                    .env("PODNET_STATE_DIR", &state)
                    .env("PODNET_RUN_DIR", dir.path().join("run"))
                    .env("NO_PROXY", "*")
                    .env_remove("RUST_LOG");
                if !state.exists() {
                    podnet::state::make_dirs(&state).unwrap();
                    identity::create(&state).unwrap();
                }
                cmd.output().unwrap()
            } else {
                dial_cli(dir.path(), carrier, &address, key, &[])
            };
            let took = started.elapsed();
            let err = stderr_of(&out);
            assert_eq!(out.status.code(), Some(69), "{carrier}, {row}: {err}");
            assert!(took < Duration::from_secs(2), "{carrier}, {row}: {took:?}");
            assert!(err.contains(words), "{carrier}, {row}: {err}");
            assert!(err.contains("127.0.0.1"), "{carrier}, {row}: {err}");
            assert_eq!(err.trim_end().lines().count(), 1, "{carrier}, {row}: {err}");
            assert!(!err.contains("os error"), "{carrier}, {row}: {err}");
        }
    }
}
