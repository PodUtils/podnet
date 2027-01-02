//! `podnet forward --network https://...`, `--network wstunnel:...` (T-126),
//! `--network vless://...`, `--network ss://...` and `--network wisp:...`
//! (T-127): a TCP stream goes through a forward proxy over TLS, a wstunnel
//! server, a VLESS server, a Shadowsocks server or a Wisp server. The
//! servers are the stand-ins of `pod-egress` (feature `standin`, T-639) and
//! the Shadowsocks server of `src/networks/egress_stand.rs` on the loopback,
//! with a CA that `--ca-file` gives: no public server and no account. The
//! secrets come from the environment, never from `argv`.

mod test_host;

#[path = "../src/networks/turn_mock.rs"]
mod turn_mock;

#[path = "../src/networks/egress_stand.rs"]
mod egress_stand;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use egress_stand as stand;
use pod_egress::standin::wstunnel as wst_stand;
use pod_egress::standin::{self, via as proxy_stand, vless as vless_stand, wisp as wisp_stand};

/// The user of the proxy stand-in.
const USER: &str = "proxy-user";
/// The password of the proxy stand-in (a made-up value).
const PASSWORD: &str = "proxy-secret-for-tests";
/// The path prefix of the wstunnel stand-in (a made-up value).
const PREFIX: &str = "prefix-secret-for-tests";
/// The path of the WebSocket of the Wisp stand-in.
const WISP_PATH: &str = "/wisp/";

/// A forward proxy over TLS: CONNECT on HTTP/1.1 with Basic of
/// [`USER`]:[`PASSWORD`].
async fn https_proxy() -> proxy_stand::Stand {
    let plan = proxy_stand::Plan {
        alpn: vec![b"http/1.1".to_vec()],
        mode: proxy_stand::Mode::Carry,
        credentials: Some((USER.into(), PASSWORD.into())),
        mitm: None,
        names: Default::default(),
    };
    proxy_stand::start(stand::server_config(), plan)
        .await
        .unwrap()
}

/// A wstunnel server over TLS that takes the prefix [`PREFIX`] alone.
async fn wstunnel() -> wst_stand::Stand {
    let wst = wst_stand::Wst {
        restrict: Some(PREFIX.into()),
        ..wst_stand::Wst::v11()
    };
    wst_stand::start(wst, Some(stand::server_config()))
        .await
        .unwrap()
}

/// A Wisp server of version 2.1 that confirms each stream, with no TLS.
async fn wisp() -> wisp_stand::Stand {
    let confirm = pod_egress::wisp::packet::ext::CONFIRM;
    let speaks = wisp_stand::Speaks::V2 {
        extensions: vec![(confirm, Vec::new())],
        refuse: None,
    };
    wisp_stand::Stand::start(speaks, 64).await.unwrap()
}

/// The variables of the roads and of the proxy of the host are removed
/// first, so that the host's own do not reach the command.
fn podnet(sub: &[&str], args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_podnet"));
    cmd.args(sub).args(args);
    for name in [
        "PODNET_HTTPS_PROXY_AUTH",
        "PODNET_HTTPS_PROXY_AUTH_FILE",
        "PODNET_HTTPS_PROXY_VERSION",
        "PODNET_WSTUNNEL_SECRET",
        "PODNET_WSTUNNEL_SECRET_FILE",
        "PODNET_VLESS_ID",
        "PODNET_VLESS_ID_FILE",
        "PODNET_SHADOWSOCKS_KEY",
        "PODNET_SHADOWSOCKS_KEY_FILE",
        "PODNET_PROXY",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "NO_PROXY",
        "no_proxy",
        "SSL_CERT_FILE",
        "RUST_LOG",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A port where no program listens, as long as the socket lives: no other test can get it.
fn closed_port() -> (tokio::net::TcpSocket, u16) {
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = held.local_addr().unwrap().port();
    (held, port)
}

fn free_tcp_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The CA of the stands and a file of `secret`, in `dir`.
fn files(dir: &tempfile::TempDir, secret: &str) -> (String, String) {
    let ca = dir.path().join("ca.pem");
    std::fs::write(&ca, stand::ca_pem()).unwrap();
    let file = dir.path().join("secret");
    test_host::write_private(&file, format!("{secret}\n")).unwrap();
    // A key file of Shadowsocks must be private (T-641).
    let private = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    std::fs::set_permissions(&file, private).unwrap();
    let path = |p: std::path::PathBuf| p.to_str().unwrap().to_string();
    (path(ca), path(file))
}

/// A TCP forward through each road: the bytes come back from the echo
/// target, and no secret is in the output.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tcp_forward_goes_through_each_road_of_pod_egress() {
    test_host::need_loopback!();
    let echo = standin::echo().await.unwrap();
    let echo_at = format!("127.0.0.1:{}", echo.port);
    let (proxy, wst) = (https_proxy().await, wstunnel().await);
    let vless = vless_stand::ws_server(stand::server_config())
        .await
        .unwrap();
    let (ss, wisp) = (stand::shadowsocks().await, wisp().await);
    let line = format!("{USER}:{PASSWORD}");
    let key = format!("{}:{}", stand::SS_METHOD, stand::SS_PASSWORD);
    let roads = [
        (
            format!("https://127.0.0.1:{}", proxy.port),
            "PODNET_HTTPS_PROXY_AUTH_FILE",
            line.as_str(),
        ),
        (
            format!("wstunnel:wss://127.0.0.1:{}", wst.port),
            "PODNET_WSTUNNEL_SECRET_FILE",
            PREFIX,
        ),
        (
            format!(
                "vless://127.0.0.1:{}?type=ws&security=tls&path=%2Fws",
                vless.port
            ),
            "PODNET_VLESS_ID_FILE",
            vless_stand::ID,
        ),
        (
            format!("ss://{}", ss.addr),
            "PODNET_SHADOWSOCKS_KEY_FILE",
            key.as_str(),
        ),
        // A Wisp server takes no secret: the file is not read.
        (
            format!("wisp:ws://127.0.0.1:{}{WISP_PATH}", wisp.port),
            "PODNET_UNUSED_FILE",
            "no-secret-of-wisp",
        ),
    ];
    for (network, variable, secret) in roads {
        let dir = tempfile::tempdir().unwrap();
        let (ca, file) = files(&dir, secret);
        let port = free_tcp_port();
        let listen = format!("127.0.0.1:{port}={echo_at}");
        let args = [
            "-L",
            &listen,
            "--network",
            &network,
            "--ca-file",
            &ca,
            "--run-for",
            "60",
        ];
        let mut cmd = podnet(&["forward"], &args);
        cmd.env(variable, &file)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = Proc(cmd.spawn().unwrap());
        let mut stdout = BufReader::new(child.0.stdout.take().unwrap());
        let mut first = String::new();
        stdout.read_line(&mut first).unwrap();
        assert!(first.starts_with("podnet: forward"), "{network}: {first:?}");
        let label = match network.split_once('?') {
            Some((at, _)) => format!("{at}/ws"),
            None => network.clone(),
        };
        assert!(first.contains(&format!("via {label}")), "{first:?}");
        for text in ["first", "second"] {
            echo_through(port, text);
        }
        let _ = child.0.kill();
        let mut output = first;
        stdout.read_to_string(&mut output).unwrap();
        let mut err = String::new();
        child
            .0
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        output.push_str(&err);
        assert!(
            !output.contains(secret),
            "a secret is in the output: {output}"
        );
    }
    for (count, road) in [
        (proxy.seen.connects().len(), "https"),
        (wst.seen.lock().unwrap().targets.len(), "wstunnel"),
        (vless.seen.targets.lock().unwrap().len(), "vless"),
        (ss.seen.lock().unwrap().targets.len(), "ss"),
        (wisp.seen.lock().unwrap().connects.len(), "wisp"),
    ] {
        assert_eq!(count, 2, "{road}");
    }
}

/// One connection to the listener of a forward at `port`: the banner of the
/// echo, then `text` back.
fn echo_through(port: u16, text: &str) {
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    client.write_all(text.as_bytes()).unwrap();
    let mut back = vec![0u8; standin::BANNER.len() + text.len()];
    client
        .read_exact(&mut back)
        .expect("an echo through the road");
    assert_eq!(&back[..standin::BANNER.len()], standin::BANNER);
    assert_eq!(&back[standin::BANNER.len()..], text.as_bytes());
}

/// A case of the proxy of the process: the flag or the variable, its value,
/// whether `--ca-file` gives the CA of the proxy, and the words of the
/// failure (none: the stream carries the bytes).
type ProxyCase<'a> = (&'a str, &'a str, bool, Option<&'a str>);

/// T-614: the proxy of the process takes `https://` (`--proxy`,
/// `HTTPS_PROXY`): TLS to the proxy with the roots of `--ca-file`, then
/// CONNECT with Basic inside the TLS. A proxy whose CA the roots do not hold,
/// and wrong credentials, end the stream with a line that names the proxy;
/// no password is in the output.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_proxy_of_the_process_takes_an_https_proxy() {
    test_host::need_loopback!();
    let echo = standin::echo().await.unwrap();
    let proxy = https_proxy().await;
    let dir = tempfile::tempdir().unwrap();
    let (ca, _) = files(&dir, "unused");
    let at = format!("127.0.0.1:{}", proxy.port);
    let right = format!("https://{USER}:{PASSWORD}@{at}");
    let wrong = format!("https://{USER}:hunter2@{at}");
    let cases: [ProxyCase<'_>; 4] = [
        ("--proxy", &right, true, None),
        ("HTTPS_PROXY", &right, true, None),
        ("--proxy", &right, false, Some("TLS")),
        ("--proxy", &wrong, true, Some("407")),
    ];
    for (given, value, with_ca, fails) in cases {
        let port = free_tcp_port();
        let listen = format!("127.0.0.1:{port}=127.0.0.1:{}", echo.port);
        let mut args = vec!["-L", &listen, "--run-for", "60"];
        if with_ca {
            args.extend(["--ca-file", &ca]);
        }
        let mut cmd = podnet(&["forward"], &args);
        match given {
            "--proxy" => cmd.env("PODNET_PROXY", value),
            variable => cmd.env(variable, value),
        };
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = Proc(cmd.spawn().unwrap());
        let mut stdout = BufReader::new(child.0.stdout.take().unwrap());
        let mut first = String::new();
        stdout.read_line(&mut first).unwrap();
        assert!(first.starts_with("podnet: forward"), "{given}: {first:?}");
        match fails {
            None => echo_through(port, "through the proxy of the process"),
            Some(_) => {
                let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(15)))
                    .unwrap();
                let _ = client.write_all(b"x");
                let mut back = Vec::new();
                let _ = client.read_to_end(&mut back);
                assert!(!back.starts_with(standin::BANNER), "{given}: an echo");
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let _ = child.0.kill();
        let mut output = first;
        stdout.read_to_string(&mut output).unwrap();
        let mut err = String::new();
        let mut stderr = child.0.stderr.take().unwrap();
        stderr.read_to_string(&mut err).unwrap();
        output.push_str(&err);
        if let Some(words) = fails {
            assert!(
                err.contains(words) && err.contains(&format!("https://{at}")),
                "{given} {words}: {err}"
            );
        }
        assert!(
            !output.contains(PASSWORD) && !output.contains("hunter2"),
            "{given}: a password is in the output: {output}"
        );
    }
    let basic = proxy_stand::Plan {
        credentials: Some((USER.into(), PASSWORD.into())),
        ..proxy_stand::Plan::new()
    }
    .basic();
    let carried = proxy
        .seen
        .connects()
        .iter()
        .filter(|c| c.authorization == basic)
        .count();
    assert_eq!(carried, 2, "the two streams with the right credentials");
}

/// A case of a fault: the spec, the variables, and the text that the line
/// must name.
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

/// One rule for each bad spec and missing secret of a road at the command:
/// exit 64, a line that names the variable or the form, and no secret.
#[test]
fn a_bad_road_spec_or_secret_is_a_usage_error_with_no_secret() {
    let cases: [Case; 10] = [
        ("https://user:hunter2@127.0.0.1:9", &[], "password"),
        (
            "https://user@127.0.0.1:9",
            &[],
            "PODNET_HTTPS_PROXY_AUTH_FILE",
        ),
        (
            "https://127.0.0.1:9",
            &[("PODNET_HTTPS_PROXY_AUTH", "hunter2")],
            "PODNET_HTTPS_PROXY_AUTH",
        ),
        ("wstunnel:wss://127.0.0.1:9/hunter2", &[], "path prefix"),
        (
            "wstunnel:ws://192.0.2.1:9",
            &[("PODNET_WSTUNNEL_SECRET", "hunter2")],
            "wss://",
        ),
        (
            "vless://hunter2@127.0.0.1:9?type=ws",
            &[],
            "PODNET_VLESS_ID_FILE",
        ),
        ("vless://127.0.0.1:9?type=ws", &[], "PODNET_VLESS_ID_FILE"),
        (
            "ss://127.0.0.1:9",
            &[("PODNET_SHADOWSOCKS_KEY", "hunter2")],
            "PODNET_SHADOWSOCKS_KEY",
        ),
        (
            "ss://hunter2@127.0.0.1:9",
            &[],
            "PODNET_SHADOWSOCKS_KEY_FILE",
        ),
        ("wisp:wss://u:hunter2@127.0.0.1:9/", &[], "no user"),
    ];
    for (network, vars, named) in cases {
        let mut cmd = podnet(
            &["forward"],
            &["-L", "127.0.0.1:5399=127.0.0.1:22", "--network", network],
        );
        cmd.envs(vars.iter().copied());
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(64), "{network}: {out:?}");
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(all.contains(named), "{network}: {all}");
        assert!(!all.contains("hunter2"), "{network}: {all}");
    }
    // T-676: --egress https:// is the proxy of the process when no setting
    // of the network https:// is lost; else one line names both forms.
    for (network, variable) in [
        ("https://user@127.0.0.1:9", None),
        ("https://127.0.0.1:9", Some("PODNET_HTTPS_PROXY_AUTH")),
        ("https://127.0.0.1:9", Some("PODNET_HTTPS_PROXY_VERSION")),
    ] {
        let mut cmd = podnet(&["--egress", network, "doctor"], &[]);
        if let Some(name) = variable {
            cmd.env(name, "user:hunter2");
        }
        let out = cmd.output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(64),
            "{network} {variable:?}: {out:?}"
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("--proxy https://USER:PASSWORD@HOST") && err.contains("--network"),
            "{err}"
        );
        assert!(!err.contains("hunter2"), "{err}");
    }
    // --egress names the other networks of the registry.
    for network in [
        "wstunnel:wss://127.0.0.1:9",
        "vless://127.0.0.1:9?type=ws",
        "ss://127.0.0.1:9",
        "wisp:wss://127.0.0.1:9/",
    ] {
        let out = podnet(&["--egress", network, "doctor"], &[])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(64), "{network}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("podnet forward") && err.contains("--network"),
            "{err}"
        );
    }
}

/// The row of `network` in `net doctor --json --network`.
fn doctor_row(network: &str, ca: &str, variable: &str, file: &str) -> serde_json::Value {
    let out = podnet(
        &["net", "doctor"],
        &["--json", "--network", network, "--ca-file", ca],
    )
    .env(variable, file)
    .output()
    .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let doc: serde_json::Value = serde_json::from_str(&text).expect("one JSON document");
    let name = format!("network {network}");
    doc["probes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["probe"] == name.as_str())
        .cloned()
        .unwrap_or_else(|| panic!("no row of the network: {text}"))
}

/// `net doctor --network` (T-126): the row of a road is `ok` when its server
/// takes TLS with the CA of `--ca-file`, and `fail` with the hop when no
/// server answers. No secret reaches the document.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn net_doctor_has_a_row_for_each_road_that_names_the_hop() {
    test_host::need_loopback!();
    let (proxy, wst) = (https_proxy().await, wstunnel().await);
    let dir = tempfile::tempdir().unwrap();
    let line = format!("{USER}:{PASSWORD}");
    let (ca, auth) = files(&dir, &line);
    let dir2 = tempfile::tempdir().unwrap();
    let (_, prefix) = files(&dir2, PREFIX);
    let closed = free_tcp_port();
    let rows = [
        (
            format!("https://127.0.0.1:{}", proxy.port),
            "PODNET_HTTPS_PROXY_AUTH_FILE",
            auth.clone(),
            "ok",
            "",
        ),
        (
            format!("wstunnel:wss://127.0.0.1:{}", wst.port),
            "PODNET_WSTUNNEL_SECRET_FILE",
            prefix.clone(),
            "ok",
            "",
        ),
        (
            format!("https://127.0.0.1:{closed}"),
            "PODNET_HTTPS_PROXY_AUTH_FILE",
            auth,
            "fail",
            "the proxy",
        ),
        (
            format!("wstunnel:wss://127.0.0.1:{closed}"),
            "PODNET_WSTUNNEL_SECRET_FILE",
            prefix,
            "fail",
            "the wstunnel server",
        ),
    ];
    for (network, variable, file, status, hop) in rows {
        let ca = ca.clone();
        let n = network.clone();
        let row = tokio::task::spawn_blocking(move || doctor_row(&n, &ca, variable, &file))
            .await
            .unwrap();
        assert_eq!(row["status"], status, "{network}: {row}");
        assert!(
            row["detail"].as_str().unwrap_or_default().contains(hop),
            "{row}"
        );
        let text = row.to_string();
        assert!(!text.contains(PASSWORD) && !text.contains(PREFIX), "{text}");
    }
}

/// `net doctor --network` (T-127): the row of a VLESS, a Shadowsocks and a
/// Wisp server is `ok` when its server takes the connection (and the opening
/// of Wisp), and `fail` with the hop when no server answers. No secret
/// reaches the document.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn net_doctor_has_a_row_for_each_server_road_that_names_the_hop() {
    test_host::need_loopback!();
    let vless = vless_stand::ws_server(stand::server_config())
        .await
        .unwrap();
    let (ss, wisp) = (stand::shadowsocks().await, wisp().await);
    let key = format!("{}:{}", stand::SS_METHOD, stand::SS_PASSWORD);
    let (dir, dir2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ca, id) = files(&dir, vless_stand::ID);
    let (_, key_file) = files(&dir2, &key);
    let (_held, closed) = closed_port();
    let vless_at = |at: String| format!("vless://{at}?type=ws&security=tls&path=%2Fws");
    let (id_var, key_var) = ("PODNET_VLESS_ID_FILE", "PODNET_SHADOWSOCKS_KEY_FILE");
    let wisp_at = |at: String| format!("wisp:ws://{at}{WISP_PATH}");
    let rows = [
        (
            vless_at(format!("127.0.0.1:{}", vless.port)),
            id_var,
            &id,
            "ok",
            "",
        ),
        (format!("ss://{}", ss.addr), key_var, &key_file, "ok", ""),
        (
            wisp_at(format!("127.0.0.1:{}", wisp.port)),
            id_var,
            &id,
            "ok",
            "",
        ),
        (
            vless_at(format!("127.0.0.1:{closed}")),
            id_var,
            &id,
            "fail",
            "the VLESS server",
        ),
        (
            format!("ss://127.0.0.1:{closed}"),
            key_var,
            &key_file,
            "fail",
            "the Shadowsocks server",
        ),
        (
            wisp_at(format!("127.0.0.1:{closed}")),
            id_var,
            &id,
            "fail",
            "the Wisp server",
        ),
    ];
    for (network, variable, file, status, hop) in rows {
        let (ca, file, n) = (ca.clone(), file.clone(), network.clone());
        let row = tokio::task::spawn_blocking(move || doctor_row(&n, &ca, variable, &file))
            .await
            .unwrap();
        assert_eq!(row["status"], status, "{network}: {row}");
        assert!(
            row["detail"].as_str().unwrap_or_default().contains(hop),
            "{row}"
        );
        let text = row.to_string();
        assert!(
            !text.contains(vless_stand::ID) && !text.contains(stand::SS_PASSWORD),
            "{text}"
        );
    }
}
