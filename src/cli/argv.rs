//! The argument rewrites before the parse: the cloudflared flags, the token
//! files, the name of the command, the arguments of `podnet pod` and the
//! hint for a server command in the foreground.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use crate::cli::Cli;

/// `--log-format json` (issue 181): the last error line is JSON too.
pub(crate) static LOG_JSON: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Flags of cloudflared that podnet does not have, with the advice for each
/// (E9).
pub(crate) const CLOUDFLARED_FLAGS: &[(&str, &str)] = &[
    (
        "--logfile",
        "the log goes to stderr: redirect it (2>FILE), or use --detach and podnet logs",
    ),
    (
        "--log-directory",
        "the log goes to stderr: redirect it, or use --detach and podnet logs",
    ),
    (
        "--pidfile",
        "use --detach: podnet ps shows the pid, podnet stop stops it",
    ),
    ("--metrics", "podnet has no metrics listener flag"),
    (
        "--origincert",
        "a named tunnel needs --token, --token-file or --credentials-file",
    ),
    (
        "--autoupdate-freq",
        "podnet does not update itself: podnet update",
    ),
    (
        "--grace-period",
        "podnet drains the open streams for up to 90 s at a stop",
    ),
    (
        "--edge-ip-version",
        "podnet tries IPv4 and IPv6 edge addresses",
    ),
    ("--region", "podnet uses the global region"),
    (
        "--retries",
        "podnet connects again with a backoff and no limit",
    ),
    ("--tag", "podnet sends no tags"),
    ("--post-quantum", "podnet has no post-quantum option"),
];

/// cloudflared arguments for `tunnel` (E9): `tunnel run` is `tunnel`;
/// `--no-autoupdate` is ignored; `--loglevel LEVEL` becomes -v, -vv or -q
/// (info: nothing). Other arguments stay. Only before `--`, and only when
/// the command is `tunnel`.
pub(crate) fn cloudflared_compat(args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let Some(words) = args
        .iter()
        .map(|a| a.to_str().map(str::to_string))
        .collect::<Option<Vec<String>>>()
    else {
        return args;
    };
    let end = words.iter().position(|w| w == "--").unwrap_or(words.len());
    let Some(at) = words[..end].iter().position(|w| w == "tunnel") else {
        return args;
    };
    // The command is tunnel (not a value "tunnel" of another command).
    let plain: Vec<String> = words
        .iter()
        .filter(|w| *w != "--no-autoupdate")
        .cloned()
        .collect();
    if command_name(&plain).as_deref() != Some("tunnel") {
        return args;
    }
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let word = &words[i];
        if i >= end {
            out.push(word.clone());
            i += 1;
            continue;
        }
        if i == at + 1 && word == "run" {
            i += 1;
            continue;
        }
        if word == "--no-autoupdate" {
            i += 1;
            continue;
        }
        let level = if let Some(level) = word.strip_prefix("--loglevel=") {
            i += 1;
            Some(level.to_string())
        } else if word == "--loglevel" {
            i += 2;
            words.get(i - 1).cloned()
        } else {
            None
        };
        if let Some(level) = level {
            match level.to_ascii_lowercase().as_str() {
                "debug" => out.push("-v".into()),
                "trace" => out.push("-vv".into()),
                "warn" | "error" | "fatal" | "panic" => out.push("-q".into()),
                _ => {}
            }
            continue;
        }
        out.push(word.clone());
        i += 1;
    }
    out.into_iter().map(Into::into).collect()
}

/// The token file that other users can read.
static OPEN_TOKEN_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// One line of the log for a token file that other users can read. A file of
/// `TUNNEL_TOKEN_FILE` counts for a command that takes its token: an image sets the
/// variable for each command.
pub(crate) fn warn_open_token_file(command: Option<&str>) {
    let Some(path) = OPEN_TOKEN_FILE.get() else {
        return;
    };
    let word = command.and_then(|command| command.split(' ').next());
    let takes = matches!(word, Some("tunnel" | "serve" | "share"));
    if takes || TOKEN_FILE.get() == Some(&"--token-file") {
        tracing::warn!(
            "other users of this host can read the token file {}: chmod 600 it",
            path.display()
        );
    }
}

/// The token of a file (E4): the text with no white space at the ends; an
/// error for an empty or a large file. A file that other users can read gives one
/// line ([`warn_open_token_file`]): a program that has such a file goes on.
fn read_token_file(path: &std::path::Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(path).map_err(|e| {
        let class = match e.kind() {
            std::io::ErrorKind::NotFound => podnet::exit::Fault::NoInput,
            _ => podnet::exit::Fault::Usage,
        };
        podnet::exit::fault(
            class,
            anyhow::anyhow!("the token file {}: {e}", path.display()),
        )
    })?;
    if meta.is_file() && meta.mode() & 0o044 != 0 {
        let _ = OPEN_TOKEN_FILE.set(path.to_path_buf());
    }
    if meta.len() > 64 * 1024 {
        bail!(
            "{} is not a token file: it has {} bytes",
            path.display(),
            meta.len()
        );
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let token = text.trim();
    if token.is_empty() {
        bail!("the token file {} is empty", path.display());
    }
    Ok(token.to_string())
}

/// Read the token of --token-file (or of TUNNEL_TOKEN_FILE) into the token
/// variable of the command, before the parse: the token is then not on a
/// command line, and each user of the token reads it as before. A token
/// flag together with a token file is an error.
/// The flag or variable whose file gave the token (`apply_token_files`).
static TOKEN_FILE: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Where the token of a named tunnel of this command came from: `--token`,
/// the file of `--token-file` or `TUNNEL_TOKEN_FILE`, or `TUNNEL_TOKEN`.
fn token_source(argv: &[String]) -> &'static str {
    let given = argv
        .iter()
        .take_while(|w| *w != "--")
        .any(|w| w == "--token" || w.starts_with("--token="));
    match (given, TOKEN_FILE.get()) {
        (true, _) => "--token",
        (false, Some(file)) => file,
        (false, None) => "TUNNEL_TOKEN",
    }
}

/// The credentials of the token of a named tunnel of `tunnel`, `serve` and
/// `share`. A value that is no token exits 78 with one line ([`named_token`]).
pub(crate) fn tunnel_token(token: &str) -> Result<podnet::config::Credentials> {
    let argv: Vec<String> = std::env::args().collect();
    named_token(token, token_source(&argv))
}

/// [`tunnel_token`] with the source of the token: the line names the
/// source, the part of the token that is wrong (the typed cause of
/// `pod-cloudflare`, `TokenError`) and the step (T-777).
fn named_token(token: &str, source: &str) -> Result<podnet::config::Credentials> {
    use podnet::exit::{fault, Fault};
    podnet::config::parse_token(token).map_err(|e| {
        // Each text of `TokenError` names one part and holds no byte of the
        // token (podcrates v0.91.0, T-3059).
        let why = match pod_cloudflare::fail::find::<podnet::config::TokenError>(&e) {
            Some(kind) => kind.to_string(),
            None => podnet::exit::text_of(&e),
        };
        fault(
            Fault::Config,
            anyhow::anyhow!(
                "{source}: the value is not the token of a named tunnel: {why}; copy the whole token again from the Cloudflare dashboard (the tunnel, its install command)"
            ),
        )
    })
}

pub(crate) fn apply_token_files(argv: &[String]) -> Result<()> {
    let command = command_name(argv);
    if matches!(command.as_deref(), Some("link status" | "link mesh")) {
        return Ok(());
    }
    let relay_connect = matches!(command.as_deref(), Some("relay connect" | "relay status"));
    let variable = if relay_connect {
        podnet::relay_reverse::CONNECT_TOKEN_VARIABLE
    } else {
        "TUNNEL_TOKEN"
    };
    if relay_connect {
        // PODNET_RELAY_CONNECT_TOKEN gives way to --pair-file; the flag of a
        // token does not.
        let given = |flag: &str| {
            argv.iter()
                .any(|w| w == flag || w.strip_prefix(flag).is_some_and(|v| v.starts_with('=')))
        };
        for flag in ["--token", "--token-file"] {
            if given("--pair-file") && given(flag) {
                bail!("{flag} and --pair-file: give one of them");
            }
        }
    }
    let mut path = None;
    let mut words = argv.iter().skip(1);
    while let Some(word) = words.next() {
        if word == "--" {
            break;
        }
        if (word == "--token" || word.starts_with("--token="))
            && argv
                .iter()
                .any(|w| w == "--token-file" || w.starts_with("--token-file="))
        {
            bail!("--token and --token-file: give one of them");
        }
        if let Some(value) = word.strip_prefix("--token-file=") {
            path = Some(PathBuf::from(value));
        } else if word == "--token-file" {
            path = words.next().map(PathBuf::from);
        }
    }
    let path_from_flag = path.is_some();
    if path.is_none() && !relay_connect && std::env::var_os("TUNNEL_TOKEN").is_none() {
        path = std::env::var_os("TUNNEL_TOKEN_FILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
    }
    let Some(path) = path else {
        return Ok(());
    };
    let token = read_token_file(&path)?;
    podnet::relay_reverse::hide_token(&token);
    let _ = TOKEN_FILE.set(if path_from_flag {
        "--token-file"
    } else {
        "TUNNEL_TOKEN_FILE"
    });
    // SAFETY: one thread: the runtime does not exist yet.
    unsafe { std::env::set_var(variable, token) };
    Ok(())
}

/// Whether stdin and stderr are both no terminal (an agent, a pipe, a
/// service).
pub(crate) fn no_terminal() -> bool {
    use std::io::IsTerminal as _;
    !std::io::stdin().is_terminal() && !std::io::stderr().is_terminal()
}

/// The commands that serve until a stop signal. Each one takes --run-for:
/// the hint names it (GitHub #647).
pub(crate) const SERVER_COMMANDS: &[&str] = &[
    "tunnel",
    "serve",
    "share",
    "connect",
    "relay node",
    "derp node",
    "ssh-relay",
];

/// The flags that end a server command without a stop signal: it runs in
/// the background, stops after a time or an event, or does one task and
/// exits (issue 617, T-627: --check, --hash-password, --add-user, --stdio).
const ENDS_ALONE: &[&str] = &[
    "--detach",
    "--run-for",
    "--exit-on-verify",
    "--stop-after",
    "--idle-secs",
    "--check",
    "--hash-password",
    "--add-user",
    "--replace-user",
    "--stdio",
    "--help",
    "-h",
];

/// E12: one line for a server command in the foreground with no terminal
/// (a tool call of an agent waits for its end): --detach or --run-for.
pub(crate) fn foreground_hint(
    command: Option<&str>,
    argv: &[String],
    child: bool,
    no_terminal: bool,
) -> Option<String> {
    let command = command?;
    if child || !no_terminal || !SERVER_COMMANDS.contains(&command) {
        return None;
    }
    let given = |flag: &str| {
        argv.iter()
            .any(|a| a == flag || a.starts_with(&format!("{flag}=")))
    };
    if ENDS_ALONE.iter().any(|f| given(f)) {
        return None;
    }
    Some(format!(
        "podnet {command} runs in the foreground until a stop signal, and no terminal is attached: add --detach to run it in the background (podnet ps, podnet stop), or --run-for SECS"
    ))
}

/// The command of `argv` for the report: `tunnel`, `warp run`, or `None`.
pub(crate) fn command_name(argv: &[String]) -> Option<String> {
    let tree = crate::cli::tree::of(argv);
    let (mut cmd, mut words) = (&tree, Vec::new());
    let mut rest = argv.iter().skip(1);
    while let Some(word) = next_word(&tree, cmd, &mut rest) {
        let Some(sub) = cmd.find_subcommand(word) else {
            break;
        };
        words.push(word.clone());
        cmd = sub;
    }
    (!words.is_empty()).then(|| words.join(" "))
}

/// The next word of `rest` that is no option of `cmd`, no global option of
/// `root` and no value of one. None at `--` and at another option.
pub(crate) fn next_word<'a>(
    root: &clap::Command,
    cmd: &clap::Command,
    rest: &mut impl Iterator<Item = &'a String>,
) -> Option<&'a String> {
    // Issue 181: an option before the subcommand (podnet -q tunnel, podnet
    // --proxy URL warp run) is skipped, with its value; before, the name
    // stopped at the first option.
    while let Some(arg) = rest.next() {
        if arg == "--" {
            return None;
        }
        let Some(option) = arg.strip_prefix('-') else {
            return Some(arg);
        };
        let (name, inline) = match option.split_once('=') {
            Some((n, _)) => (n, true),
            None => (option, false),
        };
        // A global option can also come between two command names.
        let globals = root.get_arguments().filter(|a| a.is_global_set());
        let mut options = cmd.get_arguments().chain(globals);
        let found = match name.strip_prefix('-') {
            Some(long) => options.find(|a| a.get_long() == Some(long)),
            // -vv, -q: the first letter names the option.
            None => name
                .chars()
                .next()
                .and_then(|c| options.find(|a| a.get_short() == Some(c))),
        }?;
        let takes_value = found.get_action().takes_values();
        let short_with_value = !name.starts_with('-') && name.chars().count() > 1;
        if takes_value && !inline && !short_with_value {
            rest.next();
        }
    }
    None
}

/// The global network option of `podnet OPTION pod`, which the pod does not
/// use (issue 189): its proxy is `-x`.
pub(crate) fn pod_network_option(cli: &Cli) -> Option<&'static str> {
    if cli.proxy.is_some() {
        Some("--proxy")
    } else if cli.no_proxy {
        Some("--no-proxy")
    } else if cli.resolve.is_some() {
        Some("--resolve")
    } else if cli.ca_file.is_some() {
        Some("--ca-file")
    } else {
        None
    }
}

/// The arguments of the pod: what follows the word `pod` in `argv` (clap
/// can drop the first `--` of the trailing arguments).
pub(crate) fn pod_args_of(argv: &[String], parsed: &[String]) -> Vec<String> {
    let tail = &argv[argv.len().saturating_sub(parsed.len() + 1)..];
    if tail.first().map(String::as_str) == Some("--") && tail[1..] == *parsed {
        return tail.to_vec();
    }
    parsed.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-777: a value that is no token of a named tunnel names its source,
    /// the part that is wrong, and the step; each exits 78. The words of
    /// the parser alone (`base64: Invalid input length`) are not the line.
    #[test]
    fn a_bad_tunnel_token_names_its_source_and_the_step() {
        use base64::Engine as _;
        let b64 = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
        let uuid = "11111111-2222-3333-4444-555555555555";
        let cases: [(String, &str, &str); 5] = [
            (
                "abc".into(),
                "--token",
                "the token is base64, but its content is not JSON",
            ),
            (
                b64(r#"{"a":"a","t":"x","s":"z"}"#),
                "TUNNEL_TOKEN",
                "the field \"s\" of the token is not base64",
            ),
            (
                b64(r#"{"a":"x"}"#),
                "--token-file",
                "the token has no string field \"t\"",
            ),
            (
                b64(r#"{"a":"x","t":"no","s":"c2VjcmV0"}"#),
                "--token",
                "the field \"t\" of the token is not a UUID",
            ),
            (
                "!!!".into(),
                "--token",
                "the value is not the token of a named tunnel: the token is not base64;",
            ),
        ];
        for (token, source, words) in cases {
            let err = named_token(&token, source).unwrap_err();
            let text = podnet::exit::text(&err);
            assert_eq!(podnet::exit::code_of(&err), 78, "{token}: {text}");
            assert!(text.starts_with(&format!("{source}: ")), "{token}: {text}");
            assert!(text.contains(words), "{token}: {text}");
            assert!(
                text.contains("copy the whole token again"),
                "{token}: {text}"
            );
            assert!(!text.contains("base64: Invalid"), "{token}: {text}");
            assert!(!text.contains("is not valid"), "{token}: {text}");
        }
        let good = b64(&format!(r#"{{"a":"x","t":"{uuid}","s":"c2VjcmV0"}}"#));
        assert!(named_token(&good, "--token").is_ok());
        let argv = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(
            token_source(&argv(&["podnet", "tunnel", "--token", "x"])),
            "--token"
        );
        assert_eq!(
            token_source(&argv(&["podnet", "tunnel", "--token=x"])),
            "--token"
        );
        assert_eq!(
            token_source(&argv(&["podnet", "tunnel", "--", "--token"])),
            "TUNNEL_TOKEN"
        );
    }
}
