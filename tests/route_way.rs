//! The way of each guest and each network in the outputs of the binary, against the
//! schemas of `docs/schema/`.

mod json_schema;
mod route_life_kit;
mod test_host;

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use route_life_kit::*;
use serde_json::Value;

const STATUS: &str = include_str!("../docs/schema/route-status.schema.json");

/// A router whose optional network `away` never comes up. One guest and one door
/// ask for it, and the guest has the key `tailscale`.
fn config(root: &Path) -> String {
    let root = root.display();
    format!("networks:\n  home: direct\n  away: tailscale:{root}/absent\noptional:\n  away: home\nprobe: off\ncontrol: unix:{root}/ctl\ndoors:\n  - listen: unix:{root}/door\n    via: away\nguests:\n  - wire: unix:{root}/wire\n    name: vm\n    net: 10.66.0.0/24\n    via: away\n    dns: fake\n    tailscale: home\n  - wire: unix:{root}/plain\n    net: 10.67.0.0/24\n    via: home\n")
}

/// A flow through the door at `door` that sends `word` to an echo server.
fn flow(door: &Path, word: &[u8]) -> UnixStream {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut far, _) = listener.accept().unwrap();
        let mut copy = far.try_clone().unwrap();
        let _ = std::io::copy(&mut far, &mut copy);
    });
    let mut io = UnixStream::connect(door).unwrap();
    io.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    io.write_all(&[5, 1, 0]).unwrap();
    io.read_exact(&mut [0u8; 2]).unwrap();
    let mut ask = vec![5, 1, 0, 1, 127, 0, 0, 1];
    ask.extend(port.to_be_bytes());
    io.write_all(&ask).unwrap();
    let mut reply = [0u8; 10];
    io.read_exact(&mut reply).unwrap();
    assert_eq!(reply[1], 0);
    io.write_all(word).unwrap();
    let mut back = vec![0u8; word.len()];
    io.read_exact(&mut back).unwrap();
    assert_eq!(back, word);
    io
}

fn named<'a>(doc: &'a Value, list: &str, name: &str) -> &'a Value {
    let rows = doc[list].as_array().unwrap();
    rows.iter().find(|r| r["name"] == name).unwrap()
}

/// `--status --json`, its text, `ps --json` and the ready file name the way of now, the
/// way that was asked for, the reason and the flows of each way.
#[test]
fn each_output_names_the_way() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let root = dir.path();
    let file = root.join("route.yml");
    std::fs::write(&file, config(root)).unwrap();
    let ready = root.join("ready.json");
    let args = [
        "--config",
        file.to_str().unwrap(),
        "--ready-file",
        ready.to_str().unwrap(),
        "--name",
        "r",
    ];
    let _router = KillOnDrop(route(root, &args).stdout(Stdio::null()).spawn().unwrap());
    wait_doc(&ready, 20);
    let _open = flow(&root.join("door"), b"hello");

    let doc = status(&root.join("ctl"));
    json_schema::check(&doc, &json_schema::read(STATUS));
    let vm = named(&doc, "guests", "vm");
    assert_eq!(vm["way"]["asked"], "away");
    assert_eq!(vm["way"]["now"], "home");
    assert_eq!(vm["way"]["fallback_in_use"], true);
    assert!(vm["way"]["reason"].is_string());
    assert_eq!(vm["tailscale_way"]["now"], "home");
    assert_eq!(doc["guests"][1]["tailscale_way"], Value::Null);
    let away = named(&doc, "networks", "away");
    assert_eq!(away["way"]["now"], "home");
    assert_eq!(away["used"][0]["way"], "home");
    assert_eq!(away["used"][0]["tcp"], 1);
    assert_eq!(away["used"][0]["bytes_up"], 5);
    let home = named(&doc, "networks", "home");
    assert_eq!(home["way"]["fallback_in_use"], false);
    assert_eq!(home["used"], away["used"]);

    let at = format!("unix:{}", root.join("ctl").display());
    let text = route(root, &["--status", &at]).output().unwrap();
    let text = String::from_utf8(text.stdout).unwrap();
    for line in [
        "  way  asked away  now home, a fallback  since ",
        "  over home  tcp 1  udp 0",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }

    let listed = std::process::Command::new(BIN)
        .args(["ps", "--json"])
        .env("PODNET_RUN_DIR", root.join("run"))
        .env("XDG_STATE_HOME", root.join("xdg"))
        .output()
        .unwrap();
    let listed: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let ways = &named(&listed, "instances", "r")["ways"];
    assert_eq!(named(ways, "guests", "vm")["way"], vm["way"], "{listed}");
    assert_eq!(named(ways, "networks", "away")["used"], away["used"]);

    let ready = wait_doc(&ready, 5);
    assert_eq!(named(&ready, "guests", "vm")["way"]["asked"], "away");
}
