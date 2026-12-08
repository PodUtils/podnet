//! The address forms of the third-party roads: the check of an endpoint
//! before a probe, and the split of `HOST[:PORT]` (T-368, T-807).
//!
//! The IRC and Syncthing roads use the parsers of `pod-link`. The form of
//! the Syncthing road changed in T-807: an old form gets one line that
//! names the new form.

use anyhow::{anyhow, bail, Context, Result};

use super::ThirdPartyKind;

/// The line for the old Syncthing forms (`syncthing+tls://`, `&tls=`).
pub const OLD_SYNCTHING_FORM: &str = "the form syncthing+tls:// and the key tls= are gone: \
the protocol connection of a relay is always TLS, and ?id= is the device ID of the relay; \
write relay://HOST:PORT/?id=RELAY_ID[&to=DEVICE_ID][&token=TOKEN]";

/// Check the address of a road of `kind`. The error is one line.
///
/// The IRC and Syncthing roads parse the address with `pod-link`; the
/// other roads need a non-empty address.
pub fn check_endpoint(kind: ThirdPartyKind, endpoint: &str) -> Result<(), String> {
    let text = endpoint.trim();
    if text.is_empty() {
        return Err("empty endpoint".to_string());
    }
    match kind {
        ThirdPartyKind::Irc => pod_link::irc::Endpoint::parse(text)
            .map(drop)
            .map_err(|e| e.to_string()),
        ThirdPartyKind::Syncthing => {
            if is_old_syncthing_form(text) {
                return Err(OLD_SYNCTHING_FORM.to_string());
            }
            pod_link::syncthing::Endpoint::parse(text)
                .map(drop)
                .map_err(|e| e.to_string())
        }
        _ => Ok(()),
    }
}

/// `syncthing+tls://`, or a query with the key `tls`.
fn is_old_syncthing_form(text: &str) -> bool {
    if text.starts_with("syncthing+tls://") {
        return true;
    }
    let query = text.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .any(|pair| pair.split_once('=').map_or(pair, |(k, _)| k) == "tls")
}

/// Split `HOST[:PORT]` or `[V6][:PORT]`; no port gives `default_port`.
pub(crate) fn split_host_port(authority: &str, default_port: u16) -> Result<(String, u16)> {
    let authority = authority.trim();
    if authority.is_empty() {
        bail!("missing host in road URL");
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .ok_or_else(|| anyhow!("unclosed IPv6 bracket in {authority:?}"))?;
        let port = match tail.strip_prefix(':') {
            Some(p) => p
                .parse::<u16>()
                .with_context(|| format!("invalid port in {authority:?}"))?,
            None if tail.is_empty() => default_port,
            None => bail!("invalid authority {authority:?}"),
        };
        return Ok((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port_str)) if !host.is_empty() => {
            let port = port_str
                .parse::<u16>()
                .with_context(|| format!("invalid port in {authority:?}"))?;
            Ok((host.to_string(), port))
        }
        _ => Ok((authority.to_string(), default_port)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each address of the IRC and Syncthing roads: accepted, or refused
    /// with one line; an old Syncthing form names the new form.
    #[test]
    fn each_address_of_the_irc_and_syncthing_roads_is_checked() {
        let relay = "relay://127.0.0.1:22067/?id=";
        let id = pod_link::syncthing::DeviceId([7; 32]).to_string();
        let new_form = "relay://HOST:PORT";
        let rows: Vec<(ThirdPartyKind, String, Result<(), &str>)> = vec![
            (ThirdPartyKind::Irc, "irc://h:6667/road".into(), Ok(())),
            (
                ThirdPartyKind::Irc,
                "irc://h/r?nick=a&stream=2".into(),
                Ok(()),
            ),
            (ThirdPartyKind::Irc, "irc://h".into(), Err("no /CHANNEL")),
            (ThirdPartyKind::Irc, "irc://h/r?k=v".into(), Err("the key")),
            (ThirdPartyKind::Syncthing, format!("{relay}{id}"), Ok(())),
            (
                ThirdPartyKind::Syncthing,
                format!("{relay}{id}&to={id}"),
                Ok(()),
            ),
            (
                ThirdPartyKind::Syncthing,
                format!("syncthing://h/?id={id}"),
                Ok(()),
            ),
            (
                ThirdPartyKind::Syncthing,
                "relay://h/".into(),
                Err("no ?id=RELAY_ID"),
            ),
            (
                ThirdPartyKind::Syncthing,
                "syncthing+tls://h/?id=X".into(),
                Err(new_form),
            ),
            (
                ThirdPartyKind::Syncthing,
                format!("{relay}{id}&tls=1"),
                Err(new_form),
            ),
            (ThirdPartyKind::Mqtt, "mqtt://h/t".into(), Ok(())),
            (ThirdPartyKind::Mqtt, " ".into(), Err("empty endpoint")),
        ];
        for (kind, address, want) in rows {
            let got = check_endpoint(kind, &address);
            match (want, &got) {
                (Ok(()), Ok(())) => {}
                (Err(part), Err(line)) => {
                    assert!(line.contains(part), "{address}: {line}");
                    assert!(!line.contains('\n'), "{address}: one line: {line}");
                }
                _ => panic!("{address}: {got:?}"),
            }
        }
    }
}
