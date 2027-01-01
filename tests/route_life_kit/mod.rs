//! The helpers of the tests of the life of `podnet route`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

pub const BIN: &str = env!("CARGO_BIN_EXE_podnet");

pub fn free_port() -> u16 {
    crate::test_host::own_port()
}

/// The ToolKit file `name` with its paths in `dir` and the published port
/// `port`.
pub fn fixture(dir: &Path, name: &str, port: u16) -> PathBuf {
    let path = format!(
        "{}/tests/data/route_life/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let text = text
        .replace("/RUN", &dir.display().to_string())
        .replace("127.0.0.1:2022", &format!("127.0.0.1:{port}"));
    let out = dir.join(name);
    std::fs::write(&out, text).unwrap();
    out
}

/// `podnet route ARGS` with the run and state directories in `dir`, and its
/// stderr in `dir/NAME.err`.
pub fn route(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(BIN);
    cmd.arg("route")
        .args(args)
        .env("PODNET_RUN_DIR", dir.join("run"))
        .env("XDG_STATE_HOME", dir.join("xdg"))
        .env_remove("PODNET_ERROR_PROGRAM")
        .env_remove("NOTIFY_SOCKET")
        .env_remove("HTTPS_PROXY")
        .env_remove("https_proxy");
    cmd
}

/// Start the router of `file` in the foreground, with `--ready-file
/// dir/ready.json`; its stderr goes to `err`.
pub fn spawn(dir: &Path, file: &Path, err: &Path, extra: &[&str]) -> KillOnDrop {
    let ready = dir.join("ready.json");
    let mut args = vec![
        "--config",
        file.to_str().unwrap(),
        "--ready-file",
        ready.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    route(dir, &args)
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(err).unwrap())
        .spawn()
        .map(KillOnDrop)
        .unwrap()
}

/// A child that ends with the test, also when the test fails.
pub struct KillOnDrop(pub Child);

impl std::ops::Deref for KillOnDrop {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl std::ops::DerefMut for KillOnDrop {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The JSON document at `path`, once it is there (at most `secs`).
pub fn wait_doc(path: &Path, secs: u64) -> Value {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(doc) = serde_json::from_str(&text) {
                return doc;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("{} did not come in {secs} s", path.display());
}

pub fn term(child: &mut Child) -> Option<i32> {
    // SAFETY: a signal to a child of this test.
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

pub fn status(ctl: &Path) -> Value {
    let out = Command::new(BIN)
        .args([
            "route",
            "--status",
            &format!("unix:{}", ctl.display()),
            "--json",
        ])
        .env_remove("PODNET_ERROR_PROGRAM")
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
}

/// A guest stack at 10.66.0.2 on the wire `unix:WIRE`, and the task that moves its
/// packets.
pub fn guest_on(wire: &Path) -> (pod_netstack::NetStack, tokio::task::JoinHandle<()>) {
    use pod_netstack::{NetStack, StackConfig, Subnet};
    use podnet::router::guest::wire::{connect_seqpacket, PacketFd, PACKET_MAX};
    let fd = PacketFd::new(connect_seqpacket(wire).unwrap()).unwrap();
    let guest = NetStack::over_link(StackConfig {
        local_v4: [10, 66, 0, 2].into(),
        subnet: Subnet {
            v4: [10, 66, 0, 0].into(),
            v4_prefix: 0,
            ..Default::default()
        },
        ..Default::default()
    });
    let (up, down) = (guest.link_out(), guest.link_in());
    let pump = tokio::spawn(async move {
        let mut buf = vec![0; PACKET_MAX];
        loop {
            tokio::select! {
                packet = up.recv() => fd.send(&packet).await.unwrap(),
                result = fd.recv(&mut buf) => match result {
                    Ok(n) if n > 0 => { down.push(buf[..n].to_vec()); }
                    _ => break,
                }
            }
        }
    });
    (guest, pump)
}

/// The ready file of the process `pid`, once it is there.
pub fn wait_doc_of(path: &Path, pid: u32, secs: u64) -> Value {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let doc = wait_doc(path, secs);
        if doc["pid"] == pid {
            return doc;
        }
        assert!(
            Instant::now() < end,
            "{}: no document of pid {pid} in {secs} s: {doc}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
