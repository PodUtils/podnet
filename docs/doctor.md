# Checks: doctor, status, bench and bug reports

This page gives the commands that check this host and podnet: `doctor` (the path to the edge, and what
dev work can do), `pod doctor`, `net doctor`, `status`, `ports`, `components`, `bench`, `bug-report` and `agent`. Each
check gives `ok`, `fail` or `unknown`.

## `podnet doctor`

`podnet doctor` tests the path from this host to the edge, and gives `ok`,
`fail` or `unknown` for each hop (the words of `podnet net doctor` and
`podnet doctor --agent` too). In `--json`, the key is `status`; the key
`verdict` has the same value, for readers of the old key:

* the proxy of each target (the password is never printed), and the
  targets that `NO_PROXY` sends direct;
* TCP to `api.trycloudflare.com:443`, `api.cloudflareclient.com:443`, the
  edge on 7844 by name and by address, the MASQUE front door
  (`162.159.198.2:443`) and the WebSocket relay (`PODNET_RELAY`). A name is
  resolved first, with the chain of podnet: the addresses and the time, or
  the error. Each path gets up to 9 samples, 125 ms apart, in
  at most 10 s: best, median, p95, jitter and loss. A refusal (a proxy 403,
  a TCP reset) is an answer, not a loss;
* TLS on each open path: the issuer, and if the chain ends at the roots that
  podnet expects. A proxy that answers 200 and then sends no byte, and a proxy
  that terminates TLS, are named. A handshake that ends gives one more line,
  the key exchange: `key exchange X25519MLKEM768 (hybrid)` (post-quantum) or
  `key exchange X25519 (classical)`. podnet offers the hybrid group first and
  an X25519 share in the same hello, so a peer that does not know the hybrid
  group takes X25519 with no retry;
* names and addresses: if the proxy allows one and refuses the other;
* UDP 7844: one QUIC packet (answered, refused or unknown);
* NAT: the class of the NAT of this host (`pod-natprobe`, the profile `Fast`, the
  STUN servers of the built-in catalog that the egress policy permits): the
  connectivity, the mapping and the filtering of IPv4. `ok` with the classes,
  `refused` where UDP to the servers is blocked, `unknown` with the reason. No
  STUN request goes out where UDP 7844 is refused;
* the lane `masque_udp443`: one QUIC packet to the MASQUE front door on UDP 443.
  `ok` on any answer. `fail` on a refusal, and on silence when UDP 7844
  answers. `unknown` on silence when UDP 7844 does not answer, and when a
  proxy is set (no proxy carries UDP);
* the lane `ws_upgrade`: an HTTP/1.1 `Upgrade: websocket` request over TLS to
  the edge host on 7844, through the proxy when one is set. `ok` on `101`.
  `fail` on another status, a TLS fault or a refusal. `unknown` when no
  answer comes in twice `--timeout`. The probe adds no host: it uses the
  targets that the doctor already has;
* the clock: this host against the `Date` of the first API that answers
  TLS. More than 300 s off is `fail` (certificates and tokens fail);
* DERP (`derp`): derper's probe (`GET /derp/probe`) of the DERP servers of
  `podnet derp node` and `podnet send --derp` ([relay.md](relay.md)), through
  the way out of podnet (the proxy, `NO_PROXY`, `--resolve`, the TLS roots).
  The servers are the list of `--derp-server`, else Tailscale's four servers
  for tailcat; when none of the four answers, the first 8 servers of the main
  fleet. Each server gets one probe, all at the same time, in three times
  `--timeout` (and in the limit of `--quick`). `ok` names the first server of
  the list that answered (the home that a node takes) and its round trip.
  `fail`: each server gave another answer (a refusal, a TLS fault, an HTTP
  status). `unknown`: a server did not answer in the time limit. The line
  gives the reason of the first server. The row does not change the exit
  code.

Then a table of the legs `quic`, `http2`, `quic+warp` and `http2+relay`
(TCP and TLS to the relay; for a loopback `http://` relay, TCP only, with
the note `no TLS (http:// relay)`; the relay protocol is not tried), with the
reason for each leg that cannot work, and the roads: `direct` (quic or
http2), `warp` (quic+warp) and `relay` (http2+relay). The last line,
`next:`, gives the step to take: the `podnet tunnel` command for the legs
that work, the clock to set, or the report for an issue (`next` in
`--json`). Exit 0: at least one of the four legs (`quic`, `http2`,
`quic+warp`, `http2+relay`) can work; the relay leg alone is enough. Exit
1: none can. The exit is 1, not 69: the doctor reports the path, and its
check failed. `--json` gives one document; `--samples` and `--timeout`
make it shorter. A stop signal (Ctrl-C, SIGTERM, SIGHUP) ends the run at
once: no report, the line `podnet: doctor: a stop signal ended the run
before its verdict; no report`, and exit 1.

```sh
podnet doctor
podnet doctor --json | jq '.legs'
```

Each run also gives the row `local`: the addresses of the interfaces (no
loopback and no link-local address), the default routes of IPv4 and IPv6,
and the nameservers of `/etc/resolv.conf`, in the order of the file. A
link-local nameserver keeps its zone (`fe80::1%eth0`). A `nameserver` line
with no address that parses is not in the list; the row gives the count of
these lines (`(1 nameserver line with no address)`). The row reads files and
sends no packet.

## No dial to a public host: `--offline` and `--private-only`

A host with no egress to the internet (`private_only = true`, the network
lane `L3`) cannot let the doctor dial the edge, 1.1.1.1, a public STUN
server or a public DERP server. Two options limit the dials:

* `--offline` sends no packet. The doctor gives the local rows only: `local`,
  `proxy` (the proxy of each target), `git`, the carriers, `h3` and `ech`.
  Each probe that dials does not run: its row is `unknown` with the reason
  `skipped: --offline sends no packet`. The exit is 0.
* `--private-only --probe-target URL` dials the given URLs only. A URL is
  `http://`, `https://`, `ws://` or `wss://HOST[:PORT]` (the port is 80 or
  443 by default), for example the relay or the proxy of your network. Give
  `--probe-target` again for each more target. Each target is one row of
  `paths` with the `id` `probe`: the TCP samples, and a TLS check for
  `https://` and `wss://` (the roots of podnet: give a private root with
  `--ca-file`). A name resolves with `--resolve HOST=IP` and the system
  resolver only, never with DoH. The dial goes through the proxy of the
  process when one applies to the target (`--no-proxy` or `NO_PROXY` makes it
  direct). Each other probe does not run: its row is `unknown` with the
  reason `skipped: --private-only dials only the --probe-target URLs`. The
  exit is 0 when each target answers (TCP, and TLS for `https://` and
  `wss://`), else 1.

Under both options, the legs and the roads are `unknown` with the reason of
the option, `ok` of `--json` is false, `names` is null, and `--relay` and
`PODNET_RELAY` are not dialled. The first line of the text and the key
`scope` of `--json` give the option and each skipped probe. These
command lines exit 64: `--offline` with `--private-only`; either option with
`--agent`, `--shape`, `--ssh-relay` or `--derp-server`; `--private-only` with
no `--probe-target`; `--probe-target` with no `--private-only`.
`--private-only` with no target would test nothing: for no dial at all, give
`--offline`.

The probes that a run of the doctor can skip, by their names in
`scope.skipped`: `dns` (the lookup of a name of a path), `path` (the TCP
samples), `tls`, `udp` (UDP 7844), `masque_udp443`, `ws_upgrade`, `nat`
(STUN), `derp`, `clock`, `ssh_relay` and `ech` (the HTTPS records).

```sh
podnet doctor --offline --json | jq '.scope, .local'
```

```sh
podnet doctor --private-only --probe-target https://relay.internal --probe-target http://proxy.internal:3128
```

## What dev work can do: `podnet doctor --agent`

```sh
podnet doctor --agent           # a table and the commands to run
podnet doctor --agent --json
```

For each task (git over HTTPS and over SSH, pip, npm, cargo, go modules,
docker pull), the doctor tries three paths: `direct`, the proxy of the
environment, and a running `podnet warp up`. A TLS check is a handshake
with the public roots: `tls-intercepted` means that the chain is not
public but the CA bundle of this host (`SSL_CERT_FILE`) trusts it, so a
proxy or a gateway terminates TLS. It also tests UDP DNS to 1.1.1.1,
IPv6 and TCP on 127.0.0.1, and prints the commands: for example
`podnet warp up`, `podnet warp ssh-config`, or "nothing to do".

## The shape of the record layer: `podnet doctor --shape`

`podnet doctor --shape` checks the declared shape of each road of the sealed record layer against a sample of 1000 records. It
opens no connection.

```sh
podnet doctor --shape
podnet doctor --shape --json | jq '.roads'
```

Each line names one profile of `pod-shape` (page-load, video-call, terminal, file-transfer), its declared buckets and its
state: `declared` (no record observed), `observed` (each bucket within 5 percentage points of the declared histogram) or
`diverged` (a bucket or the padded fraction is outside the tolerance). A divergence prints a `warning ROAD: ...` line and the
command exits 0: a shape that diverges is a warning, not a failed session (DECL-2). `--shape` conflicts with the network
checks.

## Options of `podnet doctor`

* `--quick`: one sample for each path and 15 s for the whole run, measured from the launch of the process. The probes
  get the time that the launch leaves, less 0.75 s for the print and the exit (14.25 s after a launch of 0 s). A part
  (the two lane probes, `git`, `carriers` and `local` too) that does not end in time gets the verdict `unknown`. The JSON document keeps the same keys.
* `--samples N` (1 to 9; default 9) and `--timeout SECS` (default 3, for one connection and one TLS
  handshake) make the run shorter.
* `--relay URL` (`PODNET_RELAY`) selects the relay to test. A loopback `http://` relay is allowed: its path and
  its leg `http2+relay` check TCP only, and give `ok` when TCP works.
* `--ssh-relay HOST:PORT` and `--ssh-user USER` add the row `ssh_relay`: the TCP connect, the SSH banner and
  the login of the user (the methods of [relay.md](relay.md); the key `auth_method` names the one that the relay took), with no session and no forward. With no flag, the row reads the relay of
  a running `podnet ssh-relay` instance; with no relay, the verdict is `unknown` ([relay.md](relay.md)).
* `--connect-proxy HOST:PORT` (requires `--ssh-relay`) sends the probe through this HTTP CONNECT proxy. Without
  it, the probe uses the proxy that the other commands use for the relay: `--proxy`, `PODNET_PROXY`, then the
  proxy variables, and `NO_PROXY` applies (a relay on loopback goes through the proxy too). The probe sends no
  proxy credentials. If that proxy is SOCKS5, a unix socket, a command, or has credentials, the row is `fail`
  with the reason and the probe does not dial. A proxy that answers 407 is `fail` at the stage `connect`. The
  text row names the proxy (`proxy HOST:PORT`, or `proxy none`). The JSON row has `proxy` (`http://HOST:PORT`,
  with no credentials, or `null`).
* `--derp-server HOST[:PORT][,HOST[:PORT]...]` (port 443 by default) gives the servers of the row `derp`, for
  example a derper of your own. A bad list exits 64.
* `--offline` sends no packet; `--private-only --probe-target URL` dials the given URLs only (see "No dial to a
  public host" above). A bad URL exits 64.
* `--json`: one document.

## The JSON document

`podnet doctor --json` prints one object with `"schema": 1`. A key is added within schema 1 and never
removed or renamed. A consumer ignores a key that it does not know. The tests pin the key sets
(`tests/doctor.rs`).

| Key | Meaning |
| --- | --- |
| `schema` | Always 1. |
| `podnet` | The version of podnet. |
| `ok` | True when one leg is `ok`. |
| `quick` | True for a run of `--quick`. |
| `next` | The step to take now. |
| `names` | What the proxy does with names and addresses on 7844. |
| `roads` | `direct`, `warp` and `relay`, each with `verdict`, `status` and `reason`. |
| `lanes` | Seven egress lanes: `tunnel_quic`, `tunnel_http2`, `tunnel_quic_warp`, `masque_tcp443`, `masque_udp443`, `ws_upgrade` and `proxy`, each with `verdict`, `ms` and `reason`. |
| `legs` | `quic`, `http2`, `quic+warp` and `http2+relay`, each with `verdict`, `status` and `reason`. |
| `paths` | One object for each TCP path: `id`, `target`, `via`, `verdict`, `detail`, `samples` (loss, best, median, p95, jitter), `tls` and `dns`. `tls.key_exchange` is `null`, or the `group` (`X25519MLKEM768 (hybrid)`) and its `kind` (`hybrid` or `classical`) of a handshake that ended. |
| `clock`, `git`, `ssh_relay`, `proxy`, `udp` | The clock, the installed git, the SSH relay, the proxy of the run and the UDP 7844 probe. |
| `derp` | derper's probe of the DERP servers: `verdict`, `status`, `server` (the first server that answered, or null), `fleet` (its fleet, or null for a server of your own), `ms` (its round trip, or null), `answered` (a count), `probed` (each `HOST:PORT` that got a probe) and `detail`. It does not change `ok`. |
| `nat` | The NAT of this host: `verdict`, `connectivity`, `mapping` and `filtering` (words such as `behind-nat` and `endpoint-independent`, or null) and `detail`. It does not change `ok`. |
| `h3` | The shape of an HTTP/3 server of this run (`shape`, `congestion`, `alpn_h3`, `control_stream`, `settings`, `setting_ids`) and the schedule `cid_rotation` (`min_s`, `max_s`, `jitter`, `sample_s`). `podnet warp h3` serves the selected shape; `doctor` and `warp status` report it and observe no session. The text has the rows `h3-shape`, `h3-control-stream` and `h3-cid-rotation`. |
| `local` | The local census (T-635): `addresses` (strings), `default_route` (`ipv4` and `ipv6`, booleans), `resolvers` (the nameservers of `/etc/resolv.conf`) and `detail`. |
| `scope` | What the run could dial (T-635): `mode` (`full`, `offline` or `private-only`), `targets` (the URLs of `--probe-target`), `skipped` (the probes that did not run) and `ok` (the verdict of the exit code). |
| `carriers` | One object for each carrier of `podnet link` ([link.md](link.md)): `carrier`, `verdict`, `status` and `detail` (the reason when the host cannot use the carrier). The row `icmp` says whether a raw ICMP socket opens here: `ok` names `--allow-raw icmp`; `fail` gives `a raw ICMP socket needs CAP_NET_RAW or uid 0`. A carrier row does not change `ok`. |

`docs/protocol.md` section 9 gives each key and its type. Section 10 is the profile for a program that
reads the document (flags, exit codes, readiness, failure causes).

## Other checks

* `podnet pod doctor [--json]` measures what the host permits for `podnet pod`: `unshare`, `/dev/net/tun`,
  `ptrace`, `seccomp` user notification, memory access of the program, netfilter in a namespace and a
  veth wire, and a TCP connect to `127.0.0.1` (a refusal holds in each namespace). It says whether the `netns`, the `netns-kernel` and the `seccomp` backend can run (`backend_netns_kernel` in the JSON), the flow budget of the
  `seccomp` backend, and how much each backend holds. It exits 3 when no backend can run ([pods.md](pods.md)).
* `podnet net doctor [--json]` probes what the host permits for the virtual network: `bind` and `listen`
  for each socket family, `/dev/net/tun`, `/dev/vsock`, a C compiler for the shims, seccomp and
  capabilities, the passwd entry of this uid, UDP to the edge, `tailscaled` (`--socket PATH`; a daemon that is not `Running` is a `fail`) and the SOCKS5 listener of
  NetBird. It prints the commands that each listener allows ([networks.md](networks.md)).
  `--network SPEC` (repeatable) brings up a network of the registry, as `forward --network` takes it, and adds
  its row `network SPEC`: `ok` with the status of the link, or `fail` with the stage that failed. The row holds
  no credential.
  In `--json`, each row of `probes` has `probe`, `status`, `verdict` (the value of `status`) and `detail`. The top
  key `verdict` is `fail` when the virtual network is not ready, else `ok`; the key `summary` holds the sentence of the
  text form (`podnet-vnet: ready`, `podnet-vnet: not needed: ...`, `podnet-vnet: not ready: ...`).
* `podnet components [--json]` lists each carrier and each service of this build, with whether this host can use it
  and the reason if not ([link.md](link.md), Carriers). `--json` also gives what this version can do for a program:
  `capabilities`, `schemas`, `relay_reasons` and `commands` ([relay.md](relay.md#a-program-that-owns-a-relay-command)).
* `podnet status` prints one line of JSON about this host and opens no connection: the version,
  the platform, the proxy and its source, the TLS roots in `tls_roots`, the state of the WARP identity,
  the limit of open files in `nofile`, the detached instances and `PODNET_ERROR_PROGRAM`. It has
  `"schema": 1`. Each item of `instances` has the keys of `podnet ps --json`: `name`, `state`, `pid`, `supervisor`,
  `command`, `restarts`, `log`, and `url`, `listen` and `listens` of the ready document ([background.md](background.md)).
  A WARP instance adds `data_path` and `last_probe`. The key `at` of 0.4.0-beta.25 and before is gone.
* `podnet ports [--probe] [--json]` lists the listening TCP ports of this host (Linux).
  `--probe` connects to each port and lists only those that accept. With `--json`, the others are in
  `unreachable`.
* `podnet bug-report [--doctor] [--include-link]` prints a text for a bug report: the version, `podnet status`, the
  detached instances with the end of their logs, and the names of the variables that are set. It hides
  device IDs, tunnel IDs, tokens and credentials. It opens no connection unless `--doctor` adds the JSON
  of `podnet doctor`. `--include-link` adds the dump of each link instance that runs (the verb `dump` of its control
  socket, [link.md](link.md)); an instance that does not answer is one line with the error.

## Measure a way out: `podnet bench`

`podnet bench URL` sends `GET` requests to an `http://` or `https://` URL through the way out of the
process (`--egress`, `--proxy` or the proxy variables; see [proxies.md](proxies.md)) and measures the
latency, the rate and the errors.

```sh
podnet bench https://example.com/
podnet --egress socks5h://127.0.0.1:1080 bench https://example.com/ --connections 8 --duration 20 --json
```

* `--connections N` (default 4): the requests in flight, each on its own connection.
* `--duration SECS` (default 10): the time to send requests. A request that started in time ends.
* `--timeout SECS` (default 10): the time limit of one request.
* The text output has the requests, the errors, the rate and the latency (min, p50, p95, p99, max). With
  `--json`, one document: `schema` (2), `podnet`, `url`, `connections`, `duration_s`, `requests`, `ok`,
  `ok_requests`, `errors`, `first_error`, `bytes`, `rate` and `latency_ms` (`min`, `p50`, `p95`, `p99`, `max`).
* `ok` is the verdict of the run, a boolean as in the other JSON documents of podnet: `true` when at least one
  request works, the same rule as the exit code 0. `ok_requests` is the count of the requests that work. Schema 1
  had the count in `ok`.
* The exit code is 0 when at least one request works (a status below 400). When no request works (`ok` is `false`),
  the output comes first, then the line `podnet: bench: no request worked: FIRST_ERROR`, and the exit code is 1.
  When the roots file of `--ca-file` or `SSL_CERT_FILE` cannot be used, the exit code is 78 (config), and the line
  names the file and its source.
* A stop signal (Ctrl-C, SIGTERM, SIGHUP) ends the run before `--duration`: a request in flight is dropped, the
  output gives the requests done (`duration_s` is the time of the run), and the rule of the exit code stays.

## Agent sandbox: `podnet agent`

```sh
podnet agent up --expose 3000      # test, start WARP if needed, expose port 3000
podnet agent status                # add --json for one JSON document: instances and report
podnet agent down                  # stop each part, put back each change
```

`podnet agent up` runs the checks of `podnet doctor --agent`. When direct networking does not do each task
(git over HTTPS and SSH, the registries, UDP DNS), it starts `podnet warp up` (`--persist` adds the shell
block; `--warp` starts it also when direct networking works; `--port PORT` selects the port of the WARP
proxy, default 40000). For each `--expose PORT`, it starts a detached quick tunnel (instance
`expose-PORT`), and tries `--transport relay` when the first try fails. It then runs the checks again and
prints one JSON document: `mode` (`warp` or `direct`), the paths that work for each task, the URLs, and
the commands to use (`eval "$(podnet warp env)"`, `podnet warp exec -- CMD`, `podnet warp ssh-config`).
When WARP was needed and `podnet warp up` failed, the document has `warp_error`, and the exit code is 69.
`warp_error` is `podnet warp up failed (exit CODE): CAUSE`, with the last error line of `warp up` as the cause. The
stderr has that cause once, in the last line, with the step `podnet doctor`. The document still goes to stdout.
When an expose failed (its `state` in `exposed` is not `ready`), the exit code is 69 too.
An entry with `"unverified": "resolution"` has a tunnel that is up, and this host cannot resolve its name: the exit code
stays 0.
