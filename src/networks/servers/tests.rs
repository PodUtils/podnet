//! `vless://`, `ss://` and `wisp:` (T-127): the specs, the secrets, and a
//! dial through each road against the stand-ins of `pod-egress` (feature
//! `standin`, T-639) and the Shadowsocks server of `egress_stand.rs` on the
//! loopback, with the CA of the stand-ins as the only root.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use pod_egress::standin::{vless as vless_stand, wisp as wisp_stand};
use pod_egress::wisp::packet::ext;

use super::super::egress_stand as stand;
use super::super::via_tests::{echo, round_trip, stand_tls, vars};
use super::super::*;
use super::{
    SHADOWSOCKS_KEY, SHADOWSOCKS_KEY_FILE, VLESS_ID, VLESS_ID_FILE, WISP_LOGIN, WISP_LOGIN_FILE,
};
use crate::dialers::Direct;

const WAIT: Duration = Duration::from_secs(20);

/// Bring the road of `spec` up with the variables of `vars`, for the router
/// network `name`, over a direct way and with the trust of the stands.
async fn up_road(
    spec: &str,
    vars: &HashMap<String, String>,
    name: Option<&str>,
) -> Result<Link, Failure> {
    let get = |key: &str| vars.get(key).cloned();
    let below: Arc<dyn Dial> = Arc::new(Direct);
    let (tls, trust) = stand_tls();
    match parse(spec)?.kind {
        Kind::Server(road) => {
            let settings = road.settings(&get, name)?;
            road.up_with(settings, Some(&below), tls, trust).await
        }
        other => panic!("{spec}: not a road: {other:?}"),
    }
}

/// The spec of the VLESS stand-in at `at`.
fn vless_spec(at: &str) -> String {
    format!("vless://{at}?type=ws&security=tls&path=%2Fws")
}

/// The path of the WebSocket of the Wisp stand-in (it takes any path).
const WISP_PATH: &str = "/wisp/";
/// The DATA packets that the Wisp stand-in buffers for each stream.
const WISP_BUFFER: u32 = 64;

/// A Wisp server of version 2.1 that confirms each stream, with no TLS.
async fn wisp_server() -> wisp_stand::Stand {
    let speaks = wisp_stand::Speaks::V2 {
        extensions: vec![(ext::CONFIRM, Vec::new())],
        refuse: None,
    };
    wisp_stand::Stand::start(speaks, WISP_BUFFER)
        .await
        .expect("the Wisp stand-in")
}

/// A stream through `link` to `target`: the bytes of `text` go, and the
/// read of the answer gives what came, or the error of the read.
async fn exchange(link: &Link, target: Target, text: &[u8]) -> Result<Vec<u8>, String> {
    let way = link.way.clone().expect("the link has a way");
    let deadline = tokio::time::Instant::now() + WAIT;
    let mut io = way
        .dial
        .dial(&target, deadline)
        .await
        .map_err(|e| e.to_string())?
        .io;
    io.write_all(text).await.map_err(|e| e.to_string())?;
    let mut back = vec![0u8; text.len()];
    match tokio::time::timeout(WAIT, io.read_exact(&mut back)).await {
        Ok(Ok(_)) => Ok(back),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("no answer in time".into()),
    }
}

#[test]
fn network_spec_the_roads_of_a_server_have_a_scheme_and_a_label() {
    for (spec, scheme, label, tls) in [
        (
            "vless://v.example:443?type=ws&security=tls&path=%2Fws",
            "vless",
            "vless://v.example:443/ws",
            true,
        ),
        (
            "VLESS://[2001:db8::1]:8080?type=xhttp&mode=stream-one#home",
            "vless",
            "vless://[2001:db8::1]:8080/",
            false,
        ),
        (
            "ss://ss.example:8388",
            "shadowsocks",
            "ss://ss.example:8388",
            false,
        ),
        (
            "SS://192.0.2.7:443/",
            "shadowsocks",
            "ss://192.0.2.7:443",
            false,
        ),
        (
            "wisp:wss://w.example/wisp/",
            "wisp",
            "wisp:wss://w.example/wisp/",
            true,
        ),
        (
            "wisp:ws://127.0.0.1:6001/",
            "wisp",
            "wisp:ws://127.0.0.1:6001/",
            false,
        ),
        (
            "wisp:w.example:8443/w/",
            "wisp",
            "wisp:wss://w.example:8443/w/",
            true,
        ),
        (
            "wisp+wss://w.example/?k=v",
            "wisp",
            "wisp:wss://w.example/",
            true,
        ),
    ] {
        let network = parse(spec).unwrap_or_else(|e| panic!("{spec}: {e}"));
        assert_eq!(network.scheme(), scheme, "{spec}");
        assert_eq!(network.label(), label, "{spec}");
        assert_eq!(network.row().scheme, scheme, "{spec}");
        assert_eq!(network.road(), Some(scheme), "{spec}");
        let checks = network.checks();
        assert_eq!(
            (checks[0].name.as_str(), checks[0].tls),
            (scheme, tls),
            "{spec}"
        );
    }
    // The SOCKS5 hop of a host named wisp, as it was.
    assert_eq!(parse("wisp:1080").unwrap().scheme(), "proxy");
}

/// One rule for each bad spec of a road: a usage line that shows no ID, no
/// key and no query.
#[test]
fn network_spec_a_bad_server_spec_is_a_usage_line_with_no_secret() {
    let uri =
        base64::engine::general_purpose::STANDARD.encode("aes-256-gcm:hunter2@h.example:8388");
    for spec in [
        "vless://hunter2@v.example:443?type=ws",
        "vless://v.example:443?type=tcp&security=tls",
        "vless://v.example:443?type=ws&security=reality",
        "vless://v.example?type=ws",
        "vless://",
        "ss://hunter2@ss.example:8388",
        &format!("ss://{uri}"),
        "ss://ss.example",
        "ss://ss.example:0",
        "ss://ss.example:8388/?plugin=hunter2",
        "ss://bad host:8388",
        "wisp:",
        // Built from its parts: a scanner of secrets takes a whole URL with
        // a password for a credential.
        &["wisp:wss://u:", "hunter2@w.example/"].concat(),
        "wisp:https://w.example/hunter2",
        "wisp:wss://w.example:99999/",
    ] {
        let err = parse(spec).expect_err(spec);
        assert_eq!(err.class, Class::Usage, "{spec}: {err}");
        assert!(!err.text().contains('\n'), "{spec}: {err}");
        assert!(!err.text().contains("hunter2"), "{spec}: {err}");
    }
}

/// One rule for each fault of a secret: a usage line that names the
/// variable and shows no value. Each fault comes before any connection.
#[tokio::test]
async fn a_server_road_secret_fault_names_the_variable_and_hides_the_value() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing").to_str().unwrap().to_string();
    let open_file = dir.path().join("open-key");
    std::fs::write(&open_file, "aes-256-gcm:hunter2\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::Permissions::from_mode(0o644);
        std::fs::set_permissions(&open_file, mode).unwrap();
    }
    let open_file = open_file.to_str().unwrap().to_string();
    let vless = "vless://v.example:443?type=ws&security=tls";
    let ss = "ss://ss.example:8388";
    let wisp = "wisp:wss://w.example/wisp/";
    let other = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("aes-256-gcm:hunter2");
    let other = format!("ss://{other}@other.example:8388");
    let cases = [
        (vless, vars(&[]), None, VLESS_ID_FILE),
        (
            vless,
            vars(&[(VLESS_ID, "x".repeat(31).as_str())]),
            None,
            VLESS_ID,
        ),
        (
            vless,
            vars(&[(VLESS_ID, "hunter2-0000-0000-0000-000000000000")]),
            None,
            VLESS_ID,
        ),
        (
            vless,
            vars(&[(VLESS_ID_FILE, &missing)]),
            None,
            VLESS_ID_FILE,
        ),
        (
            vless,
            vars(&[(VLESS_ID, "a"), (VLESS_ID_FILE, &missing)]),
            None,
            VLESS_ID,
        ),
        (
            vless,
            vars(&[("PODNET_VLESS_ID_FILE_OFFICE_4G", &missing)]),
            Some("office-4g"),
            "PODNET_VLESS_ID_FILE_OFFICE_4G",
        ),
        (ss, vars(&[]), None, SHADOWSOCKS_KEY_FILE),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, "hunter2")]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, "hunter2:aes-256-gcm")]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, "aes-256-cfb:hunter2")]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, "aes-256-gcm:")]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, "2022-blake3-aes-256-gcm:hunter2")]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, "aes-256-gcm:a\nhunter2")]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY, &other)]),
            None,
            SHADOWSOCKS_KEY,
        ),
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY_FILE, &missing)]),
            None,
            SHADOWSOCKS_KEY_FILE,
        ),
        // T-641: a key file that others can read.
        (
            ss,
            vars(&[(SHADOWSOCKS_KEY_FILE, &open_file)]),
            None,
            "chmod 600",
        ),
        (
            ss,
            vars(&[(
                SHADOWSOCKS_KEY,
                "transport:\n  $type: grpc\n  secret: hunter2\n",
            )]),
            None,
            SHADOWSOCKS_KEY,
        ),
        // T-642: the login of Wisp.
        (wisp, vars(&[(WISP_LOGIN, "hunter2")]), None, WISP_LOGIN),
        (wisp, vars(&[(WISP_LOGIN, "ann:")]), None, WISP_LOGIN),
        (
            wisp,
            vars(&[(WISP_LOGIN, "ann:hunter2\nmore")]),
            None,
            WISP_LOGIN,
        ),
        (
            wisp,
            vars(&[(WISP_LOGIN_FILE, &missing)]),
            None,
            WISP_LOGIN_FILE,
        ),
        (
            "wisp:ws://w.example/wisp/",
            vars(&[(WISP_LOGIN, "ann:hunter2")]),
            None,
            "wss://",
        ),
        (
            wisp,
            vars(&[("PODNET_WISP_LOGIN_OFFICE_4G", "hunter2")]),
            Some("office-4g"),
            "PODNET_WISP_LOGIN_OFFICE_4G",
        ),
    ];
    for (spec, vars, name, named) in cases {
        let err = match up_road(spec, &vars, name).await {
            Ok(_) => panic!("{spec} {vars:?}: it came up"),
            Err(e) => e,
        };
        assert_eq!(err.class, Class::Usage, "{spec} {vars:?}: {err}");
        assert!(err.text().contains(named), "{spec} {vars:?}: {err}");
        assert!(!err.text().contains("hunter2"), "{spec} {vars:?}: {err}");
        assert!(!err.text().contains('\n'), "{spec} {vars:?}: {err}");
    }
}

/// The ID from a file and from a variable carries the bytes over a
/// WebSocket with TLS. A wrong ID ends the stream before VLESS's answer, and
/// the read says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vless_dialer_through_a_stand_in_server() {
    pod_testkit::need_loopback!();
    let server = vless_stand::ws_server(stand::server_config())
        .await
        .expect("the VLESS stand-in");
    let echo = echo().await;
    let at = format!("127.0.0.1:{}", server.port);
    let spec = vless_spec(&at);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("id");
    std::fs::write(&file, format!("{}\n", vless_stand::ID)).unwrap();
    let file = file.to_str().unwrap();
    for (given, form) in [
        (vars(&[(VLESS_ID_FILE, file)]), "file"),
        (vars(&[(VLESS_ID, vless_stand::ID)]), "variable"),
    ] {
        let link = up_road(&spec, &given, None)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(link.status["id"], form, "{}", link.status);
        assert_eq!(link.status["transport"], "a WebSocket", "{}", link.status);
        assert_eq!(
            link.way.as_ref().unwrap().label(),
            format!("vless://{at}/ws")
        );
        assert!(!link.status.to_string().contains(vless_stand::ID));
        round_trip(&link, echo.port, b"through VLESS")
            .await
            .unwrap();
    }
    assert_eq!(server.seen.targets.lock().unwrap().len(), 2);
    let link = up_road(&spec, &vars(&[(VLESS_ID, "another-id")]), None)
        .await
        .unwrap();
    let err = exchange(&link, Target::new("127.0.0.1", echo.port), b"x")
        .await
        .expect_err("a wrong ID");
    assert!(err.contains("refused the ID"), "{err}");
    // The stand-in dials the target of the right ID alone.
    assert_eq!(server.seen.targets.lock().unwrap().len(), 2);
}

/// `METHOD:PASSWORD` from a file and from a variable, and the `ss://` URI
/// of the server, carry the bytes. A wrong password gets no answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shadowsocks_dialer_through_a_stand_in_server() {
    pod_testkit::need_loopback!();
    let (server, echo) = (stand::shadowsocks().await, echo().await);
    let spec = format!("ss://{}", server.addr);
    let key = format!("{}:{}", stand::SS_METHOD, stand::SS_PASSWORD);
    let userinfo = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&key);
    let uri = format!("ss://{userinfo}@{}#home", server.addr);
    let (host, port) = (server.addr.ip(), server.addr.port());
    // T-641: the access keys of Outline, as `shadowsocks::access_key` reads
    // them: SIP008's JSON, Outline's YAML, and a salt prefix.
    let json = format!(
        r#"{{"server":"{host}","server_port":{port},"password":"{}","method":"{}"}}"#,
        stand::SS_PASSWORD,
        stand::SS_METHOD
    );
    let yaml = format!(
        "transport:\n  $type: tcpudp\n  tcp:\n    $type: shadowsocks\n    endpoint: {host}:{port}\n    cipher: {}\n    secret: {}\n    prefix: \"POST \"\n",
        stand::SS_METHOD,
        stand::SS_PASSWORD
    );
    let dir = tempfile::tempdir().unwrap();
    let file = private_file(&dir, "key", &format!("{key}\n"));
    let yaml_file = private_file(&dir, "outline.yaml", &yaml);
    for (given, form, prefix) in [
        (vars(&[(SHADOWSOCKS_KEY_FILE, &file)]), "file", false),
        (vars(&[(SHADOWSOCKS_KEY, &key)]), "variable", false),
        (vars(&[(SHADOWSOCKS_KEY, &uri)]), "variable", false),
        (vars(&[(SHADOWSOCKS_KEY, &json)]), "variable", false),
        (vars(&[(SHADOWSOCKS_KEY_FILE, &yaml_file)]), "file", true),
    ] {
        let link = up_road(&spec, &given, None)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(link.status["key"], form, "{}", link.status);
        assert_eq!(link.status["prefix"], prefix, "{}", link.status);
        assert_eq!(link.status["websocket"], false, "{}", link.status);
        assert_eq!(link.status["method"], stand::SS_METHOD, "{}", link.status);
        assert_eq!(link.way.as_ref().unwrap().label(), spec);
        assert!(!link.status.to_string().contains(stand::SS_PASSWORD));
        round_trip(&link, echo.port, b"through Shadowsocks")
            .await
            .unwrap();
    }
    assert_eq!(server.seen.lock().unwrap().targets.len(), 5);
    let wrong = vars(&[(SHADOWSOCKS_KEY, "aes-256-gcm:hunter2")]);
    let link = up_road(&spec, &wrong, None).await.unwrap();
    let err = exchange(&link, Target::new("127.0.0.1", echo.port), b"x")
        .await
        .expect_err("a wrong password");
    assert!(!err.contains("hunter2"), "{err}");
    assert_eq!(server.seen.lock().unwrap().refused, 1);
}

/// A file of `text` in `dir` that others cannot read (mode 0600), as a key
/// file must be: its path.
fn private_file(dir: &tempfile::TempDir, name: &str, text: &str) -> String {
    use std::os::unix::fs::PermissionsExt as _;
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    path.to_str().unwrap().to_string()
}

/// T-641: an Outline key whose TCP part is a WebSocket at a `wss://` URL
/// names the server of its URL. `up` proves the TLS of that server (a TLS
/// stand-in with the CA of the test), and the status says `websocket` and
/// holds no path of the URL, which is often the secret of the server.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shadowsocks_key_of_a_websocket_proves_the_tls_of_its_server() {
    pod_testkit::need_loopback!();
    let tls = super::super::via_tests::wstunnel().await;
    let at = format!("127.0.0.1:{}", tls.port);
    let yaml = format!(
        "transport:\n  $type: shadowsocks\n  endpoint:\n    $type: websocket\n    url: wss://{at}/path-secret/tcp\n  cipher: {}\n  secret: {}\n",
        stand::SS_METHOD,
        stand::SS_PASSWORD
    );
    let link = up_road(
        &format!("ss://{at}"),
        &vars(&[(SHADOWSOCKS_KEY, &yaml)]),
        None,
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(link.status["websocket"], true, "{}", link.status);
    let text = link.status.to_string();
    assert!(
        !text.contains("path-secret") && !text.contains(stand::SS_PASSWORD),
        "{text}"
    );
    // The key of another server than the spec's is a usage line.
    let other = format!("ss://127.0.0.1:{}", tls.port.wrapping_add(1).max(1));
    let err = up_road(&other, &vars(&[(SHADOWSOCKS_KEY, &yaml)]), None)
        .await
        .expect_err("another server");
    assert_eq!(err.class, Class::Usage, "{err}");
    assert!(err.text().contains("another server"), "{err}");
}

/// Two streams of one connection carry the bytes; a target that the server
/// cannot reach is a failure with the reason of the server; a connection
/// that the server closed is opened again by the next dial.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wisp_dialer_through_a_stand_in_server() {
    pod_testkit::need_loopback!();
    let (server, echo) = (wisp_server().await, echo().await);
    let spec = format!("wisp:ws://127.0.0.1:{}{WISP_PATH}", server.port);
    let link = up_road(&spec, &vars(&[]), None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(link.status["version"], "2.1", "{}", link.status);
    assert_eq!(link.status["confirms"], true, "{}", link.status);
    assert_eq!(link.way.as_ref().unwrap().label(), spec);
    round_trip(&link, echo.port, b"first through Wisp")
        .await
        .unwrap();
    round_trip(&link, echo.port, b"second through Wisp")
        .await
        .unwrap();
    let upgrades = || server.seen.lock().unwrap().headers.len();
    assert_eq!(upgrades(), 1, "one WebSocket");
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let err = exchange(&link, Target::new("127.0.0.1", closed.port()), b"x")
        .await
        .expect_err("a refused target");
    assert!(err.contains("0x44"), "{err}");
    server.end_all().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    round_trip(&link, echo.port, b"after the close")
        .await
        .unwrap();
    assert_eq!(upgrades(), 2, "a new WebSocket");
    let to_echo = |c: &&(u32, String, u16)| c.2 == echo.port;
    let connects = server.seen.lock().unwrap().connects.clone();
    assert_eq!(connects.iter().filter(to_echo).count(), 3, "{connects:?}");
}

/// T-642: a server of Wisp version 2 that asks for a password takes the
/// login from the file and from the variable, and the streams carry the
/// bytes. No login and a wrong password fail at `up` with a line that names
/// the server and the refusal, and no password.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wisp_dialer_sends_the_login_to_a_server_that_asks_for_it() {
    pod_testkit::need_loopback!();
    let speaks = wisp_stand::Speaks::Password {
        user: "ann".into(),
        password: "wisp-secret-for-tests".into(),
        required: true,
    };
    let server = wisp_stand::Stand::start(speaks, WISP_BUFFER)
        .await
        .expect("the Wisp stand-in");
    let echo = echo().await;
    let spec = format!("wisp:ws://127.0.0.1:{}{WISP_PATH}", server.port);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("login");
    std::fs::write(&file, "ann:wisp-secret-for-tests\n").unwrap();
    let file = file.to_str().unwrap();
    let right = "ann:wisp-secret-for-tests";
    // The variables, and the form of the login, or the words and the class
    // of the failure at up: the client refuses a server that requires a
    // login when it has none, and the server refuses a wrong password.
    let cases = [
        (vars(&[(WISP_LOGIN_FILE, file)]), Ok("file")),
        (vars(&[(WISP_LOGIN, right)]), Ok("variable")),
        (vars(&[]), Err(("requires a user name", Class::Protocol))),
        (
            vars(&[(WISP_LOGIN, "ann:hunter2")]),
            Err(("0xc0", Class::Refused)),
        ),
    ];
    for (given, want) in cases {
        match (up_road(&spec, &given, None).await, want) {
            (Ok(link), Ok(form)) => {
                assert_eq!(link.status["login"], form, "{}", link.status);
                assert!(!link.status.to_string().contains("wisp-secret"));
                round_trip(&link, echo.port, b"through Wisp with a login")
                    .await
                    .unwrap();
            }
            (Err(e), Err((words, class))) => {
                let text = e.text();
                assert!(
                    text.starts_with(&format!("{spec}: the Wisp server")) && text.contains(words),
                    "{text}"
                );
                assert!(!text.contains("hunter2"), "{text}");
                assert_eq!(e.class, class, "{text}");
            }
            (got, want) => panic!("{given:?}: {:?}, want {want:?}", got.map(|l| l.status)),
        }
    }
    let logins = server.seen.lock().unwrap().logins.clone();
    let ann = Some("ann".to_string());
    assert_eq!(logins, vec![ann.clone(), ann.clone(), ann]);
}

/// A server that does not answer fails at `up`, and the line starts with
/// the spec and names the hop.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_road_with_no_server_fails_at_up_and_names_the_hop() {
    pod_testkit::need_loopback!();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    for (spec, given, hop) in [
        (
            vless_spec(&format!("127.0.0.1:{port}")),
            vars(&[(VLESS_ID, vless_stand::ID)]),
            "the VLESS server",
        ),
        (
            format!("ss://127.0.0.1:{port}"),
            vars(&[(SHADOWSOCKS_KEY, "aes-256-gcm:pw")]),
            "the Shadowsocks server",
        ),
        (
            format!("wisp:wss://127.0.0.1:{port}/"),
            vars(&[]),
            "the Wisp server",
        ),
    ] {
        let err = up_road(&spec, &given, None).await.expect_err("no server");
        let label = parse(&spec).unwrap().label();
        assert!(err.text().starts_with(&format!("{label}: {hop}")), "{err}");
    }
}
