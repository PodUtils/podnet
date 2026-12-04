//! `podnet net doctor --network SPEC` (T-722): a spec that does not parse is
//! a bad value of the command line. It exits 64 with the one line of
//! `forward --network`, before a check runs. A spec that parses and does not
//! work keeps its `fail` row and the exit code of the doctor.

use std::process::Command;

#[test]
fn a_bad_network_spec_of_net_doctor_exits_64() {
    // The spec, and the row that it gives: `None` for a spec that does not
    // parse (exit 64, one line), else the start of the text of its row.
    let rows: [(&str, Option<&str>); 4] = [
        ("bogus://x", None),
        ("notaspec", None),
        ("socks4://127.0.0.1:1080", None),
        ("turns://127.0.0.1:1", Some("fail")),
    ];
    let mut bad = Vec::new();
    for (spec, row) in rows {
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(["net", "doctor", "--network", spec])
            .env("PODNET_TURN_USER", "u")
            .env("PODNET_TURN_PASSWORD", "p")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let lines: Vec<&str> = stderr.lines().collect();
        match row {
            None => {
                let line = lines.first().copied().unwrap_or_default();
                if out.status.code() != Some(64)
                    || lines.len() != 1
                    || !line.starts_with(&format!("podnet: --network: {spec}"))
                    || !line.contains("https://[USER@]HOST[:PORT]")
                    || !stdout.is_empty()
                {
                    bad.push(format!("{spec}: {:?} {stderr} {stdout}", out.status.code()));
                }
            }
            Some(verdict) => {
                let found = stdout
                    .lines()
                    .find(|l| l.starts_with(&format!("network {spec}")))
                    .is_some_and(|l| l.split_whitespace().nth(2) == Some(verdict));
                if !found || out.status.code() == Some(64) {
                    bad.push(format!("{spec}: {:?} {stdout} {stderr}", out.status.code()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// T-787 (GitHub #942): the key `verdict` is a word of the doctors (`ok`,
/// `fail`, `unknown`, `unsupported`) in each document: each row of `net
/// doctor --json` has `verdict` with the value of `status`, and the top
/// `verdict` is a word, with the sentence in `summary`. `pod doctor --json`
/// keeps its words.
#[test]
fn each_verdict_of_a_doctor_is_a_word() {
    const WORDS: [&str; 4] = ["ok", "fail", "unknown", "unsupported"];
    let json = |args: &[&str]| -> serde_json::Value {
        let out = Command::new(env!("CARGO_BIN_EXE_podnet"))
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&out.stdout)))
    };
    let mut faults = Vec::new();
    let mut word = |place: String, value: &serde_json::Value| {
        if !value.as_str().is_some_and(|v| WORDS.contains(&v)) {
            faults.push(format!("{place}: {value}"));
        }
    };
    let net = json(&["net", "doctor", "--json"]);
    word("net doctor .verdict".into(), &net["verdict"]);
    assert!(
        net["summary"]
            .as_str()
            .is_some_and(|s| s.starts_with("podnet-vnet: ")),
        "{net}"
    );
    for row in net["probes"].as_array().expect("probes") {
        word(format!("net doctor {}", row["probe"]), &row["verdict"]);
        assert_eq!(row["verdict"], row["status"], "{row}");
    }
    let pod = json(&["pod", "doctor", "--json"]);
    for (name, value) in pod["verdicts"].as_object().expect("verdicts") {
        word(format!("pod doctor .verdicts.{name}"), value);
    }
    for (name, cap) in pod["capabilities"].as_object().expect("capabilities") {
        word(format!("pod doctor {name}"), &cap["verdict"]);
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
