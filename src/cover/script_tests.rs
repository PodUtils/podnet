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

/// Each missing key, unknown key and bad value: the line names the key.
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
    let cases = [
        (good.replace("date = \"2026-10-30\"\n", ""), "no key date"),
        (
            good.replace("cover_version = \"1.7.2\"\n", ""),
            "no key cover_version",
        ),
        (drop_table("split"), "no table split"),
        (drop_table("record_size"), "no table record_size"),
        (drop_table("timing"), "no table timing"),
        (
            format!("split_policy = \"none\"\n{good}"),
            "the key split_policy",
        ),
        (
            good.replace("[split]\nmin", "[split]\npolicy = 1\nmin"),
            "split.policy",
        ),
        (
            good.replace("micros = 2400", "delay = 2400"),
            "timing.delay",
        ),
        (good.replace("2026-10-30", "30-10-2026"), "date:"),
        (good.replace("max = 1600", "max = 20000"), "split:"),
        (good.replace("count = 70", "count = 0"), "timing:"),
        (good.replace("max = 640", "max = 20000"), "record_size:"),
    ];
    for (text, key) in cases {
        let err = parse(&text).expect_err(key);
        assert!(err.contains(key), "{key}: {err}");
        assert!(!err.contains('\n'), "{key}: one line: {err}");
    }
    let err = parse("split_policy = \"none\"\n").unwrap_err();
    assert!(
        err.contains("the keys are date, cover_version, seed, record_size, timing, split"),
        "{err}"
    );
}
