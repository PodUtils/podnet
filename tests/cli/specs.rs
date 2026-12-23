//! A network spec that each consumer reads (the router file, `pod -x`,
//! `net doctor --network`) gives one result for one fault.

use super::*;

/// T-778 (GitHub #933): a proxy host with a bad bracket is refused by each
/// consumer with its documented code and a line that names the fault: the
/// router file 78 (with or without `--check`), `pod -x` and `net doctor
/// --network` 64. Before, each consumer took `[::1` as a host.
#[test]
fn a_proxy_host_with_a_bad_bracket_is_refused_by_each_consumer() {
    let dir = crate::test_host::private_dir().unwrap();
    // (the spec, the words of the fault)
    let specs = [
        ("socks5://[::1", "unterminated ["),
        ("http://[::1:80", "unterminated ["),
        ("socks5://[::1]x:1", "after ]"),
    ];
    let mut faults = Vec::new();
    for (i, (spec, words)) in specs.iter().enumerate() {
        let file = dir.path().join(format!("r{i}.yml"));
        std::fs::write(
            &file,
            format!(
                "networks:\n  home: \"{spec}\"\ndoors:\n  - listen: tcp://127.0.0.1:0\n    via: home\n"
            ),
        )
        .unwrap();
        let file = file.to_str().unwrap();
        // (the words of the command, the code)
        let runs: [(Vec<&str>, i32); 4] = [
            (vec!["route", "--config", file, "--check"], 78),
            (vec!["route", "--config", file, "--run-for", "2"], 78),
            (vec!["pod", "-x", spec, "--", "true"], 64),
            (vec!["net", "doctor", "--network", spec], 64),
        ];
        for (args, code) in runs {
            let out = podnet(&args);
            let text = stderr(&out);
            if out.status.code() != Some(code) || !text.contains(words) {
                faults.push(format!(
                    "{args:?}: exit {:?}, want {code} and {words:?}; got {text:?}",
                    out.status.code()
                ));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
