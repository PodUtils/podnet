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
