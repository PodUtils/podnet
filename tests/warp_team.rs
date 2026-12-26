//! T-003 (GitHub #149): `warp register --team-token` against the API
//! stand-in of `pod-testkit` on the loopback. The token goes on the
//! `POST /reg` of a new device only, as `CF-Access-Jwt-Assertion`. It is
//! in no file and in no log line. Each refusal has its exit code.

mod test_host;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use pod_testkit::stand;

const ASSERTION: &str = "cf-access-jwt-assertion";
const DOMAIN: &str = "team-a.cloudflareaccess.com";
/// The key of the front door in each record. No test opens a session.
const DOOR_KEY: &str = "-----BEGIN PUBLIC KEY-----\nAA==\n-----END PUBLIC KEY-----\n";

/// `METHOD PATH` of each request, and the value of its assertion header.
type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// The stand-in API, with a log of the assertion header of each request
/// and a switch that refuses each `POST` with 403.
struct World {
    api: stand::warp::Api,
    served: stand::Stand,
    /// `METHOD PATH` and the value of the assertion header.
    seen: Seen,
    refuse: Arc<AtomicBool>,
    dir: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        World::changed("", "")
    }

    /// The stand-in with `from` replaced by `to` in each answer.
    fn changed(from: &'static str, to: &'static str) -> World {
        let api = stand::warp::Api::new(DOOR_KEY, "192.0.2.1", "2001:db8::1");
        // The names and the types of a real answer for a team (T-953).
        api.serve_team("Example Org");
        let seen: Seen = Arc::default();
        let refuse = Arc::new(AtomicBool::new(false));
        let inner = api.handler();
        let (log, no) = (seen.clone(), refuse.clone());
        let served = stand::http(move |request: &stand::Request| {
            let line = format!("{} {}", request.method, request.target);
            let assertion = request.header(ASSERTION).map(str::to_string);
            log.lock().unwrap().push((line, assertion));
            if request.method == "POST" && no.load(Ordering::SeqCst) {
                return stand::Answer::new(403, r#"{"success":false,"errors":[{"code":1000}]}"#);
            }
            let mut answer = inner(request);
            if !from.is_empty() {
                let body = String::from_utf8_lossy(&answer.body).replace(from, to);
                answer.body = body.into_bytes();
            }
            answer
        })
        .unwrap();
        let dir = test_host::private_dir().unwrap();
        podnet::state::make_dirs(&dir.path().join("run")).unwrap();
        World {
            api,
            served,
            seen,
            refuse,
            dir,
        }
    }

    fn identity(&self) -> PathBuf {
        self.dir.path().join("warp.json")
    }

    /// `podnet -vv warp ARGS` with the API of the stand-in and `env`.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_podnet"));
        command
            .args(["-vv", "warp", "--no-proxy"])
            .args(args)
            .env("PODNET_WARP_API", format!("http://{}", self.served.addr()))
            .env("PODNET_STATE_DIR", self.dir.path().join("state"))
            .env("PODNET_RUN_DIR", self.dir.path().join("run"))
            .env_remove("PODNET_WARP_TEAM_TOKEN")
            .env_remove("PODNET_WARP_TEAM_TOKEN_FILE")
            .env_remove("PODNET_WARP_TEAM_SNI")
            .env_remove("PODNET_ERROR_PROGRAM")
            .stdin(std::process::Stdio::null());
        for (key, value) in env {
            command.env(key, value);
        }
        command.output().unwrap()
    }

    /// `podnet -vv warp --identity FILE ARGS`.
    fn warp(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let identity = self.identity();
        let mut all = vec!["--identity", identity.to_str().unwrap()];
        all.extend_from_slice(args);
        self.run(&all, env)
    }

    fn seen(&self) -> Vec<(String, Option<String>)> {
        self.seen.lock().unwrap().clone()
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn code(out: &Output) -> Option<i32> {
    out.status.code()
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A team token of `DOMAIN` that expires at `exp`.
fn token(exp: i64) -> String {
    let payload = format!(
        r#"{{"iss":"https://{DOMAIN}","aud":["aud-of-the-team"],"exp":{exp},"sub":"device"}}"#
    );
    format!(
        "{}.{}.{}",
        b64(br#"{"alg":"RS256","kid":"k1"}"#),
        b64(payload.as_bytes()),
        b64(b"a-made-up-signature-of-the-stand-in")
    )
}

fn later() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    i64::try_from(now).unwrap() + 3600
}

/// Each file under `dir`, with its text.
fn files_under(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else {
            let body =
                String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).into_owned();
            out.push((path, body));
        }
    }
    out
}

#[test]
fn a_team_token_goes_on_the_post_of_a_new_device_only() {
    test_host::need_loopback!();
    let world = World::new();
    let secret = token(later());
    let out = world.warp(&["register", "--team-token", &secret], &[]);
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert_eq!(code(&out), Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!("team        {DOMAIN}")),
        "{stdout}"
    );
    assert!(stderr.contains("enrolled a managed device"), "{stderr}");
    let seen = world.seen();
    let posts: Vec<_> = seen
        .iter()
        .filter(|(l, _)| l.starts_with("POST "))
        .collect();
    assert_eq!(posts.len(), 1, "{seen:?}");
    assert_eq!(posts[0].1.as_deref(), Some(secret.as_str()));
    for (line, assertion) in seen.iter().filter(|(l, _)| !l.starts_with("POST ")) {
        assert!(assertion.is_none(), "{line} carried the team token");
    }
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(world.identity()).unwrap()).unwrap();
    assert_eq!(stored["team"]["domain"], DOMAIN);
    assert!(stored["team"]["enrolled_at"].as_u64().unwrap() > 0);
    assert!(stored["device"]["tunnel_type"] == "masque");
    let account = &stored["device"]["account"];
    assert_eq!(account["managed"], "not_api_managed");
    assert_eq!(account["organization"], "Example Org");
    // The answer holds a code that lifts the policy of the team.
    assert!(!format!("{stdout}{stderr}").contains("stand-in-override-code"));

    // The second run: the saved device; the token has no effect, and no
    // request carries it. status keeps the record and shows it.
    let out = world.warp(&["register", "--team-token", &secret], &[]);
    let stderr2 = text(&out.stderr);
    assert_eq!(code(&out), Some(0), "{stderr2}");
    assert!(
        stderr2.contains("the team token has no effect"),
        "{stderr2}"
    );
    let out = world.warp(&["status", "--json"], &[]);
    let status = text(&out.stdout);
    assert_eq!(code(&out), Some(0), "{status}{}", text(&out.stderr));
    let doc: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(doc["team"]["domain"], DOMAIN, "{status}");
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(world.identity()).unwrap()).unwrap();
    assert_eq!(stored["team"]["domain"], DOMAIN, "status kept the record");
    assert_eq!(world.api.asked("POST"), 1);
    let carried = world.seen().iter().filter(|(_, a)| a.is_some()).count();
    assert_eq!(carried, 1);

    // A team device has no license of its own: 78 and no request.
    let before = world.seen().len();
    let out = world.warp(&["license", "ABCDEFGH-12345678-ABCDEFGH"], &[]);
    assert_eq!(code(&out), Some(78), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("team device has no license"));
    assert_eq!(world.seen().len(), before, "no request of license");

    // The token is in no file and in no line of the output.
    for (path, body) in files_under(world.dir.path()) {
        assert!(
            !body.contains(&secret),
            "{} holds the token",
            path.display()
        );
    }
    for output in [&stdout, &stderr, &stderr2, &status] {
        assert!(!output.contains(&secret), "the output holds the token");
    }
}

#[test]
fn a_team_token_of_the_variable_or_a_file_enrols_and_the_sni_is_kept() {
    test_host::need_loopback!();
    let secret = token(later());
    // The variable.
    let world = World::new();
    let out = world.warp(&["register"], &[("PODNET_WARP_TEAM_TOKEN", &secret)]);
    assert_eq!(code(&out), Some(0), "{}", text(&out.stderr));
    assert_eq!(world.seen()[0].1.as_deref(), Some(secret.as_str()));
    // A file of mode 0600, and --team-sni into the record.
    let world = World::new();
    let file = world.dir.path().join("team.jwt");
    test_host::write_private(&file, format!("{secret}\n")).unwrap();
    set_mode(&file, 0o600);
    let out = world.warp(
        &[
            "register",
            "--team-token-file",
            file.to_str().unwrap(),
            "--team-sni",
            "door.example.net",
        ],
        &[],
    );
    assert_eq!(code(&out), Some(0), "{}", text(&out.stderr));
    assert_eq!(world.seen()[0].1.as_deref(), Some(secret.as_str()));
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(world.identity()).unwrap()).unwrap();
    assert_eq!(stored["team"]["sni"], "door.example.net");
}

/// T-953 (GitHub #1075): a field of the answer that podnet does not need
/// costs a warning and never the device, which the service holds already.
#[test]
fn a_field_of_an_unknown_form_never_costs_the_device() {
    test_host::need_loopback!();
    for (from, to) in [
        (r#""managed":"not_api_managed""#, r#""managed":true"#),
        (r#""managed":"not_api_managed""#, r#""managed":{"by":7}"#),
        (r#""ports":[443,500,1701,4500]"#, r#""ports":"any""#),
        (r#""organization":"Example Org""#, r#""organization":null"#),
    ] {
        let world = World::changed(from, to);
        let secret = token(later());
        let out = world.warp(&["register", "--team-token", &secret], &[]);
        let stderr = text(&out.stderr);
        assert_eq!(code(&out), Some(0), "{to}: {stderr}");
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(world.identity()).unwrap()).unwrap();
        assert_eq!(stored["device"]["id"], "stand-in-device-1", "{to}");
        assert_eq!(world.api.devices(), 1, "{to}: one device");
        assert!(!stderr.contains("stand-in-token"), "{to}: {stderr}");
    }
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A case of the table: what the run gives, the exit code, a word of the
/// line, and whether a request reached the API.
struct Case {
    what: &'static str,
    args: Vec<String>,
    env: Vec<(&'static str, String)>,
    /// Give `--identity FILE` before the arguments.
    identity: bool,
    refuse: bool,
    code: i32,
    word: &'static str,
    requests: bool,
}

// Each refusal of a team token: 64 for a usage error, 66 and 71 for the
// file, 78 for a token that cannot be used (before any request), 69 for a
// refusal of the API.
#[test]
fn each_refusal_of_a_team_token_has_its_exit_code() {
    test_host::need_loopback!();
    let good = token(later());
    let expired = token(1_700_000_000);
    let probe = World::new();
    let loose = probe.dir.path().join("loose.jwt");
    std::fs::write(&loose, &good).unwrap();
    set_mode(&loose, 0o644);
    let private = probe.dir.path().join("private.jwt");
    std::fs::write(&private, &good).unwrap();
    set_mode(&private, 0o600);
    let missing = probe.dir.path().join("missing.jwt");
    let s = |v: &str| v.to_string();
    let path = |p: &Path| p.to_str().unwrap().to_string();
    let cases = vec![
        Case {
            what: "expired",
            args: vec![s("register"), s("--team-token"), expired.clone()],
            env: vec![],
            identity: true,
            refuse: false,
            code: 78,
            word: "expired at Tue, 14 Nov 2023 22:13:20 GMT",
            requests: false,
        },
        Case {
            what: "malformed",
            args: vec![s("register"), s("--team-token"), s("not-a-jwt")],
            env: vec![],
            identity: true,
            refuse: false,
            code: 78,
            word: "three parts",
            requests: false,
        },
        Case {
            what: "two forms",
            args: vec![
                s("register"),
                s("--team-token"),
                good.clone(),
                s("--team-token-file"),
                path(&private),
            ],
            env: vec![],
            identity: true,
            refuse: false,
            code: 64,
            word: "give one of them",
            requests: false,
        },
        Case {
            what: "a flag and the variable of the file",
            args: vec![s("register"), s("--team-token"), good.clone()],
            env: vec![("PODNET_WARP_TEAM_TOKEN_FILE", path(&private))],
            identity: true,
            refuse: false,
            code: 64,
            word: "give one of them",
            requests: false,
        },
        Case {
            what: "ephemeral",
            args: vec![
                s("--ephemeral"),
                s("register"),
                s("--team-token"),
                good.clone(),
            ],
            env: vec![],
            identity: false,
            refuse: false,
            code: 64,
            word: "a team device is kept",
            requests: false,
        },
        Case {
            what: "no state directory",
            args: vec![s("register")],
            env: vec![
                ("PODNET_WARP_TEAM_TOKEN", good.clone()),
                ("PODNET_STATE_DIR", s("none")),
            ],
            identity: false,
            refuse: false,
            code: 64,
            word: "give --identity PATH",
            requests: false,
        },
        Case {
            what: "sni alone",
            args: vec![s("register"), s("--team-sni"), s("door.example.net")],
            env: vec![],
            identity: true,
            refuse: false,
            code: 64,
            word: "goes with --team-token",
            requests: false,
        },
        Case {
            what: "sni not a name",
            args: vec![
                s("register"),
                s("--team-token"),
                good.clone(),
                s("--team-sni"),
                s("door:443"),
            ],
            env: vec![],
            identity: true,
            refuse: false,
            code: 64,
            word: "not a DNS name",
            requests: false,
        },
        Case {
            what: "missing file",
            args: vec![s("register"), s("--team-token-file"), path(&missing)],
            env: vec![],
            identity: true,
            refuse: false,
            code: 66,
            word: "does not exist",
            requests: false,
        },
        Case {
            what: "loose file",
            args: vec![s("register"), s("--team-token-file"), path(&loose)],
            env: vec![],
            identity: true,
            refuse: false,
            code: 71,
            word: "chmod 600",
            requests: false,
        },
        Case {
            what: "refused by the API",
            args: vec![s("register"), s("--team-token"), good.clone()],
            env: vec![],
            identity: true,
            refuse: true,
            code: 69,
            word: DOMAIN,
            requests: true,
        },
    ];
    for case in cases {
        let world = World::new();
        world.refuse.store(case.refuse, Ordering::SeqCst);
        let args: Vec<&str> = case.args.iter().map(String::as_str).collect();
        let env: Vec<(&str, &str)> = case.env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let out = if case.identity {
            world.warp(&args, &env)
        } else {
            world.run(&args, &env)
        };
        let stderr = text(&out.stderr);
        assert_eq!(code(&out), Some(case.code), "{}: {stderr}", case.what);
        assert!(stderr.contains(case.word), "{}: {stderr}", case.what);
        assert_eq!(
            !world.seen().is_empty(),
            case.requests,
            "{}: {:?}",
            case.what,
            world.seen()
        );
        for secret in [&good, &expired] {
            assert!(
                !stderr.contains(secret.as_str()),
                "{}: the line holds the token",
                case.what
            );
            assert!(
                !text(&out.stdout).contains(secret.as_str()),
                "{}",
                case.what
            );
        }
        assert!(
            !world.identity().exists() || case.code == 0,
            "{}: a file",
            case.what
        );
    }
}
