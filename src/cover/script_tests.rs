//! The tests of the load of a cover script (T-728).

use super::*;

/// The example of `docs/link.md`, "The cover script": the first `toml`
/// block after that heading.
fn example() -> String {
    let doc =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/link.md")).unwrap();
    let section = doc
        .split("### The cover script")
        .nth(1)
        .expect("the section");
    let block = section.split("```toml\n").nth(1).expect("a toml block");
    block.split("```").next().unwrap().to_string()
}

/// GitHub #863: the example of the document loads, as the user copies it.
#[test]
fn the_cover_script_of_the_document_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cover.toml");
    std::fs::write(&path, example()).unwrap();
    let script = load(&path).expect("the example loads");
    assert_eq!(script.date, "2026-10-30");
    assert_eq!(script.record_size.len(), 2);
    assert_eq!(script.timing.len(), 2);
    assert_eq!((script.split.min, script.split.max), (512, 1600));
}

/// Each missing key, unknown key and bad value: the line names the path,
/// the key and its allowed values (PodUtils/podcrates@T-1974).
#[test]
fn each_fault_of_the_cover_script_names_its_key() {
    let good = example();
    let drop_table = |name: &str| {
        let mut out = String::new();
        let mut skip = false;
        for line in good.lines() {
            if line.starts_with('[') {
                skip = line.trim_matches(['[', ']']) == name;
            }
            if !skip {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    };
    // The text, then the words that the line holds: the key and its values.
    let cases: [(String, &[&str]); 12] = [
        (
            good.replace("date = \"2026-10-30\"\n", ""),
            &["has no date", "`date`", "YYYY-MM-DD"],
        ),
        (
            good.replace("cover_version = \"1.7.2\"\n", ""),
            &["has no cover_version", "`cover_version`"],
        ),
        (
            drop_table("split"),
            &["no split policy", "`split`", "16..=16384"],
        ),
        (drop_table("record_size"), &["`[[record_size]]`", "`count`"]),
        (
            drop_table("timing"),
            &["`[[timing]]`", "`micros`", "microseconds"],
        ),
        (
            format!("split_policy = \"none\"\n{good}"),
            &[
                "line 1",
                "unknown field `split_policy`",
                "`date`, `cover_version`, `seed`, `record_size`, `timing`, `split`",
            ],
        ),
        (
            good.replace("[split]\nmin", "[split]\npolicy = 1\nmin"),
            &["unknown field `policy`", "`min` or `max`"],
        ),
        (
            good.replace("micros = 2400", "delay = 2400"),
            &[
                "unknown field `delay`",
                "`micros`, `jitter_micros`, `count`",
            ],
        ),
        (
            good.replace("2026-10-30", "30-10-2026"),
            &["`date` = \"30-10-2026\"", "YYYY-MM-DD"],
        ),
        (
            good.replace("max = 1600", "max = 20000"),
            &["`split` policy", "`max` = 20000", "16..=16384"],
        ),
        (
            good.replace("count = 70", "count = 0"),
            &["`[[timing]]` bucket", "`count` = 0", "1 or more"],
        ),
        (
            good.replace("max = 640", "max = 20000"),
            &["`[[record_size]]` bucket", "`max` = 20000", "1..=16384"],
        ),
    ];
    for (text, words) in cases {
        let err = parse(&text).expect_err(words[0]);
        assert!(err.starts_with("the cover script cover.toml "), "{err}");
        for word in words {
            assert!(err.contains(word), "{word}: {err}");
        }
        assert!(!err.contains('\n') && !err.contains('^'), "one line: {err}");
    }
}

/// A missing file names its path one time.
#[test]
fn a_missing_cover_script_names_its_path_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("none.toml");
    let err = load(&path).unwrap_err();
    assert_eq!(err.matches(&*path.to_string_lossy()).count(), 1, "{err}");
    assert!(err.contains("is not there"), "{err}");
}
