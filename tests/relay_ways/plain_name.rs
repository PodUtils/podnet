//! A pair in a file that a user wrote as `NAME.json`, with no prefix: each command
//! that looks a pair up finds it, a renewal writes to it, and a stop removes it.

use super::*;

/// The files of the pairs of `home`, sorted.
fn files(fronts: &Fronts, home: &str) -> Vec<String> {
    let dir = std::fs::read_dir(fronts.dir.path().join(home).join("relay")).unwrap();
    let names = dir.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.filter(|name| name.ends_with(".json")).collect();
    names.sort();
    names
}

async fn output(mut cmd: Command) -> (Option<i32>, String, String) {
    let out = timeout(LIMIT, cmd.output()).await.unwrap().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (out.status.code(), text(&out.stdout), text(&out.stderr))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pair_file_with_no_prefix_lives_as_the_other_one() {
    test_host::need_loopback!();
    let _alone = crate::rig::alone().await;
    let fronts = Fronts::new().await;
    for (home, ways) in [
        ("both", &["--derp-server", &fronts.derp][..]),
        ("one", &["--no-derp"]),
    ] {
        fronts
            .json(home, &[&["pair", "--json"][..], ways].concat())
            .await;
        let dir = fronts.dir.path().join(home).join("relay");
        for end in ["json", "ways.json"] {
            let (old, new) = (format!("pair-{NAME}.{end}"), format!("{NAME}.{end}"));
            let moved = std::fs::rename(dir.join(old), dir.join(new));
            assert_eq!(moved.is_ok(), end == "json" || home == "both");
        }
        let before = files(&fronts, home);
        // More than half of the life of the pair is over: the node renews it at once.
        let file = dir.join(format!("{NAME}.json"));
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
        };
        let mut doc = read();
        let start = doc["expires"].as_u64().unwrap() - 3_480_000;
        doc["expires"] = start.into();
        std::fs::write(&file, doc.to_string()).unwrap();
        fronts.rig.relay(Way::First).life = Some(3_600_000);

        // An entry of autostart runs the node.
        let to = fronts.rig.target.to_string();
        let add = ["autostart", "add", "boot", "--manual", "--"];
        let ca = fronts.ca.to_str().unwrap();
        let node = ["--ca-file", ca, "--no-proxy", "relay", "node", NAME];
        let entry = [&add[..], &node, &["--to", &to, "--json"]].concat();
        let (code, _, said) = output(fronts.program(home, &entry)).await;
        assert_eq!(code, Some(0), "{said}");
        let mut node = fronts.program(home, &["autostart", "run", "boot"]);
        let mut node = node.stderr(Stdio::inherit()).spawn().unwrap();
        let mut line = String::new();
        let mut out = BufReader::new(node.stdout.take().unwrap());
        let ready = timeout(LIMIT, out.read_line(&mut line)).await;
        ready.expect("no ready document").unwrap();
        assert!(line.contains(NAME), "{line}");
        let ends = || read()["expires"].as_u64().unwrap();
        crate::rig::wait_for(LIMIT, || ends() > start).await;
        assert_eq!(files(&fronts, home), before, "{home}: after the renewal");

        ends_of(&fronts, home).await;
        let (_, status, said) = output(fronts.program(home, &["status", "--json"])).await;
        let status: serde_json::Value = serde_json::from_str(&status).expect(&said);
        let pair = &status["relay"]["pairs"][0];
        assert_eq!(
            (&pair["name"], &pair["state"]),
            (&NAME.into(), &"valid".into())
        );

        let (code, _, said) = output(fronts.podnet(home, &["stop", NAME])).await;
        assert_eq!(code, Some(0), "{home}: {said}");
        let status = timeout(LIMIT, node.wait()).await.expect("the node ends");
        assert_eq!(status.unwrap().code(), Some(78), "{home}");
        assert!(files(&fronts, home).is_empty(), "{home}");
        fronts.rig.relay(Way::First).stopped.clear();
    }
}

/// A session from the host of the node, with no token.
async fn ends_of(fronts: &Fronts, home: &str) {
    let cmd = fronts.podnet(home, &["connect", NAME]);
    ends(fronts.session(cmd).await).await;
}

/// Each command finds the pair, and two files for it give one line.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_command_finds_a_pair_file_with_no_prefix() {
    test_host::need_loopback!();
    let fronts = Fronts::new().await;
    let dir = fronts.dir.path().to_str().unwrap().to_string();
    let to = ["--to", "127.0.0.1:9", "--run-for", "1"];
    let serve = ["--ingress", "relay", "--run-for", "1", "--pair", "box"];
    let commands = [
        [&["relay", "node", "box"][..], &to].concat(),
        [&["relay", "node"][..], &to].concat(),
        vec!["relay", "connect", "box", "--wait", "0"],
        [&["serve", &dir][..], &serve].concat(),
        [&["git", "serve", "--anon-read", "--root", &dir][..], &serve].concat(),
        vec!["relay", "stop", "box"],
    ];
    let home = fronts.dir.path().join("home/relay");
    podnet::state::make_dirs(&home).unwrap();
    let (first, plain) = (home.join("pair-box.json"), home.join("box.json"));
    // No server is at the relay of the pair.
    let doc = |token: &str| {
        serde_json::json!({
            "relay": "127.0.0.1:1", "name": "box", "node_token": token, "layered": true,
            "connect_token": CONNECT_TOKEN, "stop_token": "testonly-stop",
            "expires": 4_000_000_000_000_u64,
        })
        .to_string()
    };
    for args in &commands {
        for (files, none, lines) in [(0, true, 0), (1, false, 0), (2, false, 1)] {
            let _ = std::fs::remove_dir_all(&home);
            podnet::state::make_dirs(&home).unwrap();
            if files > 0 {
                test_host::write_private(&plain, doc("testonly-a")).unwrap();
            }
            if files > 1 {
                test_host::write_private(&first, doc("testonly-b")).unwrap();
            }
            let (code, _, said) = output(fronts.program("home", args)).await;
            assert_eq!(
                said.contains("no pair"),
                none,
                "{args:?} {files}: {code:?} {said}"
            );
            assert_ne!(code, Some(64), "{args:?}: {said}");
            let both = said.matches("two files for the pair box").count();
            assert_eq!(both, lines, "{args:?} {files}: {said}");
            let named = [&first, &plain]
                .iter()
                .all(|file| said.contains(file.to_str().unwrap()));
            assert!(lines == 0 || named, "{args:?}: {said}");
        }
    }
}
