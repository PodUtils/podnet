//! `podnet warp delete` and `warp export --delete` (T-911, GitHub #1047): no
//! command about the saved device registers a new one, and a device that the
//! service no longer has can be deleted.

use super::*;

/// The API at a port that nothing listens on.
fn no_answer() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}

/// An API that answers each request with 500.
fn fails() -> String {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0u8; 4096]);
            let _ = stream.write_all(
                b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    base
}

/// Change the stored record at `path`.
fn change(path: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut record = stored(path);
    edit(&mut record);
    // The mode of the file stays 0600.
    std::fs::write(path, record.to_string()).unwrap();
}

fn both(out: &Output) -> String {
    format!("{}{}", text(&out.stdout), text(&out.stderr))
}

#[test]
fn warp_stand_in_delete_registers_nothing() {
    test_host::need_loopback!();
    /// What answers the delete.
    enum Service {
        Has,
        Gone,
        Silent,
        Fails,
    }
    use Service::*;
    let enrolled: fn(&mut serde_json::Value) = |_| ();
    let created: fn(&mut serde_json::Value) = |record| record["state"] = "created".into();
    let no_token: fn(&mut serde_json::Value) = |record| record["device"]["token"] = "".into();
    let bad_token: fn(&mut serde_json::Value) = |record| record["device"]["token"] = "bad".into();
    let gone = "stand-in-device-1: the service has no such device; local file removed";
    let refused =
        "stand-in-device-1: the service refused the credentials (401); local file removed";
    // The record, the service, the exit code, the DELETE requests that the
    // stand-in gets, and a part of the output.
    let rows = [
        ("enrolled", enrolled, Has, 0, 1, "deleted"),
        ("created", created, Has, 0, 1, "deleted"),
        ("enrolled", enrolled, Gone, 0, 1, gone),
        ("created", created, Gone, 0, 1, gone),
        ("bad token", bad_token, Has, 0, 1, refused),
        ("enrolled", enrolled, Silent, 69, 0, ""),
        ("created", created, Silent, 69, 0, ""),
        ("enrolled", enrolled, Fails, 69, 0, "500"),
        ("no token", no_token, Has, 78, 0, "no token"),
    ];
    for (n, (record, edit, service, code, deletes, says)) in rows.into_iter().enumerate() {
        let row = format!("row {n}, {record}");
        let world = World::new();
        ok(&world.warp(&["register"]), &row);
        let path = world.identity();
        if matches!(service, Gone) {
            let saved = std::fs::read(&path).unwrap();
            ok(&world.warp(&["delete"]), &row);
            podnet::warp::write_private_file(&path, &saved).unwrap();
        }
        change(&path, edit);
        let before = file_text(&path);
        let asked = |method| world.api.asked(method);
        let (posts, patches, had) = (asked("POST"), asked("PATCH"), asked("DELETE"));
        let out = match service {
            Has | Gone => world.warp(&["delete"]),
            Silent => world.warp_at(&no_answer(), &["delete"], None),
            Fails => world.warp_at(&fails(), &["delete"], None),
        };
        let said = both(&out);
        assert_eq!(out.status.code(), Some(code), "{row}: {said}");
        assert!(said.contains(says), "{row}: {said}");
        assert_eq!(asked("DELETE"), had + deletes, "{row}");
        assert_eq!(asked("POST"), posts, "{row}: a new device");
        assert_eq!(asked("PATCH"), patches, "{row}: an enrolment");
        assert_eq!(path.exists(), code != 0, "{row}: the file");
        if code == 0 {
            let left = usize::from(says == refused);
            assert_eq!(world.api.devices(), left, "{row}");
        } else {
            assert_eq!(file_text(&path), before, "{row}: the file stays as it was");
        }
    }
}

/// The device is gone then, and the file is of no use: the error names it.
#[cfg(unix)]
#[test]
fn warp_stand_in_delete_names_a_file_that_stays() {
    use std::os::unix::fs::PermissionsExt as _;
    test_host::need_loopback!();
    // SAFETY: geteuid has no precondition.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipping: root can remove each file");
        return;
    }
    let world = World::new();
    ok(&world.warp(&["register"]), "register");
    let mode = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(world.dir.path(), mode).unwrap();
    };
    mode(0o500);
    let out = world.warp(&["delete"]);
    mode(0o700);
    let said = both(&out);
    assert_eq!(out.status.code(), Some(71), "{said}");
    assert!(
        said.contains(world.identity().to_str().unwrap()) && said.contains("the device is deleted"),
        "{said}"
    );
    assert_eq!(world.api.devices(), 0);
}

/// With no `--identity`: clap refuses that flag together with `--ephemeral`.
#[test]
fn warp_stand_in_a_command_about_the_saved_device_refuses_ephemeral() {
    test_host::need_loopback!();
    let world = World::new();
    for args in [
        &["delete"][..],
        &["status"],
        &["license", "stand-in-key"],
        &["rotate"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["warp", "--no-proxy", "--ephemeral"])
            .args(args)
            .env("PODNET_WARP_API", format!("http://{}", world.served.addr()))
            .env("PODNET_STATE_DIR", world.dir.path().join("state"))
            .env("PODNET_RUN_DIR", world.dir.path().join("run"))
            .env_remove("PODNET_ERROR_PROGRAM")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let said = both(&out);
        assert_eq!(out.status.code(), Some(64), "{args:?}: {said}");
        assert!(said.contains("are for a saved one"), "{args:?}: {said}");
        assert_eq!(world.api.asked("POST"), 0, "{args:?}: a new device");
    }
}

/// The stand-in behind a door that holds the first request until the test sends
/// to the second channel. The first channel tells of the request.
fn holds(
    world: &World,
    request: &'static [u8],
) -> (
    String,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    use std::io::{Read as _, Write as _};
    let api = world.served.addr();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tell, asked) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (n, near) in listener.incoming().flatten().enumerate() {
            let (mut near, mut far) = (near, std::net::TcpStream::connect(api).unwrap());
            let mut head = [0u8; 4096];
            let got = near.read(&mut head).unwrap();
            if n == 0 {
                assert!(head[..got].starts_with(request), "the first request");
                tell.send(()).unwrap();
                let _ = wait.recv();
            }
            far.write_all(&head[..got]).unwrap();
            let (mut from, mut to) = (near.try_clone().unwrap(), far.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut from, &mut to));
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut far, &mut near);
                let _ = near.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    (base, asked, release)
}

/// The names in the directory of the world, for a file that a command leaves.
fn left(world: &World) -> Vec<String> {
    let entries = std::fs::read_dir(world.dir.path()).unwrap();
    let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name.ends_with(".del")).collect()
}

/// A program with no lock (`mv`, a restore) replaces the file while the service
/// answers. The new file stays, and the command says so.
#[test]
fn warp_stand_in_a_file_that_replaces_the_saved_device_stays() {
    test_host::need_loopback!();
    let rows: [(&[&str], &'static [u8], i32, &str); 2] = [
        (&["delete"], b"DELETE ", 71, "another program replaced"),
        (
            &["license", "stand-in-key"],
            b"PUT ",
            0,
            "set on the device stand-in-device-1",
        ),
    ];
    for (args, request, code, says) in rows {
        let world = World::new();
        ok(&world.warp(&["register"]), "register");
        let path = world.identity();
        let (base, asked, release) = holds(&world, request);
        let out = std::thread::scope(|scope| {
            let running = scope.spawn(|| world.warp_at(&base, args, None));
            let wait = std::time::Duration::from_secs(20);
            asked.recv_timeout(wait).expect("the request");
            let mut other = stored(&path);
            other["device"]["id"] = "another-device".into();
            podnet::warp::write_private_file(&path, other.to_string().as_bytes()).unwrap();
            release.send(()).unwrap();
            running.join().unwrap()
        });
        let said = both(&out);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {said}");
        assert!(said.contains(says), "{args:?}: {said}");
        assert_eq!(stored(&path)["device"]["id"], "another-device", "{args:?}");
        assert!(left(&world).is_empty(), "{args:?}: {:?}", left(&world));
    }
}

/// A command that starts while the `DELETE` has no answer waits for the end of
/// the delete. It does not use the device that goes, and the delete does not
/// remove a file that the command writes.
#[test]
fn warp_stand_in_a_command_during_a_delete_waits_for_its_end() {
    test_host::need_loopback!();
    let wg = |world: &World| world.dir.path().join("wg.json").display().to_string();
    // The second command, its exit code, and the devices that it registers.
    let rows: [(&[&str], i32, usize); 5] = [
        (&["status"], 66, 0),
        (&["license", "stand-in-key"], 66, 0),
        (&["rotate"], 66, 0),
        (&["register"], 0, 1),
        (&["export", "--new", "--out", "-"], 0, 1),
    ];
    for (second, code, new) in rows {
        let world = World::new();
        world.api.serve_key("c3RhbmQtaW4tcGVlci1rZXk=");
        let device = wg(&world);
        let export = second[0] == "export";
        let of_file: &[&str] = &["--export-identity", &device];
        let (first, delete) = match export {
            true => (vec!["export", "--out", "-"], vec!["export", "--delete"]),
            false => (vec!["register"], vec!["delete"]),
        };
        let with = |args: &[&str]| -> Output {
            match export {
                true => world.warp(&[args, of_file].concat()),
                false => world.warp(args),
            }
        };
        ok(&with(&first), "the first device");
        let path = match export {
            true => std::path::PathBuf::from(&device),
            false => world.identity(),
        };
        let was = stored(&path);
        let posts = world.api.asked("POST");
        let (base, asked, release) = holds(&world, b"DELETE ");
        let (deleted, out) = std::thread::scope(|scope| {
            let deleting = scope.spawn(|| match export {
                true => world.warp_at(&base, &[&delete[..], of_file].concat(), None),
                false => world.warp_at(&base, &delete, None),
            });
            let wait = std::time::Duration::from_secs(20);
            asked.recv_timeout(wait).expect("the DELETE");
            let running = scope.spawn(|| with(second));
            // Time for the fault: with no lock the command ends in it. The
            // end state below does not depend on this time.
            let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !running.is_finished() && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            release.send(()).unwrap();
            (deleting.join().unwrap(), running.join().unwrap())
        });
        ok(&deleted, &format!("{second:?}: the delete"));
        assert_eq!(out.status.code(), Some(code), "{second:?}: {}", both(&out));
        assert_eq!(world.api.asked("POST"), posts + new, "{second:?}");
        assert_eq!(path.exists(), new == 1, "{second:?}: the file");
        assert!(left(&world).is_empty(), "{second:?}: {:?}", left(&world));
        if new == 1 {
            // The stand-in can give the id of the deleted device again.
            assert_ne!(stored(&path), was, "{second:?}: the new device");
            assert_eq!(world.api.devices(), 1, "{second:?}");
        }
    }
}

#[test]
fn warp_stand_in_status_license_and_rotate_register_no_device() {
    test_host::need_loopback!();
    let world = World::new();
    ok(&world.warp(&["register"]), "register");
    let path = world.identity();
    let whole = std::fs::read(&path).unwrap();
    let edits: [fn(&mut serde_json::Value); 2] = [
        |record| record["state"] = "created".into(),
        |record| record["device"]["tunnel_type"] = "wireguard".into(),
    ];
    for edit in edits {
        std::fs::write(&path, &whole).unwrap();
        change(&path, edit);
        let before = file_text(&path);
        let asked = (world.api.asked("POST"), world.api.asked("PATCH"));
        for args in [&["status"][..], &["license", "stand-in-key"], &["rotate"]] {
            let out = world.warp(args);
            let said = both(&out);
            assert_eq!(out.status.code(), Some(78), "{args:?}: {said}");
            assert!(said.contains("podnet warp register"), "{args:?}: {said}");
            let now = (world.api.asked("POST"), world.api.asked("PATCH"));
            assert_eq!(now, asked, "{args:?}");
            assert_eq!(file_text(&path), before, "{args:?}");
        }
    }
}

#[test]
fn warp_stand_in_export_delete_ends_when_the_device_is_gone() {
    test_host::need_loopback!();
    let world = World::new();
    world.api.serve_key("c3RhbmQtaW4tcGVlci1rZXk=");
    let device = world.dir.path().join("wg.json");
    let config = world.dir.path().join("wg.conf");
    let (device_arg, config_arg) = (device.to_str().unwrap(), config.to_str().unwrap());
    let export = ["export", "--export-identity", device_arg];
    let make = [&export[..], &["--out", config_arg]].concat();
    let delete = [&export[..], &["--delete"]].concat();
    ok(&world.warp(&make), "export");
    let saved = std::fs::read(&device).unwrap();

    let out = world.warp_at(&no_answer(), &delete, None);
    assert_eq!(out.status.code(), Some(69), "{}", both(&out));
    assert!(device.exists(), "no answer: the file stays");

    let out = world.warp(&delete);
    ok(&out, "the service has it");
    assert!(both(&out).contains("is deleted"), "{}", both(&out));
    assert!(!device.exists());

    let out = world.warp(&delete);
    assert_eq!(out.status.code(), Some(66), "{}", both(&out));
    assert!(both(&out).contains("no exported device"), "{}", both(&out));

    podnet::warp::write_private_file(&device, &saved).unwrap();
    let out = world.warp(&delete);
    ok(&out, "the service does not have it");
    assert!(
        both(&out).contains("the service has no such device; local file removed"),
        "{}",
        both(&out)
    );
    assert!(!device.exists());
    assert_eq!(world.api.asked("POST"), 1, "one device");
}

#[test]
fn warp_saved_device_refusals() {
    test_host::need_loopback!();
    let world = World::new();
    ok(&world.warp(&["register"]), "register");
    let mut faults = Vec::new();
    for status in [401, 403, 404, 429, 503] {
        let api = format!("http://{}", refusing_api(status));
        let code = match status {
            401 | 403 | 404 => 77,
            429 => 75,
            _ => 69,
        };
        for args in [
            &["status"][..],
            &["status", "--json"],
            &["rotate"],
            &["license", "ABCDEFGH-12345678-ABCDEFGH"],
        ] {
            let out = world.warp_at(&api, args, None);
            let line = text(&out.stderr);
            let http = format!("HTTP {status}");
            if out.status.code() != Some(code)
                || line.lines().count() != 1
                || line.matches(&http).count() != 1
                || !line.contains(world.identity().to_str().unwrap())
                || !line.contains(if code == 77 {
                    "podnet warp register"
                } else {
                    "try again"
                })
            {
                faults.push(format!("{args:?} {status}: {:?} {line}", out.status.code()));
            }
            if args.contains(&"--json") {
                let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
                if doc["detail"].as_str().unwrap().matches(&http).count() != 1 {
                    faults.push(doc.to_string());
                }
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn warp_export_check_requires_a_handshake() {
    test_host::need_loopback!();
    let world = World::new();
    use base64::Engine as _;
    world
        .api
        .serve_key(&base64::engine::general_purpose::STANDARD.encode([9u8; 32]));
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = silent.local_addr().unwrap().to_string();
    let out = world.warp(&[
        "export",
        "--check",
        "--endpoint",
        &addr,
        "--probe",
        "127.0.0.1:1",
    ]);
    let said = both(&out);
    assert_eq!(out.status.code(), Some(69), "{said}");
    assert!(
        said.contains("UDP") && said.contains(&addr) && said.contains("handshake"),
        "{said}"
    );
    assert!(!said.contains("--new") && !said.contains("dead"), "{said}");
    assert_eq!(said.trim().lines().count(), 1, "{said}");
}
