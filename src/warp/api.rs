//! The client of the API of WARP.

use std::sync::Arc;

use anyhow::Result;
use pod_core::Dial;

use super::register;
use crate::egress::Proxy;

/// The API of WARP through `proxy`, or the egress of the process. A bad
/// [`register::API_VARIABLE`] is a configuration error (exit 78).
pub(crate) fn api(proxy: Option<&Proxy>) -> Result<pod_warp::Api> {
    api_with_carrier(proxy, None)
}

pub(super) fn api_with_carrier(
    proxy: Option<&Proxy>,
    carrier: Option<&Arc<dyn Dial>>,
) -> Result<pod_warp::Api> {
    let bases = register::api_bases(std::env::var(register::API_VARIABLE).ok().as_deref())
        .map_err(|e| crate::exit::fault(crate::exit::Fault::Config, e))?;
    Ok(api_client(proxy, carrier).with_bases(bases))
}

/// The API of WARP through `carrier` or `proxy` at the bases of the variable,
/// or at the default bases when the variable is bad.
pub(super) fn api_or_default(
    proxy: Option<&Proxy>,
    carrier: Option<&Arc<dyn Dial>>,
) -> pod_warp::Api {
    api_with_carrier(proxy, carrier).unwrap_or_else(|_| api_client(proxy, carrier))
}

/// The API of WARP at the default bases, through `carrier` or `proxy`.
fn api_client(proxy: Option<&Proxy>, carrier: Option<&Arc<dyn Dial>>) -> pod_warp::Api {
    let dial = carrier
        .cloned()
        .unwrap_or_else(|| crate::egress::egress(proxy.cloned()));
    let client = pod_proxy::Client::new(register::api_tls_context(carrier.is_some()), dial)
        .with_user_agent(format!("podnet/{}", env!("CARGO_PKG_VERSION")))
        .with_records(crate::egress::resolver());
    pod_warp::Api::new(client)
}
