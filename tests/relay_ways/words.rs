//! What a user reads when a way, a token or a switch is wrong: one line for each
//! cause, with the next step (T-1059).

use super::*;

async fn said(mut cmd: Command) -> (Option<i32>, String) {
    let out = timeout(LIMIT, cmd.output()).await.unwrap().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    (out.status.code(), said)
}

/// The URL of a server that gives `status` to each request.
async fn refuses(status: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = socket.read(&mut [0; 4096]).await;
            let answer = format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\n\r\n");
            let _ = socket.write_all(answer.as_bytes()).await;
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_cause_has_one_line_and_its_step() {
    use std::os::unix::fs::PermissionsExt as _;
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    let path = |name: &str| fronts.dir.path().join(name).to_str().unwrap().to_string();
    let (file, tokens) = (path("host.json"), path("token"));
    let pair = ["pair", "--json", "--derp-server", &fronts.derp];
    let pair = [&pair[..], &["--operator-file", &file]].concat();
    let doc = fronts.json("node", &pair).await;
    let text = doc["connect_token_text"].as_str().unwrap();

    // The host with other servers: the relay `url`, and DERP at `derp`.
    let other = |name: &str, url: &str, derp: &str| {
        use podnet::derp::{Server, Ticket};
        let mut host: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        host["ways"][0]["url"] = url.into();
        let ticket = host["ways"][1]["ticket"].as_str().unwrap();
        let mut ticket = Ticket::parse(ticket).unwrap();
        ticket.server = Server::parse(derp).unwrap();
        host["ways"][1]["ticket"] = ticket.to_string().into();
        test_host::write_private(path(name), host.to_string()).unwrap();
        path(name)
    };
    let connect = |file: &str, more: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
        cmd.args(more)
            .args(["relay", "connect", "--pair-file", file, "--wait", "0"])
            .env("PODNET_STATE_DIR", path("operator"))
            .env_remove("RUST_LOG")
            .stdin(Stdio::null());
        cmd
    };
    podnet::state::make_dirs(&fronts.dir.path().join("operator")).unwrap();
    // The proxy of this host refuses each way.
    let proxy = refuses("403 Forbidden").await;
    let host = other("proxied.json", "https://relay.example", "derp.example:443");
    let (code, line) = said(connect(&host, &["--proxy", &proxy])).await;
    assert_eq!(code, Some(69), "{line}");
    assert_eq!(line.matches(&proxy).count(), 1, "{line}");
    assert!(line.contains("DERP at derp.example"), "{line}");
    assert!(line.contains("--no-proxy goes around it"), "{line}");
    // The relay limits the requests, and says for how long, or not.
    for (answer, step) in [
        ("429 Too Many Requests", "try again in a minute"),
        (
            "429 Too Many Requests\r\nretry-after: 30",
            "try again after the time that the relay asks for",
        ),
    ] {
        let host = other("limited.json", &refuses(answer).await, &fronts.derp);
        let (code, line) = said(connect(&host, &["--no-proxy"])).await;
        assert_eq!(code, Some(75), "{line}");
        assert!(line.contains(step), "{line}");
        assert_eq!(line.matches("try again").count(), 1, "{line}");
        assert_eq!(line.matches("HTTP 429").count(), 1, "{line}");
    }

    // A token that is cut, with each part that a person can lose.
    for cut in [text.len() - 7, text.len() - 8, text.len() / 2, 13] {
        let cmd = fronts.podnet("operator", &["connect", NAME, "--token", &text[..cut]]);
        let (code, line) = said(cmd).await;
        assert_eq!(code, Some(78), "{cut}: {line}");
        assert!(line.contains("copy its two lines again"), "{cut}: {line}");
        assert!(!line.contains(&text[14..40]), "{cut}: {line}");
    }

    // A token file that others can read, and one that they cannot.
    let (mut node, _) = fronts.node("node", &[NAME]).await;
    std::fs::write(&tokens, text).unwrap();
    for (mode, warns) in [(0o644, 1), (0o600, 0)] {
        std::fs::set_permissions(&tokens, std::fs::Permissions::from_mode(mode)).unwrap();
        let args = ["connect", NAME, "--token-file", &tokens];
        let mut child = fronts.session(fronts.podnet("operator", &args)).await;
        drop(child.stdin.take());
        let out = timeout(LIMIT, child.wait_with_output()).await.unwrap();
        let out = out.unwrap();
        let line = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{line}");
        let step = format!("read the token file {tokens}: chmod 600 it");
        assert_eq!(line.matches(&step).count(), warns, "{mode:o}: {line}");
    }
    node.kill().await.unwrap();
    crate::rig::wait_for(LIMIT, || !fronts.rig.has_node(Way::First)).await;

    // A plain node of a pair with two ways: no operator gets a session, and the line
    // does not send them to `--plain`.
    let to = fronts.rig.target.to_string();
    let args = ["node", NAME, "--to", &to, "--plain", "--json"];
    let mut node = fronts.podnet("node", &args).spawn().unwrap();
    let mut line = String::new();
    let mut ready = BufReader::new(node.stdout.take().unwrap());
    let read = timeout(LIMIT, ready.read_line(&mut line)).await;
    read.expect("no ready document").unwrap();
    let file = ["connect", "--pair-file", &file, "--wait", "0"];
    for more in [&[][..], &["--plain"]] {
        let mut cmd = fronts.podnet("operator", &[&file[..], more].concat());
        cmd.stdin(Stdio::null());
        let (code, line) = said(cmd).await;
        assert_ne!(code, Some(0), "{more:?}: {line}");
    }
    node.start_kill().unwrap();
    let out = timeout(LIMIT, node.wait_with_output()).await.unwrap();
    let line = String::from_utf8_lossy(&out.unwrap().stderr).into_owned();
    assert_eq!(line.matches("runs the plain mode").count(), 1, "{line}");
    assert!(line.contains("no operator gets a session"), "{line}");
    assert!(!line.contains("needs --plain"), "{line}");
}
