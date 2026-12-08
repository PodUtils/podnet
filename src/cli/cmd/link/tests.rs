//! The tests of the flags of the carriers of `podnet link`.

use super::*;

fn args(allow_other_uid: bool, ring: Option<usize>) -> CarrierArgs {
    CarrierArgs {
        carrier: "unix".into(),
        up_carrier: None,
        down_carrier: None,
        allow_other_uid,
        ring,
        seal: false,
        record: None,
        dns_server: None,
        dns_zone: None,
        s3_endpoint: None,
        s3_region: None,
        s3_credentials: None,
        s3_prune: false,
        allow_raw: Vec::new(),
        link_linger: std::time::Duration::ZERO,
        link_profile: pod_link::Profile::DEFAULT,
        tune: Default::default(),
        spec_address: None,
    }
}

/// T-692: each value of --link-linger, and the settings of the link.
#[test]
fn the_linger_of_the_link_takes_0_to_1s() {
    let ms = std::time::Duration::from_millis;
    let cases: [(&str, Result<std::time::Duration, &str>); 9] = [
        ("0", Ok(ms(0))),
        ("0ms", Ok(ms(0))),
        ("20ms", Ok(ms(20))),
        ("1s", Ok(ms(1000))),
        ("1000ms", Ok(ms(1000))),
        ("1001ms", Err("give 0 to 1s")),
        ("2s", Err("give 0 to 1s")),
        ("20", Err("no unit")),
        ("fast", Err("no unit")),
    ];
    for (text, want) in cases {
        match (linger_of(text), want) {
            (Ok(got), Ok(want)) => assert_eq!(got, want, "{text}"),
            (Err(got), Err(want)) => assert!(got.contains(want), "{text}: {got}"),
            (got, want) => panic!("{text}: {got:?}, not {want:?}"),
        }
    }
    let mut chosen = args(false, None);
    chosen.link_linger = ms(20);
    assert_eq!(chosen.link_settings().linger, ms(20));
    assert_eq!(
        Settings {
            linger: std::time::Duration::ZERO,
            ..chosen.link_settings()
        },
        Settings::default()
    );
}

/// T-687: each value of --link-profile, and the settings that it
/// gives. `default` keeps each present value; `degraded` gives a dead
/// time past its outage; another name is refused with the names.
#[test]
fn the_link_profile_is_a_name_and_sets_the_link() {
    use pod_link::Profile;
    let cases: [(&str, Result<Profile, &str>); 4] = [
        ("default", Ok(Profile::DEFAULT)),
        ("degraded", Ok(Profile::DEGRADED)),
        ("Degraded", Err("give default or degraded")),
        ("", Err("is not a link profile")),
    ];
    for (text, want) in cases {
        match (profile_of(text), want) {
            (Ok(got), Ok(want)) => assert_eq!(got, want, "{text}"),
            (Err(got), Err(want)) => assert!(got.contains(want), "{text}: {got}"),
            (got, want) => panic!("{text}: {got:?}, not {want:?}"),
        }
    }
    let mut chosen = args(false, None);
    assert_eq!(chosen.link_settings(), Settings::default());
    chosen.link_profile = Profile::DEGRADED;
    let slow = chosen.link_settings();
    assert!(slow.dead_after > Profile::DEGRADED.outage, "{slow:?}");
    assert!(slow.keepalive >= Profile::DEGRADED.record_time(slow.frame_size));
    assert_eq!(slow.check(), Ok(()));
}

#[test]
fn the_flags_reach_the_options_of_the_carriers() {
    let default = Options::default();
    assert!(!args(false, None).options().allow_other_uid);
    assert!(args(true, None).options().allow_other_uid);
    assert_eq!(args(false, None).options().ring, default.ring);
    assert_eq!(args(false, Some(65536)).options().ring, 65536);
}
