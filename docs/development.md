# Development

Rules for the code and the tests of podnet. `CLAUDE.md` has the rules of
each session; `docs/maintenance.md` has the procedures.

## Checks before a push

Run `sh scripts/agent/check.sh`. It runs these checks:

* `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`;
* `cargo todo check` (the work record in `TODO/`, `TODO/RULES.md`);
* `python3 -I scripts/check-size.py`, `python3 -I scripts/check-layers.py` and `python3 -I scripts/check-claims.py`;
* `cargo doc` with `-D warnings`;
* `python3 -I scripts/doc-commands.py --check` and `python3 -I scripts/gate-scenarios.py --check`;
* the man page, the installer core, the workflows and `shellcheck`;
* `cargo test --workspace`. `sh scripts/agent/check.sh notest` skips it.

Push only when each exits 0. CI (`.github/workflows/ci.yml`) runs the same.

Tests that read the tree:

* A new `pod-*` crate in `Cargo.toml` needs a name in the log filter of
  `crates/podnet-core/src/report.rs`
  (`report::tests::the_log_filter_names_each_pod_crate_of_podnet`).
* A new environment variable needs a fact in `src/manual/facts.rs`
  (`each_variable_of_the_code_is_a_fact`).
* After a change of a document, a help text or the version, run
  `cargo test --bin podnet -- --ignored write_the_llms_files`.
* A test that binds a loopback socket starts with `need_loopback!()` (see
  "Rules for tests").

## File size

A Rust file has 800 lines or fewer. `scripts/check-size.py` fails on a
longer file, except the files of `scripts/size-allow.txt`. An allowlisted
file can only become smaller: when it becomes smaller, lower its count
(`python3 -I scripts/check-size.py --update`). Do not add a file to the
list: split the file.

## Layers

Each top module of `src/` belongs to one crate of the split
(`docs/research/podnet/architecture.md`, section 4.1): core, vnet, relay,
warp, serve, cloudflare or podnet (`LAYER` in the script is the list). `scripts/check-layers.py` has the table
of module to crate and the crates that each crate may use. A `crate::X`
reference (outside `#[cfg(test)]`) to a crate that the crate of the module
may not use is a fault, except the rows of `scripts/layers-allow.txt`.
The list can only shrink: remove a row when its reference is cut. Do not
add a row: move the item to a lower crate. A new top module needs a row
in `LAYER` of the script. `--list` prints each reference between crates.

## Documented commands

Each fenced `sh` or `bash` block of `README.md` and `docs/*.md` (not
`docs/releases/`, `docs/reports/`, `docs/research/`) is a test (T-358,
step 2). `scripts/doc-commands.txt` gives each block a class, with one
line `FILE HASH CLASS REASON`:

| Class | Meaning |
| --- | --- |
| `run` | It runs offline as written, with `podnet` on PATH. |
| `scenario` | It runs offline as written after a set-up: a file of `scripts/doc-scenarios/` named by the hash of the block. |
| `live` | It runs as written (maybe after a set-up) with a live service that a runner of GitHub reaches. |
| `live-manual` | It needs a live service and a thing that the runner does not have: a second host, an account or a credential, a value of the user (a placeholder), a change of the host, the source tree. |
| `root` | It needs root or a kernel feature. |
| `skip` | It is not a command to run as written: a template with placeholders, a reference list, two hosts. |

HASH is the first 10 hex digits of the SHA-256 of the block. A change of a
block changes its hash, so a new or changed block needs a new line.
`--list` prints each block with its file, line, hash and class.
`--check` fails on a block with no line and on a line with no block. It
also fails on a `scenario` line with no set-up file (the hash and `.sh` in `scripts/doc-scenarios/`),
on a scenario file with no function `setup`, on a scenario file with no
`scenario`, `live` or `root` line, and on a `BACKGROUND` line that names no
line of the block. `--run` runs each `run` and each `scenario` block with
`sh -e` in a new temporary HOME and working directory, with
`target/debug/podnet` (or `--bin PATH`) first on PATH, and a time limit of
30 s for each block. A reason that starts with `[needs TOOL,TOOL]` names
the other programs of the block: with one of them absent, `--run` does not
run the block (MISS) and exits 1 (0 with `--miss-ok`). Two blocks with the
same text run once. CI runs `--check` (job `workflows`) and `--run` (job
`test`).

`--run --class live` runs the `live` blocks, and `--run --class root` the
`root` blocks. A `live` or a `root` block can have a set-up
(a file of `scripts/doc-scenarios/` named by the hash of the block) with the same form as a scenario. A
`live` block gets the proxy variables and `SSL_CERT_FILE` of the
environment. A `live` block that fails because a service refuses this host
for a time (HTTP 429 of the quick-tunnel service, the certificate of Let's
Encrypt at the door of WARP) is n.a. A block whose quick tunnel has a name
that does not work, as the one of `cloudflared` in the same minutes, is n.a.
also (`scripts/quick-tunnel-control.sh`).
A `root` block is n.a. when the user
is not root. In GitHub Actions (`GITHUB_ACTIONS=true`), `--run` gives a
mask for each tunnel host and each id in the output of a `live` block
before it prints the output. A set-up that registers a WARP device removes
it in `teardown` (`doc_warp_delete`); `doc_socks_out PORT` starts a SOCKS5
stand-in to the network of the host.

| Class | Where it runs |
| --- | --- |
| `run`, `scenario` | `--run` in the job `test` of `ci.yml` (the debug binary); the lane case `docs` in the labs of `DOC_LABS` of `scripts/lab-lane.sh` (`gate.yml`, the static release binary, as the user `runner`). |
| `live` | The step "The documented commands of the class live" of `live.yml` (the release binary, the network of the runner, 6 minutes at most). |
| `root` | The step "The documented commands of the class root" of `live.yml`, with `sudo`. |
| `live-manual`, `skip` | Not run. |

### The scenario of a block

A scenario gives a block what it needs to run offline: files, variables,
a server or a stand-in on the loopback or on a unix socket. The block stays
as a user types it. The scenario is a shell file of `scripts/doc-scenarios/`:
the hash of the block and `.sh`. `--run` reads `scripts/doc-scenarios/lib.sh`
(the helpers), then the scenario, in the work directory of the block.
`DOC_ROOT` is the root of the repository, and `DOC_DIR` is a private
directory for the logs of the run.

| Part | Use |
| --- | --- |
| `setup()` | Necessary. It runs before the block. Write the files. Give a variable to the block with `export`. Start a server with `doc_bg CMD...`. |
| `BACKGROUND="N M"` | The lines of the block (from 1) that run in the background, for example a server in the foreground that a user starts in a first shell. Each line starts at its place in the block. A line that ends with a backslash takes the next line with it. |
| `ready()` | It runs after each background line, with its number (1 for the first). Wait for the server here (`doc_wait_tcp PORT`, `doc_wait_udp PORT`, `doc_wait_path PATH`, `doc_wait_line FILE REGEX`). |
| `check()` | It runs after the block. Examine the result (a file that the block wrote). |
| `teardown()` | It runs at the end, also after a failure. |
| `STDIN=FILE` | The stdin of the block, for example a password that curl asks for. The block has no terminal. |
| `LIMIT=SECONDS` | A longer time limit for a slow block. |

At the end of each run, `--run` stops each command of `doc_bg` and each
background line, then `podnet stop --all` stops each detached instance.
Then it stops each other process of the block. A set-up that cannot run on
this host calls `doc_na REASON`: for example `doc_need_loopback` (no TCP
listener on the loopback), `doc_need_port PORT [udp]` (the block names a
port that another program holds) and `doc_free_socket PATH` (another
process serves a fixed socket path of the block, or a stale socket of
another user is at that path). `--run` then prints
`n.a.` and the reason, and does not count the block as failed. n.a. does
not change the exit code.

A `run` or `scenario` block that fails is a defect of the code or of the
document: record it in `TODO/fixes.md`. Do not give a failing block the
class `skip`. Do not change what a command does to make a block pass. Give
a block the class `skip` only when it is not a command to run as written,
and write why. When a set-up can make a `skip` or `live` block run
offline, give it a scenario. When a set-up can make a `live-manual` block
run on the runner, give it the class `live` and the set-up. Keep the total
time of the `live` blocks under the limit of their step.

## The lane in the profiles of pod-lab

`scripts/lab-lane.sh` runs the lane of podnet (T-358, step 1) in the
profiles of `pod-lab` (`PodUtils/podcrates:crates/pod-lab/LANES.md`). It
takes the binary `podlab` and the podnet binary to test, and runs each
command in a lab of each profile with `podlab run PROFILE -- ...`.

1. Get `podlab`. The release of podcrates `v0.58.0` or later has the static
   binary: `sh scripts/get-podlab.sh TAG` (for example `v0.82.1`) downloads
   `podlab-ARCH-unknown-linux-musl` and `SHA256SUMS` into the new directory
   `.work/podlab-TAG` and checks the SHA-256. Not each tag of podcrates
   has a release: when the release of the tag does not have the asset, the
   script takes the newest release at or below the tag that has it, and
   writes one line with the two versions (T-514). It reads the list of
   releases from the GitHub REST API (`GET_PODLAB_API`, default
   `https://api.github.com`; `GH_TOKEN` when it is set). Exit codes: 1 when
   a download or the check fails or no release has the asset, 64 for usage.
   The release has no
   signature of its assets (their entry 717 of podcrates), so the check stops at
   `SHA256SUMS`. Give the directory as PODLAB: the lane checks the asset
   against `SHA256SUMS` again before each run. Or build `podlab` in a clone
   of podcrates at the tag that podnet takes: `cargo build --release -p
   pod-lab --features cli --target x86_64-unknown-linux-musl` (with
   `CC_x86_64_unknown_linux_musl=clang`), and give the binary as PODLAB.
2. Build the release binary of podnet (`docs/build.md`).
3. Run `sh scripts/lab-lane.sh PODLAB PODNET [PROFILE...]` as a user that
   is not root. With no PROFILE, it runs each profile of `podlab list`
   and the row `allow-connect`. Use a clean environment (`env -i
   PATH=/usr/bin:/bin HOME=DIR`): a proxy variable of the host must not
   go into a lab.
   As root, the profile `nonroot-nocaps` does not hold, and each other lab
   runs as root. As root, run it as uid 65534: `setpriv --reuid 65534
   --regid 65534 --clear-groups env LANE_DIR=DIR sh scripts/lab-lane.sh
   PODLAB PODNET`, with a DIR that uid 65534 can write.

The commands: `podnet --version`, `podnet man --no-pager`, `podnet doctor`
(exit 0 or 1, no panic), `podnet net shim --forward
127.0.0.1:7001=unix:PATH` with a dynamic Python client and a unix echo
server (with a negative control: with no shim, the client gets no echo),
`podnet link listen` and `podnet link dial` over the unix carrier,
`podnet pod --backend seccomp` and `--backend netns` around `/bin/true`,
and `podnet net proxy --listen unix:PATH` with a SOCKS5 greeting.

The case `docs` runs the `run` and `scenario` blocks of the documents
(`scripts/doc-commands.py --run --miss-ok`, see Documented commands) with
the binary of the lane, in the labs of `DOC_LABS`: `proxy-only`,
`bind-denied`, `nonroot-nocaps`, `no-net-admin`, `no-loopback`,
`udp-denied` and `listen-denied`. The lane copies the documents, the list
of classes and the set-ups to `LANE_DIR/doc-tree`. A set-up that the lab
cannot give makes its block n.a.; a failed block fails the row.

The script prints one row for each profile and command: `pass`, `fail`
with the log, or `n.a.` with the reason (a lab that does not hold here; a
pod backend that podnet refuses with exit 3 and a reason). It exits 1 on a
failure. The logs are in `LANE_DIR` (default `.work/lab-lane`), which must
not be in `/tmp` or in `HOME`. The podnet binary must not be in `HOME`
(the lab `noexec-home` mounts it noexec). It needs `python3`, `cc` (for the shim) and
`timeout`.

`.github/workflows/gate.yml` runs the lane on a GitHub runner as the
user `runner` (not root): the static release binary, `podlab` of the
podcrates tag of `Cargo.toml`, each profile and `allow-connect`, then the
plant `LANE_PLANT=net` in `proxy-only`. It turns off
`kernel.apparmor_restrict_unprivileged_userns` first: the labs need a user
namespace. Start it by hand: `gh workflow run gate.yml -R PodUtils/podnet
--ref main`. `release.yml` calls it as its job `gate`, in the dry run and
on the tag: the job `publish` needs it, so no release is published
without a passing gate. `gate.yml` keeps the rows of the lane as the
artifact `gate`. `scripts/gate-notes.sh LANE.TXT [RUN-URL]` writes them as
the section "The release gate" of the notes of a release (the counts, and
each row in a block that opens on a click); the job `publish` adds it to
the body, and stops when a row fails.

### The scenarios of each command

`src/cli/scenarios.txt` has one line for each command with no subcommand:
the path of the command, then each scenario that runs the release binary
with that command (T-358 step 4):

* `live:STEP`: a step of `live.yml` (live services, each push to `main`),
* `ci:STEP`: a step of the job `static` of `ci.yml` (the consumers),
* `lane:CASE`: a case of `scripts/lab-lane.sh` (the gate of each release).

`scripts/gate-scenarios.py` finds each call of the binary in the steps and
in the scripts that the steps run. The cases of the lane have a map in the
script (`LANE_MAP`), and so do the commands that a step runs through
another program, such as a unit of systemd (`VIA`, with the text that the
step must hold). A command with no scenario is experimental: its help
starts with "Experimental:" (`src/cli/help.rs`). After a change of a
workflow, of the lane or of the commands, write the file again:

```sh
python3 -I scripts/gate-scenarios.py --write
```

`--check` fails when the file does not agree (`check.sh` and the job
`workflows` of `ci.yml` run it). A new command needs a new line `PATH |`
first; a test of `src/cli/help_tests.rs` checks that each command has a
line. `--notes LANE.TXT` writes the section "The scenarios of each command"
of the notes of a release: the experimental commands, and each other
command with its scenarios. A lane scenario counts only when a row of its
case passed in LANE.TXT. The job `publish` of `release.yml` adds it after
the section of the gate.

### The network labs

`podlab` of podcrates `v0.60.0` or later has network labs. Each lab is a
network namespace with no route out, with its own stand-in proxy on
`127.0.0.1:3128` (or no proxy), a TLS stand-in server that answers each
name, and `SSL_CERT_FILE`. The lane runs these commands in the labs
`proxy-only`, `proxy-tls-reterminate`, `proxy-per-name`,
`ws-upgrade-refused`, `sni-allowlist`, `no-proxy-no-dns` and `ipv6-only`:

* `version` and `doctor`. The doctor must name the proxy of the lab:
  `proxy  http://127.0.0.1:3128 (credentials: present)` in `proxy-only`,
  `(credentials: none)` in the other proxy labs, and `proxy  none: each
  connection is direct` in a lab with no proxy.
* `net-curl`: no podnet. `curl https://lab.test/` gets HTTP 200 through
  the proxy of the lab (the control of the lab).
* `net-pod-auto`, `net-pod-seccomp` and `net-pod-netns`: `podnet pod
  --backend BACKEND -- curl https://lab.test/` with the proxy of the lab
  from the environment. The program must get HTTP 200.

In a lab with no proxy, `net-curl` is n.a., and a `net-pod` command is
n.a. when `podnet pod` refuses with `no proxy: give -x PROXY`. The plant
`LANE_PLANT=net` gives podnet a proxy that does not listen: each `net-pod`
command must fail. `ipv6-only` does not hold on a kernel with no IPv6.

### The row ipv6-host

The lab `ipv6-only` of `podlab` has no route out: its IPv6 address is on
the loopback of the lab, so its rows do not reach a real IPv6 network. The
row `ipv6-host` is not a profile of `pod-lab`. It runs the rows of the
network labs on the host itself, with no lab: run the lane in an IPv6-only
host. The step "An IPv6-only host" of `live.yml` runs it in the namespace
`v6only` of `scripts/v6only/up.sh` (IPv6 only, out through WARP; no proxy),
after `scripts/v6only/acceptance.sh`:

```sh
sh scripts/v6only/run.sh env LANE_DIR="$RUNNER_TEMP/v6lane" sh "$PWD/scripts/lab-lane.sh" \
    "$RUNNER_TEMP/podlab" "$PWD/target/release/podnet" ipv6-host
```

* `podlab-check`: `podlab check ipv6-only --network NAME:443
  --network-literal ADDRESS` checks the host: no IPv4 default route, a
  connect to `127.0.0.1` allowed, an IPv6 default route, and a TLS
  ClientHello to ADDRESS port 443 that gets a certificate. Exit 3 (a part
  is unseen) is n.a., and the rows run. Another exit makes each row n.a.
* `version`, `errors` and `doctor`. The doctor must say `proxy  none: each
  connection is direct`.
* `net-curl`: no podnet. `curl https://NAME/` gets HTTP 200 directly (the
  control of the host).
* `net-bench`: `podnet bench https://NAME/` with no proxy. Each request
  gets an answer.
* `net-exit`: `podnet exit --stdio` with no proxy; a SOCKS5 CONNECT to
  `NAME:443`, then TLS and GET over the session get HTTP 200.
* `net-pod-auto`, `net-pod-seccomp` and `net-pod-netns`: n.a. when
  `podnet pod` refuses with `no proxy: give -x PROXY`.

NAME is `LANE_HOST_NAME` (default `one.one.one.one`, a name with A and
AAAA records: podnet must go on to the IPv6 address). ADDRESS is
`LANE_HOST_LITERAL` (default `2606:4700:4700::1111`). The step fails when
a row fails, or when `version` or `doctor` does not pass. With no PROFILE,
the lane does not run `ipv6-host`.

### The row allow-connect

The row `allow-connect` is not a profile of `pod-lab`. The lane runs
it in `podlab run --allow-connect PORT bind-denied` (podlab
`v0.58.0` or later): Landlock refuses each TCP connect, except a connect to
PORT. Outside the lab, a stand-in HTTP CONNECT proxy
(`tests/consumers/connect-proxy.py`) listens on `127.0.0.1:PORT`. It writes
each request line to `LANE_DIR/proxy.txt`, and connects only
`proxy.test:PORT+1`, to a server on `127.0.0.1:PORT+1` with the body
`podnet-proxy-only`. It refuses each other target with HTTP 403. PORT is
`LANE_PROXY_PORT` (default 7120). Run the row alone with
`sh scripts/lab-lane.sh PODLAB PODNET allow-connect`.

The commands:

* `proxy-direct`: no podnet. A GET of `http://127.0.0.1:PORT+1/` must
  fail with `Permission denied` (the negative control).
* `proxy-port`: no podnet. A CONNECT through the proxy gets the body (the
  control of the lab: the proxy port is open).
* `proxy-pod-auto` and `proxy-pod-seccomp`: `podnet pod [--backend
  seccomp] -x http://127.0.0.1:PORT -- python3 client.py urllib
  http://proxy.test:PORT+1/`.
* `proxy-pod-env`: `podnet pod` with no `-x`, and `HTTPS_PROXY`,
  `HTTP_PROXY` and `NO_PROXY=localhost,127.0.0.1` as a proxy-only host
  sets them.
* `proxy-doctor`: `podnet doctor` with `HTTPS_PROXY`. It must exit 0 or
  1 with no panic, the proxy must log its CONNECT requests, and the doctor
  must name the HTTP 403 of the proxy.

A pod command passes when the pod exits 0, the program printed the body,
and the proxy logged `CONNECT proxy.test:PORT+1`. `LANE_PLANT` plants a
defect: `refuse` (the proxy refuses each CONNECT) or `port` (podnet gets
the port PORT+2, which the lab refuses). With each plant, each pod command
must fail.

## The consumer .NET HttpClient

`scripts/consumer-dotnet.sh` runs the real use of a consumer (T-358, step
3): the HTTP client of the runner of PodUtils/podrunner, under the vnet
shim. The client is `tests/consumers/dotnet-http` (.NET 8, no NuGet
package). It sends GET to `http://127.0.0.1:PORT/` with the default
`SocketsHttpHandler`, which opens dual-mode AF_INET6 sockets.

1. Install the SDK: `apt-get install -y -qq dotnet-sdk-8.0`.
2. Build the release binary of podnet (`docs/build.md`), and `podlab`
   (above) for the lab.
3. Run `sh scripts/consumer-dotnet.sh PODNET [PODLAB [PROFILE]]`. The
   default PROFILE is `bind-denied`. As root, the lab cases run as uid
   65534.

The script builds the client, serves a broker on a unix socket and a TCP
server on `127.0.0.1:PORT` with another body, and builds the shim with
`--forward 127.0.0.1:PORT=unix:PATH`. The cases:

* `direct`: no lab, no shim. The client gets the body of the TCP server.
* `shim`: no lab, the shim. The client gets the body of the broker.
* `lab-bare`: the lab, no shim. The connect fails with `Permission denied`.
* `lab-shim`: the lab, the shim. The client gets the body of the broker.

A shim case also checks the shim log (`connect -> forward`) and the peer
of the AF_UNIX connection of the broker (`SO_PEERCRED`: the `dotnet`
process). `CONSUMER_SHIM=PATH` takes another shim: the job `static` of
`ci.yml` plants a shim with no match of the IPv4-mapped address, and the check must fail. CI runs the cases with no lab.

## The consumer Python HTTP client

`scripts/consumer-python.sh` runs a Python HTTP client under the vnet shim
(T-358, step 3). The client is `tests/consumers/python-http/client.py`:
`urllib.request` of the standard library, and `requests` when `python3`
can import it (the script copies the package for uid 65534). The servers
are `tests/consumers/servers.py`.

1. Build the release binary of podnet (`docs/build.md`), and `podlab`
   (above) for the lab.
2. Run `sh scripts/consumer-python.sh PODNET [PODLAB [PROFILE]]`. The
   default PROFILE is `bind-denied`. As root, the lab cases run as uid
   65534.

The script serves a broker and an HTTP proxy on unix sockets, and a decoy
TCP server with another body on each port. The shim has the forwards
`127.0.0.1:PORT` to the broker and `127.0.0.1:PORT+1` to the proxy. The
cases, for each library:

* `direct`: no lab, no shim. The client gets the body of the decoy.
* `shim`: no lab, the shim. The client gets the body of the broker.
* `proxy`: no lab, the shim and `HTTP_PROXY=http://127.0.0.1:PORT+1`. The
  client gets the body of the proxy, and the proxy gets the request line
  `GET http://consumer.test/`.
* `lab-bare`: the lab, no shim. The connect fails with `Permission denied`.
* `lab-shim` and `lab-proxy`: the lab and the shim, as `shim` and `proxy`.

A shim case also checks the shim log (`connect -> forward`) and the peer
of the AF_UNIX connection (`SO_PEERCRED`: the `python3` process). The job
`static` of `ci.yml` runs the cases with no lab, and a planted shim with no
match of a forward, which must fail with `Connection refused`.

## The consumer pod: podnet pod around a dynamic program

`scripts/consumer-pod.sh` runs `podnet pod` around a dynamic program in
the labs of `pod-lab` (T-358, step 3). It is a local command: CI does not
build `podlab`.

1. Build the release binary of podnet and `podlab` (above).
2. Run `sh scripts/consumer-pod.sh PODNET PODLAB [PROFILE...]`. With no
   PROFILE, it runs in `bind-denied`, `no-net-admin`, `no-tun` and
   `udp-denied`. As root, each lab case runs as uid 65534.

Outside the lab, a SOCKS5 server on a unix socket is the upstream of the
pod. It connects only `consumer.test:PORT`, to a server with the body
`podnet-consumer-pod`. A decoy on `127.0.0.1:PORT` has another body. The
programs are `python3` (`urllib`) and `curl` when it exists. Each one sends
GET to `http://consumer.test:PORT/` and exits 42 when it got the body. The
rows:

* `control`: no lab, no pod. The program gets the decoy.
* `bare`: the lab, no pod. In `bind-denied`, the connect must fail with
  `Permission denied`. In another lab, the row only says what the lab does.
* `auto`, `netns`, `seccomp` and `netns-kernel`: `podnet pod --backend
  BACKEND -x socks5://unix:PATH -- PROGRAM` in the lab. A row passes when
  the pod exits 42, the program got the body, and the upstream got the
  CONNECT of `consumer.test:PORT`. A row is n.a. only when podnet exits 3
  with a reason, in a lab that takes what the backend needs by design. A
  failure with an entry of the record says `fail, known: T-NNN`.

`CONSUMER_PLANT=decoy` makes the upstream send the name to the decoy: each
pod row must fail.

## Rules for tests

* **A test for each fix.** A fix of a defect comes with a test that fails
  on the code before the fix. Run the new test on the old code one time
  (the control), and write in the commit message that it fails there.
* **A planted defect for each check.** A new check (a test, a CI step, a
  scan) must fail on a planted defect before it is trusted. Examples: the
  secret scan of `secrets.yml` scans a planted key first; the HTTP/2 data
  frame test fails with no `data_frame_budget`.
* **No sleep as a proof.** A test does not wait a fixed time and then
  assert that a thing did not occur. It waits for an event (a channel, a
  socket count) with a time limit. For time limits of podnet (backoff,
  expiry, budgets), use `#[tokio::test(start_paused = true)]` and a
  paused clock, or make the limit a parameter.
* **Loopback only.** A unit or integration test uses loopback servers
  (`127.0.0.1:0`, a Unix socket in a temporary directory). It does not
  use the internet. The `live.yml` workflow does the live checks.
* **The quick tunnel has a stand-in.** `tests/standin/` holds a stand-in of
  the quick-tunnel service and of the Cloudflare edge (`mod standin;`, from
  pod-cloudflare). `Standin::start_quic` also serves the QUIC leg (UDP, the
  ALPN `argotunnel`).
  Use it for a test of podnet that needs a tunnel: it makes no call to
  Cloudflare. It uses `--service-url`, `PODNET_EDGE` and a test CA in
  `SSL_CERT_FILE`; the QUIC leg also uses `PODNET_UDP=on`. Cloudflare does not use it. It cannot prove
  that the real edge accepts a change: `live.yml` keeps one real quick
  tunnel for each leg. The design is in
  `docs/research/podnet/cf-edge-standins.md`.
* **Skip on a host with no loopback.** A host can refuse
  `bind(AF_INET)`, have no loopback interface, or not resolve
  `localhost` (issue 217). A test that needs TCP or UDP on `127.0.0.1`
  starts with `crate::test_host::need_loopback!();` (in `src/`) or
  `test_host::need_loopback!();` (in `tests/`,
  after `mod test_host;`). A test that resolves `localhost` starts with
  `need_localhost!()`. The probe is `tests/test_host/mod.rs`. On such a
  host the test prints `skipping, REASON` and returns.
* **A port of its own.** A test that gives a port to a router or to a child
  takes it from `test_host::own_port()`: no other test gets that port. The port
  of a bind to port 0 is free again after the bind.
* **The restricted-host check.** `sh scripts/restricted-host.sh` runs
  `cargo test --workspace` with `bind()` of `AF_INET` and `AF_INET6`
  refused (EACCES) in each test binary (`scripts/deny-bind.c`). The CI job
  `restricted-host` runs it. A new test that binds a loopback socket
  and has no skip fails there. For the case of no loopback, run the test
  binary in a new network namespace:
  `unshare -Urn target/debug/deps/podnet-HASH` (the loopback is down there).
* **No shared state.** A test makes its own temporary directory
  (`tempfile`) and sets `PODNET_STATE_DIR` or the paths that it needs. It
  does not write in the `HOME` of the host.
* **No secret in a test.** A test token or password is a made-up value. A
  URL with a user part in a test uses a loopback port with no server. Add
  each finding of the secret scan of such a value to
  `.github/secrets-allow.txt`, with the reason.

## The ends of a flow

What one side of a TCP flow must see when the other side ends. The rule has one sentence: each byte that the road took
comes in order, and a clean end says that the writer ended well. "All" is each byte. "Reset" is each byte, then a reset.

| The end of the writer | Published port, to the client | Published port, to the guest | Guest through `direct`, to the target | A road to a guest | Door on `direct`, both ways | Door or guest through a proxy, to the target | Door through a proxy, to the client |
| --- | --- | --- | --- | --- | --- | --- | --- |
| FIN | all, clean: G | all, clean: G | all, clean: G | all, clean: G | all, clean: D | all, clean: D, G | all, clean: D |
| Reset before the FIN | reset: G, 1 | reset, can lose bytes (T-1042): G | reset: G, 2 | reset, can lose bytes (T-1042): G | reset: D, 3 | all that came, **clean** (T-1041): D, G | reset: D |
| Reset after the FIN | all, clean: G | all, clean: G | all, clean: G | all, clean: G | all, clean: D | all, clean: D, G | all, clean: D |
| Gone with no word | reset, can lose bytes: G | reset: **empty** | reset, can lose bytes: G, 4 | reset: **empty** | reset: **empty** | clean: G for a guest, **empty** for a client | reset: D (a stand-in for the time-out) |
| A failed write, flush or shutdown of the road | none: no carrier | none | none | an end, no promise: G | none | no promise: D, G | all, then the end of the target: D, 5 |
| A slow reader | all: G | all: G | all: G | all: G | all: D | all: D, G | all: D |
| A slow reader that sends more | all: G | all, if it sends 1 MiB at most: G | all, if it sends 1 MiB at most: G | all, if it sends 1 MiB at most: G | all: D, 6 | all, if it sends 1 MiB at most: D, G | all: D |
| Cut by the owner | reset, can lose bytes: G, 7 | the guest left | reset, can lose bytes: G | the guest left | reset, can lose bytes: D, 8 | no promise: D, G | reset, can lose bytes: D |

* A client of a door on a unix socket or in memory has no reset: it gets each byte and a clean end. A flow limit
  (`with_flow_limit`) promises the order of the bytes only.
* A program that sends more than 1 MiB to a side that is gone gets a reset, and can lose the last bytes of that side
  (`ANSWER_MOST`). It never gets a clean end after a part.
* D is `door::model_tests::each_order_of_events_of_a_door_keeps_the_rule` (`crates/podnet-netns`), G is
  `router::guest::model_tests::each_order_of_events_of_a_guest_keeps_the_rule`. Each seed draws the plans of two programs,
  the road and the owner, and runs them over the real copy. `FLOW_MODEL=FIRST:COUNT` gives the seeds of a long run; a
  fault prints its seed, and `FLOW_MODEL=SEED:1` runs it again. The order of the kernel is not fixed: repeat a seed 20 times.
* The tests of one case: 1 `a_client_gets_each_byte_of_a_guest_that_aborts_and_then_a_reset`, 2
  `a_target_gets_each_byte_of_a_guest_that_aborts_and_then_a_reset`, 3
  `a_reset_of_one_side_of_a_door_reaches_the_other_after_the_last_byte`, 4 `the_target_of_a_lost_guest_gets_a_reset`, 5
  `a_carrier_that_fails_gives_each_byte_first`, 6 `an_answer_in_the_kernel_is_whole_when_the_client_sends_more`, 7
  `a_client_of_a_guest_that_left_gets_a_reset`, 8 `a_cut_flow_keeps_its_last_bytes`.
* No test runs these: a kernel socket whose host is gone (a keepalive of 15 min), a TLS session of rustls (the model has a
  stand-in with its errors), and each row for WARP, `wg:` and the relay. For a stream of `pod-netstack` as the upstream there is
  only the slow reader (`a_slow_far_side_of_a_stack_gets_each_byte`).

## Measurements

A measurement is a test with `#[ignore]` and a name that starts with
`measure_`: its numbers change with the load of the host. Run it alone,
when the load is low (`uptime`), and write the numbers and the load into
the record entry that asks for them.

* The cost of `tunnel --inspect` (T-244): the latency and the CPU time
  for each request at 1000 requests per second against a loopback origin,
  and the resident set of a 50 MiB upload and download with the bound of
  8 MiB over the baseline (`tests/tunnel_inspect/measure.rs`).

```sh
cargo test --test tunnel_inspect -- --ignored --test-threads=1 --nocapture measure_
```

## Endurance

`tests/route_churn.rs` changes the doors, the networks and the guests of a router by its control socket for
`CHURN_SECONDS` (default 1200), while flows move bytes. `CHURN_SEED` gives the same choices again.

```sh
cargo test --test route_churn -- --ignored --nocapture
```

## Random failures

* A test that fails one time in many runs has a defect: in the test, or in
  podnet. Do not run CI again until it is green, and do not mark the test
  ignored to get green.
* Reproduce it: run the test in a loop
  (`for i in $(seq 50); do cargo test NAME -- --exact || break; done`),
  or with less CPU (`taskset -c 0`).
* Find the race. Common causes: an assert on a sleep, a port that another
  test took, a shared file, an order of two tasks that the test takes as
  fixed.
* Fix the cause, and give the loop count of the proof in the commit
  message.

## Commits

* The subject is `area: text`, for example `relay node: expiry warnings`.
  `cliff.toml` groups the changelog by the area.
* The body says what changed and why, and names the tests.
* Write in ASD-STE100 Simplified Technical English.
