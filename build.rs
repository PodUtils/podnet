// The commit that `--version` prints, and the target triple that
// `podnet update` downloads. The release workflow sets PODNET_BUILD_COMMIT; a
// local build prints "unknown".
fn main() {
    println!("cargo:rerun-if-env-changed=PODNET_BUILD_COMMIT");
    let commit = std::env::var("PODNET_BUILD_COMMIT").unwrap_or_else(|_| "unknown".into());
    println!("cargo:rustc-env=PODNET_BUILD_COMMIT={commit}");
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".into());
    println!("cargo:rustc-env=PODNET_BUILD_TARGET={target}");
    pack_relocations(&target);
    // The harness names the compiler of the run in the conditions of a
    // measurement, so the number travels with the binary.
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = std::process::Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=PODNET_RUSTC_VERSION={version}");
    // The tag of podcrates that this build takes (the crash log and the
    // conditions of the harness name it): the tag of pod-core in Cargo.toml.
    println!("cargo:rerun-if-changed=Cargo.toml");
    let podcrates = std::fs::read_to_string("Cargo.toml")
        .ok()
        .and_then(|text| podcrates_tag(&text))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=PODNET_PODCRATES={podcrates}");
    // The date of the manual (issue 181): SOURCE_DATE_EPOCH, else the date
    // of the commit. Both are the same for each build of a commit, so a
    // rebuild gives the same binary.
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let date = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map(civil_date)
        .or_else(commit_date)
        .unwrap_or_default();
    println!("cargo:rustc-env=PODNET_BUILD_DATE={date}");
}

/// The table of the relocations of a static program in its short form: 2 MB less
/// to load and to read at each start. The start code of musl reads it. The linker
/// of zig (cargo-zigbuild) does not know the option.
fn pack_relocations(target: &str) {
    const LINKER: &str = "CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER";
    println!("cargo:rerun-if-env-changed={LINKER}");
    let zig = std::env::var(LINKER).is_ok_and(|linker| linker.contains("zig"));
    if target == "x86_64-unknown-linux-musl" && !zig {
        println!("cargo:rustc-link-arg-bins=-Wl,-z,pack-relative-relocs");
    }
}

/// The version of the tag `vX.Y.Z` of the line of `pod-core` in a manifest.
fn podcrates_tag(manifest: &str) -> Option<String> {
    let line = manifest.lines().find(|l| l.starts_with("pod-core = "))?;
    let tag = line.split("tag = \"v").nth(1)?.split('"').next()?;
    (!tag.is_empty()).then(|| tag.to_string())
}

/// YYYY-MM-DD of a Unix time (the algorithm of Howard Hinnant).
fn civil_date(secs: i64) -> String {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The date of the commit of HEAD, when git can tell it.
fn commit_date() -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["-c", "safe.directory=*", "log", "-1", "--format=%cs"])
        .output()
        .ok()?;
    let date = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && date.len() == 10).then_some(date)
}
