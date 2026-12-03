//! `podnet service`: a podnet command as a hardened service of the system
//! (T-219). The unit and its install are of `podnet::system_unit`.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand};

use podnet::system_unit::{self, Places, Spec};

#[derive(Args, Debug)]
#[command(subcommand_required = true, arg_required_else_help = false)]
pub(crate) struct ServiceArgs {
    #[command(subcommand)]
    pub(crate) command: ServiceCommand,
}

#[derive(Subcommand, Debug)]
pub(crate) enum ServiceCommand {
    /// Install a systemd unit of the system, podnet-NAME, that runs
    /// `podnet ARGS` at each boot, and start it. It needs root (else exit
    /// 77) and systemd (else exit 69). The token and a proxy password go to
    /// /etc/podnet/NAME.env (mode 0600), not to the unit. The unit has its
    /// own account, the state directory /var/lib/podnet-NAME (a restart
    /// reads the same warp.json), LimitNOFILE=70000, Restart=always and the
    /// hardening of pod-unit (NoNewPrivileges=yes, ProtectSystem=strict).
    Install {
        /// The name of the service (letters, digits, - and _).
        name: String,
        /// The podnet command and its arguments, after `--`, with no leading
        /// `podnet` (one is dropped). The command must parse.
        #[arg(last = true, required = true)]
        args: Vec<String>,
        /// Run as this account (User=ACCOUNT), which must exist and must not
        /// be root (exit 64). The default is an account of the service alone
        /// (DynamicUser=yes).
        #[arg(long, value_name = "ACCOUNT")]
        user: Option<String>,
        /// A path that the service writes, past its state directory
        /// (ReadWritePaths=). Repeat it for more paths.
        #[arg(long = "write-path", value_name = "PATH")]
        write: Vec<PathBuf>,
        /// Print the unit and write nothing. No root is necessary.
        #[arg(long)]
        print_unit: bool,
    },
    /// Remove the service: its unit and /etc/podnet/NAME.env. The state
    /// directory stays. Exit 69 when no service NAME is installed.
    Remove {
        /// The name of the service.
        name: String,
    },
    /// Show the service: its unit, the state of systemd, its file of
    /// variables and the lines of the hardening that its unit lacks. Exit 69
    /// when no service NAME is installed.
    Status {
        /// The name of the service.
        name: String,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
}

pub(crate) fn service(command: ServiceCommand) -> Result<()> {
    let places = Places::default();
    let host = pod_unit::System::default();
    match command {
        ServiceCommand::Install {
            name,
            args,
            user,
            write,
            print_unit,
        } => {
            let args = super::autostart::command_args(args, "service install")?;
            if podnet::autostart::refused_command(&args[0]) {
                return Err(podnet::exit::fault(
                    podnet::exit::Fault::Usage,
                    anyhow::anyhow!("podnet {} cannot run as a service", args[0]),
                ));
            }
            let spec = Spec {
                name,
                args,
                user,
                write,
            };
            let exe = podnet::autostart::lasting_binary()?;
            if print_unit {
                let uid_of = |user: &str| system_unit::account_uid(user, &host);
                let (text, warnings) = system_unit::render(&spec, &exe, &places, &uid_of)?;
                print!("{text}");
                for text in warnings {
                    eprintln!("podnet: warning: {text}");
                }
                return Ok(());
            }
            let env = |k: &str| std::env::var(k).ok();
            for line in system_unit::install(&spec, &exe, &places, &host, &env)? {
                println!("podnet: {line}");
            }
            Ok(())
        }
        ServiceCommand::Remove { name } => {
            for line in system_unit::remove(&name, &places, &host)? {
                println!("podnet: {line}");
            }
            Ok(())
        }
        ServiceCommand::Status { name, json } => {
            let status = system_unit::status(&name, &places, &host)?;
            if json {
                let doc = podnet::status::stamped(serde_json::to_value(&status)?);
                println!("{}", serde_json::to_string(&doc)?);
                return Ok(());
            }
            println!("unit: {}", status.unit.display());
            for (key, value) in &status.systemd {
                println!("{key}: {value}");
            }
            let mode = status.env_mode.as_deref().unwrap_or("none");
            println!("variables: {} (mode {mode})", status.env_file.display());
            println!("state directory: {}", status.state_dir.display());
            match status.missing_hardening.as_slice() {
                [] => println!("hardening: each line"),
                missing => println!("hardening: the unit lacks {}", missing.join(", ")),
            }
            Ok(())
        }
    }
}
