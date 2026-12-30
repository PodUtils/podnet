//! The way out that the user gives is the way that the traffic takes: the
//! rules of `warp run` (T-915), the network options of `warp up` (T-916),
//! and the exit code of `warp nc` through a running `warp up` (T-917).

use super::through_the_edge::{free_port, warp_cmd, world_and_edge, Down};
use super::*;

/// A proxy at a port that nothing listens on.
fn dead_proxy() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}

/// `command` with `--proxy URL` in place of its `--no-proxy`.
fn with_proxy(command: &Command, url: &str) -> Command {
    let mut out = Command::new(command.get_program());
    out.args(["--proxy", url]);
    out.args(command.get_args().filter(|arg| *arg != "--no-proxy"));
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => out.env(key, value),
            None => out.env_remove(key),
        };
    }
    out
}

/// `warp up` with a dead proxy in HTTPS_PROXY comes up only when its
/// instance gets `--no-proxy`. A dead `--proxy` makes it fail.
#[tokio::test(flavor = "multi_thread")]
async fn warp_stand_in_up_gives_its_instance_the_way_out() {
    test_host::need_loopback!();
    let (world, edge) = world_and_edge().await;
    let addr = edge.addr;
    let (without, with) = tokio::task::spawn_blocking(move || {
        let _down = Down(&world, addr);
        let dead = dead_proxy();
        let port = free_port().to_string();
        let up = ["up", "--port", &port, "--ready-timeout", "20"];
        let without = warp_cmd(&world, addr, &up)
            .env("HTTPS_PROXY", &dead)
            .output()
            .unwrap();
        let _ = warp_cmd(&world, addr, &["down"]).output();
        let with = with_proxy(&warp_cmd(&world, addr, &up), &dead)
            .output()
            .unwrap();
        (without, with)
    })
    .await
    .unwrap();
    assert!(
        without.status.success(),
        "--no-proxy: {}{}",
        text(&without.stdout),
        text(&without.stderr)
    );
    assert_eq!(
        with.status.code(),
        Some(69),
        "--proxy: {}{}",
        text(&with.stdout),
        text(&with.stderr)
    );
}

/// A flag that the backend cannot obey exits 64 before the first request:
/// the program does not run, no device is registered, and no file of a device
/// is written.
#[test]
fn warp_stand_in_run_refuses_before_the_session() {
    test_host::need_loopback!();
    let world = World::new();
    let ran = world.dir.path().join("ran");
    let nowhere = "127.0.0.1:9".parse().unwrap();
    for (flags, says) in [
        (
            &["--backend", "netns-raw", "-r", "cidr:0.0.0.0/0=reject"][..],
            "applies no -r rule",
        ),
        (
            &["--backend", "netns", "--inbound-dir", "/r"],
            "has no --inbound-dir",
        ),
        (&["-r", "bogus"], "-r bogus"),
        (&["--backend", "foo"], "is not a backend"),
    ] {
        let args = [&["run"][..], flags, &["--", "touch"]].concat();
        let out = warp_cmd(&world, nowhere, &args).arg(&ran).output().unwrap();
        let line = text(&out.stderr);
        assert_eq!(out.status.code(), Some(64), "{flags:?}: {line}");
        assert!(line.contains(says), "{flags:?}: {line}");
        assert!(!ran.exists(), "{flags:?}: the program ran");
        assert!(!world.identity().exists(), "{flags:?}: a device file");
    }
}

/// A `warp up` that refuses the connect: `warp nc` exits 69, for TCP and
/// for UDP. A name of more than 255 bytes exits 64.
#[test]
fn warp_stand_in_nc_exits_69_when_warp_up_refuses() {
    test_host::need_loopback!();
    use std::io::{Read as _, Write as _};
    let world = World::new();
    let socket = world.dir.path().join("up.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            // A probe of the socket sends nothing.
            let mut greeting = [0u8; 3];
            if stream.read_exact(&mut greeting).is_err() {
                continue;
            }
            let _ = stream.write_all(&[5, 0]);
            let _ = stream.read(&mut [0u8; 512]);
            let _ = stream.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]);
        }
    });
    let nowhere = "127.0.0.1:9".parse().unwrap();
    let long = "a".repeat(256);
    for (args, code) in [
        (&["nc", "203.0.113.9", "81"][..], 69),
        (&["nc", "-u", "203.0.113.9", "81"], 69),
        // A name that SOCKS5 cannot carry is a fault of the command line.
        (&["nc", &long, "81"], 64),
        (&["nc", "-u", &long, "81"], 64),
    ] {
        let out = warp_cmd(&world, nowhere, args)
            .env("PODNET_WARP_SOCKET", &socket)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}: {}",
            text(&out.stderr)
        );
        if args == ["nc", "203.0.113.9", "81"] {
            let line = text(&out.stderr);
            assert_eq!(line.lines().count(), 1, "{line}");
            assert_eq!(line.matches("203.0.113.9:81").count(), 1, "{line}");
            assert!(
                line.contains("host unreachable (code 4)") && line.contains("Check"),
                "{line}"
            );
        }
    }
}

/// T-988: `warp nc` to a name with no address, through a session of its own:
/// the line names the cause one time, the next line names the hop, and the
/// exit code is the one of each other command (68), for TCP and for UDP.
#[tokio::test(flavor = "multi_thread")]
async fn warp_stand_in_nc_to_a_name_with_no_address_exits_68() {
    test_host::need_loopback!();
    let (world, edge) = world_and_edge().await;
    let addr = edge.addr;
    let outs = tokio::task::spawn_blocking(move || {
        [
            &["nc", "nope.invalid", "80"][..],
            &["nc", "-u", "nope.invalid", "80"],
        ]
        .map(|args| warp_cmd(&world, addr, args).output().unwrap())
    })
    .await
    .unwrap();
    for out in outs {
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(68), "{err}");
        let lines: Vec<&str> = err.lines().filter(|l| l.starts_with("podnet: ")).collect();
        assert_eq!(lines[0].matches("no such name").count(), 1, "{err}");
        assert!(
            lines[1].starts_with("podnet: the dns hop failed; "),
            "{err}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn warp_dead_proxy_has_one_cause() {
    test_host::need_loopback!();
    let (world, _edge) = world_and_edge().await;
    ok(&world.warp(&["register"]), "register");
    let dead = dead_proxy();
    for relay in [&[][..], &["--no-relay"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["--proxy", &dead])
            .env("PODNET_RELAY", "https://127.0.0.1:1")
            .arg("warp")
            .args(relay)
            .arg("--identity")
            .arg(world.identity())
            .args(["proxy", "--listen", "tcp://127.0.0.1:0", "--run-for", "1"])
            .env("PODNET_WARP_API", format!("http://{}", world.served.addr()))
            .env("PODNET_STATE_DIR", world.dir.path().join("state"))
            .env("PODNET_RUN_DIR", world.dir.path().join("run"))
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .output()
            .unwrap();
        let line = text(&out.stderr);
        assert_eq!(out.status.code(), Some(69), "{line}");
        assert_eq!(line.lines().count(), 1, "{line}");
        assert_eq!(
            line.matches(dead.trim_start_matches("http://")).count(),
            1,
            "{line}"
        );
        assert!(
            line.contains("could not reach the proxy") && line.contains("Check"),
            "{line}"
        );
    }
}

#[test]
fn warp_tun_checks_the_interface_before_registration() {
    test_host::need_loopback!();
    let world = World::new();
    for name in [
        "averyveryverylongname0",
        "bad/name",
        "bad name",
        "a:b",
        ".",
        "..",
        "",
    ] {
        let out = world.warp(&[
            "--no-relay",
            "--masque-endpoint",
            "127.0.0.1:1",
            "tun",
            "--interface",
            name,
        ]);
        let line = text(&out.stderr);
        assert_eq!(out.status.code(), Some(64), "{name}: {line}");
        assert!(
            line.contains("--interface") && line.contains(name),
            "{line}"
        );
        assert_eq!(world.api.asked("POST"), 0);
    }
}

#[test]
fn warp_tun_needs_a_carrier_device() {
    test_host::need_loopback!();
    let world = World::new();
    let dev = "pn-absent417";
    let addr = "127.0.0.1:1".parse().unwrap();
    for proxy in ["http://127.0.0.1:1", "http+unix:/missing.sock"] {
        let cmd = warp_cmd(&world, addr, &["--no-relay", "tun", "--bind-dev", dev]);
        let out = with_proxy(&cmd, proxy).output().unwrap();
        let line = text(&out.stderr);
        assert_eq!(out.status.code(), Some(64), "{line}");
        assert!(!text(&out.stdout).contains("bound to"));
        assert!(line.contains(dev) && line.contains("--bind-dev"), "{line}");
        assert_eq!(line.lines().count(), 1, "{line}");
    }
}
