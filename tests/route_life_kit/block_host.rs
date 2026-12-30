//! A guest dials a listener on an interface of this namespace.
use pod_netstack::{NetStack, StackConfig, Subnet};
use podnet::router::guest::{
    policy::block_rule,
    wire::{connect_seqpacket, PacketFd, PACKET_MAX},
};
use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use super::{route_life_kit::*, test_host};

#[tokio::test]
async fn guest_listener_on_host_address() {
    let Some(ip) = podnet::transfer::connect::addresses()
        .into_iter()
        .find(|ip| ip.is_ipv4() && block_rule(*ip).is_none())
    else {
        eprintln!(
            "No local IPv4 address outside the fixed blocks. The guest listener test needs one."
        );
        return;
    };
    let listener = TcpListener::bind((ip, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    for (key, blocked) in [("", true), ("    block_host: false\n", false)] {
        let dir = test_host::private_dir().unwrap();
        let root = dir.path();
        let wire = root.join("guest.sock");
        let file = root.join("router.yml");
        let ctl = root.join("ctl");
        let config = format!(
            "networks:\n  a: direct\nprobe: off\ncontrol: unix:{}\nguests:\n  - wire: unix:{}\n    net: 10.66.0.0/24\n    via: a\n{key}",
            ctl.display(), wire.display()
        );
        std::fs::write(&file, config).unwrap();
        let _child = spawn(root, &file, &root.join("err"), &[]);
        wait_doc(&root.join("ready.json"), 10);
        let state = status(&ctl);
        assert_eq!(state["guests"][0]["policy"]["block_host"], blocked);
        assert!(state["host_addresses"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(ip)));
        let fd = PacketFd::new(connect_seqpacket(&wire).unwrap()).unwrap();
        let guest = NetStack::over_link(StackConfig {
            local_v4: Ipv4Addr::new(10, 66, 0, 2),
            subnet: Subnet {
                v4: Ipv4Addr::new(10, 66, 0, 0),
                v4_prefix: 0,
                ..Default::default()
            },
            ..Default::default()
        });
        let up = guest.link_out();
        let down = guest.link_in();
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
        let got = tokio::time::timeout(Duration::from_secs(4), async {
            let mut stream = guest.connect(address).await?;
            stream.established().await
        })
        .await
        .unwrap();
        assert_eq!(got.is_err(), blocked, "guest connect to {address}");
        assert_eq!(
            listener.accept().is_ok(),
            !blocked,
            "host listener at {address}"
        );
        pump.abort();
    }
}
