//! The commands of the detached instances: `ps`, `stop`, `logs` and `wait`.

use anyhow::Result;

use podnet::exit::Fault;

use crate::cli::signals::shutdown_signal;

/// The JSON of the instances (`ps --json`, `agent status --json`), with no
/// `schema` and `podnet` keys.
pub(crate) fn instances_doc(
    list: &[podnet::instances::Entry],
    dir: &std::path::Path,
) -> serde_json::Value {
    let items: Vec<serde_json::Value> = list.iter().map(|e| ps_instance(&e.record)).collect();
    serde_json::json!({
        "instances": items,
        "dir": dir.display().to_string(),
    })
}

/// One instance of `podnet ps --json`: the record of `podnet status`
/// (GitHub #993: one function gives the keys of both), and the arguments,
/// the directory, the start and the whole ready document.
fn ps_instance(r: &podnet::instances::Record) -> serde_json::Value {
    let mut doc = podnet::status::instance(r);
    doc["args"] = serde_json::json!(r.args);
    doc["cwd"] = r.cwd.clone().into();
    doc["started"] = serde_json::json!(r.started);
    doc["ready"] = serde_json::json!(r.ready);
    doc
}

/// The ways of the guests and the networks of a router that runs, from its control
/// socket: the ready document is of the start. `None`: no router, no control
/// socket, or no answer in a second.
async fn ways_of(r: &podnet::instances::Record) -> Option<serde_json::Value> {
    let control = r.ready.as_ref()?["control"].as_str()?;
    let path = std::path::Path::new(control.strip_prefix("unix:")?);
    let read = podnet::router::read_status(path);
    let status = tokio::time::timeout(std::time::Duration::from_secs(1), read);
    let status = status.await.ok()?.ok()?;
    let rows = |list: &str, keys: &[&str]| -> serde_json::Value {
        let rows = status[list].as_array().into_iter().flatten();
        rows.map(|row| {
            let kept = keys.iter().map(|key| (key.to_string(), row[*key].clone()));
            kept.collect::<serde_json::Map<_, _>>()
        })
        .collect()
    };
    Some(serde_json::json!({
        "guests": rows("guests", &["name", "wire", "way", "tailscale_way", "used"]),
        "networks": rows("networks", &["name", "way", "used"]),
    }))
}

/// `podnet ps`: the instances of the run directory.
pub(crate) async fn instances_ps(json: bool) -> Result<()> {
    let dir = podnet::instances::lookup_dir();
    podnet::instances::prune(&dir);
    let list = podnet::instances::list(&dir);
    if json {
        let mut doc = instances_doc(&list, &dir);
        for (row, entry) in list.iter().enumerate() {
            if entry.record.command == "route" {
                doc["instances"][row]["ways"] = serde_json::json!(ways_of(&entry.record).await);
            }
        }
        println!("{}", podnet::status::stamped(doc));
        return Ok(());
    }
    let now = podnet::instances::now();
    print!("{}", podnet::instances::text::table(&list, now));
    Ok(())
}

/// `podnet stop`.
pub(crate) fn instances_stop(name: Option<String>, all: bool, timeout: u64) -> Result<()> {
    let dir = podnet::instances::lookup_dir();
    let names: Vec<String> = if all {
        podnet::instances::list(&dir)
            .into_iter()
            .map(|e| e.record.name)
            .collect()
    } else {
        let name = name.unwrap_or_default();
        podnet::instances::check_name(&name).map_err(|e| podnet::exit::fault(Fault::Usage, e))?;
        let alive = podnet::instances::is_alive(&dir, &name);
        if alive && podnet::instances::read(&dir, &name).is_none() {
            // Issue 264: the locks of a live instance stay.
            return Err(podnet::detach::unreadable(&dir, &name));
        }
        if !alive {
            podnet::instances::remove(&dir, &name);
            return Err(podnet::exit::fault(
                Fault::Unavailable,
                anyhow::anyhow!("no instance {name} runs (podnet ps)"),
            ));
        }
        vec![name]
    };
    let mut failed = None;
    for name in names {
        match podnet::detach::stop(&dir, &name, std::time::Duration::from_secs(timeout)) {
            Ok(()) => println!("podnet: stopped  {name}"),
            // --all: one instance that cannot stop does not keep the
            // others running.
            Err(err) if all => {
                eprintln!("podnet: stop {name}: {err:#}");
                failed = Some(err);
            }
            Err(err) => return Err(err),
        }
    }
    match failed {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

/// `podnet logs`.
pub(crate) async fn instances_logs(name: &str, follow: bool, lines: Option<usize>) -> Result<()> {
    use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};
    let dir = podnet::instances::lookup_dir();
    let path = podnet::instances::paths(&dir, name)
        .map_err(|e| podnet::exit::fault(Fault::Usage, e))?
        .log;
    let text = std::fs::read(&path).map_err(|e| {
        podnet::exit::fault(
            Fault::Unavailable,
            anyhow::anyhow!("no log of {name} at {}: {e}", path.display()),
        )
    })?;
    let shown: Vec<u8> = match lines {
        Some(n) => {
            let all: Vec<&[u8]> = text.split_inclusive(|b| *b == b'\n').collect();
            all[all.len().saturating_sub(n)..].concat()
        }
        None => text.clone(),
    };
    {
        use std::io::Write as _;
        let mut out = std::io::stdout();
        let _ = out.write_all(&shown);
        let _ = out.flush();
    }
    if !follow {
        return Ok(());
    }
    // Follow: read what comes after the end; a log that became shorter was
    // rotated (cut to 0), so read it from its start.
    let mut offset = text.len() as u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        tokio::select! {
            _ = shutdown_signal() => return Ok(()),
            _ = tokio::time::sleep(std::time::Duration::from_millis(300)) => {}
        }
        let Ok(mut file) = tokio::fs::File::open(&path).await else {
            continue;
        };
        let len = file.metadata().await.map(|m| m.len()).unwrap_or(0);
        if len < offset {
            offset = 0;
        }
        if len == offset {
            continue;
        }
        file.seek(std::io::SeekFrom::Start(offset)).await?;
        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            offset += n as u64;
            use std::io::Write as _;
            let mut out = std::io::stdout();
            let _ = out.write_all(&buf[..n]);
            let _ = out.flush();
        }
    }
}

/// `podnet wait`.
pub(crate) fn instances_wait(name: &str, timeout: u64) -> Result<()> {
    podnet::instances::check_name(name).map_err(|e| podnet::exit::fault(Fault::Usage, e))?;
    let dir = podnet::instances::lookup_dir();
    let doc =
        podnet::detach::wait_ready_record(&dir, name, std::time::Duration::from_secs(timeout))?;
    println!("{doc}");
    Ok(())
}

#[cfg(test)]
mod tests {
    /// GitHub #993: an instance of `podnet status` and of `podnet ps
    /// --json` has the same keys and values (`ps` adds its own), with no
    /// key `at`.
    #[test]
    fn status_and_ps_give_one_record() {
        let ready = serde_json::json!({
            "url": null,
            "listen": "tcp://127.0.0.1:1090",
            "listens": ["tcp://127.0.0.1:1090", "unix:/r/d.sock"],
        });
        let record = podnet::instances::Record {
            name: "r1".into(),
            state: "ready".into(),
            pid: 42,
            command: "route".into(),
            log: "/r/r1.log".into(),
            ready: Some(ready.clone()),
            ..Default::default()
        };
        let status = podnet::status::instance(&record);
        let ps = super::ps_instance(&record);
        let keys = status.as_object().unwrap();
        for key in [
            "name",
            "state",
            "pid",
            "supervisor",
            "command",
            "restarts",
            "log",
            "url",
            "listen",
            "listens",
        ] {
            assert!(keys.contains_key(key), "{key}: {status}");
        }
        for (key, value) in keys {
            assert_eq!(&ps[key], value, "{key}");
        }
        assert!(status.get("at").is_none(), "{status}");
        assert_eq!(status["listens"], ready["listens"]);
        assert_eq!(ps["ready"], ready);
        let empty = podnet::status::instance(&podnet::instances::Record::default());
        assert!(empty["url"].is_null() && empty["listen"].is_null());
        assert_eq!(empty["listens"], serde_json::json!([]));
    }
}
