//! T-1022: a rule opens one private net for a guest of the binary, over a stand-in
//! of a proxy. The log and the status follow each change of the file.

use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

use super::{route_life_kit::*, test_host};

/// An HTTP proxy that opens nothing: it says the target of each CONNECT to the
/// client, and then sends back what it gets.
async fn proxy() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((io, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut io = BufReader::new(io);
                let (mut first, mut line) = (String::new(), String::new());
                io.read_line(&mut first).await?;
                while io.read_line(&mut line).await? > 2 {
                    line.clear();
                }
                let target = first.split(' ').nth(1).unwrap_or("?");
                let answer = format!("HTTP/1.1 200 OK\r\n\r\n{target}\n");
                io.write_all(answer.as_bytes()).await?;
                let (mut from, mut to) = tokio::io::split(io);
                tokio::io::copy(&mut from, &mut to).await
            });
        }
    });
    port
}

/// Wait until `file` has `line` one time.
async fn wait_line(file: &Path, line: &str) {
    for _ in 0..500 {
        let text = std::fs::read_to_string(file).unwrap();
        match text.matches(&format!("{line}\n")).count() {
            0 => tokio::time::sleep(Duration::from_millis(20)).await,
            count => {
                assert_eq!(count, 1, "{line:?}: {text}");
                return;
            }
        }
    }
    panic!(
        "no line {line:?}: {}",
        std::fs::read_to_string(file).unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_opens_one_net_for_a_guest_of_the_binary() {
    test_host::need_loopback!();
    let dir = test_host::private_dir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let port = proxy().await;
    std::fs::write(
        at("rules"),
        "cidr:127.0.0.0/8=road\ncidr:100.64.0.0/10=road\n",
    )
    .unwrap();
    let config = format!(
        "networks:\n  road: http://127.0.0.1:{port}\nprobe: off\ncontrol: unix:{}\nguests:\n  - wire: unix:{}\n    name: vm\n    net: 10.66.0.0/24\n    via: road\n    rule_opens: rules\n    rules: {}\n",
        at("ctl").display(),
        at("g.sock").display(),
        at("rules").display()
    );
    std::fs::write(at("r.yml"), config).unwrap();
    let log = at("err");
    let _child = spawn(dir.path(), &at("r.yml"), &log, &[]);
    wait_doc(&at("ready.json"), 10);
    let (guest, pump) = guest_on(&at("g.sock"));
    let calls = async |ip: [u8; 4]| {
        let mut c = guest
            .connect(std::net::SocketAddr::from((ip, 443)))
            .await
            .unwrap();
        let done = tokio::time::timeout(Duration::from_secs(5), c.established()).await;
        done.unwrap().map(|()| c)
    };

    let opens = "rules line 2 opens 100.64.0.0/10 over road";
    let lost = "rules line 1: cidr:127.0.0.0/8=road has no effect for a guest: the block fixed:loopback always refuses it";
    for line in [opens, lost] {
        wait_line(&log, &format!("podnet: route  guest vm: {line}")).await;
    }
    let mut open = calls([100, 64, 0, 9]).await.unwrap();
    let mut said = [0u8; 15];
    open.read_exact(&mut said).await.unwrap();
    assert_eq!(&said, b"100.64.0.9:443\n");
    for ip in [[10, 1, 2, 3], [127, 0, 0, 1], [100, 100, 100, 200]] {
        assert!(calls(ip).await.is_err(), "{ip:?}");
    }

    // The rule goes, and the flow that is open goes on.
    std::fs::write(at("rules"), "cidr:127.0.0.0/8=road\n").unwrap();
    for line in [
        "rules does not open 100.64.0.0/10 over road now",
        "1 open flows go on to an address that no rule opens for them now; each one ends by itself",
    ] {
        wait_line(&log, &format!("podnet: route  guest vm: {line}")).await;
    }
    assert!(calls([100, 64, 0, 9]).await.is_err());
    open.write_all(b"on").await.unwrap();
    open.read_exact(&mut said[..2]).await.unwrap();
    assert_eq!(&said[..2], b"on");
    let flows = &status(&at("ctl"))["guests"][0]["flows"];
    assert_eq!(
        (&flows["rule_opened"], &flows["rule_outlived"]),
        (&1.into(), &1.into())
    );
    let ctl = format!("unix:{}", at("ctl").display());
    let out = route(dir.path(), &["--status", &ctl]).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    for line in [
        "  open flows to an address that a rule opened 1, with no such rule now 1",
        &format!("  {lost}"),
    ] {
        assert_eq!(
            text.matches(&format!("{line}\n")).count(),
            1,
            "{line:?}: {text}"
        );
    }
    pump.abort();
}
