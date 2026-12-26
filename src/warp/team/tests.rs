//! The parse of a team token, the files of a token and the record `team`.

use super::*;

const NOW: i64 = 1_800_000_000;

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A token with the payload `payload`.
fn token(payload: &str) -> String {
    format!(
        "{}.{}.{}",
        b64(br#"{"alg":"RS256","kid":"k"}"#),
        b64(payload.as_bytes()),
        b64(b"signature")
    )
}

#[test]
fn a_good_token_gives_the_domain_the_audiences_and_the_expiry() {
    let text = token(&format!(
        r#"{{"iss":"https://Example.cloudflareaccess.com","aud":["a1","a2"],"exp":{}}}"#,
        NOW + 60
    ));
    let parsed = Token::parse(&format!(" {text}\n"), NOW).unwrap();
    assert_eq!(parsed.domain, "example.cloudflareaccess.com");
    assert_eq!(parsed.audiences, ["a1", "a2"]);
    assert_eq!(parsed.expires, NOW + 60);
    assert_eq!(parsed.secret(), text);
    assert!(!format!("{parsed:?}").contains(&text));
    let one = token(&format!(
        r#"{{"iss":"https://t.example.com/","aud":"x","exp":{}}}"#,
        NOW + 1
    ));
    assert_eq!(Token::parse(&one, NOW).unwrap().audiences, ["x"]);
}

/// T-983: a refused token that is the name of a key does not hide that name in
/// the line.
#[test]
fn a_token_that_is_a_word_of_the_line_hides_no_name() {
    for bad in ["token", "TOKEN", "secret"] {
        let err = Token::parse(bad, NOW).unwrap_err();
        let line = crate::report::error_line(&err);
        assert!(
            line.starts_with("podnet: the team token cannot be used: "),
            "{line}"
        );
    }
}

// Each malformed or expired token is a configuration error (exit 78) with
// the reason, and the line holds no part of the token.
#[test]
fn a_bad_token_exits_78_with_its_reason() {
    let late = NOW + 3600;
    let cases: Vec<(String, &str)> = vec![
        (String::new(), "it is empty"),
        ("a.b".into(), "three parts"),
        ("a..c".into(), "three parts"),
        ("a.b.c.d".into(), "three parts"),
        ("!!!.e30.c2ln".into(), "header is not base64url"),
        (
            format!("{}.e30.c2ln", b64(b"[1]")),
            "header is not a JSON object",
        ),
        (token("[]"), "payload is not a JSON object"),
        (token(&format!(r#"{{"exp":{late}}}"#)), "has no iss"),
        (
            token(&format!(r#"{{"iss":"http://t.example.com","exp":{late}}}"#)),
            "is not https://DOMAIN",
        ),
        (
            token(&format!(r#"{{"iss":"https://localhost","exp":{late}}}"#)),
            "is not https://DOMAIN",
        ),
        (
            token(&format!(
                r#"{{"iss":"https://t.example.com","aud":7,"exp":{late}}}"#
            )),
            "aud is not a string",
        ),
        (
            token(&format!(
                r#"{{"iss":"https://t.example.com","aud":[7],"exp":{late}}}"#
            )),
            "aud is not a list",
        ),
        (token(r#"{"iss":"https://t.example.com"}"#), "has no exp"),
        (
            token(r#"{"iss":"https://t.example.com","exp":"soon"}"#),
            "has no exp",
        ),
        (
            token(r#"{"iss":"https://t.example.com","exp":1700000000}"#),
            "expired at Tue, 14 Nov 2023 22:13:20 GMT",
        ),
        (
            token(&format!(r#"{{"iss":"https://t.example.com","exp":{NOW}}}"#)),
            "expired at",
        ),
        ("a".repeat(MAX_TOKEN + 1), "more than"),
    ];
    for (text, want) in cases {
        let err = Token::parse(&text, NOW).unwrap_err();
        let line = format!("{err:#}");
        assert_eq!(crate::exit::code_of(&err), crate::exit::CONFIG, "{line}");
        assert!(line.contains(want), "{want}: {line}");
        assert!(line.starts_with("the team token cannot be used"), "{line}");
        if text.len() > 8 {
            assert!(!line.contains(&text), "{line}");
        }
    }
}

// The file of a token: missing (66), loose or not a file (71), good.
#[cfg(unix)]
#[test]
fn the_file_of_a_token_is_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("team.jwt");
    let err = read(&Source::File(path.clone())).unwrap_err();
    assert_eq!(crate::exit::code_of(&err), crate::exit::NO_INPUT, "{err:#}");
    std::fs::write(&path, "tok\n").unwrap();
    for (mode, code) in [
        (0o644, crate::exit::OS_ERROR),
        (0o640, crate::exit::OS_ERROR),
        (0o600, 0),
        (0o400, 0),
    ] {
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        match read(&Source::File(path.clone())) {
            Ok(text) => assert_eq!((code, text.as_str()), (0, "tok\n"), "{mode:o}"),
            Err(err) => {
                assert_eq!(crate::exit::code_of(&err), code, "{mode:o}: {err:#}");
                assert!(format!("{err:#}").contains("chmod 600"), "{err:#}");
            }
        }
    }
    let err = read(&Source::File(dir.path().to_path_buf())).unwrap_err();
    assert_eq!(crate::exit::code_of(&err), crate::exit::OS_ERROR, "{err:#}");
    assert_eq!(
        read(&Source::Value("v".into())).unwrap(),
        "v",
        "a value is the token"
    );
    assert!(!format!("{:?}", Source::Value("secret".into())).contains("secret"));
}

#[test]
fn the_record_keeps_the_domain_and_names_the_masque_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("warp.json");
    assert_eq!(before(&path), Before::Absent);
    assert_eq!(load(&path), None);
    super::super::write_private(&path, br#"{"device":{},"state":"created"}"#).unwrap();
    assert_eq!(before(&path), Before::Created);
    super::super::write_private(&path, br#"{"device":{"id":"d"}}"#).unwrap();
    assert_eq!(before(&path), Before::Other);
    let record = Record {
        domain: "t.example.com".into(),
        enrolled_at: 5,
        sni: None,
    };
    store(&path, &record).unwrap();
    assert_eq!(load(&path), Some(record.clone()));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains(r#""device""#) && !text.contains("sni"),
        "{text}"
    );
    assert_eq!(record.masque_sni(), "zt-masque.cloudflareclient.com");
    let named = Record {
        sni: Some("door.example.com".into()),
        ..record
    };
    assert_eq!(named.masque_sni(), "door.example.com");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn a_dns_name_has_two_labels_of_letters_digits_and_hyphens() {
    for (name, good) in [
        ("a.b", true),
        ("zt-masque.t.example.com", true),
        ("localhost", false),
        ("a..b", false),
        ("-a.b", false),
        ("a_b.c", false),
        ("a.b:443", false),
        ("", false),
    ] {
        assert_eq!(is_dns_name(name), good, "{name}");
    }
}
