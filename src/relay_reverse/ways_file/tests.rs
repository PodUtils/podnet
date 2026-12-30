use super::*;
use crate::exit::code_of;
use crate::relay_reverse::{self as relay, pairfile::tests::written};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

fn ticket(node: &Identity) -> Ticket {
    Ticket {
        node: node.public(),
        derp: pod_derp::Key::of_member(&node.public()).unwrap(),
        server: crate::derp::Server::new("derp.example", 443).unwrap(),
    }
}

fn parts(dir: &Path) -> (Pair, Identity, HostWays, NodeWays) {
    let pair = written(&dir.join("relay"), "box", 5);
    let id = Identity::from_seed(&[1; 32]);
    let (host, node) = make(&pair, &ticket(&id), &id).unwrap();
    (pair, id, host, node)
}

#[test]
fn files_and_text_keep_the_keys_and_order() {
    let dir = tempfile::tempdir().unwrap();
    let (pair, id, host, node) = parts(dir.path());
    let (other, _) = make(&pair, &ticket(&id), &id).unwrap();
    assert_ne!(host.seal().public(), other.seal().public());
    // Before a file or a text is made: a log can come first.
    for secret in [pair.connect_token(), &host.file.operator_seed] {
        assert_eq!(crate::report::mask(secret), "<hidden>");
    }
    let path = dir.path().join("host");
    let list = dir.path().join("node");
    host.write(&path, false).unwrap();
    node.write(&list, false).unwrap();
    let body = fs::read_to_string(&path).unwrap();
    let keys = fs::read_to_string(&list).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&keys).unwrap(),
        json!({"version":1,"operators":[host.seal().public().hex()],"derp":ticket(&id).server.to_string()})
    );
    let kept = NodeWays::read(&list).unwrap();
    assert_eq!(kept.operators(), node.operators());
    assert_eq!(kept.ticket(&id), Some(ticket(&id)));
    assert!(!body.contains(pair.node_token()) && !body.contains(pair.stop_token()));
    let line = host.text().unwrap();
    assert!(line == format!("layer-ways1+\n{}", BASE64.encode(&body)));
    for part in [
        HostWays::read(&path).unwrap(),
        HostWays::from_text(&line).unwrap(),
    ] {
        assert_eq!(part.name(), "box");
        assert_eq!(part.node(), id.public());
        assert_eq!(part.seal().public(), node.operators()[0]);
        assert!(
            matches!(part.ways(), [Way::Relay {url,name,connect_token},Way::Derp{ticket: address}]
            if url == &pair.relay && name == &pair.name && connect_token == pair.connect_token()
            && address == &ticket(&id).to_string())
        );
    }
    let debug = format!("{host:?} {:?} {node:?}", host.ways());
    for value in [
        pair.connect_token(),
        &host.file.operator_seed,
        &line,
        &body,
        &keys,
    ] {
        assert!(!debug.contains(value));
        assert!(crate::report::mask(value) == "<hidden>");
    }
    let mut doc: Value = serde_json::from_str(&body).unwrap();
    let first = doc["ways"][1].clone();
    for count in [1, 8] {
        let mut ways = vec![first.clone()];
        for i in 1..count {
            ways.push(json!({"kind":"relay","name":"test","url":format!("https://r{i}.example"),"connect_token":"testonly-extra"}));
        }
        doc["ways"] = json!(ways);
        fs::write(&path, doc.to_string()).unwrap();
        let read = HostWays::read(&path).unwrap();
        assert_eq!(read.ways().len(), count);
        assert!(serde_json::to_value(read.ways()).unwrap() == doc["ways"]);
    }
}

fn refused(error: anyhow::Error, source: &str, why: &str, secrets: &[&str]) {
    let message = format!("{error:#}");
    assert!(
        secrets.iter().all(|s| !message.contains(s)),
        "secret in error for {why}"
    );
    assert_eq!(code_of(&error), 78);
    assert!(
        message.contains(source) && message.contains(why),
        "{why}: {message}"
    );
}

#[test]
fn bad_parts_give_the_cause_without_the_secret() {
    let dir = tempfile::tempdir().unwrap();
    let (pair, id, host, node) = parts(dir.path());
    let path = dir.path().join("part.json");
    host.write(&path, false).unwrap();
    let good = serde_json::to_value(&host.file).unwrap();
    let relay = &good["ways"][0];
    let derp = &good["ways"][1];
    let secrets = &[
        pair.connect_token(),
        host.file.operator_seed.as_str(),
        "testonly-invalid",
    ];
    let other = ticket(&Identity::from_seed(&[2; 32]));
    refused(
        make(&pair, &other, &id).unwrap_err(),
        "host ways",
        "another node",
        secrets,
    );
    let many: Vec<_> = (0..9)
        .map(|i| {
            let mut way = relay.clone();
            way["name"] = json!(format!("pair{i}"));
            way
        })
        .collect();
    for (field, value, why) in [
        ("/version", json!(2), "version"),
        ("/name", json!("UPPER"), "host name"),
        ("/operator_seed", json!("testonly-invalid"), "operator seed"),
        ("/node", json!("00".repeat(32)), "node key"),
        ("/ways", json!([]), "1 to 8"),
        ("/ways", json!(many), "1 to 8"),
        ("/ways", json!([relay, relay]), "twice"),
        ("/ways", json!([derp, derp]), "twice"),
        (
            "/ways/0/url",
            json!("https://testonly-invalid@host.example"),
            "relay URL",
        ),
        ("/ways/0/url", json!("relay.example"), "relay URL"),
        ("/ways/0/name", json!("bad/name"), "pair name"),
        (
            "/ways/0/connect_token",
            json!("testonly-invalid token"),
            "connect token",
        ),
        (
            "/ways/0/connect_token",
            json!("layer1+testonly-invalid"),
            "connect token",
        ),
        (
            "/ways/1/ticket",
            json!("derp:testonly-invalid"),
            "DERP ticket",
        ),
        ("/ways/1/ticket", json!(other.to_string()), "another node"),
        ("/ways/1/kind", json!("testonly-invalid"), "field"),
        ("", json!(null), "field"),
        ("/ways/0", json!(null), "field"),
        ("/ways/1", json!(null), "field"),
    ] {
        let mut doc = good.clone();
        let slot = doc.pointer_mut(field).unwrap();
        if value.is_null() {
            slot["testonly-invalid"] = json!(true);
        } else {
            *slot = value;
        }
        let body = doc.to_string();
        fs::write(&path, &body).unwrap();
        refused(
            HostWays::read(&path).unwrap_err(),
            "part.json",
            why,
            secrets,
        );
        let text = format!("layer-ways1+\n{}", BASE64.encode(body));
        refused(
            HostWays::from_text(&text).unwrap_err(),
            "ways text",
            why,
            secrets,
        );
    }
    let key = node.operators()[0].hex();
    for (doc, why) in [
        (json!({"version":2,"operators":[key]}), "version"),
        (
            json!({"version":1,"operators":[key],"operator_seed":secrets[1]}),
            "field",
        ),
        (json!({"version":1,"operators":[]}), "at least one"),
        (
            json!({"version":1,"operators":["testonly-invalid"]}),
            "operator key",
        ),
        (json!({"version":1,"operators":[key,key]}), "twice"),
    ] {
        fs::write(&path, doc.to_string()).unwrap();
        refused(
            NodeWays::read(&path).unwrap_err(),
            "part.json",
            why,
            secrets,
        );
    }
    let line = host.text().unwrap();
    for (text, why) in [
        (line.replace("ways1+", "ways2+"), "mark"),
        (line.replace("layer-ways1+", "ways1+"), "mark"),
        (line["layer-ways1+\n".len()..].to_string(), "mark"),
        (line.replace('\n', "\n="), "base64url"),
        (format!("{}\n{}", &line[..40], &line[40..]), "base64url"),
        (format!("{line}="), "base64url"),
        (
            format!("layer-ways1+{}", "!".repeat(TEXT_LIMIT)),
            "too large",
        ),
        ("layer-ways1+_w".into(), "UTF-8"),
        ("layer-ways1+ew".into(), "JSON"),
    ] {
        refused(
            HostWays::from_text(&text).unwrap_err(),
            "ways text",
            why,
            secrets,
        );
    }
}

/// No released podnet sends the text to a relay: the mark stops v0.4.0-beta.31,
/// and the line break stops the older ones. The reader of a plain token, which is
/// the code of beta.31, refuses it, with the break and with none.
#[test]
fn no_reader_of_a_plain_token_takes_the_text() {
    let dir = tempfile::tempdir().unwrap();
    let (_, id, host, _) = parts(dir.path());
    let text = host.text().unwrap();
    let (mark, word) = text.split_once('\n').unwrap();
    assert_eq!(mark, "layer-ways1+");
    assert!(!word.contains(char::is_whitespace));
    let in_json: Value = serde_json::from_str(&json!({ "token": text }).to_string()).unwrap();
    for copy in [
        text.clone(),
        in_json["token"].as_str().unwrap().to_string(),
        format!("{mark}{word}"),
        format!("{mark} {word}"),
        format!("  {mark}\r\n{word}\r\n"),
    ] {
        assert!(HostWays::is_text(&copy));
        assert_eq!(HostWays::from_text(&copy).unwrap().node(), id.public());
        let error = relay::read_token(&copy).unwrap_err();
        assert_eq!(code_of(&error), 78);
        assert!(!format!("{error:#}").contains(word));
    }
    assert_eq!(crate::report::mask(word), "<hidden>");
}

#[test]
fn both_files_need_private_regular_paths() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, host, node) = parts(dir.path());
    for operator in [true, false] {
        let write = |path: &Path, replace| {
            if operator {
                host.write(path, replace)
            } else {
                node.write(path, replace)
            }
        };
        let read = |path: &Path| {
            if operator {
                HostWays::read(path).map(drop)
            } else {
                NodeWays::read(path).map(drop)
            }
        };
        let path = dir.path().join(operator.to_string());
        let link = path.with_extension("link");
        assert_eq!(code_of(&read(&path).unwrap_err()), 66);
        write(&path, false).unwrap();
        let meta = fs::metadata(&path).unwrap();
        assert_eq!(meta.mode() & 0o7777, 0o600);
        symlink(&path, &link).unwrap();
        for (file, replace, code) in [(&path, false, 64), (&link, false, 64), (&link, true, 78)] {
            assert_eq!(code_of(&write(file, replace).unwrap_err()), code);
        }
        assert_eq!(code_of(&read(&link).unwrap_err()), 78);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(code_of(&read(&path).unwrap_err()), 78);
        write(&path, true).unwrap();
        let new = fs::metadata(&path).unwrap();
        assert_ne!(new.ino(), meta.ino());
        assert_eq!(new.mode() & 0o7777, 0o600);
        read(&path).unwrap();
        fs::write(&path, " ".repeat(LIMIT + 1)).unwrap();
        assert_eq!(code_of(&read(&path).unwrap_err()), 78);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
}

#[test]
fn only_the_pair_reader_accepts_the_single_relay_part() {
    let dir = tempfile::tempdir().unwrap();
    let (mut pair, _, host, _) = parts(dir.path());
    let path = dir.path().join("operator");
    for layer in [false, true] {
        pair.state_layer(layer);
        relay::write_operator_file(&pair, &path, true).unwrap();
        let old = relay::read_operator_file(&path).unwrap();
        assert!(old.connect_token() == pair.connect_token());
        assert_eq!(old.layer, Some(layer));
        for error in [
            HostWays::read(&path).unwrap_err(),
            NodeWays::read(&path).unwrap_err(),
            HostWays::from_text(&pair.connect_token_text()).unwrap_err(),
        ] {
            assert_eq!(code_of(&error), 78);
            assert!(!format!("{error:#}").contains(pair.connect_token()));
        }
    }
    host.write(&path, true).unwrap();
    assert_eq!(
        code_of(&relay::read_operator_file(&path).err().unwrap()),
        78
    );
}

#[tokio::test]
async fn both_ends_check_the_peer_key() {
    use relay::{CarryError, Handler, SessionId};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let dir = tempfile::tempdir().unwrap();
    let (pair, id, host, node) = parts(dir.path());
    let stranger = Identity::from_seed(&[3; 32]);
    let (other, _) = make(&pair, &ticket(&id), &id).unwrap();
    let path = dir.path().join("operators");
    let keys = [host.seal().public().hex(), other.seal().public().hex()];
    node.write(&path, false).unwrap();
    fs::write(&path, json!({"version":1,"operators":keys}).to_string()).unwrap();
    let both = NodeWays::read(&path).unwrap();
    for (client, list, server, ok) in [
        (&host, &node, &id, true),
        (&other, &both, &id, true),
        (&other, &node, &id, false),
        (&host, &node, &stranger, false),
    ] {
        let op = client.seal();
        let far = list.seal(server);
        let (target, mut incoming) = relay::channel(1);
        let handler = relay::layered(relay::sealed(target, &far));
        let leg = handler
            .open(SessionId::parse(&[b'a'; 32]).unwrap())
            .await
            .unwrap();
        let (mut app, end) = tokio::io::duplex(1024);
        let settings = relay::Resume::default()
            .settings(Default::default())
            .unwrap();
        let session = relay::carry_sealed(
            leg,
            end,
            settings,
            |_| async { pod_session::resume::Next::Stop("no other leg".into()) },
            &op,
        );
        let exchange = async {
            if ok {
                let (_, mut stream) = incoming.recv().await.unwrap();
                app.write_u8(7).await.unwrap();
                assert_eq!(stream.read_u8().await.unwrap(), 7);
                stream.write_u8(9).await.unwrap();
                assert_eq!(app.read_u8().await.unwrap(), 9);
                app.shutdown().await.unwrap();
                stream.shutdown().await.unwrap();
            }
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(session, exchange)
        })
        .await
        .unwrap();
        if ok {
            result.unwrap();
        } else {
            let Err(CarryError::Channel(error)) = result else {
                panic!("expected a refusal: {result:?}")
            };
            assert_eq!(code_of(&relay::e2e_fault(error)), 77);
            assert!(incoming.try_recv().is_err());
        }
        let client_keys = client.keys();
        let node_keys = list.keys(server);
        assert_eq!(client_keys.me.public(), op.public());
        assert_eq!(node_keys.me.public(), far.public());
        assert_eq!(
            (client_keys.allows)(&far.public()),
            server.public() == id.public()
        );
        assert_eq!(
            (node_keys.allows)(&op.public()),
            list.operators().contains(&op.public())
        );
        assert!(!(node_keys.allows)(&stranger.public()));
    }
}
