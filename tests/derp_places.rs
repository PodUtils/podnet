//! The places of a DERP node (T-1048). `ssh` ends its `ProxyCommand` with a
//! signal at each logout. A client that ends so says the end of its session
//! first: a node has 16 places, and a session that is lost keeps its place for
//! 10 minutes. The binary runs against the stand-in DERP server of `pod-derp`
//! behind a TLS listener of the test.

mod test_host;

use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use pod_derp::standin::StandIn;
use pod_derp::{Server, Ticket};
use pod_identity::Identity;
use podnet::derp::{self, Keys, Road};
use podnet::relay_reverse::Target;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};

const LIMIT: Duration = Duration::from_secs(30);
/// The places of a DERP node: `derp::BUDGET` over the replay buffer of a
/// session.
const PLACES: usize = 16;

/// The stand-in at `localhost` with TLS. Gives its port and the certificate of
/// its CA.
async fn front(stand_in: Arc<StandIn>) -> (u16, String) {
    let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let ca = params.self_signed(&ca_key).unwrap().pem();
    let issuer = rcgen::Issuer::new(params, ca_key);
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let leaf = rcgen::CertificateParams::new(vec!["localhost".to_string()])
        .unwrap()
        .signed_by(&key, &issuer)
        .unwrap();
    let provider = Arc::new(pod_tls::crypto::ring_classical());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(leaf.der().to_vec())],
            rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let (acceptor, stand_in) = (acceptor.clone(), stand_in.clone());
            tokio::spawn(async move {
                if let Ok(mut tls) = acceptor.accept(socket).await {
                    let mut server = stand_in.connect();
                    let _ = tokio::io::copy_bidirectional(&mut tls, &mut server).await;
                }
            });
        }
    });
    (port, ca)
}

async fn echo() -> Target {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut read, mut write) = socket.split();
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    Target::Tcp {
        host: "127.0.0.1".into(),
        port,
    }
}

/// The client of the test: its state and the ticket of the node.
struct Client {
    dir: tempfile::TempDir,
    ca: PathBuf,
    ticket: String,
    server: String,
}

impl Client {
    fn start(&self) -> Child {
        Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["derp", "connect", &self.ticket, "--server", &self.server])
            .env("PODNET_STATE_DIR", self.dir.path())
            .env("SSL_CERT_FILE", &self.ca)
            .env("NO_PROXY", "*")
            .env_remove("RUST_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    /// A session that echoed a word.
    async fn session(&self, step: &str) -> Child {
        let mut child = self.start();
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(b"hello").await.unwrap();
        let mut got = [0u8; 5];
        let read = child.stdout.as_mut().unwrap().read_exact(&mut got);
        let read = tokio::time::timeout(LIMIT, read).await;
        if !matches!(read, Ok(Ok(_))) {
            let _ = child.start_kill();
            let out = child.wait_with_output().await.unwrap();
            panic!("{step}: {read:?}: {}", String::from_utf8_lossy(&out.stderr));
        }
        child
    }
}

/// 20 sessions in a row that a signal ends leave no place taken. The exit
/// status stays the one of the signal. A node whose places are all in use names
/// that, with exit 75, and a place that comes free serves the next session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_that_a_signal_ends_frees_its_place() {
    test_host::need_loopback!();
    let stand_in = StandIn::new(0);
    let (port, ca) = front(stand_in.clone()).await;
    let road = Road {
        dial: stand_in.dial(),
        servers: vec![StandIn::server()],
        events: derp::log_events(),
        probed: false,
    };
    let key = Identity::from_seed(&[7; 32]);
    let online = derp::online(&key, &road).await.unwrap();
    let server = format!("localhost:{port}");
    let ticket = Ticket {
        server: Server::parse(&server).unwrap(),
        ..online.ticket.clone()
    };
    let keys = Keys::new(&key, |_| true);
    tokio::spawn(derp::serve(online, road, echo().await, keys, |_| {}));
    let dir = test_host::private_dir().unwrap();
    let ca_file = dir.path().join("ca.pem");
    std::fs::write(&ca_file, ca).unwrap();
    let client = Client {
        dir,
        ca: ca_file,
        ticket: ticket.to_string(),
        server,
    };

    for round in 0..PLACES + 4 {
        let signal = [libc::SIGHUP, libc::SIGTERM][round % 2];
        ends(client.session(&format!("round {round}")).await, signal).await;
    }

    let mut held = Vec::new();
    for n in 0..PLACES {
        held.push(client.session(&format!("held {n}")).await);
    }
    let refused = client.start();
    let out = tokio::time::timeout(LIMIT, refused.wait_with_output()).await;
    let out = out.unwrap().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(75), "{said}");
    assert!(said.contains("this node keeps 16"), "{said}");
    assert!(!said.contains("resume deadline"), "{said}");
    assert!(said.contains("no flags of derp node"), "{said}");
    ends(held.pop().unwrap(), libc::SIGHUP).await;
    client.session("the place that came free").await;
}

/// End `child` with `signal`, as `ssh` does: its input stays open.
async fn ends(mut child: Child, signal: i32) {
    // `Child::wait` closes the input of the command first.
    let _input = child.stdin.take();
    // SAFETY: a signal to the child of this test.
    unsafe { libc::kill(child.id().unwrap() as i32, signal) };
    let status = tokio::time::timeout(LIMIT, child.wait()).await;
    assert_eq!(status.unwrap().unwrap().signal(), Some(signal));
}
