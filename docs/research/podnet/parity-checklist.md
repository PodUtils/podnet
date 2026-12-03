# Parity checklist: the CLI at 3bed023 (0.3.0-beta.12) -> podnet

> Reading of the tree at 3bed023 (2026-11-05). Paths and counts are history. The plan is the record (`TODO/`).

> Walked again on 2026-11-14 (T-340) for the areas that the take of `pod-warp`, the router, the transfer and the
> carriers touched: the `podnet warp` commands (section 3), the WARP variables (5), the WARP files (6), the WARP
> documents (8), the steps of `live.yml` (12) and the fuzz targets (13). 41 boxes were ticked before, 232 after (of
> 620). The router, the transfer and the carriers are new: no item of this list names them.

Tick each item when podnet has it with the same behaviour, or when a
ruling in `docs/decisions.md` records the change. Generated from
`podnet man --json` of the binary of 3bed023 and from a scan of the
tests (`study/tools/gen_checklist.py`). Regenerate it on podnet and
diff the command tree: `podnet man --json | jq '.commands[].path'`.

Columns of the command sections:

* **always-on pins**: four unit tests of `src/main.rs` cover each command
  and each flag of the tree: `the_command_tree_is_valid` (clap debug
  assert), `each_help_screen_passes_the_lint`,
  `the_manual_names_each_command_and_flag`, `each_example_of_the_manual_parses`;
  and `tests/cli.rs::the_man_page_names_each_flag`. They pin that a flag
  exists and is documented, not what it does.
* **tests**: integration tests found by a scan of `tests/*.rs` (a test
  that runs the command). Library tests of the module are in section 11.
* **live**: steps of `.github/workflows/live.yml` (line of the step) and
  the scripts that the steps run.

## 1. Global options (each command)

- [ ] `--ca-file <PATH>`
- [ ] `--proxy <URL>` (env `PODNET_PROXY`)
- [ ] `--no-proxy`
- [ ] `--resolve <HOST=IP>`
- [ ] `-q, --quiet`
- [ ] `-v, --verbose`
- [ ] `--color <COLOR>` (default `auto`; values `auto`, `always`, `never`)
- [ ] `--log-format <LOG_FORMAT>` (default `text`; values `text`, `json`)

Pinned by: `tests/cli.rs` (`log_controls`, `log_format_json_gives_json_lines_only`,
`a_log_to_a_pipe_has_no_colours`, `bad_flag_values_are_usage_errors`,
`the_environment_is_checked_alike`, `status_names_the_kind_and_the_source_of_the_proxy`),
`tests/tls.rs` (`--ca-file`, `SSL_CERT_FILE`), `tests/egress.rs` (`--proxy`, `NO_PROXY`).

## 2. Behaviour of the entry point (`src/main.rs` `main()`)

- [ ] `podnet pod ARGS` and `podnet GLOBAL pod ARGS` hand the rest of argv to `pod_netns::main_with_args` before the runtime starts; a podnet network option before `pod` is a usage error (64) (`tests/cli.rs::a_global_flag_before_pod_does_not_panic`, `main.rs::the_pod_keeps_its_double_dash`)
- [ ] `-q` sets `POD_NETNS_QUIET=1` for the pod
- [ ] cloudflared compatibility of `tunnel`: `tunnel run` = `tunnel`; `--no-autoupdate` dropped; `--loglevel debug|trace|warn|error|fatal|panic` -> `-v`/`-vv`/`-q` (`main.rs::cloudflared_arguments_work`)
- [ ] cloudflared flags with advice (usage hint, no flag): `--logfile`, `--log-directory`, `--pidfile`, `--metrics`, `--origincert`, `--autoupdate-freq`, `--grace-period`, `--edge-ip-version`, `--region`, `--retries`, `--tag`, `--post-quantum` (`CLOUDFLARED_FLAGS`)
- [ ] `--token-file PATH` / `TUNNEL_TOKEN_FILE` read into `TUNNEL_TOKEN` before the parse; for `relay connect` into `PODNET_RELAY_CONNECT_TOKEN`; `--token` with `--token-file` is an error; empty or >64 KiB file is an error (`tests/cli.rs::a_token_comes_from_a_file`)
- [ ] usage error: exit 64; with `--log-format json` the error is one JSON line; else clap text plus hints (port, URL, path, unknown word: `usage_hints`, `word_hint`) (`main.rs::a_word_that_is_no_command_gets_a_hint`, `an_unknown_command_names_the_version`, `a_bad_command_line_is_a_usage_error`)
- [ ] help exits 0; a missing subcommand (`podnet net`) is 64
- [ ] the top help: groups `HELP_GROUPS` and the block `START_HERE`; each command in one group (`main.rs::each_command_is_in_one_help_group`)
- [ ] each command help ends with its examples from `manual::facts::EXAMPLES` (`main.rs::the_help_of_a_command_has_its_examples`)
- [ ] `rlimit::raise()` (soft limit of open files) for each command except `warp exec`, `warp shell`, `warp run`, `autostart run` (`tests/cli.rs::the_soft_limit_of_open_files_is_raised`)
- [ ] `--detach`: parent starts the supervisor and prints the ready document; `--detach-child` refused from a user; `--replace` needs `--detach` (except `connect`); `--name` without `--detach` registers the process; `--no-restart` needs `--detach` or `--name` (`tests/detach.rs`)
- [ ] `--ca-file` checked before any work: a bad file exits 78 for each command
- [ ] `network_options`: `--proxy`, `--no-proxy`, `--resolve`, `PODNET_RESOLVE` set once; a bad flag is 64, a bad variable keeps its class (78)
- [ ] SIGPIPE default action for `status`, `ports`, `qr`, `man`, `completions`, `doctor`, `net doctor`, `net addresses`, `net demo` (`tests/cli.rs::a_full_stdout_is_no_panic`)
- [ ] log level: `RUST_LOG` > `-v`/`-vv`/`-q`; a bad `RUST_LOG` gives a warning and the default level; colours only on a terminal, not with `NO_COLOR`, not in a detached child
- [ ] one info line for a server command in the foreground with no terminal (`tunnel`, `serve`, `share`, `connect`, `relay node`) unless `--detach`, `--run-for`, `--exit-on-verify` (`main.rs::a_foreground_server_with_no_terminal_gets_one_line`)
- [ ] signals: SIGINT, SIGTERM, SIGHUP start a clean stop; SIGHUP stays ignored when the parent ignored it (`tests/signals.rs`, `tests/cli.rs::sigterm_is_a_clean_stop`)
- [ ] a failure: one error line (text or JSON), `hop` line, exit code of `exit::code_of`, report to `PODNET_ERROR_PROGRAM`; a supervised child passes `retry_after_s` to the supervisor (`tests/cli.rs::the_failure_report_has_the_error_once`, `the_error_program_gets_no_secret`)
- [ ] `println!`/`eprintln!` drop a failed write (issue 74) in the binary and the library

## 3. Commands, subcommands and flags

### `podnet tunnel`

- [ ] command exists: Expose a service (cloudflared-style)
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
  - [ ] `--service-url <SERVICE_URL>` (default `https://api.trycloudflare.com`)
  - [ ] `--user-agent <USER_AGENT>`
  - [ ] `--ha-connections <HA_CONNECTIONS>`
  - [ ] `--protocol <PROTOCOL>` (values `auto`, `quic`, `http2`, `h2`)
  - [ ] `--transport <TRANSPORT>` (default `auto`; values `auto`, `direct`, `warp`, `relay`)
  - [ ] `--relay <URL>` (default `https://tcp.ssh.relay.ajam.dev`; env `PODNET_RELAY`)
  - [ ] `--warp-identity <PATH>`
  - [ ] `--leg-failover <LEG_FAILOVER>` (default `staggered`; env `PODNET_LEG_FAILOVER`; values `staggered`, `serial`)
  - [ ] `--no-verify`
  - [ ] `--qr`
  - [ ] `--json`
  - [ ] `--run-for <RUN_FOR>`
  - [ ] `--auth-user <USER>` (env `PODNET_AUTH_USER`)
  - [ ] `--auth-password-file <FILE>` (env `PODNET_AUTH_PASSWORD_FILE`)
  - [ ] `--check`
  - [ ] `--url <URL>`
  - [ ] `--unix <UNIX>`
  - [ ] `--port <PORT>`
  - [ ] `--tcp <TCP>`
  - [ ] `--forward <FORWARD>`
  - [ ] `--hello-world`
  - [ ] `--config <CONFIG>`
  - [ ] `--token <TOKEN>` (env `TUNNEL_TOKEN`)
  - [ ] `--token-file <PATH>` (env `TUNNEL_TOKEN_FILE`)
  - [ ] `--credentials-file <CREDENTIALS_FILE>`
  - [ ] `--no-tls-verify`
  - [ ] `--http-host-header <HTTP_HOST_HEADER>`
  - [ ] `--strip-accept-encoding`
- tests: `cli.rs::a_bad_configuration_exits_78`, `cli.rs::a_config_with_no_rule_fails_the_check`, `cli.rs::a_log_to_a_pipe_has_no_colours`, `cli.rs::a_missing_value_is_not_an_unknown_flag`, `cli.rs::a_token_comes_from_a_file`, `cli.rs::auth_user_flags`, `cli.rs::bad_credentials_exit_78`, `cli.rs::bad_flag_values_are_usage_errors`, `cli.rs::bad_input_gives_usage_errors_not_panics`, `cli.rs::check_mode`, `cli.rs::completion_scripts`, `cli.rs::error_messages_have_one_shape`, `cli.rs::exit_codes_of_flags_and_configuration`, `cli.rs::help_and_version_exit_0`, `cli.rs::log_controls`, `cli.rs::log_format_json_gives_json_lines_only`, `cli.rs::the_config_file_gives_the_protocol_and_the_connections`, `cli.rs::the_environment_is_checked_alike`, `cli.rs::the_error_program_gets_no_secret`, `cli.rs::the_failure_report_has_the_error_once`, `cli.rs::the_log_holds_no_secret`, `cli.rs::tunnel_tcp_takes_the_scheme_and_warns`, `detach.rs::no_ready_in_time_exits_75_and_leaves_no_record`, `docs.rs::the_readme_names_each_command_with_detach`, `egress.rs::a_407_names_the_schemes`, `egress.rs::a_proxy_refusal_names_the_hop_and_keeps_the_text`, `egress.rs::no_proxy_bypasses_the_proxy`, `egress.rs::socks5_carries_the_api_and_the_edge`, `egress.rs::socks5_resolves_the_target_with_the_pins`, `signals.rs::a_sigterm_to_pid_1_during_provisioning_stops_podnet`; `src/main.rs`: `cloudflared_arguments_work`, `a_foreground_server_with_no_terminal_gets_one_line`, `a_sigterm_after_the_ready_line_stops_the_verify_cleanly`
- live: L113 SIGTERM; L132 --detach/ps/logs/stop; L152 --auth-user; L317 autostart unit; live-ws-url.sh; live-throughput.sh

### `podnet serve`

- [ ] command exists: Serve a directory over a tunnel
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
  - [ ] `--service-url <SERVICE_URL>` (default `https://api.trycloudflare.com`)
  - [ ] `--user-agent <USER_AGENT>`
  - [ ] `--ha-connections <HA_CONNECTIONS>`
  - [ ] `--protocol <PROTOCOL>` (values `auto`, `quic`, `http2`, `h2`)
  - [ ] `--transport <TRANSPORT>` (default `auto`; values `auto`, `direct`, `warp`, `relay`)
  - [ ] `--relay <URL>` (default `https://tcp.ssh.relay.ajam.dev`; env `PODNET_RELAY`)
  - [ ] `--warp-identity <PATH>`
  - [ ] `--leg-failover <LEG_FAILOVER>` (default `staggered`; env `PODNET_LEG_FAILOVER`; values `staggered`, `serial`)
  - [ ] `--no-verify`
  - [ ] `--qr`
  - [ ] `--json`
  - [ ] `--run-for <RUN_FOR>`
  - [ ] `--auth-user <USER>` (env `PODNET_AUTH_USER`)
  - [ ] `--auth-password-file <FILE>` (env `PODNET_AUTH_PASSWORD_FILE`)
  - [ ] `--check`
  - [ ] `--dir <DIR>` (required)
  - [ ] `--spa`
  - [ ] `--local <ADDR>`
  - [ ] `--token <TOKEN>` (env `TUNNEL_TOKEN`)
  - [ ] `--token-file <PATH>` (env `TUNNEL_TOKEN_FILE`)
- tests: `cli.rs::bad_credentials_exit_78`, `cli.rs::check_mode`, `cli.rs::error_messages_have_one_shape`, `cli.rs::serve_local_serves_files_on_a_unix_socket`, `cli.rs::serve_local_serves_files_on_tcp`
- live: -

### `podnet share`

- [ ] command exists: Share files or a local port in a session with a PIN
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
  - [ ] `--service-url <SERVICE_URL>` (default `https://api.trycloudflare.com`)
  - [ ] `--user-agent <USER_AGENT>`
  - [ ] `--ha-connections <HA_CONNECTIONS>`
  - [ ] `--protocol <PROTOCOL>` (values `auto`, `quic`, `http2`, `h2`)
  - [ ] `--transport <TRANSPORT>` (default `auto`; values `auto`, `direct`, `warp`, `relay`)
  - [ ] `--relay <URL>` (default `https://tcp.ssh.relay.ajam.dev`; env `PODNET_RELAY`)
  - [ ] `--warp-identity <PATH>`
  - [ ] `--leg-failover <LEG_FAILOVER>` (default `staggered`; env `PODNET_LEG_FAILOVER`; values `staggered`, `serial`)
  - [ ] `--no-verify`
  - [ ] `--qr`
  - [ ] `--json`
  - [ ] `--run-for <RUN_FOR>`
  - [ ] `--auth-user <USER>` (env `PODNET_AUTH_USER`)
  - [ ] `--auth-password-file <FILE>` (env `PODNET_AUTH_PASSWORD_FILE`)
  - [ ] `--check`
  - [ ] `--mode <MODE>` (values `upload`, `download`, `proxy`)
  - [ ] `--dir <DIR>`
  - [ ] `--file <FILE>`
  - [ ] `--port <PORT>`
  - [ ] `--unix <PATH>`
  - [ ] `--password`
  - [ ] `--stop-after`
  - [ ] `--idle-secs <IDLE_SECS>` (default `900`)
  - [ ] `--max-request <BYTES>` (default `100000000`)
  - [ ] `--token <TOKEN>` (env `TUNNEL_TOKEN`)
  - [ ] `--token-file <PATH>` (env `TUNNEL_TOKEN_FILE`)
- tests: `cli.rs::a_bare_share_names_the_modes`, `cli.rs::check_mode`, `cli.rs::error_messages_have_one_shape`, `cli.rs::exit_codes_of_flags_and_configuration`, `cli.rs::share_proxy_takes_a_unix_socket`; `src/main.rs`: `the_share_mode_follows_the_flags`, `the_idle_clock_starts_when_the_session_serves`
- live: L228 live-share.sh (QUIC, HTTP/2)

### `podnet connect`

- [ ] command exists: Bridge a local socket to a remote WebSocket forward endpoint
  - [ ] `<REMOTE>` (required)
  - [ ] `-L, --local <LOCALS>` (required; repeatable)
  - [ ] `--run-for <RUN_FOR>`
  - [ ] `--no-check`
  - [ ] `--auth-user <USER>` (env `PODNET_AUTH_USER`)
  - [ ] `--auth-password-file <FILE>` (env `PODNET_AUTH_PASSWORD_FILE`)
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
- tests: `cli.rs::bad_flag_values_are_usage_errors`, `cli.rs::exit_codes_of_flags_and_configuration`, `cli.rs::sigterm_is_a_clean_stop`, `connect.rs::connect_detach_is_in_ps_and_stops`, `connect.rs::connect_dials_through_the_proxy`, `connect.rs::connect_exits_69_when_the_remote_does_not_answer`, `connect.rs::connect_keeps_a_live_socket_and_other_files`, `connect.rs::connect_uses_resolve_pins`
- live: L219 live-throughput.sh (--forward WebSocket)

### `podnet ports`

- [ ] command exists: List local TCP ports that are listening
  - [ ] `--json`
  - [ ] `--probe`
- tests: `cli.rs::an_empty_environment_works`, `cli.rs::invalid_values_are_refused`, `cli.rs::json_documents_have_the_schema_and_the_version`, `cli.rs::ports_json_is_one_object`
- live: -

### `podnet bug-report`

- [ ] command exists: Print a text for a bug report: the version, podnet status, the detached instances and the end of their logs, and the names of the variables that are set. Device IDs, tunnel IDs, tokens and credentials are hidden. No network unless --doctor
  - [ ] `--doctor`
- tests: none found
- live: -

### `podnet completions`

- [ ] command exists: Print a completion script for a shell: bash, zsh, fish, elvish or powershell
  - [ ] `<SHELL>` (required; values `bash`, `elvish`, `fish`, `powershell`, `zsh`)
- tests: `cli.rs::bad_input_gives_usage_errors_not_panics`, `cli.rs::completion_scripts`
- live: -

### `podnet update`

- [ ] command exists: Replace this binary with the binary of a release, after checking its signature (cosign, release.yml at the tag) and its SHA-256
  - [ ] `--check`
  - [ ] `--rollback`
  - [ ] `--force`
- tests: `cli.rs::exit_codes_of_flags_and_configuration`, `cli.rs::update_refuses_a_tag_with_a_path`, `egress.rs::a_proxy_host_that_does_not_resolve_is_an_error_not_a_crash`, `egress.rs::a_proxy_url_with_no_password_is_shown`
- live: L294 --check, --version, --rollback

### `podnet qr`

- [ ] command exists: Print a QR code for a URL
  - [ ] `<URL>` (required)
- tests: none found
- live: -

### `podnet demo`

- [ ] command exists: Test the full path: a built-in origin, a tunnel, a fetch of the URL
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
  - [ ] `--service-url <SERVICE_URL>` (default `https://api.trycloudflare.com`)
  - [ ] `--user-agent <USER_AGENT>`
  - [ ] `--ha-connections <HA_CONNECTIONS>`
  - [ ] `--protocol <PROTOCOL>` (values `auto`, `quic`, `http2`, `h2`)
  - [ ] `--transport <TRANSPORT>` (default `auto`; values `auto`, `direct`, `warp`, `relay`)
  - [ ] `--relay <URL>` (default `https://tcp.ssh.relay.ajam.dev`; env `PODNET_RELAY`)
  - [ ] `--warp-identity <PATH>`
  - [ ] `--leg-failover <LEG_FAILOVER>` (default `staggered`; env `PODNET_LEG_FAILOVER`; values `staggered`, `serial`)
  - [ ] `--no-verify`
  - [ ] `--qr`
  - [ ] `--json`
  - [ ] `--run-for <RUN_FOR>`
  - [ ] `--auth-user <USER>` (env `PODNET_AUTH_USER`)
  - [ ] `--auth-password-file <FILE>` (env `PODNET_AUTH_PASSWORD_FILE`)
  - [ ] `--check`
  - [ ] `--exit-on-verify`
  - [ ] `--token <TOKEN>` (env `TUNNEL_TOKEN`)
  - [ ] `--token-file <PATH>` (env `TUNNEL_TOKEN_FILE`)
- tests: `cli.rs::check_mode`
- live: L94/L97/L100 QUIC, HTTP/2, --json; L171 UDP drop; L185 UDP refused; L199 CONNECT proxy and http+exec; L248 DNS; L283 --resolve pin; L356 --transport warp; L361 staggered legs; L381 --transport relay, --check; v6only/acceptance.sh

### `podnet net`

- [ ] command exists: Userspace virtual networking (no kernel interfaces)
- tests: `cli.rs::bad_input_gives_usage_errors_not_panics`, `cli.rs::error_messages_have_one_shape`
- live: -

### `podnet net demo`

- [ ] command exists: Prove the userspace TCP handshake + transfer in-process
- tests: none found
- live: -

### `podnet net doctor`

- [ ] command exists: Probe what this host permits
  - [ ] `--json`
- tests: `cli.rs::doctor_tells_listen_from_bind`, `cli.rs::the_environment_is_checked_alike`
- live: L185 (UDP answered / refused)

### `podnet net shim`

- [ ] command exists: Build (or locate) the LD_PRELOAD shim and print how to use it
  - [ ] `--out <OUT>`
  - [ ] `--log`
  - [ ] `--map-loopback`
  - [ ] `--json`
- tests: `shim_direct.rs::a_built_shim_needs_no_compiler_later`
- live: -

### `podnet net addresses`

- [ ] command exists: Print the default virtual address plan
  - [ ] `--json`
- tests: `cli.rs::an_empty_environment_works`, `cli.rs::bad_input_gives_usage_errors_not_panics`, `cli.rs::error_messages_have_one_shape`
- live: -

### `podnet net proxy`

- [x] command exists: Run a SOCKS5 / HTTP CONNECT proxy into the virtual network
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
  - [x] `--listen <LISTEN>` (default `unix:/tmp/podnet-vnet.socks`)
  - [x] `--map <NAME=ADDR>` (repeatable)
  - [x] `--forward <VIRT=REAL>` (repeatable)
  - [x] `--port <PORT>` (default `80`)
  - [x] `--run-for <RUN_FOR>`
  - [ ] `--switch <SWITCH>`
  - [ ] `--switch-token-file <PATH>`
  - [ ] `--address <ADDRESS>`
  - [ ] `--drop <DROP>` (default `0`)
  - [ ] `--duplicate <DUPLICATE>` (default `0`)
  - [ ] `--reorder <REORDER>` (default `0`)
  - [ ] `--seed <SEED>` (default `1`)
  - [ ] `--control <CONTROL>`
  - [ ] `--import <VIRT>` (repeatable)
- tests: `cli.rs::a_port_0_listener_prints_the_bound_port`, `cli.rs::a_tcp_switch_needs_a_token`, `cli.rs::the_fault_flags_need_a_switch_and_a_probability`, `cli.rs::the_socket_rule_of_net_and_relay`; `src/main.rs`: `the_pairs_of_listen_identity`
- live: -

### `podnet net switch`

- [ ] command exists: Run a switch that connects stacks on this host and on other hosts
  - [ ] `--listen <LISTEN>` (default `unix:/tmp/podnet-vnet.switch`)
  - [ ] `--switch-token-file <PATH>`
  - [ ] `--run-for <RUN_FOR>`
  - [ ] `--detach`
  - [ ] `--name <NAME>`
  - [ ] `--ready-timeout <SECS>` (default `60`)
  - [ ] `--replace`
  - [ ] `--no-restart`
- tests: `cli.rs::a_port_0_listener_prints_the_bound_port`, `cli.rs::a_tcp_switch_needs_a_token`, `cli.rs::autostart_from_an_instance_keeps_its_secrets_and_drops_detach_options`, `cli.rs::the_socket_rule_of_net_and_relay`, `detach.rs::a_child_goes_on_when_its_supervisor_is_killed`, `detach.rs::a_detached_instance_outlives_the_shell_that_started_it`, `detach.rs::a_failure_before_ready_gives_the_code_and_leaves_no_record`, `detach.rs::a_killed_instance_is_removed_and_can_start_again`, `detach.rs::a_named_foreground_process_is_in_ps_and_stops`, `detach.rs::a_named_foreground_process_keeps_no_secret_in_its_record`, `detach.rs::a_planned_end_is_not_restarted`, `detach.rs::a_second_start_with_the_same_name_is_the_same_instance`, `detach.rs::detach_options_need_detach_and_other_commands_refuse_it`, `detach.rs::detach_prints_only_the_ready_document_on_stdout`, `detach.rs::no_secret_in_the_arguments_of_the_child_or_in_the_record`, `detach.rs::stop_keeps_the_locks_of_a_live_instance_with_a_bad_record`, `detach.rs::stop_logs_and_wait`, `detach.rs::the_log_has_the_startup_lines_of_this_start`, `detach.rs::the_supervisor_starts_a_killed_child_again`, `detach.rs::two_starts_at_the_same_time_give_one_instance`
- live: -

### `podnet net tailscale`

- [x] command exists: Run a SOCKS5 / HTTP CONNECT front door to a tailnet through tailscaled
  - [x] `--socket <SOCKET>` (default `/var/run/tailscale/tailscaled.sock`)
  - [x] `--listen <LISTEN>` (default `unix:/tmp/podnet-socks.sock`)
  - [x] `--port <PORT>` (default `80`)
  - [x] `--run-for <RUN_FOR>`
- tests: `cli.rs::a_missing_upstream_is_named_at_start`
- live: -

### `podnet net socksify`

- [ ] command exists: Build the LD_PRELOAD shim that sends tailnet connects to a front door
  - [ ] `--out <OUT>`
  - [ ] `--socket <PATH>` (default `/tmp/podnet-socks.sock`)
  - [ ] `--log`
  - [ ] `--json`
- tests: `cli.rs::socksify_takes_a_socket_path`
- live: -

### `podnet net ts-shims`

- [ ] command exists: Write the user-table shims that Tailscale SSH needs on a host with no /etc/passwd
  - [ ] `--out <OUT>`
  - [ ] `--user <USER>`
  - [ ] `--uid <UID>`
  - [ ] `--gid <GID>`
  - [ ] `--shell <SHELL>`
  - [ ] `--json`
- tests: `cli.rs::ts_shims_skips_a_directory_open_to_others`
- live: -

### `podnet warp`

- [x] command exists: Cloudflare WARP client: registration, account, proxy, run
  (the flags below are global to each `warp` subcommand)
  - [x] `--identity <PATH>`
  - [x] `--ephemeral`
  - [x] `--resolver <SPEC>` (repeatable; env `PODNET_WARP_RESOLVERS`)
  - [x] `--device-name <NAME>` (env `PODNET_WARP_DEVICE_NAME`)
  - [x] `--device-model <MODEL>` (env `PODNET_WARP_DEVICE_MODEL`)
  - [x] `--device-locale <LOCALE>` (env `PODNET_WARP_DEVICE_LOCALE`)
  - [x] `--fragment-client-hello <MODE>` (env `PODNET_WARP_FRAGMENT`)
  - [x] `--fragment-size <MIN[-MAX]>` (env `PODNET_WARP_FRAGMENT_SIZE`)
  - [x] `--cc <NAME>` (env `PODNET_WARP_CC`)
  - [x] `--session-max-age <SECS>` (env `PODNET_WARP_SESSION_MAX_AGE`)
  - [x] `--no-relay`
  - [x] `--masque-endpoint <IP:PORT>`
  - [x] `--masque-sni <NAME>`
  - [x] `--masque-transport <PROTOCOL>` (env `PODNET_WARP_MASQUE_TRANSPORT`; values `h2`, `h3`)
  - [x] `--transport <TRANSPORT>` (env `PODNET_WARP_TRANSPORT`; values `masque`, `wireguard`)
  - [x] `--wireguard-endpoint <IP:PORT>` (env `PODNET_WARP_WG_ENDPOINT`)
  - [x] `--carry <CARRY>` (env `PODNET_WARP_CARRY`; values `none`, `wg`)
  - [x] `--carry-endpoint <IP:PORT>` (env `PODNET_WARP_CARRY_ENDPOINT`)
- tests: `cli.rs::bad_input_gives_usage_errors_not_panics`, `cli.rs::the_log_holds_no_secret`, `cli.rs::warp_status_registers_no_device`
- live: -
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; the global flags are flags of each subcommand (`tests/docs.rs::the_readme_does_not_call_warp_flags_global`); `tests/cli/exit_codes.rs::bad_input_gives_usage_errors_not_panics`, `tests/cli/log.rs::the_log_holds_no_secret`, `tests/cli/warp.rs::warp_status_registers_no_device`; the code is glue over `pod-warp` (`src/warp/`).

### `podnet warp register`

- [x] command exists: Register a device (or load the saved one) and print it
- tests: none found
- live: L446; L463 (second API host)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/warp_stand_in.rs::warp_stand_in_register_saves_one_device_and_a_second_run_loads_it`, `warp_stand_in_register_names_the_limit_of_new_devices`, `tests/warp_register.rs`; live "WARP account and probe", "WARP API through its second host".

### `podnet warp status`

- [x] command exists: Print the device and the account (type, WARP+ state, quota)
  - [x] `--json`
- tests: `docs.rs::the_readme_does_not_call_warp_flags_global`; `src/main.rs`: `warp_license_and_status_fields`
- live: L446; L463
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/warp_stand_in.rs::warp_stand_in_status_reads_the_account_of_the_saved_device`, `src/cli/cmd/warp/cli_tests.rs::warp_license_and_status_fields`; live "WARP account and probe".

### `podnet warp license`

- [x] command exists: Attach a WARP+ license key to the device
  - [x] `<KEY>` (required)
- tests: none found; `src/main.rs`: `warp_license_and_status_fields`, `license_and_expose_classes`
- live: -
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/warp_stand_in.rs::warp_stand_in_license_from_stdin_reaches_the_api`, `src/cli/cmd/warp/cli_tests.rs::warp_license_and_status_fields`.

### `podnet warp rotate`

- [x] command exists: Make a new MASQUE key and enrol it. The old key stops working
- tests: none found
- live: -
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/warp_stand_in.rs::warp_stand_in_rotate_enrols_a_new_key_for_the_same_device`.

### `podnet warp delete`

- [x] command exists: Remove the device from the WARP service and delete the saved file
- tests: none found
- live: L463; L924 (cleanup); live-batch2.sh
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/warp_stand_in.rs::warp_stand_in_delete_removes_the_device_and_the_file`; live "WARP API through its second host", "Remove the WARP device".

### `podnet warp probe`

- [x] command exists: Open the tunnel and test TCP connects through it. Exit 69 when a target fails
  - [x] `--target <TARGET>` (repeatable)
- tests: `cli.rs::the_environment_is_checked_alike`; `src/main.rs`: `probe_targets_take_a_name_or_an_address`
- live: L446; L510 (through the relay); live-batch2.sh (--fragment-client-hello, --masque-transport h3, --transport wireguard)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/cli/startup.rs::the_environment_is_checked_alike`, `src/cli/cmd/tunnel_tests.rs::probe_targets_take_a_name_or_an_address`; live "WARP account and probe", "WARP probe through the WebSocket relay", `scripts/live-batch2.sh`.

### `podnet warp exit`

- [x] command exists: Open the tunnel and print its exit: the data center (colo), the country and the address that a destination sees (from http://1.1.1.1/cdn-cgi/trace), and the IPv6 egress address (the trace at 2606:4700:4700::1111, else the TXT of whoami.cloudflare). Exit 69 when there is no answer
  - [x] `--json`
  - [x] `--no-ipv6`
- tests: none found
- live: live-batch2.sh (--json; --carry wg --transport)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; live `scripts/live-batch2.sh` (`warp exit --json`, `--carry wg`).

### `podnet warp export`

- [x] command exists: Print a WireGuard config of a new WARP device (wg-quick or JSON), for other clients. The device and its private key are in warp-wg.json of the state directory, not in warp.json. Its data path is WireGuard on UDP (port 2408), not MASQUE on TCP 443. The output holds the private key: a terminal is refused with no --out (--out - prints it), and a redirected file becomes mode 0600
  - [x] `--format <FORMAT>` (default `wg-quick`; values `wg-quick`, `json`)
  - [x] `--out <FILE>`
  - [x] `--export-identity <FILE>`
  - [x] `--endpoint <HOST:PORT>`
  - [x] `--keepalive <SECS>` (default `25`)
  - [x] `--new`
  - [x] `--delete`
- tests: none found
- live: live-batch2.sh (--format json, --export-identity, --delete)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `src/warp/export.rs::the_wg_quick_config`, `tests/commands.rs::warp_export_check_is_a_flag`; live `scripts/live-batch2.sh` (`--format json`, `--export-identity`, `--delete`).

### `podnet warp scan`

- [x] command exists: Measure front doors of WARP: the TCP connect and the TLS handshake with the pinned key, for each --candidate and the front doors of the device record. The fastest goes first. Exit 69 when none answers
  - [x] `--candidate <IP[:PORT]>` (repeatable)
  - [x] `--timeout-ms <MS>` (default `3000`)
  - [x] `--json`
- tests: `cli.rs::invalid_values_are_refused`; `src/main.rs`: `the_front_doors_of_a_scan`
- live: live-batch2.sh (--candidate --json)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/cli/exit_codes.rs::invalid_values_are_refused`, `src/cli/cmd/warp/cli_tests.rs::the_front_doors_of_a_scan`; live `scripts/live-batch2.sh`.

### `podnet warp forward`

- [x] command exists: Forward local listeners through WARP (as ssh -L): each connection to LISTEN goes through the tunnel to HOST:PORT
  - [x] `-L, --local <LISTEN=HOST:PORT>` (required; repeatable; env `PODNET_WARP_FORWARD`)
  - [x] `--strict`
  - [x] `--max-connections <N>` (default `32`)
  - [x] `--run-for <RUN_FOR>`
  - [x] `--detach`
  - [x] `--name <NAME>`
  - [x] `--ready-timeout <SECS>` (default `60`)
  - [x] `--replace`
  - [x] `--no-restart`
- tests: none found
- live: live-batch2.sh (-L --run-for)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `-L` is required unless `--list` (a new flag): `podnet warp forward` with neither exits 64; `tests/commands.rs::warp_forward_list_prints_the_forwards_of_ps`; live `scripts/live-batch2.sh` (`-L`, `--run-for`).

### `podnet warp proxy`

- [x] command exists: Run a local SOCKS5 and HTTP CONNECT proxy whose traffic goes through WARP (the proxy mode of the WARP client)
  - [x] `--listen <LISTEN>` (repeatable; default `tcp://127.0.0.1:40000`)
  - [x] `--strict`
  - [x] `--max-connections <N>` (default `0`)
  - [x] `--dns <ADDR>`
  - [x] `--proxy-user <USER>` (env `PODNET_PROXY_USER`)
  - [x] `--proxy-password-file <FILE>` (env `PODNET_PROXY_PASSWORD_FILE`)
  - [x] `-r, --rule <KIND:VALUE=ACTION>` (repeatable; env `PODNET_WARP_RULES`)
  - [x] `--l4` (env `PODNET_WARP_L4`)
  - [x] `--l4-sni <NAME>` (default `consumer-masque-proxy.cloudflareclient.com`)
  - [x] `--listen-identity <LISTEN=PATH>` (repeatable)
  - [x] `--rules-file <FILE>` (env `PODNET_WARP_RULES_FILE`)
  - [x] `--rule-default <ACTION>` (default `tunnel`)
  - [x] `--check`
  - [x] `--run-for <RUN_FOR>`
  - [x] `--detach`
  - [x] `--name <NAME>`
  - [x] `--ready-timeout <SECS>` (default `60`)
  - [x] `--replace`
  - [x] `--no-restart`
- tests: none found; `src/main.rs`: `the_pairs_of_listen_identity`
- live: L487 (exit 69); L772 --listen --dns, SOCKS5 UDP, IPv6, TCP burst vs beta.6; live-batch2.sh (rules, nested --proxy, --cc, h3, --l4 --l4-sni, wireguard)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `src/cli/cmd/warp/cli_tests.rs::the_pairs_of_listen_identity`, `tests/rule_words.rs`, `src/networks/warp_tests.rs` (the stand-in edge); live "WARP proxy", "Exit 69 for an unavailable path", `scripts/live-batch2.sh`.

### `podnet warp up`

- [x] command exists: Start WARP for this sandbox, in the background: a detached warp proxy on 127.0.0.1:PORT and on a unix socket, and an env file with the proxy variables. Later shells join it with `eval "$(podnet warp env)"`, `podnet warp exec -- CMD`, `podnet warp shell`, or --persist
  - [x] `--port <PORT>` (default `40000`)
  - [x] `--persist`
  - [x] `--env-d`
  - [x] `--ready-timeout <READY_TIMEOUT>` (default `90`)
  - [x] `--tun`
  - [x] `--replace`
  - [x] `--dns <ADDR>`
  - [x] `--proxy-user <USER>` (env `PODNET_PROXY_USER`)
  - [x] `--proxy-password-file <FILE>` (env `PODNET_PROXY_PASSWORD_FILE`)
- tests: none found; `src/main.rs`: `warp_up_tun_keeps_the_front_door`, `the_warp_up_summary_starts_with_what_works`, `the_warp_proxy_of_warp_up_parses`
- live: L487 (--tun exit 69); L525 (TCP listener refused); L549 (--persist, re-up keeps pid, one-root CA)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `src/cli/cmd/warp/cli_tests.rs::warp_up_tun_keeps_the_front_door`, `the_warp_proxy_of_warp_up_parses`, `src/warp/find.rs::the_warp_up_summary_starts_with_what_works`, the tests of `src/warp/up.rs`; live "warp up with its TCP listener refused", "warp up, env, exec, --persist and down".

### `podnet warp down`

- [x] command exists: Stop what podnet warp up started, and remove its env file and its block in ~/.bashrc and ~/.profile
- tests: none found
- live: L525; L549
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; the tests of `src/warp/up.rs`; live "warp up with its TCP listener refused", "warp up, env, exec, --persist and down".

### `podnet warp env`

- [x] command exists: Print the proxy variables of the running podnet warp up, for `eval "$(podnet warp env)"`. Exit 69 with no output when warp up has no TCP listener (no proxy variables)
- tests: `cli.rs::warp_env_with_no_proxy_variables_exits_69`
- live: L525; L549
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/cli/warp.rs::warp_env_with_no_proxy_variables_exits_69`; live "warp up, env, exec, --persist and down".

### `podnet warp exec`

- [x] command exists: Run a program under the pod of the running podnet warp up: TCP, DNS and UDP go through WARP, also for static binaries
  - [x] `-r, --rule <SPEC>` (repeatable)
  - [x] `<PROGRAM>...` (required; repeatable)
- tests: none found
- live: L525; L549
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/detach/warp_exec.rs`, `tests/pod_backend_line.rs::warp_exec_names_its_backend_once`, `tests/commands.rs::warp_exec_names_each_socket_tried`; live "warp up, env, exec, --persist and down".

### `podnet warp shell`

- [x] command exists: Run $SHELL under the pod of the running podnet warp up. When it does not run, the shell starts as it is (with the proxy variables when the env file is there)
- tests: none found
- live: -
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; no test runs the command (section 14); a run here on ce6352c with no `warp up` (`SHELL=/bin/sh`, stdin `echo via-stdin`): the line "the WARP proxy is not running ... the shell starts with no pod", the shell ran the line, exit 0.

### `podnet warp nc`

- [x] command exists: A byte pipe from stdin and stdout to HOST:PORT through WARP, for `ssh -o ProxyCommand='podnet warp nc %h %p'` and git over SSH. It uses the running podnet warp up, else a WARP session of its own
  - [x] `<HOST>` (required)
  - [x] `<PORT>` (required)
  - [x] `--via-relay`
  - [x] `-u, --udp`
  - [x] `--idle <SECS>`
  - [x] `-N, --shutdown`
- tests: none found
- live: L446 (-u 1.1.1.1 53); L549
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/commands.rs::warp_nc_finds_warp_up_of_another_state_directory`; live "WARP account and probe" (`warp nc -u`), "warp up, env, exec, --persist and down" (git over `warp nc`).

### `podnet warp ssh-config`

- [x] command exists: Print an SSH config block and GIT_SSH_COMMAND that use podnet warp nc. With --write, --remove or --check: own the block in the SSH config file, between two marker lines
  - [x] `--host <HOST>`
  - [x] `--write`
  - [x] `--remove`
  - [x] `--check`
  - [x] `--config <FILE>` (default `~/.ssh/config`)
- tests: `cli.rs::root_writes_no_file_in_the_home_of_another_user`, `cli.rs::ssh_config_refuses_a_host_with_a_newline_or_a_space`, `cli.rs::warp_ssh_config_owns_its_block`
- live: L549 (--host, --write, --check, --remove, --config)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/cli/warp.rs::warp_ssh_config_owns_its_block`, `ssh_config_refuses_a_host_with_a_newline_or_a_space`, `tests/cli/startup.rs::root_writes_no_file_in_the_home_of_another_user`; live "warp up, env, exec, --persist and down".

### `podnet warp tun`

- [x] command exists: Make a TUN interface whose packets go through WARP. Needs CAP_NET_ADMIN and /dev/net/tun. Routes are not changed
  - [x] `--interface <INTERFACE>` (default `podnet0`)
  - [x] `--default-route`
  - [x] `--detach`
  - [x] `--name <NAME>`
  - [x] `--ready-timeout <SECS>` (default `60`)
  - [x] `--replace`
  - [x] `--no-restart`
- tests: none found
- live: L487 (exit 69); L684 --default-route (root); L711 no default route
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; `tests/commands.rs::warp_tun_takes_session_max_age`, `tests/warp_routes.rs`; live "Exit 69 for an unavailable path", "warp tun --default-route (root)", "warp tun --default-route with no default route".

### `podnet warp run`

- [x] command exists: Run a program with all its traffic sent through WARP. No root and no TUN device are necessary (pod-netns)
  - [x] `--backend <BACKEND>` (default `auto`)
  - [x] `-r, --rule <SPEC>` (repeatable)
  - [x] `--keep-proxy-env`
  - [x] `--inbound-dir <DIR>`
  - [x] `<PROGRAM>...` (required; repeatable)
- tests: none found
- live: L656 --backend netns-raw; L753 --backend seccomp (TCP, UDP)
- checked 2026-11-14: `podnet man --json` of ce6352c has the command and each flag with the same default, variable and values; live "WARP run with the netns-raw backend", "WARP run" (`--backend seccomp`).

### `podnet relay`

- [x] command exists: Inbound access to this host through the WebSocket relay (--relay): pair, run a node for a local port, connect as the operator
  - [x] `--relay <URL>` (default `https://tcp.ssh.relay.ajam.dev`; env `PODNET_RELAY`)
- tests: none found
- live: -

### `podnet relay pair`

- [x] command exists: Ask the relay for a pair: a name, a node token (kept in a file of mode 0600 in the state directory) and a connect token for the operator. A pair lasts at most 72 h
  - [x] `--json`
- tests: none found
- live: L398 --json

### `podnet relay node`

- [x] command exists: Hold the node socket of a pair, and connect each session of an operator to a local service. A lost socket is opened again
  - [x] `<PAIR>`
  - [x] `--to <TARGET>` (required)
  - [x] `--detach`
  - [x] `--name <NAME>`
  - [x] `--ready-timeout <SECS>` (default `60`)
  - [x] `--replace`
  - [x] `--no-restart`
- tests: none found
- live: L398 --to --detach --name

### `podnet relay connect`

- [x] command exists: Open a session to a node and copy stdin and stdout (an SSH ProxyCommand), or each connection of --listen
  - [x] `<NAME>` (required)
  - [x] `--token <TOKEN>` (env `PODNET_RELAY_CONNECT_TOKEN`)
  - [x] `--token-file <PATH>`
  - [x] `--listen <LISTEN>`
- tests: `cli.rs::exit_codes_of_flags_and_configuration`
- live: L398 (ProxyCommand, 2 parallel sessions, banner)

### `podnet relay stop`

- [x] command exists: Stop a node and its sessions at the relay (POST /v1/stop), and remove the local pair file
  - [x] `<NAME>` (required)
- tests: `cli.rs::exit_codes_of_flags_and_configuration`
- live: L398

### `podnet pod`

- [ ] command exists: Run a program with all its traffic sent through a proxy (pod-netns)
  - [ ] `<ARGS>...` (repeatable)
- tests: `cli.rs::a_global_flag_before_pod_does_not_panic`, `cli.rs::a_missing_upstream_is_named_at_start`; `src/main.rs`: `the_pod_keeps_its_double_dash`
- live: -

### `podnet man`

- [ ] command exists: Show the manual, generated from this binary
  - [ ] `<SECTION>...` (repeatable)
  - [ ] `--no-pager`
  - [ ] `--roff`
  - [ ] `--json`
- tests: `cli.rs::an_empty_environment_works`, `cli.rs::the_listen_defaults_agree_with_the_manual`, `cli.rs::the_man_page_names_each_flag`
- live: -

### `podnet status`

- [ ] command exists: Print one line of JSON about this host. It opens no connection
  - [ ] `--json`
- tests: `cli.rs::a_full_stdout_is_no_panic`, `cli.rs::an_empty_environment_works`, `cli.rs::autostart_with_cron_and_with_nothing`, `cli.rs::bad_input_gives_usage_errors_not_panics`, `cli.rs::error_messages_have_one_shape`, `cli.rs::exit_codes_of_flags_and_configuration`, `cli.rs::invalid_values_are_refused`, `cli.rs::json_documents_have_the_schema_and_the_version`, `cli.rs::root_writes_no_file_in_the_home_of_another_user`, `cli.rs::the_environment_is_checked_alike`, `cli.rs::the_read_commands_make_no_run_directory`, `cli.rs::tunnel_tcp_takes_the_scheme_and_warns`, `cli.rs::warp_status_registers_no_device`, `detach.rs::detach_options_need_detach_and_other_commands_refuse_it`, `doctor.rs::a_proxy_that_refuses_7844_and_terminates_tls`
- live: -

### `podnet doctor`

- [ ] command exists: Test the path from this host to the edge: the proxy, TCP and TLS to the APIs, the edge (7844) and MASQUE (443), and UDP 7844. Exit 0 when at least one leg (quic, http2, quic+warp) can work, 1 when none can
  - [ ] `--json`
  - [ ] `--agent`
  - [ ] `--samples <SAMPLES>` (default `9`)
  - [ ] `--timeout <TIMEOUT>` (default `3`)
- tests: `cli.rs::the_environment_is_checked_alike`, `doctor.rs::a_proxy_that_refuses_7844_and_terminates_tls`
- live: L78 --json legs/roads/clock/paths; L361 --samples; L549 --agent --json; v6only

### `podnet autostart`

- [x] command exists: Start a podnet command at boot, with no root: a systemd user unit (it stops at logout unless linger is on), else an @reboot line in the crontab
- tests: none found
- live: -

### `podnet autostart add`

- [x] command exists: Add an entry that runs `podnet ARGS`. The token and a proxy password go to a private env file (mode 0600), not to the unit, the crontab or the command line. Exit 69 when this host has no systemd user manager and no crontab
  - [ ] `<NAME>` (required)
  - [ ] `<ARGS>...` (repeatable)
  - [ ] `--from <INSTANCE>`
- tests: `cli.rs::autostart_from_an_instance_keeps_its_secrets_and_drops_detach_options`, `cli.rs::autostart_with_cron_and_with_nothing`, `cli.rs::exit_codes_of_flags_and_configuration`
- live: L317 (systemd user unit, secrets kept out)

### `podnet autostart remove`

- [x] command exists: Remove an entry: its unit or its crontab line, and its files. Other units and crontab lines stay as they are
  - [ ] `<NAME>` (required)
- tests: `cli.rs::autostart_with_cron_and_with_nothing`
- live: L317

### `podnet autostart list`

- [x] command exists: List the entries
- tests: `cli.rs::autostart_with_cron_and_with_nothing`
- live: -

### `podnet autostart run`

- [x] command exists: Run an entry in the place of this process: the unit and the crontab line call this. It reads NAME.args and NAME.env in DIR
  - [ ] `<NAME>` (required)
  - [ ] `--dir <DIR>` (required)
- tests: none found
- live: -

### `podnet agent`

- [ ] command exists: One command for a sandbox with basic networking: test what works, start WARP when it is needed, expose ports, and print what works now and the commands to use
- tests: none found
- live: -

### `podnet agent up`

- [ ] command exists: Test the host (podnet doctor --agent), start podnet warp up when direct networking does not do each task, start a detached quick tunnel for each --expose PORT, and print one JSON document
  - [ ] `--persist`
  - [ ] `--expose <PORT>` (repeatable)
  - [ ] `--port <PORT>` (default `40000`)
  - [ ] `--warp`
- tests: `cli.rs::the_environment_is_checked_alike`; `src/main.rs`: `the_agent_commands_follow_the_listeners`, `license_and_expose_classes`
- live: L623 (--expose x2, mode warp, works)

### `podnet agent down`

- [ ] command exists: Stop what podnet agent up started and put back each change
- tests: none found
- live: L623

### `podnet agent status`

- [ ] command exists: Print the state: the instances, podnet warp up, and the doctor
- tests: none found
- live: -

### `podnet ps`

- [ ] command exists: List the instances that run in the background (--detach)
  - [ ] `--json`
- tests: `cli.rs::json_documents_have_the_schema_and_the_version`, `cli.rs::the_read_commands_make_no_run_directory`, `connect.rs::connect_detach_is_in_ps_and_stops`, `detach.rs::a_named_foreground_process_keeps_no_secret_in_its_record`
- live: L132; L398; L623

### `podnet stop`

- [ ] command exists: Stop a detached instance: SIGTERM, then SIGKILL after --timeout
  - [ ] `<NAME>`
  - [ ] `--all`
  - [ ] `--timeout <TIMEOUT>` (default `10`)
- tests: `cli.rs::autostart_from_an_instance_keeps_its_secrets_and_drops_detach_options`, `cli.rs::error_messages_have_one_shape`, `cli.rs::the_read_commands_make_no_run_directory`, `connect.rs::connect_detach_is_in_ps_and_stops`, `detach.rs::a_child_goes_on_when_its_supervisor_is_killed`, `detach.rs::a_named_foreground_process_is_in_ps_and_stops`, `detach.rs::a_named_foreground_process_keeps_no_secret_in_its_record`, `detach.rs::logs_stop_and_wait_refuse_a_name_that_leaves_the_run_directory`, `detach.rs::stop_keeps_the_locks_of_a_live_instance_with_a_bad_record`, `detach.rs::stop_logs_and_wait`, `detach.rs::the_log_has_the_startup_lines_of_this_start`, `detach.rs::the_supervisor_starts_a_killed_child_again`
- live: L132; L152; L398; L684; L711

### `podnet logs`

- [ ] command exists: Print the log of a detached instance
  - [ ] `<NAME>` (required)
  - [ ] `-f, --follow`
  - [ ] `-n, --lines <LINES>`
- tests: `cli.rs::the_read_commands_make_no_run_directory`, `detach.rs::a_named_foreground_process_is_in_ps_and_stops`, `detach.rs::logs_stop_and_wait_refuse_a_name_that_leaves_the_run_directory`, `detach.rs::stop_logs_and_wait`, `detach.rs::the_log_has_the_startup_lines_of_this_start`
- live: L132; L684

### `podnet wait`

- [ ] command exists: Wait until a detached instance is ready, and print its ready document
  - [ ] `<NAME>` (required)
  - [ ] `--timeout <TIMEOUT>` (default `60`)
- tests: `cli.rs::the_read_commands_make_no_run_directory`, `detach.rs::a_named_foreground_process_is_in_ps_and_stops`, `detach.rs::logs_stop_and_wait_refuse_a_name_that_leaves_the_run_directory`, `detach.rs::stop_logs_and_wait`, `detach.rs::wait_for_a_name_that_never_existed_says_so`
- live: -

## 4. `pod-netns` CLI (also `podnet pod`)

Hand-written parser: `crates/pod-netns/src/cli.rs` `parse_args`.

- [x] `pod-netns [OPTIONS] -- PROGRAM [ARGS]...` runs the program; exit code of the program
- [ ] `pod-netns doctor [--json]`: what the host permits; exit 3 when no backend can run (no `schema` key, own words `ok`/`no`/`available`)
- [x] `pod-netns --serve LISTEN -x PROXY`: SOCKS5, HTTP CONNECT and UDP ASSOCIATE on `unix:/path` or `tcp://host:port`
- [x] `-x, --proxy SPEC` repeatable, chains: `socks5://[user:pass@]host:port`, `http://...`, `socks5://unix:/path`, `http://unix:/path`, `tailscale:/path/to/tailscaled.sock`; default `ALL_PROXY`, `all_proxy`, `HTTPS_PROXY`, `https_proxy`, `HTTP_PROXY`, `http_proxy` (first that parses)
- [x] `-r, --rule SPEC`: `domain:NAME=PROXY`, `domain:.suffix=PROXY`, `cidr:NET=PROXY`, `cidr:NET=direct`; first match wins; seccomp: 127.0.0.0/8 direct
- [ ] `--map NAME=ADDR` repeatable
- [ ] `--keep-proxy-env`
- [x] `--backend auto|netns|seccomp`
- [ ] `--prefer-udp`
- [ ] `--inbound-dir DIR` (default `$XDG_RUNTIME_DIR/pod-netns-inbound`, else `$TMPDIR/pod-netns-inbound-UID`; owner and mode checks)
- [x] `-v, --verbose`, `-V, --version` (`pod-netns VERSION (COMMIT)`), `-h, --help`
- [ ] usage errors exit 64 (also no proxy at all); 3 when no backend can run
- [ ] program name in messages: `podnet pod` when called from podnet (`set_program_name`)
- [ ] library: `pod_netns::raw` (the `netns-raw` backend of `podnet warp run --backend netns-raw`), `socks`, `tailscale`, `upstream`, `dns`, `listen`, `QUIET_VARIABLE`, `main_with_args`, `usage`, `usage_for`

Pinned by: `crates/pod-netns/tests/usage.rs` (3), `tests/seccomp.rs` (30),
`tests/raw.rs` (1), unit tests in `crates/pod-netns/src` (43), `tests/cli.rs`
(`a_global_flag_before_pod_does_not_panic`, `a_missing_upstream_is_named_at_start`),
live L656 and L753 (`warp run --backend netns-raw|seccomp`), `scripts/test_in_box.sh`.

## 5. Environment variables (`src/manual/facts.rs` `ENVIRONMENT`)

Pinned by `manual::facts` tests `each_variable_in_the_source_is_in_the_manual`
and `each_variable_in_the_manual_is_read_by_the_source` (they scan `src/`
for `var("`, `var_os("`, `env = "` and `*_VARIABLE` constants: a crate
split must widen the scan to each crate), and `tests/cli.rs::the_environment_is_checked_alike`.

- [ ] `HTTPS_PROXY` / `https_proxy` / `ALL_PROXY` / `all_proxy`: tunnel, warp, edge discovery, pod
- [ ] `NO_PROXY` / `no_proxy`: all commands
- [ ] `PODNET_RESOLVE`: all commands
- [ ] `HTTP_PROXY` / `http_proxy`: pod
- [ ] `TUNNEL_TOKEN`: tunnel, serve, share, demo
- [ ] `TUNNEL_TOKEN_FILE`: tunnel, serve, share, demo
- [ ] `SSL_CERT_FILE`: all commands
- [x] `PODNET_STATE_DIR`: warp, tunnel --transport warp
- [ ] `XDG_STATE_HOME` / `HOME` / `XDG_RUNTIME_DIR` / `TMPDIR`: warp, net shim, net socksify, autostart
- [ ] `XDG_CONFIG_HOME`: autostart
- [ ] `PODNET_LEG_FAILOVER`: tunnel, serve, share, demo
- [ ] `NO_COLOR`: all commands
- [ ] `PODNET_EDGE`: tunnel, serve, share, demo, doctor, net doctor
- [ ] `PODNET_PROXY`: all commands
- [x] `PODNET_WARP_SHELL`: warp shell, the block of warp up --persist
- [x] `SHELL`: warp shell
- [ ] `PODNET_RUN_DIR`: --detach, ps, stop, logs, wait
- [ ] `PODNET_DETACH_NAME` / `PODNET_DETACH_HASH` / `PODNET_DETACH_COMMAND` / `PODNET_DETACH_SUPERVISED` / `PODNET_DETACH_READY_TIMEOUT`: --detach
- [ ] `PODNET_RELAY`: tunnel, serve, share, demo, relay
- [ ] `PODNET_REPO`: update
- [x] `PODNET_FOREIGN_HOME`: the state directory, warp ssh-config --write, warp up --persist and --env-d, autostart
- [ ] `PODNET_AUTH_USER` / `PODNET_AUTH_PASSWORD_FILE`: tunnel, serve, share, demo, connect
- [ ] `PODNET_RELAY_TOKEN`: tunnel, serve, share, demo
- [ ] `PODNET_RELAY_CONNECT_TOKEN`: relay connect
- [ ] `POD_NETNS_TEST_MEM`: pod (tests only)
- [x] `PODNET_WARP_API`: warp (each command that calls the WARP API)
- [x] `PODNET_WARP_TCP_BURST`: warp proxy, warp run, warp up, agent up
- [x] `PODNET_WARP_MASQUE_TRANSPORT`: warp (each command that opens a MASQUE session), warp up (its proxy)
- [x] `PODNET_WARP_TRANSPORT` / `PODNET_WARP_WG_ENDPOINT`: warp (each command that opens a session), warp up (its proxy)
- [x] `PODNET_WARP_CARRY` / `PODNET_WARP_CARRY_ENDPOINT`: warp (each command with a userspace stack), warp up (its proxy)
- [x] `PODNET_WARP_L4_FORM`: warp proxy --l4
- [x] `PODNET_WARP_L4`: warp proxy
- [x] `PODNET_WARP_SESSION_MAX_AGE`: warp proxy, warp forward, warp run, warp up
- [x] `PODNET_WARP_CC`: warp (each command with a userspace stack), warp up (its proxy), tunnel --transport warp
- [x] `PODNET_WARP_NO_CHECK`: warp proxy, warp run, warp up, warp probe, warp exit, warp nc, agent up
- [x] `POD_NETNS_QUIET`: pod, warp exec, warp shell, warp run (renamed `PODNET_NETNS_QUIET` by the rename, `TODO/rename.md`; `crates/podnet-netns/src/lib.rs` QUIET_VARIABLE)
- [x] `PODNET_PROXY_USER` / `PODNET_PROXY_PASSWORD_FILE`: warp proxy, warp up
- [x] `PODNET_WARP_DEVICE_NAME` / `PODNET_WARP_DEVICE_MODEL` / `PODNET_WARP_DEVICE_LOCALE`: warp (each command that registers a device), tunnel --transport warp
- [x] `PODNET_WARP_FRAGMENT` / `PODNET_WARP_FRAGMENT_SIZE`: warp (each command that opens a MASQUE session), warp up (its proxy)
- [x] `PODNET_WARP_RULES` / `PODNET_WARP_RULES_FILE`: warp proxy, warp up (its proxy reads them)
- [x] `PODNET_WARP_FORWARD`: warp forward
- [x] `PODNET_WARP_RESOLVERS`: warp proxy, warp up, warp run, warp tun, warp probe, warp nc, tunnel --transport warp
- [ ] `PODNET_UDP`: tunnel, serve, share, demo, doctor
- [ ] `PODNET_ERROR_PROGRAM`: all commands
- [ ] `RUST_LOG`: all commands
- [ ] `PODNET_DEBUG`: serve (SSH relay)
- [ ] `PAGER` / `TERM` / `LESS` / `LINES`: man
- [ ] `PATH`: pod, man, net shim
- [ ] `CC`: net shim, net socksify, net ts-shims
- [ ] `USER`: net ts-shims
- [ ] `LD_PRELOAD`: net shim, net socksify
- [ ] `PODNET_SWITCH_TOKEN`: net switch, net proxy --switch
- [ ] `PODNET_VNET_SHIM` / `PODNET_SOCKS_SHIM`: net shim, net socksify
- [ ] `PODNET_VNET_LOG` / `PODNET_VNET_MAP_LOOPBACK` / `PODNET_VNET_LOCAL_ADDR` / `PODNET_VNET_PREFIX` / `PODNET_VNET_HOSTS` / `PODNET_VNET_CONTROL` / `PODNET_VNET_MAX_FDS`: libpodnet-vnet.so
- [ ] `PODNET_SOCKS_PROXY` / `PODNET_SOCKS_LOG` / `PODNET_SOCKS_ALL` / `PODNET_SOCKS_MAX_FDS`: libpodnet-socks.so
- [ ] `SANDHOME_PASSWD` / `UNIXSOCKD_LOG`: net ts-shims, unixsockd
- [ ] `PODNET_BUILD_COMMIT`: the build
- [ ] `SOURCE_DATE_EPOCH`: the build

## 6. Files

- [x] `<state directory>/warp.json`
- [ ] `podnet-ca.pem (beside the binary)`
- [ ] `/etc/ssl/certs/ca-certificates.crt`
- [ ] `config.yml (--config)`
- [ ] `~/.cloudflared/<tunnel-id>.json (--credentials-file)`
- [ ] `/tmp/podnet-vnet.socks`
- [ ] `/tmp/podnet-vnet.switch`
- [ ] `/tmp/podnet-socks.sock`
- [x] `/tmp/podnet-warp-<pid>.sock`
- [ ] `$XDG_RUNTIME_DIR/pod-netns-inbound/<port>.sock, else $TMPDIR/pod-netns-inbound-<uid>/<port>.sock`
- [ ] `$TMPDIR/podnet-vnet, $TMPDIR/podnet-socks, $TMPDIR/podnet-ts-shims`
- [x] `<state directory>/warp-carry.json`, `warp-wg.json` (export), the door cache of WARP (`{"schema":1,"door","at"}`)
- [ ] `<state directory>/relay-pool-HOST.json`, `relay-token-HOST.json`, relay pair files (mode 0600)
- [x] `<state directory>/autostart/*.env` (mode 0600), systemd user unit `podnet-NAME`, crontab `@reboot` line (T-219: rendered by `pod-unit`; the mark is a line above the `@reboot` line)
- [ ] run directory (`PODNET_RUN_DIR`): one record and one log for each instance (`ps`, `logs`, `stop`, `wait`)
- [x] marker blocks: `>>> podnet warp up >>>` in `~/.profile` and `~/.bashrc` (`warp up --persist`), the block of `warp ssh-config --write`
- [ ] the shims built in `$TMPDIR/podnet-vnet`, `$TMPDIR/podnet-socks`, `$TMPDIR/podnet-ts-shims` (`libpodnet-vnet.so`, `libpodnet-socks.so`)

The state directory is `$XDG_STATE_HOME/podnet`.

## 7. Exit codes (`src/exit.rs` `TABLE`)

- [ ] 0 `success`
- [ ] 1 `failure`
- [ ] 3 `no-backend`
- [ ] 64 `usage`
- [ ] 69 `unavailable`
- [ ] 75 `tempfail`
- [ ] 78 `config`
- [ ] 124 `timeout`

Pinned by `tests/cli.rs` (`a_usage_error_exits_64`, `a_bad_configuration_exits_78`,
`exit_codes_of_flags_and_configuration`, `bad_credentials_exit_78`), `exit.rs` unit
tests, `tests/detach.rs` (124 of `wait --timeout`, 75), live L487 (69).

## 8. JSON documents

Rule (E3): each JSON document on stdout has `schema` (1) and `podnet` (the version)
through `status::stamped` (`tests/cli.rs::json_documents_have_the_schema_and_the_version`
checks `ps --json`, `ports --json`, `status`).

| Done | Command | Document | Pinned by |
| --- | --- | --- | --- |
| [ ] | `podnet status` | `status::document`: os, arch, proxy, edge_override, warp_identity, tls_roots, ... | `tests/cli.rs` (json_documents..., status_names_the_kind...), `status.rs` tests |
| [ ] | `podnet ports --json [--probe]` | `{"ports": [...], "unreachable"?}` | `tests/cli.rs::ports_json_is_one_object` |
| [ ] | `podnet ps --json` | `{"instances": [...], "dir"}`; each instance: name, state, ready, pid ... | `tests/cli.rs`, `tests/detach.rs`, live L132/L398/L623 |
| [ ] | `podnet wait NAME` | the ready record of the instance | `tests/detach.rs::stop_logs_and_wait` |
| [ ] | `--detach` (parent) | the ready document with `"event": "detached"` (`detach.rs`) | `tests/detach.rs`, live L132/L684 |
| [ ] | `tunnel`/`serve`/`share`/`demo --json` | JSON lines: `{"event":"ready", url, leg, tunnel_id, ...}` (`announce`), `{"event":"verified", url, dns}` | live L100/L113/L317; `main.rs::a_sigterm_after_the_ready_line...` |
| [ ] | `tunnel`/`serve`/`share`/`demo --detach` | `tunnel_doc` (url, verified, ...) | live L132/L152 |
| [ ] | `serve --local ADDR --json` | `{"event":"ready", url, listen}` | `tests/cli.rs::serve_local_serves_files_*` |
| [ ] | `tunnel --check --json` | `preflight` report (stamped) | `tests/cli.rs::check_mode` |
| [ ] | `connect --detach` | ready document (listen, remote) | `tests/connect.rs::connect_detach_is_in_ps_and_stops` |
| [ ] | `doctor --json` | `doctor::Report::to_json`: legs, roads, clock, paths (dns, tls), proxy, verdict | `tests/doctor.rs`, live L78/L361 |
| [ ] | `doctor --agent --json` | `agent.rs`: rows (task, direct, warp), warp_up | `agent.rs` tests, live L549 |
| [ ] | `agent up` / `agent status` | `{"event":"agent", mode, exposed[], works{}, ...}` (stamped) | `main.rs::license_and_expose_classes`, live L623 |
| [ ] | `net doctor --json` | `{"probes": [...], "verdict"}` (stamped) | `tests/cli.rs::doctor_tells_listen_from_bind` |
| [ ] | `net addresses --json` | the addresses of a subnet | `tests/cli.rs::an_empty_environment_works` |
| [ ] | `net shim --json`, `net socksify --json`, `net ts-shims --json` | the environment as one object | `tests/shim_*.rs`, `tests/cli.rs::socksify_takes_a_socket_path` |
| [ ] | `net proxy` / `net switch` (ready) | `{"listen": ...}` (`listen_doc`) | `tests/detach.rs`, `tests/cli.rs::a_port_0_listener_prints_the_bound_port` |
| [x] | `warp status --json` | the account record (pretty) | `main.rs::warp_license_and_status_fields`, live L446 |
| [x] | `warp exit --json` | `warp::exit::Exit::to_json` (colo, loc, ip, ipv6, warp) | live-batch2.sh |
| [x] | `warp scan --json` | `{"doors": [...]}` | `main.rs::the_front_doors_of_a_scan`, live-batch2.sh |
| [x] | `warp export --format json` | `warp::export` (WireGuard peer, keys, endpoint) | `warp/export.rs` tests, live-batch2.sh |
| [x] | `warp proxy`, `warp forward`, `warp tun` (ready) | ready documents (listen, default_route, ...) | live L684/L711 |
| [x] | `warp up` | `warp::up::start`: name, pid, port, tcp, persist, env_d, ... | `warp/up.rs` tests, live L525/L549 |
| [x] | `relay pair --json` | the pair with the connect token (not the node token) | live L398 |
| [x] | `relay node` (ready) | `relay_reverse::node_ready` (pair, target) | `tests/relay_reverse.rs`, live L398 |
| [ ] | `man --json` | `manual::model::Manual`: name, version, commands[], pod_usage, environment, files, exit_status, examples | `manual` tests, `tests/cli.rs::the_listen_defaults_agree_with_the_manual` |
| [ ] | `--log-format json` | one JSON object per log line; the last error line is JSON too (`error_json`) | `tests/cli.rs::log_format_json_gives_json_lines_only` |
| [ ] | `PODNET_ERROR_PROGRAM` stdin | `report::document`: schema, podnet, os, arch, command, exit, error[], hop, refusal (status, code, retry_after_s), messages[] | `report.rs` tests, `tests/cli.rs::the_failure_report_has_the_error_once` |
| [ ] | `pod-netns doctor --json` | backend verdicts (no `schema`) | `crates/pod-netns` doctor tests |
| [ ] | `bug-report [--doctor]` | text with the doctor JSON | `bug_report.rs` tests |

## 9. Examples of the manual (`manual::facts::EXAMPLES`)

Pinned by `src/main.rs::each_example_of_the_manual_parses` (each parses with the clap tree).

- [ ] `podnet doctor`
- [ ] `podnet agent up`
- [ ] `podnet tunnel --url http://127.0.0.1:8080 --detach`
- [ ] `podnet ps --json`
- [x] `podnet relay pair`
- [x] `podnet relay node --to 127.0.0.1:22`
- [ ] `podnet update --check`
- [ ] `podnet demo --exit-on-verify`
- [ ] `podnet tunnel --url http://127.0.0.1:8080`
- [ ] `podnet tunnel --unix /run/app.sock`
- [ ] `podnet tunnel --protocol http2 --url http://127.0.0.1:8080`
- [ ] `podnet tunnel --transport warp --hello-world`
- [ ] `podnet tunnel --token TOKEN --url http://127.0.0.1:8080`
- [ ] `podnet tunnel --config config.yml`
- [ ] `podnet tunnel --forward unix:/run/app.sock`
- [ ] `podnet connect wss://NAME.trycloudflare.com/__podnet/ws -L tcp://127.0.0.1:8080`
- [ ] `podnet serve --dir ./public`
- [ ] `podnet serve --dir ./public --local 127.0.0.1:8080`
- [ ] `podnet serve --dir ./public --local unix:/run/site.sock`
- [ ] `podnet share --mode upload --password`
- [ ] `podnet share --mode proxy --unix /run/api.sock`
- [ ] `podnet warp status`
- [ ] `podnet warp proxy --listen tcp://127.0.0.1:40000`
- [ ] `podnet warp run -- curl https://www.cloudflare.com/cdn-cgi/trace`
- [ ] `podnet pod -x socks5://127.0.0.1:1080 -- curl https://example.com`
- [ ] `podnet net proxy --forward 10.66.0.2:8080=unix:/run/app.sock`
- [ ] `podnet net switch --listen tcp://127.0.0.1:7000 --switch-token-file /run/secrets/switch`
- [ ] `podnet status`
- [ ] `podnet man --roff`

## 10. Library surface (crate `podnet`, `src/lib.rs`)

The library is public (docs.rs metadata, README section "Library"). The
rustdoc index of 2026-11-04 lists 1127 public items (554 fn, 247 const,
223 struct, 77 enum, 15 type, 9 trait, 2 static) in 52 modules. Keep each
path under the new crate name with `pub use` re-exports in the facade
(`podnet::warp::WarpClient`, `podnet::tunnel::Tunnel`, ...).

- [ ] root re-exports: `Config`, `Credentials`, `Protocol`, `ReconnectPolicy`, `Transport` (config); `Proxy` (egress); `ForwardTarget`, `Ingress`, `IngressRule`, `OriginOptions`, `Service` (ingress); `Metrics`, `MetricsSnapshot`; `ShareApp`, `ShareConfig`, `ShareControl`, `ShareMode`; `Tunnel`, `TunnelBuilder`, `TunnelHandle`, `Verified`; `NetStack`, `VirtAddr`, `VirtualSubnet` (vnet); `Identity`, `MasqueSession`, `StackConfig`, `WarpClient`, `WarpStack` (warp); `LocalSpec` (ws); fn `init_crypto`
- [ ] public modules (item count): warp 266, vnet 191, cloudflare 86, detach 29, manual 29, update 28, edge_h2 25, instances 25, autostart 23, origin 19, relay_reverse 19, relay_pool 19, egress 18, feature 18, util 18, state 18, doctor 16, exit 15, quicktunnel 15, report 15, resolve 15, transport 14, agent 13, config 13, trust 13, proxy_auth 11, gate 10, tunnel 10, ws_relay 10, ws 10, udp 9, net 9, relay 8, tls_fragment 8, proxy 8, hop 7, share 7, connect 6, rlimit 6, edge_discovery 6, ingress 5, preflight 5, race 4, decisions 4, ports 4, qr 4, fetch 3, bug_report 3, status 3, metrics 2, service 2, yaml 2
- [ ] `#[doc(hidden)] pub mod fuzzing` (16 entry points for `fuzz/`)
- [ ] `vnet` re-exports `pod_netns::{socks, tailscale, upstream}`, `Dialer`, `TailscaleProxy`, `UpstreamProxy`, `ProxyKind`, `Rule`, `Upstream`
- [ ] `proxy` re-exports `connect::{base64_encode, base64_encode_pub, connect_tunnel, connect_tunnel_with_auth, strip_scheme, TunnelStream}` (old paths)
- [ ] library-only subsystem (no caller in the binary): `feature` (AccessController, IpFilter, HttpBasicAuth, QR, StaticServer, StaticResponse, ShareLink), `origin` (Origin, StaticDir, tcp, unix_socket), `transport` (Transport trait: direct, HTTP CONNECT, SSH, WebSocket), `relay` (SSH port-forward relay), `util::http`, `util::tls`. Pinned only by their unit tests (feature 38, origin 25, transport 20, relay 8, util 17) and README lines 475-477
- [ ] crate `pod_netns` public API: `dns`, `listen`, `raw`, `socks`, `tailscale`, `upstream`, `ProxyListen`, `Net`, `Proxy`, `ProxyKind`, `Rule`, `RuleMatch`, `Upstream`, `set_program_name`, `usage`, `usage_for`, `main_with_args`, `QUIET_VARIABLE`

Pinned by: `tests/api_surface.rs` (the README shapes compile: quick tunnel,
transports, WarpClient, Identity, MasqueSession), `cargo doc -D warnings`
(ci.yml), `cargo package --list` for `podnet` and `pod-netns` (ci.yml).
Recommended new pin: a public-API snapshot (the item list of
`target/doc/<crate>/all.html`, sorted, in a test fixture) taken before the
first move and compared after each move.

## 11. Unit tests by module (src/, 751 tests; crates/pod-netns/src, 43)

These tests move with their module. A move that loses a test is a
regression: compare `cargo test --workspace -- --list | wc -l` before and
after each move commit (1004 tests at 3bed023: 751 + 43 + 210).

| Module | Tests | Module | Tests |
| --- | --- | --- | --- |
| warp/ | 140 | vnet/ | 84 |
| cloudflare/ | 66 | feature/ | 38 |
| main.rs | 26 | origin/ | 25 |
| share | 20 | quicktunnel | 20 |
| transport/ | 20 | proxy | 19 |
| edge_h2 | 18 | egress | 17 |
| util/ | 17 | update | 15 |
| config | 15 | state | 12 |
| gate | 11 | tunnel | 10 |
| resolve | 9 | relay_reverse, relay, proxy_auth, instances | 8 each |
| manual/, ws_relay, trust, report, fetch, autostart, agent | 7 each | ws, race, preflight, doctor, detach, connect | 6 each |
| yaml, relay_pool, ingress | 5 each | udp, tls_fragment, net, exit, edge_discovery | 4 each |
| qr, hop | 3 each | rlimit, ports, bug_report | 2 each |
| status, service, metrics, fuzzing, decisions | 1 each | pod-netns src | 43 |

Integration tests (210): `tests/cli.rs` 55, `crates/pod-netns/tests/seccomp.rs` 30,
`tests/install_script.rs` 23, `tests/detach.rs` 20, `tests/docs.rs` 11,
`tests/shim_direct.rs` 11, `tests/relay_reverse.rs` 10, `tests/egress.rs` 8,
`tests/vnet_regressions.rs` 8, `tests/shim_no_socket.rs` 6, `tests/connect.rs` 5,
`tests/af_inet_kernel.rs` 4, `tests/doctor.rs` 3, `tests/signals.rs` 3,
`tests/tls.rs` 3, `crates/pod-netns/tests/usage.rs` 3, `tests/api_surface.rs` 2,
`tests/shim_socks.rs` 1, `tests/tcp_window.rs` 1, `tests/update_umask.rs` 1,
`tests/vnet_proxy_forward.rs` 1, `crates/pod-netns/tests/raw.rs` 1.

## 12. live.yml steps (`.github/workflows/live.yml`, 969 lines)

Checked 2026-11-14 against `.github/workflows/live.yml` of 3654b05: each ticked step is there under its name, or
the note names the test in ci that replaces it.

Each step must exist in the podnet live workflow with the new binary name,
or be replaced by a step that checks the same thing.

- [x] L48 A planted failure (`inputs.plant == 'fail'`)
- [x] L58 No step drops the masks (`live-run.sh` output not sent to /dev/null)
- [x] L65 Toolchain; L70 Build (`cargo build --locked --release --bin podnet`)
- [x] L74 Edge facts (`tools/edge-facts.sh`): replaced by `scripts/services/edge-facts.sh` of PodUtils/podcrates, which its `services.yml` runs each day
- [x] L78 `doctor`, `doctor --json`: legs quic, http2, quic+warp ok; roads direct, warp, relay ok; clock ok; api DNS addresses
- [x] L94 `demo --exit-on-verify --protocol quic --transport direct`
- [x] L97 `demo --exit-on-verify --protocol http2 --transport direct`
- [x] L100 `demo --exit-on-verify --json`: ready url and leg, verified url and dns
- [x] L113 `tunnel --hello-world --run-for 60 --json`, SIGTERM after the ready line: exit 0, `SIGTERM: stopping`
- [x] L132 `tunnel --hello-world --detach --name live`, `ps --json` ready, `logs live -n 5`, `stop live`, `ps --json` empty (replaced: `tests/quick_tunnel_standin.rs::quick_tunnel_standin_detach_ps_logs_and_stop` in ci, a6d4428)
- [x] L152 `tunnel --hello-world --auth-user live --auth-password-file F --detach --name auth`: curl with the password (replaced: `quick_tunnel_standin_checks_the_auth_user` in ci, a6d4428)
- [x] L171 UDP 7844 dropped: `demo --exit-on-verify` wins with `leg=http2` (replaced: `quick_tunnel_standin_falls_back_to_http2_when_udp_is_dropped` in ci, T-316)
- [x] L179 Remove the UDP rule (replaced with L171: the stand-in needs no rule)
- [x] L185 `net doctor` UDP answered, then refused; `demo` names the refused probe, `leg=http2`
- [x] L199 local CONNECT proxy (`scripts/connect-proxy.py`): `HTTPS_PROXY=... demo`; `--proxy 'http+exec:nc 127.0.0.1 18080' demo`; the CONNECT log has the API, 7844 and the URL (the exec proxy is replaced: `quick_tunnel_standin_goes_through_an_exec_proxy` in ci, T-316)
- [x] L219 throughput of the HTTP path and of a `--forward` WebSocket (`scripts/live-throughput.sh` quic, http2)
- [x] L228 large share uploads (`scripts/live-share.sh` quic, http2, 20 and 64 MB)
- [x] L235 WebSocket through a `--url` origin (`scripts/live-ws-url.sh` quic, http2)
- [x] L243 throughput through WARP, 1 to 16 MiB (`live-throughput.sh ... warp`)
- [x] L248 no system DNS: `demo --protocol http2` uses DoH (`step="doh"`); 1.1.1.1 blocked: the 8.8.x.x DoH server (the line of pod-dns says `source="doh"`)
- [x] L283 `--resolve api.trycloudflare.com=8.8.8.8 demo` fails at the TLS name check
- [x] L294 `update --check`; `update --version v0.3.0-beta.1` (version and commit checked); `update --rollback` (against v0.4.0-beta.1)
- [x] L317 `autostart add live -- tunnel --hello-world --json` (systemd user unit, ready line in the journal, URL answers); `autostart add secret -- status --proxy=...` (no secret in the unit or in ps; env file 0600); `autostart remove`
- [x] L356 `demo --protocol quic --transport warp`
- [x] L361 UDP and TCP 7844 dropped: `doctor --samples 3 --json` (only quic+warp ok); `demo` wins with `leg=quic+warp`
- [x] L381 7844 dropped: `demo --check --transport relay` names `http2+relay`; `demo --transport relay` registers over HTTP/2; no relay token in the output
- [x] L398 `relay pair --json`; `relay node NAME --to 127.0.0.1:22 --detach --name relaynode`; ssh with `ProxyCommand=podnet relay connect NAME` (one and two parallel sessions); banner; `ps --json` `.ready.pair`; `relay stop NAME`; the node instance ends
- [x] L446 `warp register`, `warp status`, `warp probe` (udp 1.1.1.1:53 OK), `warp nc -u 1.1.1.1 53`
- [x] L463 WARP API through `api.devices.cloudflare.com`: `warp --identity F register`, `status`, `delete`
- [x] L487 exit 69: `warp tun`, `warp proxy --listen`, `warp up --tun` (names `warp tun --default-route --detach` and the root hint)
- [x] L510 MASQUE TCP dropped: `warp probe` through the WebSocket relay
- [x] L525 `warp up --port 40097` with its TCP listener refused (`.tcp == false`); `warp env` names `warp exec`; `warp exec -- curl` (`warp=on`); `warp down`
- [x] L549 `warp up --port 40100 --persist` (`.name == "warp"`, `.persist`, marker blocks); `eval "$(warp env)"`; `warp exec` with no proxy variables; git over `warp nc %h %p`; `warp nc -u`; `doctor --agent --json` (`warp_up`, rows git SSH and HTTPS); `warp ssh-config --host/--write/--check/--remove/--config`; second `warp up` keeps the pid; `SSL_CERT_FILE` with one root; `warp down` removes the blocks; `warp env` fails after down
- [x] L623 `agent up --expose 18096 --expose 18097`: exposed[0] ready, exposed[1] origin-unreachable, mode warp, works git (SSH) via warp; `agent down`; `ps --json` empty
- [x] L656 `warp run --backend netns-raw -- sh raw-check.sh` (TCP, UDP, IPv6, no root)
- [x] L684 `sudo warp --ephemeral tun --default-route --detach --name tun` (`.default_route`), then everything as before after `stop tun` (log line)
- [x] L711 `warp --ephemeral --no-relay tun --default-route --detach` in a netns with no default route and a CONNECT proxy only
- [x] L753 `warp run --backend seccomp -- curl` and a UDP program
- [x] L772 `warp proxy --listen tcp://127.0.0.1:40000 --dns 127.0.0.1:15353 --run-for 150`: SOCKS5 UDP DNS (IPv6, IPv4, a name: ATYP 3), curl through socks5h (`warp=on`, IPv6-only host, IPv6 literal), TCP burst against beta.6 (the TCP burst runs compare the settings of this binary, not beta.6)
- [x] L900 `scripts/live-batch2.sh`: `warp exit --json`; `warp scan --candidate 162.159.198.1 --json`; `warp proxy` with rules; `warp forward -L 127.0.0.1:18443=1.1.1.1:443`; nested session (`--proxy socks5h://127.0.0.1:40010 warp ... proxy`); `warp export --format json`, `--delete`; `--fragment-client-hello` probe; `--cc` proxy upload; `--masque-transport h3` probe and proxy; `PODNET_WARP_TCP_BURST`; `warp proxy --l4 --l4-sni` with `PODNET_WARP_L4_FORM`; `--transport wireguard` probe and proxy; `--carry wg exit --json`
- [x] L907 an IPv6-only host (`scripts/v6only/up.sh`, `acceptance.sh`, `down.sh`)
- [x] L915 the test box (`scripts/test_in_box.sh`); L918 the test box fails with a binary that exits 3 (`BOX_PLANT=exit3`)
- [x] L924 remove the WARP device (`warp delete`)
- [x] job `report` L948: open one issue after two failed runs

## 13. Other gates

- [ ] `ci.yml`: fmt; clippy `--workspace --all-targets -D warnings`; `cargo test --workspace`; `cargo doc -D warnings`; `cargo package --list -p podnet -p pod-netns`; man page (`podnet man --roff`); MSRV 1.89 check (`-p podnet --lib`); static musl builds; `restricted-host` (`scripts/restricted-host.sh`, bind of AF_INET refused); `Cargo.lock` current; `scripts/check-workflows.py`
- [ ] `release.yml`: cargo-zigbuild targets, armv7 in Alpine, binaries `podnet` and `pod-netns` per target, SHA256SUMS, cosign bundle, `cargo about` notes; `release-proofs.yml`
- [ ] `podnet update`: asset names `podnet-<target>`, cosign identity `release.yml` at the tag, `PODNET_REPO`
- [x] `fuzz/` targets (16): acl_rule, capnp_message, capsule, config_yaml, connect_request, connect_response_head, doh_json, h2_header_block, ingress_rule, no_proxy, proxy_url, register_response, request_head, rpc_message, srv_record, vnet_frame; `seed` bin; `fuzz.yml` weekly (26 targets on 2026-11-14, T-339; `doh_json` went with the parser to `pod-dns`: `PodUtils/podcrates:fuzz/fuzz_targets/doh_json.rs`)
- [ ] `deny.yml`, `secrets.yml` (`.github/secrets-allow.txt`), `upstream.yml` (cloudflared changes, `src/cloudflare/cloudflared-pin.txt`)
- [ ] `tests/docs.rs`: each path in backticks in the documents exists; release notes have `## Breaking`; README rules; `crates/pod-netns/LICENSE` equals `LICENSE`; README notebook cell
- [ ] `scripts/install.sh` (`tests/install_script.rs`, 23 tests)

## 14. Commands with no behaviour test

Only the always-on pins of section 3 cover these. Add a test before the
move, or accept the risk in writing: `bug-report`, `qr`, `net demo`,
`warp license`, `warp rotate`, `warp shell`, `autostart run`,
`agent status`, `serve` (only usage and `--local` tests), `wait` (no live
step). `warp register`, `warp status`, `warp exit`, `warp export`,
`warp forward`, `warp tun`, `warp run`, `warp proxy` and `relay pair`
have live steps only (no loopback test of the command): a refactor of
these is proven only by a run of `live.yml`. `relay node` and
`relay connect` have library tests (`tests/relay_reverse.rs` calls
`podnet::relay_reverse::{node, run_node, connect}` against a fake relay),
not command tests.
