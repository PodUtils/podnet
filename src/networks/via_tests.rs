//! `https://` and `wstunnel:` (T-126): the specs, the secrets, and a dial
//! through each road against the stand-ins of `pod-egress` (feature
//! `standin`, T-639) on the loopback, with the CA of `egress_stand.rs` as the
//! only root.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use pod_egress::standin::{self, via as proxy_stand, wstunnel as wst_stand};

use super::egress_stand as stand;
use super::turn_mock;
use super::*;
use crate::dialers::Direct;

const WAIT: Duration = Duration::from_secs(20);
/// The user of the proxy stand-in.
pub(super) const USER: &str = "proxy-user";
/// The password of the proxy stand-in (a made-up value).
pub(super) const PASSWORD: &str = "proxy-secret-for-tests";
/// The path prefix of the wstunnel stand-in (a made-up value).
pub(super) const PREFIX: &str = "prefix-secret-for-tests";

/// A forward proxy over TLS that takes CONNECT on HTTP/1.1 with Basic of
/// [`USER`]:[`PASSWORD`], and answers 407 to other credentials.
pub(super) async fn https_proxy() -> proxy_stand::Stand {
    let plan = proxy_stand::Plan {
        alpn: vec![b"http/1.1".to_vec()],
        mode: proxy_stand::Mode::Carry,
        credentials: Some((USER.into(), PASSWORD.into())),
        mitm: None,
        names: Default::default(),
    };
    proxy_stand::start(stand::server_config(), plan)
        .await
        .expect("the proxy stand-in")
}

/// The CONNECTs of `proxy` with the credentials, and the count of the
/// others (each one got a 407).
pub(super) fn connects_of(proxy: &proxy_stand::Stand) -> (usize, usize) {
    let basic = proxy_stand::Plan {
        credentials: Some((USER.into(), PASSWORD.into())),
        ..proxy_stand::Plan::new()
    }
    .basic();
    let all = proxy.seen.connects();
    let right = all.iter().filter(|c| c.authorization == basic).count();
    (right, all.len() - right)
}

/// A wstunnel server over TLS that takes the path prefix [`PREFIX`] alone.
pub(super) async fn wstunnel() -> wst_stand::Stand {
    let wst = wst_stand::Wst {
        restrict: Some(PREFIX.into()),
        ..wst_stand::Wst::v11()
    };
    wst_stand::start(wst, Some(stand::server_config()))
        .await
        .expect("the wstunnel stand-in")
}

/// An echo target: the banner of the stand-in, then each byte back.
pub(super) async fn echo() -> standin::Echo {
    standin::echo().await.expect("the echo stand-in")
}

/// A case of a secret fault: the spec, the variables, the name of the
/// router network, and the text that the line must name.
type Case<'a> = (&'a str, HashMap<String, String>, Option<&'a str>, &'a str);

/// The context and the trust of the stands: their CA alone, in a file of
/// this module (the file of `turn_mock::client_context` is written again by
/// each call, so a parallel read can see it half written).
pub(super) fn stand_tls() -> (Arc<pod_tls::Context>, pod_tls::Trust) {
    static MADE: std::sync::OnceLock<(Arc<pod_tls::Context>, pod_tls::Trust)> =
        std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let dir = std::env::temp_dir();
        let path = podnet_core::state::temp::random_path(&dir, "pn-road-ca-", ".pem");
        std::fs::write(&path, stand::ca_pem()).expect("the CA of the stand-ins");
        let mut settings = pod_tls::Settings::new(pod_tls::Words::new("road stand"));
        settings.ca_file = Some(pod_tls::CaFile::new("the CA of the road stands", path));
        let tls = Arc::new(pod_tls::Context::new(turn_mock::provider(), settings));
        let config = tls
            .client_config_with(&[], &[])
            .expect("the CA of the stand");
        let trust = pod_tls::Trust::caller(Arc::new(config)).expect("a trust with no ALPN");
        (tls, trust)
    })
    .clone()
}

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
        Kind::Via(spec) => {
            let settings = via::settings(&get, name)?;
            via::up_with(&spec, settings, Some(&below), tls, trust).await
        }
        Kind::Wstunnel(spec) => {
            let settings = wstunnel::settings(&get, name)?;
            wstunnel::up_with(&spec, settings, Some(&below), tls, trust).await
        }
        other => panic!("{spec}: not a road: {other:?}"),
    }
}

/// The network `https://` with the trust of the stands and no credentials, for
/// a router of a test.
pub(crate) struct Trusted(pub SpecNetwork);

impl Trusted {
    pub fn new(spec: &str) -> Trusted {
        Trusted(parse(spec).unwrap())
    }
}

impl crate::network::Network for Trusted {
    fn scheme(&self) -> &'static str {
        "https"
    }

    fn caps(&self) -> crate::network::Caps {
        self.0.caps()
    }

    fn up<'a>(
        &'a self,
        _: &'a crate::network::Ctx,
    ) -> crate::network::BoxFuture<'a, anyhow::Result<Link>> {
        Box::pin(async move { Ok(up_road(&self.0.spec, &HashMap::new(), None).await?) })
    }
}

/// The TLS of a server that [`Trusted`] takes.
pub(crate) fn acceptor() -> tokio_rustls::TlsAcceptor {
    stand::server_config().into()
}

pub(super) fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Send `text` through `link` to the echo target on the port `echo`, and
/// read the banner of the echo and `text` back.
pub(super) async fn round_trip(link: &Link, echo: u16, text: &[u8]) -> Result<(), Failure> {
    let way = link.way.clone().expect("the link has a way");
    let target = Target::new("127.0.0.1", echo);
    let mut io = way
        .dial
        .dial(&target, tokio::time::Instant::now() + WAIT)
        .await?
        .io;
    io.write_all(text).await.unwrap();
    let mut back = vec![0u8; standin::BANNER.len() + text.len()];
    tokio::time::timeout(WAIT, io.read_exact(&mut back))
        .await
        .expect("the echo in time")
        .unwrap();
    assert_eq!(&back[..standin::BANNER.len()], standin::BANNER);
    assert_eq!(&back[standin::BANNER.len()..], text);
    Ok(())
}

#[test]
fn network_spec_the_roads_of_pod_egress_have_a_scheme_and_a_label() {
    for (spec, scheme, label) in [
        (
            "https://proxy.example",
            "https",
            "https://proxy.example:443",
        ),
        (
            "https://user@proxy.example:8443",
            "https",
            "https://proxy.example:8443",
        ),
        (
            "HTTPS://proxy.example:3128/",
            "https",
            "https://proxy.example:3128",
        ),
        (
            "wstunnel:wss://ws.example",
            "wstunnel",
            "wstunnel:wss://ws.example",
        ),
        (
            "wstunnel:ws://127.0.0.1:8080",
            "wstunnel",
            "wstunnel:ws://127.0.0.1:8080",
        ),
        (
            "wstunnel:ws.example:8443",
            "wstunnel",
            "wstunnel:wss://ws.example:8443",
        ),
        (
            "wstunnel://ws.example",
            "wstunnel",
            "wstunnel:wss://ws.example",
        ),
        // The SOCKS5 hop of a host named wstunnel, as it was.
        ("wstunnel:1080", "proxy", "wstunnel:1080"),
    ] {
        let network = parse(spec).unwrap_or_else(|e| panic!("{spec}: {e}"));
        assert_eq!(network.scheme(), scheme, "{spec}");
        assert_eq!(network.label(), label, "{spec}");
        assert_eq!(network.row().scheme, scheme, "{spec}");
        assert_eq!(network.road().is_some(), scheme != "proxy", "{spec}");
    }
    let checks = parse("wstunnel:ws://127.0.0.1:8080").unwrap().checks();
    assert_eq!(checks[0].target, Target::new("127.0.0.1", 8080));
    assert!(!checks[0].tls);
    let checks = parse("https://proxy.example").unwrap().checks();
    assert_eq!(
        (checks[0].name.as_str(), checks[0].tls),
        ("https-proxy", true)
    );
}

/// One rule for each bad spec of a road: a usage line that shows no user,
/// password, path or query.
#[test]
fn network_spec_a_bad_road_spec_is_a_usage_line_with_no_secret() {
    for spec in [
        "https://user:hunter2@proxy.example",
        "https://proxy.example/hunter2",
        "https://proxy.example?key=hunter2",
        "https://",
        "https://proxy.example:0",
        "wstunnel:",
        "wstunnel:https://ws.example",
        "wstunnel:wts://ws.example",
        "wstunnel:wss://ws.example/hunter2",
        "wstunnel:wss://ws.example?hunter2",
        "wstunnel:wss://user:hunter2@ws.example",
        "wstunnel:ftp://ws.example",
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
async fn a_road_secret_fault_names_the_variable_and_hides_the_value() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("auth");
    std::fs::write(&file, "proxy-user:hunter2\n").unwrap();
    let file = file.to_str().unwrap();
    let missing = dir.path().join("missing").to_str().unwrap().to_string();
    let (auth_file, auth) = (via::AUTH_FILE_VARIABLE, via::AUTH_VARIABLE);
    let (secret_file, secret) = (wstunnel::SECRET_FILE_VARIABLE, wstunnel::SECRET_VARIABLE);
    let cases: Vec<Case<'_>> = vec![
        (
            "https://proxy-user@proxy.example",
            vars(&[]),
            None,
            auth_file,
        ),
        (
            "https://proxy.example",
            vars(&[(auth_file, &missing)]),
            None,
            auth_file,
        ),
        (
            "https://proxy.example",
            vars(&[(auth_file, file), (auth, "u:hunter2")]),
            None,
            auth,
        ),
        (
            "https://proxy.example",
            vars(&[(auth, "hunter2")]),
            None,
            auth,
        ),
        ("https://proxy.example", vars(&[(auth, "  ")]), None, auth),
        (
            "https://proxy.example",
            vars(&[(auth, "u:hunter2\nv:hunter2")]),
            None,
            auth,
        ),
        (
            "https://proxy.example",
            vars(&[(via::VERSION_VARIABLE, "3")]),
            None,
            via::VERSION_VARIABLE,
        ),
        (
            "https://proxy.example",
            vars(&[("PODNET_HTTPS_PROXY_AUTH_FILE_OFFICE_4G", &missing)]),
            Some("office-4g"),
            "PODNET_HTTPS_PROXY_AUTH_FILE_OFFICE_4G",
        ),
        (
            "wstunnel:wss://ws.example",
            vars(&[(secret, "bogus hunter2")]),
            None,
            secret,
        ),
        (
            "wstunnel:wss://ws.example",
            vars(&[(secret, "path-prefix a/hunter2")]),
            None,
            secret,
        ),
        (
            "wstunnel:wss://ws.example",
            vars(&[(secret_file, &missing)]),
            None,
            secret_file,
        ),
        (
            "wstunnel:ws://ws.example",
            vars(&[(secret, "hunter2")]),
            None,
            "wss://",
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

/// TLS to the proxy with the CA of the stand, then CONNECT on HTTP/1.1 with
/// Basic: both forms of the credentials carry the bytes. A wrong password
/// fails the dial with the 407 of the proxy, which names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn https_proxy_dialer_through_a_test_ca() {
    pod_testkit::need_loopback!();
    let (proxy, echo) = (https_proxy().await, echo().await);
    let at = format!("127.0.0.1:{}", proxy.port);
    let line = format!("{USER}:{PASSWORD}");
    let dir = tempfile::tempdir().unwrap();
    let password = dir.path().join("password");
    std::fs::write(&password, format!("{PASSWORD}\n")).unwrap();
    let password = password.to_str().unwrap();
    for (spec, given, form) in [
        (
            format!("https://{at}"),
            vars(&[(via::AUTH_VARIABLE, &line)]),
            "variable",
        ),
        (
            format!("https://{USER}@{at}"),
            vars(&[(via::AUTH_FILE_VARIABLE, password)]),
            "file",
        ),
    ] {
        let link = up_road(&spec, &given, None)
            .await
            .unwrap_or_else(|e| panic!("{spec}: {e}"));
        assert_eq!(link.status["credentials"], form, "{}", link.status);
        assert_eq!(link.way.as_ref().unwrap().label(), format!("https://{at}"));
        assert!(!link.status.to_string().contains(PASSWORD));
        round_trip(&link, echo.port, b"through the HTTPS proxy")
            .await
            .unwrap();
    }
    assert_eq!(connects_of(&proxy), (2, 0));
    let wrong = vars(&[(via::AUTH_VARIABLE, "proxy-user:hunter2")]);
    let link = up_road(&format!("https://{at}"), &wrong, None)
        .await
        .unwrap();
    let err = round_trip(&link, echo.port, b"x").await.expect_err("a 407");
    let text = err.chain();
    assert!(
        text.contains("407") && text.contains(&format!("https://{at}")),
        "{text}"
    );
    assert!(!text.contains("hunter2"), "{text}");
    assert_eq!(connects_of(&proxy), (2, 1));
}

/// A proxy whose certificate the roots do not hold fails at `up`, and the
/// line names the proxy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn https_proxy_with_an_unknown_ca_fails_at_up_and_names_the_proxy() {
    pod_testkit::need_loopback!();
    let proxy = https_proxy().await;
    let at = format!("127.0.0.1:{}", proxy.port);
    let spec = parse(&format!("https://{at}")).unwrap();
    let Kind::Via(spec) = spec.kind else {
        panic!("not https")
    };
    let settings = via::settings(&|_: &str| None, None).unwrap();
    let below: Arc<dyn Dial> = Arc::new(Direct);
    let tls = Arc::new(pod_tls::Context::new(
        turn_mock::provider(),
        pod_tls::Settings::new(pod_tls::Words::new("test")),
    ));
    let err = via::up_with(&spec, settings, Some(&below), tls, pod_tls::Trust::Default)
        .await
        .expect_err("an unknown CA");
    let text = err.text();
    assert!(
        text.starts_with(&format!("https://{at}: the proxy: TLS")),
        "{text}"
    );
}

/// The upgrade with the prefix of the secret and the token of the target,
/// the bytes in frames, with the CA of the stand. A wrong prefix fails the
/// dial with the 400 of the server, which names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wstunnel_dialer_through_a_stand_in_server() {
    pod_testkit::need_loopback!();
    let (server, echo) = (wstunnel().await, echo().await);
    let at = format!("127.0.0.1:{}", server.port);
    let spec = format!("wstunnel:wss://{at}");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("secret");
    std::fs::write(
        &file,
        format!("# the secret of the server\npath-prefix {PREFIX}\n"),
    )
    .unwrap();
    let file = file.to_str().unwrap();
    for (given, form) in [
        (vars(&[(wstunnel::SECRET_FILE_VARIABLE, file)]), "file"),
        (vars(&[(wstunnel::SECRET_VARIABLE, PREFIX)]), "variable"),
    ] {
        let link = up_road(&spec, &given, None)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(link.status["secret"], form, "{}", link.status);
        assert_eq!(link.way.as_ref().unwrap().label(), spec);
        assert!(!link.status.to_string().contains(PREFIX));
        round_trip(&link, echo.port, b"through wstunnel")
            .await
            .unwrap();
    }
    let targets = server.seen.lock().unwrap().targets.clone();
    assert_eq!(targets, vec![("127.0.0.1".to_string(), echo.port); 2]);
    // The defaults of wstunnel: the prefix v1, which this server refuses.
    let link = up_road(&spec, &vars(&[]), None).await.unwrap();
    assert_eq!(link.status["secret"], "default");
    let err = round_trip(&link, echo.port, b"x").await.expect_err("a 400");
    let text = err.text();
    assert!(
        text.contains("400") && text.contains(&format!("wss://{at}")),
        "{text}"
    );
    let seen = server.seen.lock().unwrap();
    assert_eq!(
        (seen.requests.len(), seen.targets.len()),
        (3, 2),
        "one refused"
    );
}

/// A server that does not answer fails at `up`, and the line names it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wstunnel_dialer_with_no_server_fails_at_up_and_names_the_server() {
    pod_testkit::need_loopback!();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let spec = format!("wstunnel:wss://127.0.0.1:{port}");
    let err = up_road(&spec, &vars(&[]), None)
        .await
        .expect_err("no server");
    assert!(
        err.text()
            .starts_with(&format!("{spec}: the wstunnel server")),
        "{err}"
    );
}
