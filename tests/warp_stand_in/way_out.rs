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

/// `netns-raw` with a rule exits 64, and the program does not run.
#[test]
fn warp_stand_in_run_refuses_a_rule_of_netns_raw() {
    let world = World::new();
    let ran = world.dir.path().join("ran");
    let nowhere = "127.0.0.1:9".parse().unwrap();
    let out = warp_cmd(
        &world,
        nowhere,
        &[
            "run",
            "--backend",
            "netns-raw",
            "-r",
            "cidr:0.0.0.0/0=reject",
            "--",
            "touch",
        ],
    )
    .arg(&ran)
    .output()
    .unwrap();
    assert_eq!(out.status.code(), Some(64), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("applies no -r rule"));
    assert!(!ran.exists(), "the program ran");
}

/// A `warp up` that refuses the connect: `warp nc` exits 69, for TCP and
/// for UDP.
#[test]
fn warp_stand_in_nc_exits_69_when_warp_up_refuses() {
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
    for args in [
        &["nc", "203.0.113.9", "81"][..],
        &["nc", "-u", "203.0.113.9", "81"],
    ] {
        let out = warp_cmd(&world, nowhere, args)
            .env("PODNET_WARP_SOCKET", &socket)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(69),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
}
