# The manual, the output formats and the exit codes

This page gives the manual of podnet, the machine-readable forms (`--help --json`, `man --json`, the llms
files), the global flags, the log and JSON output, the stop signals, `--check` and the exit codes.

## Global flags

These flags work before the command (`podnet --proxy URL tunnel ...`) and after it. A flag of `podnet warp`
is not global: it goes after `warp`.

| Flag | Function |
| --- | --- |
| `--ca-file PATH` | The only TLS roots (PEM) for each connection that podnet opens ([proxies.md](proxies.md)). |
| `--proxy URL`, `--no-proxy` | The proxy of each connection, or none ([proxies.md](proxies.md)). |
| `--egress SPEC` | The way out, as a network spec ([egress.md](egress.md)). |
| `--resolve HOST=IP` | Addresses for names in place of DNS ([proxies.md](proxies.md)). |
| `-q`, `-v`, `-vv` | Warnings and errors only; debug; trace. `RUST_LOG` takes priority, except a value that names only other programs (`some_server=info,error`): podnet then keeps its own level. |
| `--color auto\|always\|never` | Colours in the log. |
| `--log-format text\|json` | The log on stderr as text, or as one JSON object for each line. |

## The manual

`podnet man` shows the manual. It is generated from the command tree of the
binary, so it always agrees with `--help`. It needs no man(1), no groff and no
network. The crate `pod-manual` of PodUtils/podcrates writes it. A pager shows
it only when stdin and stdout are a terminal; `--no-pager` turns the pager off.

```sh
podnet man                      # the whole manual, in a pager on a terminal
podnet man warp run             # one command
podnet man exit-status          # one topic: environment, files, inventory, exit-status, examples, pod, see-also
podnet man --roff > podnet.1      # a man(7) page (also a release asset)
podnet man --json               # the model and the facts, for a program
podnet warp run --help --json   # the same JSON for one command (at each level)
podnet status                   # one JSON line about this host; no network
podnet ports --json             # the listening TCP ports, as one JSON object
mkdir -p ~/.local/share/bash-completion/completions
podnet completions bash > ~/.local/share/bash-completion/completions/podnet   # also zsh, fish, elvish, powershell
podnet -q tunnel ...            # warnings and errors only; -v debug, -vv trace
podnet --log-format json ...    # the log as one JSON object for each line
podnet --color never ...        # colours: auto (a terminal, no NO_COLOR), always, never
```

podnet raises the soft limit of open files (`ulimit -n`) to the hard limit at
start, at most 1048576. `podnet status` shows it in `nofile`. `warp exec`,
`warp shell`, `warp run` and `autostart run` keep the limit of the shell for
the program.

The key `relay` of `podnet status` gives the time that is left of each relay
token and of each stored pair (T-683). It reads the files of the state
directory only, and it never shows a token:

* `tokens`: each cached relay token of the state directories (each deployment
  once, from the first directory that has its file): `deployment`, and
  `minted_by`, the relay that minted the token (`host` or `host:port`; null
  for an entry of an old cache).
* `pairs`: each pair of `podnet relay pair`: `name`, `relay` and `layered`
  (whether the pair states the resumable layer; null when it states nothing;
  [relay.md](relay.md)). A host with DERP alone has `relay` null, and no time.
  A pair file that podnet cannot read has `error` in
  place of the time.
* Each token and each pair has `expires` (ms since the epoch), `expires_in`
  (s, 0 after the expiry), `left` (words) and `state`: `valid`, `expiring`
  (less than 10 minutes left: `pod-relay` mints a new token before that) or
  `expired`.
* `token_variable`: `PODNET_RELAY_TOKEN` is set. podnet then sends that token
  and does not use a cached token.

`--relay-budget SIZE` (or `PODNET_RELAY_SESSION_BUDGET`) of `tunnel`, `serve`,
`share` and `demo` lowers the bytes of one session through the relay
([relay.md](relay.md), "Hosts and limits"). A value that does not parse, or
that is less than 1 MiB, exits 64 before the command starts.

With `--json`, `podnet tunnel`, `serve`, `share` and `demo` write JSON lines on
stdout in place of the text lines. A line with `"event": "ready"` gives
`url`, `tunnel_id`, `locations` and `leg` (and `pin` for `share`). `leg` is
the edge leg that carries the tunnel: `quic`, `http2`, `quic+warp` or
`http2+relay`. The text `edge` line names it too. A line with
`"event": "verified"` comes after the fetch of the public URL. Its `dns`
field names the resolver step that resolves the public name at that time:
`system`, `doh` (public DNS resolves it, and the system resolver of this
host does not: a visitor whose resolver cached NXDOMAIN gets an error for
some seconds more), `pin` (`--resolve`) or `none`. When the tunnel is
registered and podnet got no answer through the public URL, a line with
`"event": "unverified"` comes in its place, with `url` and the cause in
`unverified`: `resolution` (this host cannot resolve the name, or its proxy
refuses it) or `no-url` (`demo --exit-on-verify` of a named tunnel: podnet does
not know its hostname, and `url` is null). The exit code does not change. With
`PODNET_VERIFY_STRICT=1`, the cause `resolution` is an error (exit 69). It does
not change `no-url`: a named tunnel has no URL to fetch, and
`demo --exit-on-verify` still exits 0. While the fetch fails, podnet logs the
first try and each fifth try at INFO, and each try after the tenth at WARN.

`--json` is not a global flag. A command without JSON output refuses it (exit 64). To know if a command takes
`--json`, read its flags: `podnet COMMAND --help --json | jq -e '.command.flags[] | select(.long == "json")'`
(see "Machine-readable help"). Each `--detach` start prints a JSON document with or without `--json`
([background.md](background.md)). `route --config FILE --detach --json` is the same as without `--json`.

## The version line

`podnet --version` prints one line: `podnet VERSION (COMMIT)`. `COMMIT` is one word (`unknown` for a local build).
Programs read the second word as the version (podrunner does). The test `the_version_line_keeps_its_form` of
`tests/contracts.rs` holds the form. A change of the form is a change of a contract: it needs a COORD issue
`(to all)` (`docs/decisions.md`, 2026-11-18, Schema ids of `pod-job`).

## JSON documents

Each JSON document of podnet on stdout obeys these rules. The test `tests/contracts.rs` checks them for each
command that runs with no network (`cargo test -p podnet --test contracts`).

1. Shape: a document is one JSON object. An event stream (a server command with `--json` in the foreground) is
   one JSON object on each line. Each line has a string `event`.
2. Stamp: each object has `schema` (a positive integer) and `podnet` (the version line of the binary). The
   documents of `man --json` and `COMMAND --help --json` keep the `schema` of `pod-manual`. A document with a
   named form (`rules check`, `init check`, `ci check`) gives the name in `kind`, for example
   `podnet.rules-check/1`. An environment
   document (`net shim`, `net socksify`, `net passwd-shim`, `net ts-shims`) is the exception: each key is a
   variable name and each value is a string, so that a shell can export each key.
3. Endpoint: each `ready` event and each `detached` document has `url` (a string or `null`), `listen` (a string
   or `null`) and `listens` (an array of strings). `listen` is the first item of `listens`, or `null` when
   `listens` is empty. A command with a local listener puts each listener in `listens`. A `detached` document
   also has `name`, `pid`, `command` and `log`.
4. Secrets: no document holds the value of a token or a password, from the environment or from the command
   line. The keys `token`, `password`, `secret`, `passphrase`, `private_key` and `seed` have no value.

`link listen --json` and `link connect --json` print a `ready` event. `link listen` puts the carrier address in
`listen` (a path for `unix`, `IP:PORT` for `tcp`): give it to `link dial` as it is.

Stop signals: from the ready line (or the `ready` event) of a server
command on, SIGINT (Ctrl-C), SIGTERM and SIGHUP each start the clean
shutdown, also during the verify of the public URL and with `--run-for`.
A stop before the `verified` event gives no `verified` event. The exit
code is 0. A second signal during the shutdown stops podnet at once.
A server command (each command with `--run-for`) takes the stop signals
also during its start, before the ready: the first signal logs
`Ctrl-C: stopping` (or `SIGTERM: stopping`) and the command exits 0 at
once. In a command that does one task and exits (also a server command
with `--check` or `--stdio`), each signal has its default action. A detached instance ignores
SIGHUP. When the parent ignores SIGHUP (`nohup`), podnet ignores it too.
A closed stdout or stderr (a pipe whose reader exited) does not stop the
shutdown: podnet drops a log line that it cannot write.

`--run-for SECONDS` counts from the start of the command, also over the
start: the dial of the quick-tunnel service, the edge, a relay or a peer.
When the time ends before the command is up (its ready line), the command
exits 124 with one line that names what the start waits for: the plan of
the start, then the step that runs now, for example
`--run-for 25 s ended before tunnel was up; it waited for a quick tunnel
from https://api.trycloudflare.com, then the registration of an edge leg
(http2+relay); the step: the start waits for the discovery of the edge
addresses (SRV _v2-origintunneld._tcp.argotunnel.com) (for 2 s)`. During the start, one line each 10 s
names the same step. Each step also gives one `INFO` line of the kind
`tunnel.wait` when it starts: the quick tunnel from its service, the
discovery of the edge addresses (its SRV record) and the registration of
each edge leg. The tests
`a_stop_signal_during_the_start_is_a_clean_stop` and
`run_for_ends_a_start_that_is_not_done_with_124` (`tests/start_guard.rs`)
start `tunnel`, `share` and `connect` against a stand-in that does not let
the start end.
`podnet pod` and `podnet warp run` give a stop signal to their program and
exit with the status of the program ([pods.md](pods.md),
[warp.md](warp.md)).

A listener that cannot bind (an address in use, a TCP bind that the host
refuses, a unix socket of another process or in a directory that does not
exist) exits 69, in each command with a listener. The error is one line: the
cause, the address one time, and the next step (another port, a unix
socket, another path). Each command gives the same step for a refused TCP
bind: for a port below 1024, a port above 1023; for a port above 1023 (the
host refuses each TCP listener), a unix socket where the command takes
one. `warp proxy` and `warp forward` bind before the
registration of a device and before the session.

`--check` on `tunnel`, `serve`, `share` and `demo` checks the plan and stops.
It tests the flags and the config file, each origin (a connection, and the
TLS handshake for `https`; no request is sent), the files and the
directories (`--dir`, `--spa` and its `index.html`, `--file`, the upload
directory, `--warp-identity`, `--credentials-file`), `PODNET_EDGE` and the edge
legs (the `legs` row is the plan: `podnet doctor` tests the reach of each
leg). It makes no Cloudflare API call and no edge connection, opens no
listening socket and writes no file. It prints no token and no PIN. Exit 0:
each check passed. Exit 1: a check of an origin failed. Exit 78: each
failed check is a check of the configuration (`PODNET_EDGE`, the credentials
file, the roots). A bad command line (64) or a bad config file (78) stops
before the check. With `--json`, the output is one
document: `{"ok", "plan", "checks": [{"name", "status", "detail"}]}`.
`serve --check --local ADDR` and `git serve --check --local ADDR` (or
`--ssh ADDR`) with no tunnel check the directory and each listener (rows
`files`, `local N` and `ssh N`; see [serve.md](serve.md)). They bind each TCP
address with no listen, and close it at once.

```sh
podnet serve --check --dir ./site --spa
podnet tunnel --check --json --config config.yml | jq -e .ok
```

`route --check-bind` checks the file as `route --check` does, then tries
each endpoint of the file with no start: it binds each published listener,
each TCP door and each DNS door at the same time and releases them, and it
reads each unix path with no connect. Each doubt is busy: a unix path is free
only when no file is there. Exit 69 when an endpoint is busy.
`route --ready-file FILE` writes the ready document of the router to FILE
(mode 0600, one rename) when it is ready, and `route --start-timeout
SECONDS` ends a start that is not done in time with exit 75. When
`NOTIFY_SOCKET` is set (a systemd service of `Type=notify`), `podnet route`
sends `READY=1` after its ready file and `STOPPING=1` at its clean stop. A
start of `podnet route` that fails gives one line with the stage, the
resource, the reason and the code ([exit-codes.md](exit-codes.md), "The
start of `podnet route`"; [router.md](router.md), "Start, ready and stop").

The exit codes follow sysexits.h. `podnet man exit-status` gives the full list, and
[exit-codes.md](exit-codes.md) gives the codes that a script must tell apart. The codes of `podnet link` are
in [link.md](link.md). Each bench worker waits after a failed request. A good request resets the retry delay.
`podnet doctor` and `podnet bench` give 1 (not 69) when no leg can work or no request
worked: their job is the check, and the check failed.

`PODNET_ERROR_PROGRAM=/path/to/program` gives a JSON report of each failure
(version, system, command, exit code, the last 64 log lines) to that program
on its stdin. Credentials are masked. The program does not get
`TUNNEL_TOKEN`, the relay tokens, or a proxy variable with a user and a
password in its environment. Use it to collect failures in tests.

## Machine-readable help and the llms files

* `podnet man --json` prints the manual as one JSON object of `pod-manual` (schema 1): `schema`, `name`,
  `version`, `date`, `about`, `description`, `commands`, `topics`, `facts`, `examples` and `see_also`. Each
  entry of `commands` has `path`, `aliases`, `about`, `notes`, `usage`, `args` (positional), `flags` and `rules`.
  Each flag has `short`, `long`, `value`, `help`, `kind`, `default`, `values`, `env`, `required` and
  `repeatable`. `facts` has `variables` (in groups), `exits` (each `code` is a value, `128+N` or the code of
  the program), `files` and `tables` (the inventory).
* `podnet man --json SECTION` prints one section: `{"schema", "name", "command"}` for a command. For a topic, the
  section and its key are: `environment` (`variables`), `files` (`files`), `exit-status` (`exits`), `examples`
  (`examples`) and `inventory` (`table`).
* `podnet COMMAND --help --json` prints the JSON of `podnet man --json COMMAND` for one command, at each level
  (`podnet route --help --json`, `podnet warp run --help --json`). At the root it prints the root command.
* `podnet man --roff` prints a man(7) page. `podnet.1` is a release asset.
* `llms.txt` is an index of the commands and the documents. `llms-full.txt` holds the manual (the output of
  `podnet man --no-pager`) and the text of the documents of this repository. Both are in the root of the
  repository and are release assets. The writer of `pod-manual` makes them from the model. The test
  `the_llms_files_equal_the_model` fails when a file is old. After a change of the command tree, of the manual,
  of the version or of a listed document, run `cargo test --bin podnet -- --ignored write_the_llms_files`.
* `podnet completions SHELL` prints a completion script for `bash`, `zsh`, `fish`, `elvish` or `powershell`.
