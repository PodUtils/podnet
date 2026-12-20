//! Anonymous Cloudflare WARP registration: `pod-warp`'s calls, the device
//! record, and podnet's variable of the API.

use anyhow::Result;

pub use crate::services::warp::{
    api_base, api_second, api_version, client_version, connect_uri, masque_port, masque_sni,
    user_agent,
};
pub use pod_warp::api::ApiError;
pub use pod_warp::device::*;
pub use pod_warp::register::*;

pub use super::hints::{
    DeviceHints, DEVICE_LOCALE_VARIABLE, DEVICE_MODEL_VARIABLE, DEVICE_NAME_VARIABLE,
};

/// The environment variable with the one API base to use
/// (`https://HOST[:PORT]`).
pub const API_VARIABLE: &str = "PODNET_WARP_API";

/// The API bases to try, in order: [`API_VARIABLE`] alone when it is set,
/// else [`api_base`] and [`api_second`].
pub fn api_bases(value: Option<&str>) -> Result<Vec<String>> {
    pod_warp::api::bases(value)
        .map_err(|failure| anyhow::anyhow!("{API_VARIABLE}: {}", failure.chain()))
}

/// The HTTP status of a WARP API answer in the chain of `err`.
pub fn api_status(err: &anyhow::Error) -> Option<u16> {
    err.chain()
        .find_map(|e| e.downcast_ref::<ApiError>())
        .map(|e| e.status)
}

/// The TLS context for inner WARP API requests that exit an outer carrier
/// (`--tor` or `--cloudflare-access`): uses compiled WebPKI + system roots
/// rather than `--ca-file` / `SSL_CERT_FILE`, because the outer CA signs the
/// corporate MITM proxy hop while post-carrier API calls see Cloudflare's
/// genuine WebPKI certificate.
pub(super) fn carrier_tls_context() -> std::sync::Arc<pod_tls::Context> {
    static INNER: std::sync::OnceLock<std::sync::Arc<pod_tls::Context>> =
        std::sync::OnceLock::new();
    INNER
        .get_or_init(|| {
            let mut words = pod_tls::Words::new("podnet");
            words.ech_strict = "--ech strict or PODNET_ECH=strict".into();
            let settings = pod_tls::Settings::new(words);
            std::sync::Arc::new(pod_tls::Context::new(super::provider(), settings))
        })
        .clone()
}

/// The TLS context for WARP API requests: [`carrier_tls_context`] when dialing
/// through an explicit outer carrier (`--tor` / `--cloudflare-access`), else
/// the process context ([`crate::trust::context`]).
pub(super) fn api_tls_context(via_carrier: bool) -> std::sync::Arc<pod_tls::Context> {
    if via_carrier {
        carrier_tls_context()
    } else {
        crate::trust::context().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_api_bases() {
        assert_eq!(api_bases(None).unwrap(), [api_base(), api_second()]);
        assert_eq!(api_bases(Some(" ")).unwrap(), [api_base(), api_second()]);
        assert_eq!(
            api_bases(Some("http://127.0.0.1:8080")).unwrap(),
            ["http://127.0.0.1:8080"]
        );
        for bad in [
            "http://api.cloudflareclient.com",
            "api.cloudflareclient.com",
            "https://api.cloudflareclient.com/v0",
            "https://",
        ] {
            let err = api_bases(Some(bad)).unwrap_err().to_string();
            assert!(err.starts_with(API_VARIABLE), "{bad}: {err}");
        }
    }

    #[test]
    fn carrier_api_tls_uses_webpki_roots_not_process_ca_file() {
        let direct = api_tls_context(false);
        let carried = api_tls_context(true);
        assert!(std::sync::Arc::ptr_eq(&direct, crate::trust::context()));
        assert!(!std::sync::Arc::ptr_eq(&carried, crate::trust::context()));
        let roots = carried.roots().expect("compiled WebPKI roots load");
        assert!(
            roots.store.len() >= 100,
            "expected Mozilla WebPKI root store, got {} roots",
            roots.store.len()
        );
        carried
            .client_config_with(&[], &[])
            .expect("carrier TLS client config builds");
    }
}
