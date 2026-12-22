//! T-060: each `--egress` gives the same parse as its old flag.

use clap::FromArgMatches as _;

use crate::cli::help::top_command;
use crate::cli::way::rewrite;
use crate::cli::Cli;

fn words(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn parse(a: &[String]) -> Cli {
    let matches = top_command().try_get_matches_from(a).expect("a parse");
    Cli::from_arg_matches(&matches).expect("a Cli")
}

/// The network fields of a parse, and of the tunnel options when the
/// command has them.
fn way(cli: &Cli) -> String {
    format!("{:?} {} {:?}", cli.proxy, cli.no_proxy, cli.egress)
}

fn same_as(via: &[&str], old: &[&str]) {
    let rewritten = rewrite(&words(via)).unwrap_or_else(|e| panic!("{via:?}: {e}"));
    assert_eq!(rewritten, words(old), "{via:?}");
    let (a, b) = (parse(&rewritten), parse(&words(old)));
    assert_eq!(way(&a), way(&b));
    assert_eq!(format!("{:?}", a.command), format!("{:?}", b.command));
}

#[test]
fn egress_alias_direct_is_no_proxy() {
    same_as(
        &["podnet", "--egress", "direct", "status"],
        &["podnet", "--no-proxy", "status"],
    );
    same_as(
        &["podnet", "status", "--egress=direct"],
        &["podnet", "status", "--no-proxy"],
    );
}

/// T-674: `--egress process` is the way of the process, the default: no flag.
#[test]
fn egress_alias_process_is_the_default_way() {
    same_as(
        &["podnet", "--egress", "process", "status"],
        &["podnet", "status"],
    );
    same_as(
        &["podnet", "status", "--egress=process"],
        &["podnet", "status"],
    );
}

#[test]
fn egress_alias_a_proxy_url_is_proxy() {
    same_as(
        &["podnet", "--egress", "socks5h://127.0.0.1:1080", "status"],
        &["podnet", "--proxy", "socks5h://127.0.0.1:1080", "status"],
    );
    same_as(
        &["podnet", "status", "--egress", "http+unix:/run/p.sock"],
        &["podnet", "status", "--proxy", "http+unix:/run/p.sock"],
    );
}

#[test]
fn egress_alias_relay_is_transport_relay() {
    let url = "http://localhost:8080";
    same_as(
        &["podnet", "tunnel", "--url", url, "--egress", "relay"],
        &["podnet", "tunnel", "--url", url, "--transport", "relay"],
    );
    same_as(
        &["podnet", "--egress", "relay", "tunnel", "--url", url],
        &["podnet", "tunnel", "--transport", "relay", "--url", url],
    );
    same_as(
        &[
            "podnet",
            "tunnel",
            "--url",
            url,
            "--egress",
            "relay:relay.example",
        ],
        &[
            "podnet",
            "tunnel",
            "--url",
            url,
            "--transport",
            "relay",
            "--relay",
            "https://relay.example",
        ],
    );
}

/// GitHub #979: `--egress relay` and `relay:URL` give `--transport relay`
/// only to a command with both `--transport` and `--relay`. Each other
/// command refuses them with one line, before clap (no clap text).
#[test]
fn egress_relay_goes_to_the_tunnel_commands_only() {
    let url = "relay:https://127.0.0.1:9";
    let taken: [&[&str]; 4] = [
        &["tunnel", "--url", "http://localhost:8080"],
        &["serve", "--dir", "."],
        &["share", "--dir", "."],
        &["git", "serve", "--root", "."],
    ];
    for spec in ["relay", url] {
        for rest in taken {
            let mut via = words(&["podnet"]);
            via.extend(words(rest));
            via.extend(words(&["--egress", spec]));
            let rewritten = rewrite(&via).unwrap_or_else(|e| panic!("{via:?}: {e}"));
            assert!(rewritten.contains(&"--transport".to_string()), "{via:?}");
            parse(&rewritten);
        }
    }
    let refused: [(&str, &[&str]); 7] = [
        ("agent up", &["agent", "up"]),
        ("warp proxy", &["warp", "proxy", "--ephemeral"]),
        ("warp register", &["warp", "register", "--ephemeral"]),
        ("warp tun", &["warp", "tun"]),
        ("bench", &["bench", "http://127.0.0.1:9/"]),
        ("connect", &["connect", "wss://127.0.0.1:9/x"]),
        ("pod", &["pod", "--", "true"]),
    ];
    for spec in ["relay", url] {
        for (name, rest) in refused {
            let mut via = words(&["podnet", "--egress", spec]);
            via.extend(words(rest));
            let line = rewrite(&via).expect_err(name);
            assert!(line.starts_with("--egress "), "{name}: {line}");
            assert!(!line.contains('\n'), "{name}: {line}");
            assert!(!line.contains("--relay"), "{name}: {line}");
        }
    }
}

#[test]
fn egress_alias_pod_takes_netbird_as_a_socks5_hop_on_the_loopback() {
    let rewritten = rewrite(&words(&[
        "podnet",
        "--egress",
        "netbird",
        "--egress",
        "netbird:1081",
        "pod",
        "--",
        "true",
    ]))
    .unwrap();
    assert_eq!(
        rewritten,
        words(&[
            "podnet",
            "pod",
            "-x",
            "127.0.0.1:1080",
            "-x",
            "127.0.0.1:1081",
            "--",
            "true"
        ])
    );
}

/// T-115: the tailnet is a hop of the pod, and a process command names the
/// hop in its refusal.
#[test]
fn network_spec_tailscale_is_a_hop_of_the_pod_and_refused_by_a_process_command() {
    let spec = "tailscale:/run/tailscale/tailscaled.sock";
    let rewritten = rewrite(&words(&["podnet", "--egress", spec, "pod", "--", "true"])).unwrap();
    assert_eq!(
        rewritten,
        words(&["podnet", "pod", "-x", spec, "--", "true"])
    );
    let refused = rewrite(&words(&["podnet", "--egress", spec, "status"])).unwrap_err();
    assert!(refused.contains("a hop of podnet pod"), "{refused}");
    // The label of the network hides the path of the socket (it can name
    // the tailnet).
    assert!(refused.contains("tailscale:<socket>"), "{refused}");
    assert!(!refused.contains("/run/tailscale"), "{refused}");
}

/// T-117: a WireGuard network is not a hop of the pod and not a flag of a
/// process command. The refusal names the commands that start it.
#[test]
fn network_spec_wg_is_refused_by_the_pod_and_by_a_process_command_with_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wg0.conf");
    let key = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=";
    std::fs::write(
        &path,
        format!("[Interface]\nPrivateKey = {key}\nAddress = 10.9.0.2/32\n[Peer]\nPublicKey = {key}\nEndpoint = 127.0.0.1:51820\n"),
    )
    .unwrap();
    let spec = format!("wg:{}", path.display());
    for args in [
        words(&["podnet", "--egress", &spec, "pod", "--", "true"]),
        words(&["podnet", "--egress", &spec, "status"]),
    ] {
        let refused = rewrite(&args).unwrap_err();
        assert!(refused.contains("forward --network"), "{refused}");
        assert!(refused.contains("podnet route"), "{refused}");
        assert!(!refused.contains('\n'), "{refused}");
    }
}

// T-117: a chain of networks comes up in forward and route only.
#[test]
fn network_spec_a_chain_is_refused_by_the_pod_and_by_a_process_command_with_one_line() {
    let spec = "socks5h://u:pw@p.example:1080 over direct";
    for args in [
        words(&["podnet", "--egress", spec, "pod", "--", "true"]),
        words(&["podnet", "--egress", spec, "status"]),
    ] {
        let refused = rewrite(&args).unwrap_err();
        assert!(refused.contains("forward --network"), "{refused}");
        assert!(refused.contains("podnet route"), "{refused}");
        assert!(!refused.contains('\n'), "{refused}");
        assert!(!refused.contains("pw"), "{refused}");
    }
}

#[test]
fn egress_alias_pod_takes_each_via_as_an_x_hop_in_order() {
    let rewritten = rewrite(&words(&[
        "podnet",
        "--egress",
        "socks5://127.0.0.1:1080",
        "--egress=unix:/run/p.sock",
        "pod",
        "--",
        "curl",
        "--egress",
        "x",
    ]))
    .unwrap();
    assert_eq!(
        rewritten,
        words(&[
            "podnet",
            "pod",
            "-x",
            "socks5://127.0.0.1:1080",
            "-x",
            "unix:/run/p.sock",
            "--",
            "curl",
            "--egress",
            "x",
        ])
    );
    // A --egress after the word pod is the pod's own option.
    let own = words(&["podnet", "pod", "--egress", "direct", "--", "true"]);
    assert_eq!(rewrite(&own).unwrap(), own);
    // The program's own --egress after -- stays.
    let tail = words(&["podnet", "status", "--", "--egress", "x"]);
    assert_eq!(rewrite(&tail).unwrap(), tail);
}

#[test]
fn egress_alias_a_spec_that_the_command_cannot_take_is_one_usage_line() {
    let err = |a: &[&str]| rewrite(&words(a)).expect_err("refused");
    assert!(
        err(&["podnet", "--egress", "direct", "--egress", "direct", "status"]).contains("a chain")
    );
    assert_eq!(
        err(&[
            "podnet",
            "--egress",
            "direct",
            "--proxy",
            "http://p:1",
            "status"
        ]),
        "--egress and --proxy name one way: give one of them"
    );
    assert!(
        err(&["podnet", "--egress", "unix:/run/p.sock", "status"]).contains("a hop of podnet pod")
    );
    assert!(err(&["podnet", "--egress", "relay", "status"]).contains("status has no relay way"));
    assert!(err(&["podnet", "--egress", "relay", "pod", "--", "true"])
        .contains("not a hop of podnet pod"));
    assert!(err(&[
        "podnet",
        "--egress",
        "http+exec:nc %h %p",
        "pod",
        "--",
        "true"
    ])
    .contains("podnet pod cannot take it"));
    for words in [
        &["podnet", "--egress", "turn://t.example:3478", "status"][..],
        &[
            "podnet",
            "--egress",
            "turns://t.example",
            "pod",
            "--",
            "true",
        ],
    ] {
        let text = err(words);
        assert!(text.contains("is not a proxy of the process"), "{text}");
        assert!(text.contains("podnet forward"), "{text}");
    }
    for words in [
        &["podnet", "--egress", "devtunnel://lab", "status"][..],
        &["podnet", "--egress", "devtunnel://lab", "pod", "--", "true"],
    ] {
        let text = err(words);
        assert!(text.contains("is not a proxy"), "{text}");
        assert!(text.contains("podnet forward"), "{text}");
    }
    for words in [
        &["podnet", "--egress", "warp", "status"][..],
        &["podnet", "--egress", "warp", "pod", "--", "true"],
    ] {
        let text = err(words);
        assert!(text.contains("is not a proxy of the process"), "{text}");
        assert!(text.contains("--network warp"), "{text}");
    }
    // T-126: the roads of pod-egress are networks of the registry.
    // T-127: and so are VLESS, Shadowsocks and Wisp.
    // T-643, T-676: an HTTPS proxy is a hop of the pod and the proxy of
    // the process (TLS, then CONNECT); the other roads are not.
    let spec = "https://proxy.example:8443";
    assert_eq!(
        rewrite(&words(&["podnet", "--egress", spec, "pod", "--", "true"])).unwrap(),
        words(&["podnet", "pod", "-x", spec, "--", "true"])
    );
    assert_eq!(
        rewrite(&words(&["podnet", "--egress", spec, "status"])).unwrap(),
        words(&["podnet", "--proxy", spec, "status"])
    );
    for spec in [
        "wstunnel:wss://ws.example",
        "ss://ss.example:8388",
        "wisp:wss://w.example/wisp/",
    ] {
        for words in [
            &["podnet", "--egress", spec, "status"][..],
            &["podnet", "--egress", spec, "pod", "--", "true"],
        ] {
            let text = err(words);
            assert!(text.contains("is a network of the registry"), "{text}");
            assert!(text.contains(&format!("--network {spec}")), "{text}");
        }
    }
    assert!(err(&["podnet", "status", "--egress"]).contains("--egress needs a value"));
    let secret = err(&["podnet", "--egress", "gopher://u:secret@p:70", "status"]);
    assert!(!secret.contains("secret"), "{secret}");
}

#[test]
fn egress_alias_the_old_via_of_serve_names_ingress() {
    let err = top_command()
        .try_get_matches_from(["podnet", "serve", "/tmp", "--via", "none"])
        .expect_err("--via is gone");
    let hints = crate::cli::help::usage_hints(&err);
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert!(
        hints[0].contains("--ingress tunnel|relay|none"),
        "{hints:?}"
    );
}

/// T-303: `link dial` and `link connect` keep each `--egress` as an element
/// of the chain, in the order of the line, from before and after the command.
#[test]
fn egress_of_link_dial_and_connect_is_a_chain_in_order() {
    for command in ["dial", "connect"] {
        let line = words(&[
            "podnet",
            "--egress",
            "socks5://a:1",
            "link",
            command,
            "K@h:2",
            "--egress=socks5://b:1",
            "--egress",
            "http://c:3",
        ]);
        let rewritten = rewrite(&line).unwrap();
        assert!(rewritten
            .iter()
            .all(|w| w != "--proxy" && w != "--no-proxy"));
        let cli = parse(&rewritten);
        assert_eq!(
            cli.egress,
            ["socks5://a:1", "socks5://b:1", "http://c:3"],
            "{command}"
        );
        assert!(cli.proxy.is_none());
    }
    let both = words(&[
        "podnet",
        "--proxy",
        "http://p:1",
        "link",
        "dial",
        "K@h:2",
        "--egress",
        "direct",
    ]);
    assert!(rewrite(&both).unwrap_err().contains("name one way"));
}

/// T-676: `--egress https://...` is a proxy URL only when no setting of the
/// network `https://` would be lost: one table for the user in the spec and
/// each variable of the network.
#[test]
fn an_https_egress_is_a_proxy_url_only_when_no_setting_is_lost() {
    use crate::cli::way::https_as_proxy;
    let cases: &[(&str, Option<&str>, Option<&str>)] = &[
        ("https://p.example:8443", None, None),
        ("https://p.example", None, None),
        (
            "https://u@p.example:8443",
            None,
            Some("takes its password from a variable"),
        ),
        (
            "https://p.example:8443",
            Some("PODNET_HTTPS_PROXY_AUTH_FILE"),
            Some("PODNET_HTTPS_PROXY_AUTH_FILE (a setting"),
        ),
        (
            "https://p.example:8443",
            Some("PODNET_HTTPS_PROXY_AUTH"),
            Some("PODNET_HTTPS_PROXY_AUTH (a setting"),
        ),
        (
            "https://p.example:8443",
            Some("PODNET_HTTPS_PROXY_VERSION"),
            Some("PODNET_HTTPS_PROXY_VERSION (a setting"),
        ),
    ];
    for (spec, set, refused) in cases {
        let get = |name: &str| (Some(name) == *set).then(|| "x".to_string());
        let label = spec.replace("u@", "");
        match (https_as_proxy(spec, &label, &get), refused) {
            (Ok(()), None) => {}
            (Err(text), Some(words)) => {
                assert!(text.contains(words), "{spec} {set:?}: {text}");
                assert!(
                    text.contains("--proxy https://USER:PASSWORD@HOST"),
                    "{text}"
                );
                assert!(text.contains(&format!("--network {label}")), "{text}");
            }
            (got, want) => panic!("{spec} {set:?}: {got:?}, want {want:?}"),
        }
    }
}

/// T-780 (GitHub #935): a network that is not a hop of the pod gives the
/// line of its rule after the word pod (`-x`, `--proxy`, `--egress`), the
/// same line as `podnet --egress SPEC pod`. A proxy and `direct` pass to
/// the parser of the pod.
#[test]
fn a_network_that_is_not_a_hop_is_refused_after_the_word_pod() {
    use crate::cli::way::pod_own_hops;
    // (the spec, the words of the line)
    let refused = [
        ("relay", "the relay is not a hop of podnet pod"),
        (
            "relay:relay.example",
            "the relay is not a hop of podnet pod",
        ),
        ("wg:/x", "does not start a WireGuard tunnel"),
        ("wg:/x over warp", "a chain of networks is not a proxy"),
        ("warp", "WARP is a network of the registry"),
        ("turn://t.example:3478", "a TURN network"),
        ("devtunnel://lab", "a Dev Tunnels network"),
        ("wisp:wss://w.example/p", "a Wisp server"),
    ];
    for (spec, line) in refused {
        for flag in ["-x", "--proxy", "--egress"] {
            let own = words(&["-v", flag, spec, "--", "true"]);
            let text = pod_own_hops(&own).expect_err(spec);
            assert!(text.contains(line), "{flag} {spec}: {text}");
            assert!(text.contains("use ") || text.contains("give "), "{text}");
        }
        // The line of the global --egress, where it parses.
        if let Err(global) = rewrite(&words(&["podnet", "--egress", spec, "pod", "--", "true"])) {
            if !spec.starts_with("wg:") {
                let own = pod_own_hops(&words(&["--egress", spec])).unwrap_err();
                assert_eq!(own, global, "{spec}");
            }
        }
    }
    for spec in [
        "direct",
        "socks5://127.0.0.1:1080",
        "127.0.0.1:1080",
        "unix:/run/p.sock",
        "https://proxy.example:8443",
        "netbird",
    ] {
        assert_eq!(
            pod_own_hops(&words(&["-x", spec, "--", "true"])),
            Ok(()),
            "{spec}"
        );
    }
    // The words of the program are not read.
    assert_eq!(pod_own_hops(&words(&["--", "prog", "-x", "relay"])), Ok(()));
}
