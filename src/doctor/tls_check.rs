use super::*;
use pod_tls::groups::Taken;

/// A verifier that keeps the chain of the server, then asks `inner` (or
/// accepts, with no `inner`).
#[derive(Debug)]
pub(super) struct Recorder {
    inner: Option<Arc<dyn ServerCertVerifier>>,
    seen: Mutex<Vec<CertificateDer<'static>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(end_entity.clone().into_owned());
            seen.extend(intermediates.iter().map(|c| c.clone().into_owned()));
        }
        match &self.inner {
            Some(inner) => {
                inner.verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
            }
            None => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// A stream that counts the bytes it reads.
pub(super) struct Counting {
    inner: BoxedIo,
    read: Arc<AtomicU64>,
}

impl AsyncRead for Counting {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let poll = std::pin::Pin::new(&mut self.inner).poll_read(cx, buf);
        let n = buf.filled().len() - before;
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        poll
    }
}

impl AsyncWrite for Counting {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

pub(super) fn issuer_of(der: &[u8]) -> Option<String> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    Some(cert.issuer().to_string())
}

pub(super) fn verifier(tls: Tls) -> Result<Option<Arc<dyn ServerCertVerifier>>, String> {
    let extra: &[&[u8]] = match tls {
        Tls::Web => &[],
        Tls::Edge => &[crate::cloudflare::edge_roots_pem()],
        Tls::Masque | Tls::Plain => return Ok(None),
    };
    let context = crate::trust::context();
    let roots = context.roots().map_err(|e| format!("{e:#}"))?;
    let store = roots.with_extra(extra).map_err(|e| format!("{e:#}"))?;
    let v = rustls::client::WebPkiServerVerifier::builder_with_provider(
        Arc::new(store),
        context.provider().clone(),
    )
    .build()
    .map_err(|e| e.to_string())?;
    Ok(Some(v as Arc<dyn ServerCertVerifier>))
}

/// A client configuration on the provider of podnet (the hybrid group
/// first, PodUtils/podcrates@T-2101), not on the provider of the process: a
/// configuration built before `init_crypto` would fix the provider of the
/// process to another one.
fn client_config(verifier: Arc<dyn ServerCertVerifier>) -> Result<rustls::ClientConfig, String> {
    let provider = crate::trust::context().provider().clone();
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("the TLS versions of podnet: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth())
}

/// A TLS connector that asks `verifier` (the probe of the lane `ws_upgrade`).
pub(super) fn connector(
    verifier: Arc<dyn ServerCertVerifier>,
    alpn: Vec<Vec<u8>>,
) -> Result<tokio_rustls::TlsConnector, String> {
    let mut config = client_config(verifier)?;
    config.alpn_protocols = alpn;
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// One TLS handshake on the path to `target`.
pub(super) async fn tls(target: &Target, timeout: Duration, gate: &scope::Gate) -> TlsResult {
    let unknown = |detail: String| TlsResult {
        verdict: Verdict::Unknown,
        issuer: None,
        detail,
        exchange: None,
    };
    let inner = match verifier(target.tls) {
        Ok(v) => v,
        Err(e) => return unknown(format!("the roots of podnet: {e}")),
    };
    let recorder = Arc::new(Recorder {
        inner,
        seen: Mutex::new(Vec::new()),
        provider: Arc::new(crate::net::tls_provider()),
    });
    let mut config = match client_config(recorder.clone()) {
        Ok(config) => config,
        Err(e) => return unknown(e),
    };
    let sni = match target.tls {
        Tls::Web | Tls::Plain => target.host.clone(),
        Tls::Edge => crate::cloudflare::h2_sni().to_string(),
        Tls::Masque => {
            config.alpn_protocols = vec![b"h2".to_vec()];
            crate::warp::register::masque_sni().to_string()
        }
    };
    let Ok(name) = ServerName::try_from(sni.clone()) else {
        return unknown(format!("the name {sni} is not a TLS name"));
    };
    let read = Arc::new(AtomicU64::new(0));
    let work = async {
        let io = gate
            .tcp(scope::Probe::Tls, &target.host, target.port, timeout)
            .await?;
        let io = Counting {
            inner: io,
            read: read.clone(),
        };
        tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(name, io)
            .await
            .map_err(anyhow::Error::from)
    };
    let result = tokio::time::timeout(timeout, work).await;
    let issuer = recorder
        .seen
        .lock()
        .ok()
        .and_then(|s| s.first().and_then(|c| issuer_of(c)));
    let got = read.load(Ordering::Relaxed);
    let carries_nothing = || TlsResult {
        verdict: Verdict::Refused,
        issuer: None,
        exchange: None,
        detail: format!(
            "the {} answers and carries nothing: no TLS byte came back",
            if crate::egress::proxy_for(&target.host, target.port).is_some() {
                "proxy"
            } else {
                "peer"
            }
        ),
    };
    match result {
        // PodUtils/podcrates@T-2101: the key exchange of the handshake.
        Ok(Ok(stream)) if target.tls == Tls::Masque => TlsResult {
            exchange: Some(Taken::of(stream.get_ref().1)),
            ..masque_door(issuer)
        },
        Ok(Ok(stream)) => TlsResult {
            verdict: Verdict::Ok,
            detail: match &issuer {
                Some(i) => format!("issuer {i}; the chain is valid"),
                None => "the chain is valid".into(),
            },
            issuer,
            exchange: Some(Taken::of(stream.get_ref().1)),
        },
        Err(_) if got == 0 => carries_nothing(),
        Err(_) => unknown(format!(
            "the TLS handshake took more than {} ms",
            timeout.as_millis()
        )),
        Ok(Err(err)) => {
            let cert_fault = err.chain().any(|e| {
                e.downcast_ref::<std::io::Error>()
                    .and_then(|io| io.get_ref())
                    .and_then(|i| i.downcast_ref::<rustls::Error>())
                    .is_some_and(|r| matches!(r, rustls::Error::InvalidCertificate(_)))
            });
            if cert_fault {
                let who = issuer.clone().unwrap_or_else(|| "an unknown issuer".into());
                let hint = match target.tls {
                    Tls::Web => "a proxy terminates TLS: give its root with --ca-file",
                    _ => "a proxy terminates TLS: the edge legs cannot pass through it",
                };
                TlsResult {
                    verdict: Verdict::Refused,
                    issuer,
                    detail: format!("the certificate is issued by {who}, not by a root that podnet expects; {hint}"),
                    exchange: None,
                }
            } else if got == 0 {
                carries_nothing()
            } else {
                TlsResult {
                    verdict: Verdict::Unknown,
                    issuer,
                    detail: format!("{err:#}"),
                    exchange: None,
                }
            }
        }
    }
}

/// The verdict of a MASQUE door by the issuer of its certificate (GitHub
/// #718): WARP's door shows a key of Cloudflare, which a device pins; a
/// certificate of Let's Encrypt is an outage of WARP's side (unknown: a later
/// try passes); another issuer is a middlebox that terminates TLS, and MASQUE
/// cannot pass through it.
pub(super) fn masque_door(issuer: Option<String>) -> TlsResult {
    use crate::hop::DoorCert;
    let Some(i) = issuer.clone() else {
        return TlsResult {
            verdict: Verdict::Unknown,
            detail: "the door showed no certificate".into(),
            issuer,
            exchange: None,
        };
    };
    let class = crate::hop::door_cert(&i);
    let (verdict, detail) = match class {
        DoorCert::Warp => (
            Verdict::Ok,
            format!("issuer {i} (WARP's door; the key is pinned per device)"),
        ),
        DoorCert::Outage => (Verdict::Unknown, format!("issuer {i}: {}", class.hint())),
        DoorCert::Middlebox => (Verdict::Refused, format!("issuer {i}: {}", class.hint())),
    };
    TlsResult {
        verdict,
        detail,
        issuer,
        exchange: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A self-signed certificate and its key, in PEM.
    fn certificate() -> (String, String) {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
        let cert = params.self_signed(&key).unwrap();
        (cert.pem(), key.serialize_pem())
    }

    /// The key exchange of the handshake of the doctor (the provider of
    /// podnet, `client_config`) with a server of each provider: the
    /// provider of podnet takes the hybrid group, a server of ring alone
    /// takes X25519. The line of the report names the group and its kind.
    #[tokio::test]
    async fn the_doctor_names_the_key_exchange_of_its_handshake() {
        crate::init_crypto();
        crate::test_host::need_loopback!();
        let (cert, key) = certificate();
        let hybrid = Arc::new(crate::net::tls_provider());
        let classical = Arc::new(pod_tls::crypto::ring_classical());
        let rows = [
            (hybrid, "X25519MLKEM768 (hybrid)", "hybrid"),
            (classical, "X25519 (classical)", "classical"),
        ];
        for (provider, line, kind) in rows {
            let acceptor =
                pod_tls::server::acceptor(provider, cert.as_bytes(), key.as_bytes(), &[]).unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                let _ = acceptor.accept(tcp).await;
            });
            let recorder = Arc::new(Recorder {
                inner: None,
                seen: Mutex::new(Vec::new()),
                provider: Arc::new(crate::net::tls_provider()),
            });
            let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
            let name = ServerName::try_from("localhost").unwrap();
            let stream = connector(recorder, Vec::new())
                .unwrap()
                .connect(name, tcp)
                .await
                .unwrap();
            let taken = Taken::of(stream.get_ref().1);
            assert_eq!(taken.kind(), kind, "{taken}");
            let result = TlsResult {
                verdict: Verdict::Ok,
                issuer: None,
                detail: "the chain is valid".into(),
                exchange: Some(taken),
            };
            assert_eq!(
                result.lines(),
                format!("    tls ok: the chain is valid\n    key exchange {line}\n")
            );
            server.abort();
        }
    }
}
