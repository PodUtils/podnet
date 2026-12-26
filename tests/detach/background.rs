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

/// T-987: a second start with the same arguments from another build of the
/// program. With no `--replace`, the instance stays and one line names the
/// other build. With `--replace`, the new program runs. The same bytes at
/// another path are the same program.
#[test]
fn replace_after_an_update_starts_the_new_program() {
    let env = Env::new();
    let switch = env.switch();
    let bin = Path::new(env!("CARGO_BIN_EXE_podnet"));
    let same = env.run.with_file_name("podnet-same");
    std::fs::copy(bin, &same).unwrap();
    let new = env.run.with_file_name("podnet-new");
    std::fs::copy(bin, &new).unwrap();
    // A byte after the end of an ELF file changes no behaviour.
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .append(true)
        .open(&new)
        .unwrap()
        .write_all(b"\n")
        .unwrap();
    let start = |program: &Path, last: &[&str]| {
        let mut cmd = Command::new(program);
        cmd.args(["net", "switch", "--listen", &switch])
            .args(["--detach", "--name", "up"])
            .args(last)
            .env("PODNET_RUN_DIR", &env.run)
            .env_remove("RUST_LOG")
            .env_remove("PODNET_ERROR_PROGRAM");
        let out = cmd.output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(0), "{err}");
        (ready_doc(&out)["pid"].as_i64().unwrap(), err)
    };
    let told = |err: &str| err.matches("the instance up runs ").count();
    let (first, err) = start(bin, &[]);
    assert_eq!(told(&err), 0, "{err}");
    for last in [&[][..], &["--replace"]] {
        let (pid, err) = start(&same, last);
        assert_eq!((pid, told(&err)), (first, 0), "{last:?}: {err}");
    }
    let (pid, err) = start(&new, &[]);
    assert_eq!((pid, told(&err)), (first, 1), "{err}");
    assert!(err.contains("another build of podnet"), "{err}");
    let (second, err) = start(&new, &["--replace"]);
    assert_eq!(told(&err), 0, "{err}");
    assert_ne!(second, first, "the old program still runs");
    // An instance of another version: its ready document names it.
    let record = env.run.join("up.json");
    let text = std::fs::read_to_string(&record).unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    doc["ready"]["podnet"] = "0.0.1 (old)".into();
    std::fs::write(&record, doc.to_string()).unwrap();
    let (pid, err) = start(&new, &[]);
    assert_eq!((pid, told(&err)), (second, 1), "{err}");
    assert!(err.contains("runs podnet 0.0.1 (old)"), "{err}");
    let (pid, _) = start(&new, &["--replace"]);
    assert_ne!(pid, second);
}
