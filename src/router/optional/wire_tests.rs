//! The tests of a network that can fail in real time: a guest on its wire,
//! and the start of the command with its ready file.

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::lab::*;
use super::*;
use crate::router::guest::kit::{at, guest_config, join, within, Fake, GUEST};
use crate::router::guest::wire::{seqpacket_pair, Opened};
use crate::router::parse;

/// A guest over a loss: its TCP flow gets a reset. Its UDP flow keeps the
/// same two addresses, and its next datagram takes the way of now.
#[tokio::test]
async fn a_guest_gets_a_reset_and_its_datagrams_move() {
    let lab = Lab::new([]);
    let text = "networks:\n  spare: direct\n  warp: warp\noptional:\n  warp: spare\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: warp\n";
    let router = lab.router(text).await;
    let optional = router.control.optional("warp").unwrap();
    within(5, "up", until(&router, "up")).await;
    // The spare carries UDP here: a loss gives the flow another socket.
    let spare = Fake::new("spare");
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(
        router.guests[0]
            .clone()
            .serve_with(Opened::Packets(near), policy),
    );
    let guest = pod_netstack::NetStack::over_link(guest_config());
    let tasks = join(&guest, far);
    let to = at("93.184.216.34", 5353);
    let mut tcp = within(5, "connect", guest.connect(to)).await.unwrap();
    let mut label = [0u8; 5];
    within(5, "label", tcp.read_exact(&mut label))
        .await
        .unwrap();
    assert_eq!(&label, b"warp|");
    let mut udp = guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let mut buf = [0u8; 64];
    udp.send_to(b"one", to).await.unwrap();
    within(5, "answer", udp.recv_from(&mut buf)).await.unwrap();

    optional.down("a test");
    optional.out.replace(spare.clone());
    let end = within(5, "the end of the flow", tcp.read_u8()).await;
    assert_eq!(end.unwrap_err().kind(), std::io::ErrorKind::ConnectionReset);
    udp.send_to(b"two", to).await.unwrap();
    within(5, "answer", udp.recv_from(&mut buf)).await.unwrap();
    assert_eq!(spare.udp.sent(), [(to, b"two".to_vec())]);
    let mut tcp = within(5, "connect", guest.connect(to)).await.unwrap();
    let mut label = [0u8; 6];
    within(5, "label", tcp.read_exact(&mut label))
        .await
        .unwrap();
    assert_eq!(&label, b"spare|");
    served.abort();
    for task in tasks {
        task.abort();
    }
}

/// A UDP flow of a guest that began on the fallback moves when the network
/// comes up: its next datagram opens a socket there, and the guest sees the
/// same two addresses. A TCP flow and the socket of a door stay.
#[tokio::test]
async fn a_udp_flow_leaves_the_fallback_when_the_network_is_up() {
    let gate = Arc::new(Notify::new());
    let lab = Lab::new([Act::Gate(gate.clone())]);
    lab.others_udp.store(true, Ordering::SeqCst);
    let text = "networks:\n  spare: direct\n  warp: warp\noptional:\n  warp: spare\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: warp\n";
    let router = lab.router(text).await;
    let (near, far) = seqpacket_pair().unwrap();
    let policy = router.live.guests.policy(0);
    let served = tokio::spawn(
        router.guests[0]
            .clone()
            .serve_with(Opened::Packets(near), policy),
    );
    let guest = pod_netstack::NetStack::over_link(guest_config());
    let tasks = join(&guest, far);
    let to = at("93.184.216.34", 5353);
    let door = router.ways["warp"].dial.datagrams().await.unwrap();
    let mut tcp = within(5, "connect", guest.connect(to)).await.unwrap();
    let mut label = [0u8; 4];
    within(5, "label", tcp.read_exact(&mut label))
        .await
        .unwrap();
    let mut udp = guest.bind_udp(at(GUEST, 40000)).await.unwrap();
    let mut buf = [0u8; 64];
    udp.send_to(b"one", to).await.unwrap();
    within(5, "answer", udp.recv_from(&mut buf)).await.unwrap();
    assert_eq!(*lab.sockets.lock().unwrap(), ["out", "out"]);
    gate.notify_one();
    within(5, "up", until(&router, "up")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    udp.send_to(b"two", to).await.unwrap();
    let (n, from) = within(5, "answer", udp.recv_from(&mut buf)).await.unwrap();
    assert_eq!((&buf[..n], from), (&b"two"[..], to));
    assert_eq!(*lab.sockets.lock().unwrap(), ["out", "out", "warp"]);
    within(5, "the TCP flow", async {
        tcp.write_all(b"ping").await.unwrap();
        tcp.read_exact(&mut label).await.unwrap();
    })
    .await;
    assert_eq!(&label, b"ping");
    crate::network::send_to(&*door, b"door", to).await.unwrap();
    served.abort();
    for task in tasks {
        task.abort();
    }
}

/// The start of the command and its ready file, in real time: ready while
/// the network hangs; the file gets the new state with no other change; a
/// stop ends a try that runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_ready_file_follows_the_state() {
    use crate::router::life::start::{start, Options};
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("ready.json");
    let opts = || Options {
        ready_file: Some(ready.clone()),
        ..Options::default()
    };
    let read =
        || -> Value { serde_json::from_str(&std::fs::read_to_string(&ready).unwrap()).unwrap() };
    let warp = |doc: &Value| doc["networks"][1].clone();
    let text = file("out").replace("/tmp/r.sock", &format!("{}/r.sock", dir.path().display()));
    let config = parse(&text).unwrap();
    let gate = Arc::new(Notify::new());
    let lab = Lab::new([Act::Gate(gate.clone())]);
    let running = start(&config, opts(), lab.connector()).await.unwrap();
    let first = read();
    let old = warp(&first);
    assert_eq!(
        (&old["name"], &old["kind"]),
        (&json!("warp"), &json!("warp"))
    );
    assert_eq!(
        (&old["state"], &old["up"]),
        (&json!("starting"), &json!(false))
    );
    assert_eq!(old["fallback"], "out");
    assert!(first["networks"][0].get("state").is_none(), "{first}");
    gate.notify_one();
    within(10, "the new state in the file", async {
        while warp(&read())["state"] != "up" {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert_eq!(warp(&read())["fallback_in_use"], false);
    running.stop().await;

    let lab = Lab::new([Act::Hang]);
    let running = start(&config, opts(), lab.connector()).await.unwrap();
    assert_eq!(warp(&read())["state"], "starting");
    assert_eq!(lab.dropped.load(Ordering::SeqCst), 0);
    within(3, "the stop", running.stop()).await;
    within(3, "the end of the try", lab.gives_up(1)).await;
    assert!(!ready.exists());
}
