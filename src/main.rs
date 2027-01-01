//! podnet command line.

/// `println!`, `print!` and `eprintln!` that drop a failed write (issue
/// 74). The std macros panic when the write fails: a detached instance
/// writes to its log, and a full disk or a closed stream must not stop it.
/// A command that only prints keeps the default action of SIGPIPE.
macro_rules! println {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stdout(), $($arg)*);
    }};
}

macro_rules! print {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::write!(::std::io::stdout(), $($arg)*);
    }};
}

macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stderr(), $($arg)*);
    }};
}

mod cli;

/// One allocator for the static binaries of PodUtils. On another target than musl it is the
/// one of the system.
#[global_allocator]
static ALLOC: pod_alloc::Alloc = pod_alloc::Alloc;

use anyhow::Context;
use clap::FromArgMatches as _;
use tracing_subscriber::EnvFilter;

use cli::argv::{
    apply_token_files, cloudflared_compat, command_name, foreground_hint, no_terminal, pod_args_of,
    pod_network_option, warn_open_token_file, LOG_JSON,
};
use cli::help::{asks_help, error_json, json_wanted, print_error, top_command, usage_hints};
use cli::opts::{detach_of, network_options, replaces_a_socket};
use cli::signals::{install_command_signals, install_signals};
use cli::{async_main, Cli, Command, VERSION};

/// The most time of the end of the process: the stop of the samples of the
/// data path and the shutdown of the runtime together (T-869).
const STOP_BUDGET: std::time::Duration = std::time::Duration::from_secs(2);

fn main() {
    // T-651: the limit of `doctor --quick` counts from the launch.
    podnet::doctor::mark_launch();
    // podnet-netns forks and makes its own runtime. Start it before the async
    // runtime of podnet exists.
    // args() panics on an argument that is not UTF-8 (issue 57); clap then
    // reports the bad argument as a usage error.
    // A detached child (issue 70) closes the descriptors that it got and
    // drops its flag before anything else.
    let args = podnet::detach::prepare(std::env::args_os().collect());
    // Issue 210: the error report gives the refusal of a quick tunnel.
    podnet::report::read_refusals_with(podnet::quicktunnel::retry_of);
    // LOG-1: a panic writes the backtrace, the versions and the last
    // events, under the bound and with redaction at write time.
    podnet::crashlog::install_from_env();
    // PodUtils/podcrates@T-2101: the provider of the process (the hybrid
    // group first) before the first TLS configuration of any command.
    podnet::init_crypto();
    // EGRESS-4: the policy of the deployment is the one that classifies a
    // destination, and it is installed before the first dial.
    if let Err(err) = podnet::policy::install_from_env() {
        eprintln!("podnet: {err}");
        std::process::exit(podnet::exit::CONFIG);
    }
    if let Some(result) = cli::cmd::route::supervisor(&args) {
        if let Err(err) = result {
            eprintln!("podnet: {}", podnet::exit::text(&err));
            std::process::exit(podnet::exit::code_of(&err));
        }
        return;
    }
    // GitHub #725: each dial of a pod (netns, seccomp, `--serve`) asks the
    // same policy before the rules of `-r`.
    podnet_netns::rules::set_permit(|host, port| {
        podnet::policy::permit(host, port)
            .map(drop)
            .map_err(|refused| refused.reason)
    });
    // T-643: an https:// upstream of a pod (and of each other user of the
    // hops of podnet-netns) takes the trust of podnet.
    podnet_netns::upstream::set_proxy_tls(upstream_tls);
    let args = cloudflared_compat(args);
    // T-060: each --egress becomes its old flag (--no-proxy, --proxy,
    // --transport relay, or -x of the pod).
    let args = match cli::way::egress_aliases(args) {
        Ok(args) => args,
        Err(err) => {
            eprintln!("podnet: {err}");
            std::process::exit(podnet::exit::USAGE);
        }
    };
    let argv: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if cli::help::relay_json(&argv) {
        podnet::relay_reverse::events::turn_on();
    }
    if let Err(err) = apply_token_files(&argv) {
        // A file that is missing is no fault of the command line (66).
        let err = match podnet::exit::code_of(&err) {
            podnet::exit::NO_INPUT => err,
            _ => podnet::exit::fault(podnet::exit::Fault::Usage, err),
        };
        let code = podnet::exit::code_of(&err);
        let line = format!("podnet: {}", podnet::exit::text(&err));
        cli::help::print_failure(&err, &line, code);
        std::process::exit(code);
    }
    // T-222: `--help --json` prints the JSON of the command from the model
    // of pod-manual, as `podnet man --json COMMAND` does. For `pod`, only the
    // words before `--` count: the words after it are the program's (T-455).
    let own = match argv.get(1).map(String::as_str) {
        Some("pod") => argv.iter().position(|a| a == "--").unwrap_or(argv.len()),
        _ => argv.len(),
    };
    // T-651: the model costs 1.08 s of CPU in a debug build (more under
    // load), so only a line that asks for help builds it.
    if argv[..own].iter().any(|a| a == "--json") && asks_help(&argv[1..own]) {
        use clap::CommandFactory;
        let manual = podnet::manual::manual(Cli::command());
        if let Some(help) = pod_manual::help::request(&manual, &argv[1..own]).filter(|h| h.json) {
            match pod_manual::help::answer(&manual, &help) {
                Ok(text) => {
                    // T-451: the document has `podnet`, as each document.
                    print!("{}", podnet::status::stamped_text(&text));
                    std::process::exit(podnet::exit::SUCCESS);
                }
                Err(err) => {
                    eprintln!("podnet: {err}");
                    std::process::exit(podnet::exit::USAGE);
                }
            }
        }
    }
    if argv.get(1).map(String::as_str) == Some("pod") {
        pod_variables(&argv[2..]);
        // T-780: a network that is not a hop of the pod gets the line of
        // its rule, as `podnet --egress SPEC pod` gives it.
        if let Err(line) = cli::way::pod_own_hops(&argv[2..]) {
            print_error(&format!("podnet pod: {line}"), podnet::exit::USAGE);
            std::process::exit(podnet::exit::USAGE);
        }
        pod_names();
        std::process::exit(podnet_netns::main_with_args(&argv[2..]));
    }
    // A program asks for the version often, to compare it with its own pin.
    if let [_, flag] = args.as_slice() {
        if flag == "--version" || flag == "-V" {
            println!("podnet {VERSION}");
            return;
        }
    }
    // A login or a health check starts one process each time, so a good
    // command line builds no help. The full tree gives each refusal its text.
    let parsed = cli::tree::parse(&args).map_or_else(
        || {
            top_command()
                .try_get_matches_from(&args)
                .and_then(|matches| Cli::from_arg_matches(&matches))
        },
        Ok,
    );
    // Issue 612: expose stands for another command. main runs that command
    // with its own argument line: --detach and --name after `--` work.
    let (argv, parsed) = match parsed {
        Ok(cli) if matches!(cli.command, Command::Expose(_)) => {
            match cli::cmd::expose::resolve(&argv, cli) {
                Ok((inner, cli)) => (inner, Ok(cli)),
                Err(err) => (argv, Err(err)),
            }
        }
        other => (argv, other),
    };
    let cli = match parsed {
        Ok(cli) => cli,
        Err(err) => {
            use clap::error::ErrorKind;
            // Help that the user asked for exits 0. Help that comes up
            // because a subcommand is missing (podnet net) is a usage error.
            let code = match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => podnet::exit::SUCCESS,
                _ => podnet::exit::USAGE,
            };
            // Issue 181: with --log-format json, a usage error is one JSON
            // line too (found in argv: the parse failed).
            let text = err.render().to_string();
            if code != podnet::exit::SUCCESS && podnet::relay_reverse::events::is_on() {
                let usage = podnet::exit::fault(
                    podnet::exit::Fault::Usage,
                    anyhow::anyhow!("the command line is wrong"),
                );
                cli::help::print_failure(&usage, &text, code);
            } else if code != podnet::exit::SUCCESS && json_wanted(&argv) {
                eprintln!("{}", error_json(&text, code));
            } else {
                let _ = err.print();
                for line in usage_hints(&err) {
                    eprintln!("{line}");
                }
            }
            if code != podnet::exit::SUCCESS {
                podnet::report::send(command_name(&argv).as_deref(), code, None);
            }
            std::process::exit(code);
        }
    };
    let supervisor = matches!(&cli.command, Command::Route(r) if r.alive);
    let command = if supervisor {
        Some("route".to_string())
    } else {
        command_name(&argv)
    };
    LOG_JSON.store(
        cli.log_format == "json",
        std::sync::atomic::Ordering::Relaxed,
    );
    podnet_netns::set_log_json(cli.log_format == "json");
    // Issue 115: -q silences the warnings of the pod too. No thread runs
    // yet.
    if cli.quiet {
        // SAFETY: one thread: the runtime does not exist yet.
        unsafe { std::env::set_var(podnet_netns::QUIET_VARIABLE, "1") };
    }
    // Issue 189: `podnet -v pod -- PROG` (a global option before pod) runs the
    // pod too; before, it panicked. Still one thread: the pod forks.
    if let Command::Pod { args } = &cli.command {
        if let Some(option) = pod_network_option(&cli) {
            // T-643: the roots of the pod are its own --ca-file.
            let instead = match option {
                "--ca-file" => "give the roots to the pod with podnet pod --ca-file FILE",
                _ => "give the proxy to the pod with -x",
            };
            print_error(
                &format!("podnet: podnet pod does not use {option}; {instead} (podnet pod --help)"),
                podnet::exit::USAGE,
            );
            std::process::exit(podnet::exit::USAGE);
        }
        let pod_args = pod_args_of(&argv, args);
        pod_variables(&pod_args);
        pod_names();
        std::process::exit(podnet_netns::main_with_args(&pod_args));
    }
    // Issue 126: a server command holds one descriptor for each connection.
    // A command that runs a program of the user leaves its limit as it is.
    let runs_a_program = matches!(
        command.as_deref(),
        Some("warp exec" | "warp shell" | "warp run" | "autostart run")
    );
    if !runs_a_program {
        podnet::rlimit::raise();
    }
    // T-308: the name of a live link.
    if let (Command::Link(_), Some(detach)) = (&cli.command, detach_of(&cli.command)) {
        if let (Some(name), false) = (&detach.name, podnet::detach::is_child()) {
            let checked = match podnet::instances::run_dir() {
                Ok(dir) => podnet::link_alias::precheck(&dir, name, detach.replace),
                Err(_) => podnet::link_alias::check(name),
            };
            if let Err(err) = checked {
                eprintln!("podnet: {}", podnet::exit::text(&err));
                std::process::exit(podnet::exit::code_of(&err));
            }
        }
    }
    if let Some(max) = detach_of(&cli.command).and_then(|d| d.log_max) {
        podnet::detach::set_log_max(max);
    }
    if let Some(detach) = detach_of(&cli.command).filter(|d| d.detach) {
        let name = command.clone().unwrap_or_default();
        if !podnet::detach::is_child() {
            std::process::exit(podnet::detach::start(&name, &detach.options()));
        }
        if let Err(err) = podnet::detach::child_begin() {
            eprintln!("podnet: --detach: {}", podnet::exit::text(&err));
            std::process::exit(podnet::detach::TEMPFAIL);
        }
    } else if podnet::detach::is_child() {
        eprintln!("podnet: --detach-child is for podnet itself");
        std::process::exit(podnet::exit::USAGE);
    } else if let Some(detach) = detach_of(&cli.command) {
        if detach.replace && !replaces_a_socket(&cli.command) {
            eprintln!("podnet: --replace needs --detach");
            std::process::exit(podnet::exit::USAGE);
        }
        // Issue 209: --name with no --detach registers this process.
        // GitHub #987: forward and cover name it with --instance.
        let flag = podnet::detach::name_flag(command.as_deref().unwrap_or_default());
        match &detach.name {
            Some(name) => {
                if let Err(err) = podnet::instances::check_name(name) {
                    eprintln!("podnet: {flag}: {}", podnet::exit::text(&err));
                    std::process::exit(podnet::exit::USAGE);
                }
                if let Err(err) =
                    podnet::detach::register(name, command.as_deref().unwrap_or_default())
                {
                    // T-712: the class of the error gives the code (a name in
                    // use is 69); an error with no class stays 75.
                    eprintln!("podnet: {flag}: {}", podnet::exit::text(&err));
                    let code = podnet::exit::code_of(&err);
                    std::process::exit(match code {
                        podnet::exit::FAILURE => podnet::detach::TEMPFAIL,
                        code => code,
                    });
                }
            }
            None if detach.no_restart => {
                eprintln!("podnet: --no-restart needs --detach or {flag}");
                std::process::exit(podnet::exit::USAGE);
            }
            None if detach.log_max.is_some() => {
                eprintln!("podnet: --log-max needs --detach or {flag}");
                std::process::exit(podnet::exit::USAGE);
            }
            None => {}
        }
    }
    if let Some(path) = &cli.ca_file {
        podnet::trust::set_ca_file(path.clone());
        // Issue 173: a roots file that cannot be used exits 78 for each
        // command (status and doctor too), before any work.
        if let Err(err) = podnet::trust::context().roots() {
            // Issue 253: trust::roots names the file already.
            let err = podnet::exit::fault(podnet::exit::Fault::Config, err.into());
            print_error(
                &podnet::report::error_line_in(&err, command.as_deref()),
                podnet::exit::code_of(&err),
            );
            let code = podnet::exit::code_of(&err);
            podnet::report::send(command.as_deref(), code, Some(&err));
            std::process::exit(code);
        }
    }
    if let Err(err) = network_options(&cli) {
        // A flag is a usage error; a variable (PODNET_RESOLVE) has its class.
        let err = if podnet::exit::code_of(&err) == podnet::exit::FAILURE {
            podnet::exit::fault(podnet::exit::Fault::Usage, err)
        } else {
            err
        };
        print_error(
            &podnet::report::error_line_in(&err, command.as_deref()),
            podnet::exit::code_of(&err),
        );
        let code = podnet::exit::code_of(&err);
        podnet::report::send(command.as_deref(), code, Some(&err));
        std::process::exit(code);
    }
    // A command that only prints ends at a closed stdout (podnet status |
    // head) with no panic: the default action of SIGPIPE. The server
    // commands keep SIGPIPE ignored.
    if matches!(
        command.as_deref(),
        Some(
            "status"
                | "ports"
                | "components"
                | "qr"
                | "man"
                | "completions"
                | "doctor"
                | "net doctor"
                | "net addresses"
                | "net demo"
        )
    ) {
        // SAFETY: signal() with SIG_DFL, before any thread starts.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    }
    let word = match (cli.quiet, cli.verbose) {
        (true, _) => "warn",
        (false, 0) => "info",
        (false, 1) => "debug",
        (false, _) => "trace",
    };
    let mut level = podnet::report::log_filter(word);
    use cli::cmd::warp::WarpCommand;
    if word == "info"
        && matches!(&cli.command, Command::Warp(args)
        if matches!(args.command, WarpCommand::Status { .. } | WarpCommand::Rotate | WarpCommand::License { .. }))
    {
        level.push_str(",pod_warp::api=warn");
    }
    let filter = match std::env::var("RUST_LOG") {
        Ok(value) if !value.is_empty() => {
            let own = podnet::report::rust_log(&value, word);
            EnvFilter::try_new(own).unwrap_or_else(|e| {
                // Before, a bad RUST_LOG gave the default level with no word.
                eprintln!(
                    "podnet: RUST_LOG={value:?} does not parse ({e}); the log level is {level}"
                );
                EnvFilter::new(&level)
            })
        }
        _ => EnvFilter::new(&level),
    };
    // Colours only on a terminal: a log file or a pipe gets plain text.
    let ansi = match cli.color.as_str() {
        "always" => true,
        "never" => false,
        // A detached instance writes its log to a file (issue 103).
        _ => {
            std::io::IsTerminal::is_terminal(&std::io::stderr())
                && std::env::var_os("NO_COLOR").is_none()
                && !podnet::detach::is_child()
        }
    };
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(podnet::report::TeeStderr)
        // Issue 861: the note of a failed write uses `eprintln!` of std,
        // which panics on a closed stderr. TeeStderr does not fail; this is
        // the second path.
        .log_internal_errors(false);
    if cli.log_format == "json" {
        builder.json().with_ansi(false).init();
    } else {
        builder.with_ansi(ansi).init();
    }
    warn_open_token_file(command.as_deref());
    if let Some(line) = foreground_hint(
        command.as_deref(),
        &argv,
        podnet::detach::is_child(),
        no_terminal(),
    ) {
        tracing::info!("{line}");
    }
    let (serving, mut builder) = if supervisor {
        (None, tokio::runtime::Builder::new_current_thread())
    } else {
        (
            cli::start::serving(&argv),
            tokio::runtime::Builder::new_multi_thread(),
        )
    };
    let result = pod_alloc::runtime(builder.enable_all())
        .context("starting the async runtime")
        .and_then(|runtime| {
            let result = runtime.block_on(async {
                install_command_signals(matches!(&cli.command, Command::Route(r)
                    if r.config.is_some() && !r.check && !r.check_bind && r.export.is_none() && r.to.is_none()), install_signals);
                // T-739, T-740: --run-for and the stop signals cover the
                // start of a server command.
                cli::start::guard(serving, async_main(cli)).await
            });
            // T-869: an orderly end confirms the data path sample of each
            // healthy WARP session (none: no wait); a crash or a kill does
            // not. It and the shutdown of the runtime share one deadline.
            let deadline = std::time::Instant::now() + STOP_BUDGET;
            podnet::ws_relay::confirm_at_stop_within(deadline);
            // T-592: a read of stdin blocks a thread of the runtime until
            // the input ends, and a drop of the runtime waits for each such
            // thread. The command is done: wait at most one second. T-651:
            // the doctor printed its report, and a probe that still blocks
            // (a UDP probe, a git that hangs) must not delay the exit.
            let wait = match command.as_deref() {
                Some("doctor") => std::time::Duration::ZERO,
                _ => std::time::Duration::from_secs(1),
            };
            runtime.shutdown_timeout(
                wait.min(deadline.saturating_duration_since(std::time::Instant::now())),
            );
            result
        });
    podnet::detach::unregister();
    // A cause has its own code only while no byte of stdin and stdout moved.
    if let Err(err) = result.map_err(podnet::stdio::settle) {
        let code = podnet::exit::code_of(&err);
        let line = podnet::report::error_line_in(&err, command.as_deref());
        // Issues 182 and 210: a supervised child tells its supervisor how
        // long the service asks to wait.
        if let Some(secs) = podnet::quicktunnel::retry_of(&err).and_then(|r| r.retry_after_s) {
            podnet::detach::retry_after(secs);
        }
        // The report has the error in "error"; "messages" holds the log
        // lines before it (issue 55: the line was in both).
        cli::help::print_failure(&err, &line, code);
        podnet::report::send(command.as_deref(), code, Some(&err));
        std::process::exit(code);
    }
}

/// T-531: the checks of the variables that each other command runs in
/// `network_options` (a bad PODNET_RESOLVE exits 78). The pod goes to
/// `podnet_netns` before that parse, so it runs them here. The help and the
/// version of the pod do not need them.
fn pod_variables(args: &[String]) {
    let mut own = args.iter().take_while(|a| *a != "--");
    if own.any(|a| matches!(a.as_str(), "-h" | "--help" | "-V" | "--version")) {
        return;
    }
    if let Err(err) = cli::opts::variable_checks() {
        let code = podnet::exit::code_of(&err);
        print_error(
            &format!("podnet pod: {}", podnet::report::chain_text(&err)),
            code,
        );
        std::process::exit(code);
    }
}

/// The trust of an `https://` upstream of the hops of `podnet-netns`
/// (T-643): the roots of podnet, with the `--ca-file` of the pod when it
/// gives one, as for the proxy of the process (T-614).
fn upstream_tls(ca_file: Option<&std::path::Path>) -> podnet_netns::upstream::ProxyTls {
    if let Some(path) = ca_file {
        podnet::trust::set_ca_file(path.to_path_buf());
    }
    podnet_netns::upstream::ProxyTls {
        context: podnet::trust::context().clone(),
        trust: podnet::trust::ws_trust(),
    }
}

/// The names of `podnet pod` (T-135): its messages start with
/// `podnet pod:`, and `--version` prints the version line of podnet.
fn pod_names() {
    podnet_netns::set_program_name("podnet pod");
    podnet_netns::set_version_line(concat!(
        "podnet ",
        env!("CARGO_PKG_VERSION"),
        " (",
        env!("PODNET_BUILD_COMMIT"),
        ")"
    ));
}

#[cfg(test)]
mod tests {
    /// The allocator that runs is the one that a static binary ships.
    #[test]
    fn the_allocator_is_the_one_that_ships() {
        assert_eq!(pod_alloc::secure_level(), pod_alloc::SHIPS);
    }
}
