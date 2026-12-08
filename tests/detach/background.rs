use super::*;

/// The files of `podnet cover` in `dir` (the secret files at mode 0600),
/// and its arguments, with its own `--name`.
fn cover_args(dir: &Path) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt as _;
    let site = dir.join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), "<html>notes</html>\n").unwrap();
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let cert = rcgen::CertificateParams::new(vec!["localhost".to_string()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    std::fs::write(dir.join("chain.pem"), cert.pem()).unwrap();
    for (name, text) in [
        ("key.pem", key.serialize_pem()),
        ("switch.hex", "ab".repeat(32)),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
        std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/cover/script.toml");
    let at = |name: &str| dir.join(name).display().to_string();
    [
        "cover",
        "--listen",
        "127.0.0.1:0",
        "--site",
        &at("site"),
        "--script",
        &script.display().to_string(),
        "--cert",
        &at("chain.pem"),
        "--key",
        &at("key.pem"),
        "--switch-key",
        &at("switch.hex"),
        "--to",
        "127.0.0.1:9",
        "--name",
        "notes.example",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// A wg-quick file of a server in `dir` with ListenPort 0; its arguments.
fn wg_args(dir: &Path) -> Vec<String> {
    use std::os::unix::fs::PermissionsExt as _;
    let key = |b: u8| {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode([b; 32])
    };
    let file = dir.join("wg.conf");
    let text = format!(
        "[Interface]\nPrivateKey = {}\nListenPort = 0\nAddress = 10.9.0.1/24\n\n\
         [Peer]\nPublicKey = {}\nAllowedIPs = 10.9.0.2/32\n",
        key(7),
        key(9)
    );
    std::fs::write(&file, text).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    ["wg", "serve", "--config", file.to_str().unwrap()]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// GitHub #987: `forward`, `wg serve` and `cover` start with `--detach`,
/// print the ready document with their listeners, are in `podnet ps
/// --json`, and `podnet stop` ends them. `forward` and `cover` keep their
/// own `--name`; their instance name is `--instance`.
#[test]
fn background_commands() {
    test_host::need_loopback!();
    let env = Env::new();
    let dir = env.sock.parent().unwrap().to_path_buf();
    let fsock = dir.join("f.sock");
    let forward: Vec<String> = [
        "forward",
        "-L",
        "0=127.0.0.1:9",
        "-L",
        &format!("unix:{}=127.0.0.1:9", fsock.display()),
        "--name",
        "db.internal=127.0.0.1:5432",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // The command, its arguments, the instance flag, the start of `listen`.
    let rows: [(&str, Vec<String>, &str, &str); 3] = [
        ("forward", forward, "--instance", "tcp://127.0.0.1:"),
        ("wg serve", wg_args(&dir), "--name", "udp:"),
        ("cover", cover_args(&dir), "--instance", "tcp://127.0.0.1:"),
    ];
    for (i, (command, args, flag, listen)) in rows.into_iter().enumerate() {
        let name = format!("bg{i}");
        let mut argv: Vec<&str> = args.iter().map(String::as_str).collect();
        argv.extend(["--detach", flag, &name, "--ready-timeout", "30"]);
        let start = env.run(&argv);
        assert!(
            start.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&start.stderr)
        );
        let doc = ready_doc(&start);
        assert_eq!(doc["name"], name.as_str(), "{command}: {doc}");
        let at = doc["listen"].as_str().unwrap_or_default();
        assert!(at.starts_with(listen), "{command}: {doc}");
        assert!(!at.ends_with(":0"), "{command}: port 0 in {doc}");
        if command == "forward" {
            let unix = format!("unix:{}", fsock.display());
            assert_eq!(doc["listens"][1], unix.as_str(), "{doc}");
        }
        let listed = instance(&env, &name);
        assert_eq!(listed["command"], command, "{command}: {listed}");
        let stop = env.run(&["stop", &name, "--timeout", "5"]);
        assert!(
            stop.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&stop.stderr)
        );
        assert!(instance(&env, &name).is_null(), "{command}: still listed");
    }
    assert!(!connects(&fsock), "the forward stopped");
}
