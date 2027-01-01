//! A change of the published ports of a guest that runs, over the wire.

use std::net::SocketAddr;

use pod_netstack::NetStack;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

use super::kit::*;
use crate::router::reload::set_body;

/// A service of the guest at `port`: it writes its port, then it echoes.
async fn serve(guest: &NetStack, port: u16) {
    let mut listener = guest.listen(at(GUEST, port)).await.unwrap();
    tokio::spawn(async move {
        while let Ok(mut stream) = listener.accept().await {
            tokio::spawn(async move {
                let _ = stream.write_u16(port).await;
                let (mut r, mut w) = tokio::io::split(stream);
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
}

/// A connection to the published port `at`, and the port of the guest that answers.
async fn connect(at: SocketAddr) -> std::io::Result<(TcpStream, u16)> {
    let mut stream = TcpStream::connect(at).await?;
    let port = within(5, "the guest", stream.read_u16()).await?;
    Ok((stream, port))
}

async fn echoes(stream: &mut TcpStream) {
    stream.write_all(b"ping").await.unwrap();
    let mut back = [0u8; 4];
    within(5, "the echo", stream.read_exact(&mut back))
        .await
        .unwrap();
    assert_eq!(&back, b"ping");
}

fn free() -> SocketAddr {
    let one = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    one.local_addr().unwrap()
}

/// `publish` changes with the flows open: a port gets another guest address, a new port
/// opens, and one that goes takes no connection. The status names the listeners of now.
#[tokio::test]
async fn the_published_ports_change_while_the_guest_runs() {
    crate::test_host::need_loopback!();
    let (kept, gone, new) = (free(), free(), free());
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let udp_port = udp.local_addr().unwrap();
    drop(udp);
    let text = format!("networks:\n  a: direct\n  b: direct\nguests:\n  - wire: unix:/unused\n    name: vm\n    net: 10.66.0.0/24\n    via: a\n    publish:\n      - {kept}={GUEST}:22\n      - {gone}={GUEST}:22\n      - udp:{udp_port}={GUEST}:9\n");
    let rig = Rig::new(&text, Fake::new("A"), Fake::new("B")).await;
    serve(&rig.guest, 22).await;
    serve(&rig.guest, 23).await;
    let (mut on_kept, port) = connect(kept).await.unwrap();
    assert_eq!(port, 22);
    let (mut on_gone, _) = connect(gone).await.unwrap();

    let list = format!("publish={kept}={GUEST}:23,{new}={GUEST}:22");
    let body = set_body("vm", &[list]).unwrap().to_string();
    let set = rig
        .router
        .handle("POST", "/route/set-guest", body.as_bytes());
    let status = set.await.unwrap();
    let listeners = status["guests"][0]["publish_listeners"].as_array().unwrap();
    let shown: Vec<_> = listeners
        .iter()
        .map(|l| l["listen"].as_str().unwrap())
        .collect();
    assert_eq!(shown, [kept.to_string(), new.to_string()]);
    assert_eq!(status["guests"][0]["publish"].as_array().unwrap().len(), 2);

    echoes(&mut on_kept).await;
    echoes(&mut on_gone).await;
    assert_eq!(connect(kept).await.unwrap().1, 23);
    assert_eq!(connect(new).await.unwrap().1, 22);
    // The task of the listener ends at its next step.
    let closed = async {
        while TcpStream::connect(gone).await.is_ok() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        while std::net::UdpSocket::bind(udp_port).is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    within(5, "the end of the old listeners", closed).await;
    echoes(&mut on_gone).await;

    // None, and then the first one again.
    for (list, open) in [
        ("publish=".to_string(), false),
        (format!("publish={gone}={GUEST}:22"), true),
    ] {
        let body = set_body("vm", &[list]).unwrap().to_string();
        let set = rig
            .router
            .handle("POST", "/route/set-guest", body.as_bytes());
        set.await.unwrap();
        let left = rig.router.status()["guests"][0]["publish_listeners"].clone();
        assert_eq!(left.as_array().unwrap().len(), usize::from(open));
    }
    assert_eq!(connect(gone).await.unwrap().1, 22);
    echoes(&mut on_kept).await;
}
