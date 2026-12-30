//! `podnet warp register`, `status`, `license`, `rotate` and `delete`: the
//! WARP account and the saved device.

use anyhow::{Context, Result};

use podnet::exit::{Fault, ResultExt};

use super::{WarpArgs, WarpCommand};

/// `podnet warp delete` for the identity file `path`. It makes no client: a
/// client can register a new device (T-911).
pub(crate) async fn delete(args: &WarpArgs, path: &std::path::Path) -> Result<()> {
    use podnet::warp::saved::{self, Removed};
    let carrier = super::client::warp_carrier(args).await?;
    let (id, removed) = saved::delete(path, carrier.as_ref()).await?;
    match removed {
        Removed::Deleted => println!("device      {id} deleted"),
        _ => println!(
            "device      {id}: {}; local file removed ({})",
            removed.says(),
            path.display()
        ),
    }
    Ok(())
}

/// `podnet warp status`, `license` and `rotate` for the identity file `path`.
/// They register no device (T-911).
pub(crate) async fn saved(args: WarpArgs, path: &std::path::Path) -> Result<()> {
    // A key on stdin can come late: read it before the lock.
    let key = match &args.command {
        WarpCommand::License { key } => Some(license_key(key)?),
        _ => None,
    };
    let carrier = super::client::warp_carrier(&args).await?;
    let (mut saved, held) = podnet::warp::saved::open(path, carrier).await?;
    if matches!(args.command, WarpCommand::Rotate) {
        saved
            .rotate(&held)
            .await
            .map_err(|err| account_error(path, err, None))?;
        println!("key         rotated");
        print_device(&saved.client, Some(path), args.masque_endpoint);
        return Ok(());
    }
    drop(held);
    match args.command {
        WarpCommand::Status { json } => {
            // QUIC-5: an enrolment failure and a transport failure have
            // distinct phases, JSON fields, and exit classes.
            let report = |err| account_error(path, err, Some(json));
            saved.client.refresh().await.map_err(report)?;
            saved.save_unless_changed().await?;
            let mut account = saved.client.account().await.map_err(report)?;
            // Issue 116: the instance of warp up, with the account.
            let instance = podnet::warp::up::instance_state();
            let tun = podnet::warp::live::instance::instance_state_tun();
            // QUIC-5: the data path of the instance is a transport state,
            // not an enrolment state.
            let transport_dead = instance["data_path"].as_str() == Some("tcp-dead");
            let transport_err = transport_dead.then(|| {
                podnet::warp::masque::MasqueError::transport(
                    "the data path of warp up does not answer",
                )
            });
            if json {
                let active = podnet::warp::identity::warp_plus_label(&account) == "yes";
                if let Some(doc) = account.as_object_mut() {
                    doc.insert("instance".into(), instance);
                    doc.insert("tun_instance".into(), tun);
                    // Issue 178: warp_plus of the API is not the state of
                    // the account; warp_plus_active is.
                    doc.insert("warp_plus_active".into(), active.into());
                    doc.insert("h3".into(), podnet::warp::h3::doc());
                    // T-003: the team of a team device, else null.
                    doc.insert("team".into(), serde_json::to_value(saved.client.team())?);
                    if let Some(ep) = args.masque_endpoint {
                        doc.insert("masque_endpoint".into(), ep.to_string().into());
                    }
                    if let Some(err) = &transport_err {
                        doc.insert("state".into(), err.status_state().into());
                        doc.insert("failure_kind".into(), err.kind().into());
                        doc.insert("detail".into(), err.detail().into());
                    } else {
                        doc.insert("state".into(), "ok".into());
                    }
                }
                // T-519: the stamp of each document. A key `schema` of the
                // record of the provider does not replace it.
                if let Some(doc) = account.as_object_mut() {
                    doc.insert("schema".into(), 1.into());
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&podnet::status::stamped(account))?
                );
                if let Some(err) = transport_err {
                    eprintln!("{}", err.status_line());
                    return Err(podnet::exit::fault(
                        Fault::Unavailable,
                        anyhow::anyhow!("{}", err.detail()),
                    ));
                }
                return Ok(());
            }
            print_device(&saved.client, Some(path), args.masque_endpoint);
            println!(
                "warp up     {}",
                podnet::warp::live::instance::instances_line(&instance, &tun)
            );
            println!("h3          {}", podnet::warp::h3::line());
            let field = |name: &str| account.get(name).map(plain_value).unwrap_or_default();
            println!("type        {}", field("account_type"));
            println!(
                "warp+       {}",
                podnet::warp::identity::warp_plus_label(&account)
            );
            println!("premium     {}", field("premium_data"));
            println!("quota       {}", field("quota"));
            if let Some(err) = transport_err {
                eprintln!("{}", err.status_line());
                return Err(podnet::exit::fault(
                    Fault::Unavailable,
                    anyhow::anyhow!("{}", err.detail()),
                ));
            }
        }
        WarpCommand::License { .. } => {
            let key = key.unwrap_or_default();
            if let Some(team) = saved.client.team() {
                return Err(podnet::exit::fault(
                    Fault::Config,
                    anyhow::anyhow!(
                        "the device is of the Zero Trust team {}: a team device has no license of its own, and the plan of the team applies",
                        team.domain
                    ),
                ));
            }
            let account = saved.client.set_license(&key).await.map_err(|err| {
                if matches!(podnet::warp::identity::license_fault(&err), Fault::Usage) {
                    podnet::exit::fault(
                        Fault::Usage,
                        anyhow::anyhow!(
                            "The WARP API refused the license for {}. Check the license key.",
                            path.display()
                        ),
                    )
                } else if podnet::warp::register::api_status(&err).is_none() {
                    podnet::exit::fault(Fault::Unavailable, err)
                } else {
                    account_error(path, err, None)
                }
            })?;
            let field = |name: &str| account.get(name).map(plain_value).unwrap_or_default();
            match saved.save_unless_changed().await? {
                None => println!("license     set"),
                Some(why) => println!(
                    "license     set on the device {}; {} is not written: {why}",
                    saved.client.device().id,
                    path.display()
                ),
            }
            println!("type        {}", field("account_type"));
            println!(
                "warp+       {}",
                podnet::warp::identity::warp_plus_label(&account)
            );
        }
        _ => unreachable!("warp() gives this function its commands only"),
    }
    Ok(())
}

/// Only status prints the state of enrolment. File errors keep their class.
fn account_error(
    path: &std::path::Path,
    err: anyhow::Error,
    status: Option<bool>,
) -> anyhow::Error {
    let (fault, reason, step) = match podnet::warp::register::api_status(&err) {
        Some(code @ (401 | 403 | 404)) => (
            Fault::NoPermission,
            format!("the WARP API refused the device (HTTP {code})"),
            "Check the identity. For a missing device, run podnet warp delete and podnet warp register.",
        ),
        Some(code) => (
            if code == 429 { Fault::TempFail } else { Fault::Unavailable },
            format!("the WARP API answered HTTP {code}"),
            "Wait and try again.",
        ),
        None if status.is_none() => return err,
        None => (
            podnet::warp::h3::enrolment_fault(&podnet::warp::h3::enrolment(&err)),
            podnet::exit::text(&err),
            "Check the WARP API connection.",
        ),
    };
    let detail = format!("{reason} for {}. {step}", path.display());
    let line = if let Some(json) = status {
        let failure = podnet::warp::masque::MasqueError::enrolment(detail);
        if json {
            println!("{}", podnet::status::stamped(failure.status_json()));
        }
        failure.status_line()
    } else {
        detail
    };
    podnet::exit::fault_whole(fault, anyhow::anyhow!(line))
}

/// The key of `podnet warp license KEY`, or of stdin for `-`.
fn license_key(key: &str) -> Result<String> {
    let mut key = key.to_string();
    if key == "-" {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::Read::take(std::io::stdin(), 4096), &mut text)
            .context("reading the license key from stdin")
            .fault(Fault::Usage)?;
        key = text.trim().to_string();
        if key.is_empty() {
            return Err(podnet::exit::fault(
                Fault::Usage,
                anyhow::anyhow!("no license key on stdin"),
            ));
        }
    }
    podnet::report::hide(&key);
    Ok(key)
}

/// A JSON value for a text line: a string with no quotes (issue 178).
pub(crate) fn plain_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "-".into(),
        other => other.to_string(),
    }
}

pub(crate) fn print_device(
    client: &podnet::warp::WarpClient,
    path: Option<&std::path::Path>,
    masque_endpoint: Option<podnet::warp::masque::MasqueEndpoint>,
) {
    let device = client.device();
    println!("device      {}", device.id);
    println!("account     {}", device.account.id);
    println!("tunnel      {}", device.tunnel_type);
    println!("key type    {}", device.key_type);
    let or_dash = |v: Option<String>| v.unwrap_or_else(|| "-".into());
    println!(
        "ipv4        {}",
        or_dash(device.ipv4().map(|a| a.to_string()))
    );
    println!(
        "ipv6        {}",
        or_dash(device.ipv6().map(|a| a.to_string()))
    );
    println!(
        "masque      {}",
        or_dash(
            masque_endpoint
                .map(|ep| ep.to_string())
                .or_else(|| device.masque_endpoint().map(|a| a.to_string()))
        )
    );
    println!("protocol    {}", device.policy.tunnel_protocol);
    if let Some(team) = client.team() {
        println!("team        {}", team.domain);
    }
    match path {
        Some(path) => println!("saved       {}", path.display()),
        None => println!("saved       no (--ephemeral or PODNET_STATE_DIR=none)"),
    }
}
