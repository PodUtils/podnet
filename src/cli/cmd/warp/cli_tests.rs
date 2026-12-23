use super::account::plain_value;
use super::args::non_empty_key;
use super::client::identity_pairs;
use super::probe::{parse_door, scan_hint};
use super::up::{warp_up_args, warp_up_tun_args};
use super::WarpCommand;
use crate::cli::{Cli, Command};
use clap::Parser as _;
use std::path::PathBuf;

// The IPv6-only kit, 0002: warp up --tun gives its child the front door
// and the TLS name.
#[test]
fn the_pairs_of_listen_identity() {
    let main = std::path::Path::new("/s/warp.json");
    let pairs = identity_pairs(
        &[
            "tcp://127.0.0.1:40001=/s/b.json".into(),
            "unix:/run/c.sock=/s/c.json".into(),
        ],
        Some(main),
        &["tcp://127.0.0.1:40000".into()],
    )
    .unwrap();
    assert_eq!(pairs.len(), 2);
    // Issue 178: the listener of --listen.
    assert!(identity_pairs(
        &["tcp://127.0.0.1:40000=/s/b.json".into()],
        Some(main),
        &["tcp://127.0.0.1:40000".into()],
    )
    .is_err());
    assert_eq!(pairs[1].1, PathBuf::from("/s/c.json"));
    for bad in [
        vec!["127.0.0.1:40001=/s/warp.json"],
        vec!["127.0.0.1:40001=/s/b.json", "127.0.0.1:40002=/s/b.json"],
        vec!["127.0.0.1:40001=/s/b.json", "127.0.0.1:40001=/s/c.json"],
        vec!["127.0.0.1:40001"],
        vec!["=/s/b.json"],
        vec!["nothing=/s/b.json"],
    ] {
        let specs: Vec<String> = bad.iter().map(|s| s.to_string()).collect();
        assert!(identity_pairs(&specs, Some(main), &[]).is_err(), "{bad:?}");
    }
}

#[test]
fn the_front_doors_of_a_scan() {
    assert_eq!(
        parse_door("162.159.198.1").unwrap().to_string(),
        "162.159.198.1:443"
    );
    assert_eq!(parse_door("162.159.198.1:8443").unwrap().port(), 8443);
    assert_eq!(
        parse_door("2606:4700:103::1").unwrap().to_string(),
        "[2606:4700:103::1]:443"
    );
    assert_eq!(parse_door("[2606:4700:103::1]:443").unwrap().port(), 443);
    assert!(parse_door("engage.cloudflareclient.com").is_err());
    assert!(parse_door("162.159.198.0/24").is_err());
}

#[test]
fn warp_up_tun_keeps_the_front_door() {
    let cli = Cli::try_parse_from([
        "podnet",
        "warp",
        "--masque-endpoint",
        "[2606:4700:103::2]:443",
        "--masque-sni",
        "example.test",
        "--ephemeral",
        "up",
        "--tun",
    ])
    .unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    let argv = warp_up_tun_args(&args, 30, false);
    let has = |a: &str, b: &str| argv.windows(2).any(|w| w[0] == a && w[1] == b);
    assert!(
        has("--masque-endpoint", "[2606:4700:103::2]:443"),
        "{argv:?}"
    );
    assert!(has("--masque-sni", "example.test"), "{argv:?}");
    assert!(argv.contains(&"--ephemeral".to_string()));
    let tun = argv.iter().position(|a| a == "tun").unwrap();
    assert!(argv.iter().position(|a| a == "--masque-endpoint").unwrap() < tun);
    let parsed = Cli::try_parse_from(std::iter::once("podnet".to_string()).chain(argv));
    assert!(parsed.is_ok(), "the argv parses");
}

#[test]
fn the_warp_proxy_of_warp_up_parses() {
    let cli =
        Cli::try_parse_from(["podnet", "warp", "--no-relay", "up", "--port", "40100"]).unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    let argv = warp_up_args(&args, 40100, std::path::Path::new("/r/warp.sock"), 30);
    let parsed = Cli::try_parse_from(std::iter::once("podnet".to_string()).chain(argv)).unwrap();
    let Command::Warp(inner) = parsed.command else {
        panic!("not warp: the child command line")
    };
    assert!(inner.no_relay);
    match inner.command {
        WarpCommand::Proxy { listen, detach, .. } => {
            assert_eq!(listen, ["tcp://127.0.0.1:40100", "unix:/r/warp.sock"]);
            assert!(detach.detach);
            assert_eq!(detach.name.as_deref(), Some("warp"));
        }
        other => panic!("{other:?}"),
    }
}

// Issue 178: an empty license key is a usage error; a text field has no
// quotes; warp_plus_active follows the account.
#[test]
fn warp_license_and_status_fields() {
    let err = Cli::try_parse_from(["podnet", "warp", "license", ""]).unwrap_err();
    assert_eq!(err.exit_code(), 2, "clap error");
    assert!(non_empty_key("  ").is_err());
    assert_eq!(non_empty_key(" k ").unwrap(), "k");
    assert_eq!(plain_value(&serde_json::json!("free")), "free");
    assert_eq!(plain_value(&serde_json::json!(5)), "5");
    assert_eq!(plain_value(&serde_json::Value::Null), "-");
    let free = serde_json::json!({"account_type": "free", "warp_plus": true});
    assert_eq!(podnet::warp::identity::warp_plus_label(&free), "no");
    let limited_empty = serde_json::json!({"account_type": "limited"});
    assert_eq!(
        podnet::warp::identity::warp_plus_label(&limited_empty),
        "no"
    );
    let plus = serde_json::json!({"account_type": "limited", "premium_data": 10});
    assert_eq!(podnet::warp::identity::warp_plus_label(&plus), "yes");
    let unlimited = serde_json::json!({"account_type": "unlimited"});
    assert_eq!(podnet::warp::identity::warp_plus_label(&unlimited), "yes");
    let team = serde_json::json!({"account_type": "team"});
    assert_eq!(podnet::warp::identity::warp_plus_label(&team), "yes");
    let premium = serde_json::json!({"account_type": "premium"});
    assert_eq!(podnet::warp::identity::warp_plus_label(&premium), "yes");
    let unknown = serde_json::json!({"account_type": "enterprise"});
    assert_eq!(podnet::warp::identity::warp_plus_label(&unknown), "no");
}

// #627: the hint of warp scan is a command that parses as printed.
#[test]
fn the_scan_hint_is_a_command() {
    let hint = scan_hint("162.159.198.2:443");
    let command = hint.split("  (").next().unwrap();
    let parsed = Cli::try_parse_from(command.split_whitespace());
    assert!(parsed.is_ok(), "{command}: {:?}", parsed.err());
}

// Issue 486 (QUIC-8): --tuic with nc, and the link that it carries.
#[test]
fn the_tuic_link_of_nc() {
    let words = [
        "podnet",
        "warp",
        "--tuic",
        "tuic://123e4567-e89b-12d3-a456-426614174000:pw@edge.test:443?sni=edge.test&allow_insecure=1",
        "nc",
        "example.test",
        "443",
    ];
    let cli = Cli::try_parse_from(words).unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("warp")
    };
    let text = args.tuic.as_deref().unwrap();
    let link = podnet::roads::tuic::Link::parse(text).unwrap();
    assert_eq!(link.host, "edge.test");
    assert_eq!(link.port, 443);
    assert_eq!(link.sni, "edge.test");
    assert!(link.allow_insecure);
    match args.command {
        WarpCommand::Nc {
            host, port, udp, ..
        } => {
            assert_eq!(host, "example.test");
            assert_eq!(port, 443);
            assert!(!udp);
        }
        other => panic!("nc: {other:?}"),
    }
    assert!(podnet::roads::tuic::Link::parse("tuic://h:443").is_err());
}

// T-631: each rule kind accepted by the warp proxy rule parser appears in
// `warp proxy --rule` help and in docs/warp.md.
#[test]
fn the_help_names_each_rule_kind() {
    use clap::CommandFactory as _;
    use podnet::warp::rules::RuleMatch;

    let err = RuleMatch::parse("foo:bar").unwrap_err().to_string();
    let list = err
        .split('(')
        .nth(1)
        .and_then(|s| s.split(')').next())
        .expect("parser error lists rule kinds in parentheses");
    let kinds: Vec<&str> = list.split(',').map(str::trim).collect();
    assert!(
        kinds.len() >= 4,
        "expected at least 4 rule kinds from parser, got {kinds:?}"
    );

    let examples = [
        ("domain", "domain:example.com"),
        ("cidr", "cidr:10.0.0.0/8"),
        ("port", "port:22"),
        ("tcp", "tcp:1.2.3.4:5"),
    ];
    for (kind, sample) in examples {
        assert!(
            kinds.contains(&kind),
            "parser list {kinds:?} missing {kind}"
        );
        assert!(
            RuleMatch::parse(sample).is_ok(),
            "parser must accept {sample}"
        );
    }

    let cmd = Cli::command();
    let warp = cmd.find_subcommand("warp").expect("warp subcommand");
    let proxy = warp
        .find_subcommand("proxy")
        .expect("warp proxy subcommand");
    let rule_arg = proxy
        .get_arguments()
        .find(|a| a.get_long() == Some("rule"))
        .expect("warp proxy --rule argument");
    let help = rule_arg
        .get_long_help()
        .or_else(|| rule_arg.get_help())
        .expect("help text for --rule")
        .to_string();

    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/warp.md"))
        .expect("read docs/warp.md");
    let rules_section = doc
        .split("Rules of `warp proxy`")
        .nth(1)
        .and_then(|s| s.split("## Run a program").next())
        .expect("docs/warp.md has Rules of warp proxy section");

    for kind in &kinds {
        assert!(
            help.contains(kind),
            "warp proxy --rule help does not name rule kind {kind:?}: {help}"
        );
        assert!(
            rules_section.contains(&format!("`{kind}`")),
            "docs/warp.md does not name rule kind `{kind}`"
        );
    }
}

#[test]
fn warp_probe_off_parses_without_clap_panic() {
    let cli = Cli::try_parse_from(["podnet", "warp", "probe", "--probe", "off"]).unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    assert_eq!(args.probe, Some(super::args::ProbeSpec::Off));
    assert_eq!(args.probe.unwrap().into_option(), None);

    let cli = Cli::try_parse_from(["podnet", "warp", "probe", "--probe", "1.1.1.1:443"]).unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    assert_eq!(
        args.probe.unwrap().into_option().unwrap().target,
        "1.1.1.1:443".parse().unwrap()
    );
}

#[test]
fn warp_cloudflare_access_and_tor_flags_parse_and_forward() {
    let cli = Cli::try_parse_from([
        "podnet",
        "warp",
        "--cloudflare-access",
        "a.trycloudflare.com,b.trycloudflare.com",
        "--cloudflare-access-client-id-file",
        "/r/cf-id",
        "--cloudflare-access-client-secret-file",
        "/r/cf-secret",
        "up",
    ])
    .unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    let argv = warp_up_args(&args, 40100, std::path::Path::new("/r/warp.sock"), 30);
    let parsed = Cli::try_parse_from(std::iter::once("podnet".to_string()).chain(argv)).unwrap();
    let Command::Warp(inner) = parsed.command else {
        panic!("not warp")
    };
    assert_eq!(
        inner.cloudflare_access.as_deref(),
        Some("a.trycloudflare.com,b.trycloudflare.com")
    );
    assert_eq!(
        inner.cloudflare_access_client_id_file.as_deref(),
        Some(std::path::Path::new("/r/cf-id"))
    );
    assert_eq!(
        inner.cloudflare_access_client_secret_file.as_deref(),
        Some(std::path::Path::new("/r/cf-secret"))
    );

    let cli = Cli::try_parse_from([
        "podnet",
        "warp",
        "--tor",
        "--tor-bridge",
        "webtunnel [2001:db8::1]:443 0BAC39417268B96B9F514EF763FA6FBA1A788956 url=https://b.test/p",
        "probe",
    ])
    .unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    assert!(args.tor);
    assert_eq!(args.tor_bridge.len(), 1);

    let cli =
        Cli::try_parse_from(["podnet", "warp", "--tor", "--tor-transport", "meek", "up"]).unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("not warp")
    };
    let argv = warp_up_args(&args, 40100, std::path::Path::new("/r/warp.sock"), 30);
    let parsed = Cli::try_parse_from(std::iter::once("podnet".to_string()).chain(argv)).unwrap();
    let Command::Warp(inner) = parsed.command else {
        panic!("not warp")
    };
    assert!(inner.tor);
    assert_eq!(inner.tor_transport.as_deref(), Some("meek"));

    // --cloudflare-access and --tor are mutually exclusive.
    assert!(Cli::try_parse_from([
        "podnet",
        "warp",
        "--cloudflare-access",
        "a.trycloudflare.com",
        "--tor",
        "probe",
    ])
    .is_err());
}

// GitHub #1005 ask 1: the carrier's mark and device of warp tun.
#[test]
fn the_carrier_mark_and_device_of_warp_tun() {
    let parse = |line: &str| Cli::try_parse_from(line.split_whitespace());
    let cli = parse("podnet warp tun --interface warp0 --mark 51 --bind-dev eth0").unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("warp")
    };
    let WarpCommand::Tun { mark, bind_dev, .. } = args.command else {
        panic!("tun")
    };
    assert_eq!((mark, bind_dev.as_deref()), (Some(51), Some("eth0")));
    // 0 is no mark: a usage error of clap
    assert!(parse("podnet warp tun --mark 0").is_err());
    assert!(parse("podnet warp tun --mark x").is_err());
    let cli = parse("podnet warp tun").unwrap();
    let Command::Warp(args) = cli.command else {
        panic!("warp")
    };
    let WarpCommand::Tun { mark, bind_dev, .. } = args.command else {
        panic!("tun")
    };
    assert_eq!((mark, bind_dev), (None, None));
}

/// T-915: `warp run` refuses a backend that is not one, and a flag that
/// `netns-raw` cannot obey, before the first connection.
#[test]
fn warp_run_refuses_a_flag_that_the_backend_does_not_obey() {
    let rule = ["-r", "domain:example.test=reject"];
    let dir = ["--inbound-dir", "/r"];
    // The backend, the flags, and a part of the error line.
    let rows: [(&str, &[&str], Option<&str>); 15] = [
        ("auto", &[], None),
        ("auto", &rule, None),
        ("auto", &dir, None),
        ("netns", &rule, None),
        ("netns-kernel", &rule, None),
        ("seccomp", &rule, None),
        ("seccomp", &dir, None),
        ("netns-raw", &[], None),
        ("netns-raw", &rule, Some("applies no -r rule")),
        ("netns-raw", &dir, Some("has no --inbound-dir")),
        ("netns", &dir, Some("has no --inbound-dir")),
        ("netns-kernel", &dir, Some("has no --inbound-dir")),
        ("auto", &["-r", "domain:example.test"], Some("KIND:VALUE")),
        (
            "seccomp",
            &["-r", "bogus:x=reject"],
            Some("-r bogus:x=reject"),
        ),
        (
            "foo",
            &[],
            Some("auto, netns-raw, netns, netns-kernel, seccomp"),
        ),
    ];
    for (backend, flags, says) in rows {
        let argv = [
            &["podnet", "warp", "run", "--backend", backend][..],
            flags,
            &["--", "true"],
        ]
        .concat();
        let Command::Warp(args) = Cli::try_parse_from(argv).unwrap().command else {
            panic!("not warp")
        };
        let got = super::run::check(&args.command);
        match says {
            None => assert!(got.is_ok(), "{backend} {flags:?}: {got:?}"),
            Some(part) => {
                let err = got.expect_err(backend);
                assert_eq!(podnet::exit::code_of(&err), podnet::exit::USAGE, "{err:#}");
                assert!(format!("{err:#}").contains(part), "{err:#}");
            }
        }
    }
}

/// T-915: `auto` takes `netns-raw` only with no flag that it cannot obey,
/// and only then asks the host.
#[test]
fn warp_run_auto_takes_raw_only_with_no_rule_and_no_directory() {
    let rule = ["domain:example.test=reject".to_string()];
    let dir = std::path::Path::new("/r");
    for (backend, rules, inbound, available, want) in [
        ("auto", &[][..], None, true, true),
        ("auto", &[], None, false, false),
        ("auto", &rule, None, true, false),
        ("auto", &[], Some(dir), true, false),
        ("netns-raw", &[], None, false, true),
        ("netns", &[], None, true, false),
        ("seccomp", &[], None, true, false),
    ] {
        let got = super::run::takes_raw(backend, rules, inbound, || available);
        assert_eq!(got, want, "{backend} {rules:?} {inbound:?} {available}");
    }
}

/// T-916: each network option of the command line goes to the instance of
/// `warp up`. A value of a variable does not: the child has the variable.
#[test]
fn warp_up_gives_its_instance_the_network_options() {
    // The flags, the variables, and the options of the instance.
    type Row<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)], &'a [&'a str]);
    let none: &[(&str, &str)] = &[];
    let proxy = "http://127.0.0.1:1";
    let rows: [Row; 10] = [
        (&[], none, &[]),
        (&["--no-proxy"], none, &["--no-proxy"]),
        (&["--proxy", proxy], none, &["--proxy", proxy]),
        (&["--proxy", proxy], &[("PODNET_PROXY", proxy)], &[]),
        (
            &["--proxy", proxy],
            &[("PODNET_PROXY", "http://127.0.0.1:2")],
            &["--proxy", proxy],
        ),
        (
            &["--resolve", "a=192.0.2.1"],
            none,
            &["--resolve", "a=192.0.2.1"],
        ),
        (&["--ca-file", "/c.pem"], none, &["--ca-file", "/c.pem"]),
        (&["--ech", "off"], none, &["--ech", "off"]),
        (&["--ech-grease"], none, &["--ech-grease"]),
        // The variable can have the value "off".
        (
            &["--ech-grease"],
            &[("PODNET_ECH_GREASE", "0")],
            &["--ech-grease"],
        ),
    ];
    for (flags, vars, want) in rows {
        let argv = [&["podnet"][..], flags, &["warp", "up"]].concat();
        let cli = Cli::try_parse_from(argv).unwrap();
        let env = |name: &str| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        };
        let got = crate::cli::opts::network_args(&cli, &env);
        assert_eq!(got, want, "{flags:?} {vars:?}");
        let Command::Warp(args) = cli.command else {
            panic!("not warp")
        };
        let up = warp_up_args(&args, 40100, std::path::Path::new("/r/warp.sock"), 30);
        let child = [vec!["podnet".to_string()], got, up].concat();
        assert!(Cli::try_parse_from(&child).is_ok(), "{child:?}");
    }
}
