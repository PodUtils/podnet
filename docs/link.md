# The link: `podnet link`

This page gives `podnet link`: a link between two installs of podnet over a carrier. A link holds many streams. Each end proves
its Ed25519 key to the other end before the link offers a service. An allow list says which peers may open streams.

## Commands

```sh
podnet link status --create                       # make the key of this install, print its fingerprint
podnet link listen /run/user/1000/app.sock --allow peers.txt --to unix:/run/user/1000/origin.sock
podnet link dial /run/user/1000/app.sock --peer FINGERPRINT-OF-THE-LISTENER      # stdin and stdout over one stream
podnet link dial /run/user/1000/app.sock --allow trusted.txt --check --json      # connect, check, print, exit 0
podnet link listen /run/user/1000/app.sock --allow peers.txt --detach --name app  # in the background
podnet link status                                # the fingerprint, and the link instances that run
podnet link close app                             # stop the instance; the listener removes its socket
podnet link carriers                              # each carrier, and whether this host can use it
podnet link p2p --peer HOST:PORT --relay turn://TURN:3478   # the direct path first, then the relay
podnet components                                 # each carrier and service of this build, with its feature
podnet link connect /run/user/1000/app.sock --peer FINGERPRINT --control /run/user/1000/link.ctl   # hold a link, run a control socket
podnet link status --control /run/user/1000/link.ctl --json                                         # ask that socket
podnet forward -L 8080=peer:FINGERPRINT/http      # a local port to a service of the peer (forward.md)
```

* `link listen ADDRESS --allow FILE` binds the address through the carrier. It prints the address (for the unix carrier: the
  path and its mode, 0600), the fingerprint of this install and the size of the allow list. A carrier with an IP address
  whose bind the host refuses exits 69 with one line: the address, the cause and the step. A TCP carrier (`tcp`, `ws`, `h2`,
  `poll`, `sse`, `chunked`, `httppoll`) gets a port above 1023 for a port below 1024, another port for a port in use, else the
  unix carrier. A UDP carrier (`quic`, `udp`, `dns`) gets the same steps for a port, else a TCP carrier or the unix carrier.
  This is also true for each door of `--resume`. `--service NAME=TARGET` (repeat it,
  16 at most) sets where the streams of the service NAME go; `--to TARGET` is `--service raw=TARGET`. A TARGET is `host:port` or
  `unix:/path`. `--service socks5` (no target) makes this end the server side of SOCKS5 (see "The service `socks5`"). `--service http` (no target) makes this end an HTTP proxy (see "The service `http`"). `--service NAME=exec:/ABS/PATH` runs a program for each stream (see "The service `exec`"). `--service NAME=jobs:/ABS/DIR` runs a queue of jobs (see "The service `exec`"). `--service ss` (no target) makes this end a Shadowsocks server (see "The service `ss`"). `--service trojan` (no target) makes this end a Trojan server (see "The service `trojan`"). A stream for a service that the listener does not have is refused (the opener exits 69). A second
  listener at a live address exits 69. A regular file at the address exits 64 and stays. A stale socket file is replaced.
* `link dial ADDRESS` connects, proves the key of this install, and checks the key of the listener. Give `--peer FINGERPRINT`
  (repeat it for more than one) or `--allow FILE`: the dialer trusts no listener by default (else exit 64). Then it copies stdin
  to one stream of the service `--service NAME` (default `raw`), and the stream to stdout. The lines about the peer go to stderr. `--check` stops after the check and prints the
  fingerprint of the peer; with `--json` it prints one document.
  At the end of stdin, the dialer half-closes the stream (a `CLOSE` of its side) and reads until the peer ends the stream:
  `printf REQUEST | podnet link dial ...` gets the answer. The listener half-closes the `--to` target in the same way, and
  sends what the target writes until the target closes. A target that closes its connection at a half close (an HTTP server
  with no half-close support) gives no answer.
* `link connect ADDRESS (--peer FINGERPRINT | --allow FILE)` connects, runs the hello, and holds the link until the link ends
  (exit 69) or a stop signal. It runs the control socket. The ready document has `carrier`, `address`, `fingerprint`, `peer` and
  `control`. It accepts `--detach`, `--name` and the other flags of the background record. `--service NAME=TARGET` (the forms of
  `link listen --service`: a raw target, `socks5`, `http`, `exec:/ABS/PATH` with `--exec-arg`, `--exec-env`, `--exec-user`) serves the
  streams that the peer opens. The grant of the peer in the `--allow` file (`services=`; a `--peer` key has every service) applies before
  any service: a service that it does not grant gets answer 6 and is counted in `refused_service`. A stream for a service that
  this end does not have gets answer 1. With no `--service`, each stream gets answer 1.
* `link status [NAME]` prints the fingerprint of this install and the link instances (`link listen --detach` or `--name`).
  `--create` makes the key when there is none; without it, `status` writes nothing. `--json` prints one document with `identity`
  and `links`. For an instance that runs a control socket, each row has `live` (the document of the verb `status`: the links, with
  the peer, the role, the streams and the counters), or `live: null` and `live_error` when the socket does not answer: the row is
  then the background record. `--control PATH [--token-file FILE]` asks one socket (the `control` of a ready document); a wrong
  token exits 77, and a socket that does not answer exits 69.
* `link close NAME` ends each link that the instance holds with the verb `close-link` of its control socket (one line `closed link
  ID  PEER` for each), then stops the instance (SIGTERM, then SIGKILL after `--timeout`, default 10 s). A socket that does not
  answer is one line on stderr, and the stop goes on. A name that is no link instance exits 64: use `podnet stop`.
* `link carriers [--json]` prints one line for each carrier: its framing, duplex, order, MTU, the cost class, the rate,
  the address form and the addressing mode, then `available` or `unavailable:` with the reason. The JSON has the same facts,
  `available` (bool), `reason` (string or null), `limit` (string or null) and `rate` (`bytes_per_second`,
  `poll_interval_ms`, `poll`, `cost`). For the TCP and UDP carriers, podnet asks the host one time: a TCP bind of
  `127.0.0.1:0`, a TCP connect to `127.0.0.1:1` (a refused port is an allowed socket) and a UDP bind of `127.0.0.1:0`; each
  socket closes at once. Only `EACCES` and `EPERM` count. A host that refuses the TCP bind and the TCP connect makes the TCP
  carriers `unavailable`; a host that refuses the UDP bind makes `quic`, `udp` and `dns` `unavailable`. A host that refuses
  only the TCP bind keeps the TCP carriers `available`, with the limit `dial only: ...` (the line: `available (dial only:
  ...)`). An egress policy that refuses `127.0.0.1:1` skips the connect.
* `link p2p --peer HOST:PORT [--direct HOST:PORT] [--relay turn://HOST[:PORT]] [--timeout MS] [--check] [--json]` carries a
  TCP stream to a peer. It tries the direct path first, and it takes the relay only when the direct path is refused or does
  not answer before `--timeout` (3000 ms by default): TURN-7, the direct path is preferred, because a relay adds a hop that
  sees the volume of the flow. Another failure of the direct path (a name that does not resolve, a policy) is the answer. A
  refused or silent direct path with no `--relay` exits 69; the line gives the cause (the words of the refusal, or no answer in
  `--timeout`) and asks for `--relay` (T-762). The
  text gives `path`, the class of the direct failure, the allocation `lifetime` and the `rate limit`; the JSON gives `path`,
  `direct_failure`, `lifetime_s` and `rate_limit`. `--check` stops after the path opens. A host that refuses UDP gives one
  line `path relay skipped: the host refuses UDP: HOST-ERROR`, and exit 69. No line, and no JSON document, holds the TURN
  credential. The account comes from `PODNET_TURN_USER` and `PODNET_TURN_PASSWORD_FILE` (or `PODNET_TURN_PASSWORD`);
  `PODNET_TURN_LIFETIME` (1 to 3600 s) and `PODNET_TURN_RATE_LIMIT` (bytes for each second) are settings of the allocation.

`--detach`, `--name`, `--ready-timeout`, `--replace` and `--no-restart` of `link listen` and `link connect` are the flags of the background record
([background.md](background.md)). `podnet ps`, `logs`, `wait` and `stop` work on a link instance. The ready document has
`carrier`, `address`, `listen` (the same address), `mode`, `fingerprint`, `allow`, `to`, `services` (name to target) and `control`.

## Names for live links

`--name NAME` of `link listen` and `link connect` names the instance. For a link, the rules are:

* A name has 1 to 32 characters from `a-z 0-9 -`. Another name exits 64.
* A name is unique among the live instances. A second start with a name that a live instance holds exits 64 (also with
  `--detach`; `--replace` stops the old instance first). At most 64 link instances are live; the 65th exits 64.
* The name is in the background record, so `podnet ps` and `podnet link status NAME` show it.
* A name never replaces the fingerprint. The first dial still needs `--peer` or `--allow` (else exit 64).
* `link connect` binds its name to the fingerprint of the peer that it proved. The file `NAME.peer` in the run directory
  holds it, and it lives as long as the record: a clean stop removes both, so a name is not reused while its record exists.
  A dial under the same name to a peer with another fingerprint exits 77 and keeps the binding. A supervisor that starts
  the instance again checks the same binding.

## The service of a stream

The hello admits a peer for the whole link and binds no stream. The opener of a stream names the service in its first line,
`PNSVC1 NAME` (a name of 1 to 32 characters from `A-Z a-z 0-9 . _ -`), and the other end answers with one byte before any data:
0 open, 1 no such service, 2 the origin of the service did not answer, 7 open and sealed (a listener with `--seal`, T-759). A
byte other than 0 or 7 exits 69 at the opener (6, the allow list does not grant the service, exits 77). `link dial` (and its
SOCKS5 door) checks the answer against its own `--seal`: 0 to a dialer with `--seal`, or 7 to a dialer with no `--seal`,
exits 69 with one line that names `--seal`. The control socket takes both answers: it carries the bytes for a client that
seals them itself or not (`forward -L ...=peer:`). A hop of a mesh passes the answer of the next hop on. The default service
is `raw`.

### The service `raw`

The service `raw` copies the bytes of the stream to its target and back. It adds no framing: one byte in is one byte out. Half-close
goes in both directions. The end of the input of one side shuts down the write side of the other side, and the other direction stays
open until its own end. A stream of 4 MiB in each direction arrives unchanged (`tests/link_raw.rs`). The copy has no record size
of its own.

### The service `socks5`

`--service socks5` runs the server side of the SOCKS5 front door (`podnet_netns::door::Door`, the code of `podnet pod --serve`) on the
stream. The opener speaks SOCKS5 on its end, for example `podnet link dial ADDRESS --peer FP --service socks5`. The peer is on the
allow list before the stream opens, so a stranger gets exit 77 and no service runs. `CONNECT` goes from the host of the listener. A name
resolves there. A refused or failed `CONNECT` gets a SOCKS5 failure reply. A stream whose first byte is not 5 (HTTP `CONNECT`, for
example) ends with no answer. `socks5` takes no target: `--service socks5=TARGET` exits 64. There is no user and password: the link
admits the peer. `UDP ASSOCIATE` (command 3) gets reply 7, command not supported: a UDP socket of the peer would be
unreachable for the opener. `BIND` (command 2) listens on a TCP port of the host of the listener: on the loopback, or on the address
of `--socks-bind-ip IP` (a bad address exits 64). Reply 1 gives the address and the port. The first incoming connection (30 s at
most; else reply 6) ends the wait and the listener closes. Reply 2 gives its source, and its bytes pass on the same stream. RFC 1928
puts the incoming connection on the control connection, so the opener needs no second stream. The `BIND` address of the request is
not checked against the source of the incoming connection. UDP uses the command `0x83` of `pod-proxy` (UDP in the stream): after the greeting, the opener sends the
request `05 83 00 01 00 00 00 00 00 00` and gets `05 00 00 01 00 00 00 00 00 00`. Then each datagram in each direction is a frame on
the stream: a length of 2 bytes (big endian), then a SOCKS5 UDP datagram (RFC 1928, section 7). The datagrams leave from one UDP socket
of the host of the listener, and a name in a frame resolves there. The frame is in `docs/proxies.md`, "UDP in the stream". Without
`--listen`, `link dial` carries bytes only: an opener that is a plain SOCKS5 client writes the frames itself.

#### The local door (`link dial --service socks5 --listen ADDRESS`)

`podnet link dial ADDRESS --peer FP --service socks5 --listen 127.0.0.1:1080 [--resolve-at peer|local]` does not copy stdin and
stdout. It listens at `ADDRESS` (`HOST:PORT`, or `unix:/PATH`; no default) and serves the front door (`podnet_netns::door::Door`;
SOCKS5 and HTTP `CONNECT`) to local clients. The line `podnet: socks5 door  ADDRESS` is the first line of stdout. The door runs
until a stop signal (exit 0) or the end of the link (exit 69). `--listen` needs `--service socks5` (else exit 64) and conflicts with
`--check` and `--announce`. The code is `podnet::link_door`.

* `CONNECT`: the door opens one stream of the link for each request, speaks SOCKS5 to the service `socks5` of the peer, and copies the
  bytes. A refusal of the peer is a failure reply to the client (the code is coarse: the door maps the text of the failure).
* Names: `--resolve-at peer` (the default) sends the name in the request, and the peer resolves it. `--resolve-at local` resolves the
  name at the opener (the system resolver, and the pins of the global `--resolve`) and sends an address. The door tries each
  address in the order of the resolver, on a new stream for each, until the peer accepts one. The failure of the last address
  goes to the client. The flag is not called
  `--resolve`: that name is the global flag of the pins.
* `BIND`: the door opens a stream, sends the request, and copies both replies and the bytes of the incoming connection. The listener
  is at the peer (see above).
* `UDP ASSOCIATE`: the door opens a UDP socket for the client (the address of the reply) and one stream with the command `0x83` of the
  peer. Each datagram of the client is a frame on the stream, and each answer is a frame back. A name in a datagram resolves at the
  opener (the datagrams of a way take an address). The association ends when the client closes the control connection, after 300 s
  with no datagram, or when the link ends. The queue is 256 datagrams: a datagram for a full queue is dropped.
* The door checks no user: it serves each local client that can reach `ADDRESS`. Use a loopback address, or a unix socket.

Proof: `tests/link_door.rs`, `tests/link_socks5.rs`.
`link dial` exits at once when the far end ends the stream, also when stdin is still open.

### The service `http`

`--service http` runs an HTTP proxy on the stream (`podnet_netns::door::Door`, the same code as `podnet pod --serve`). The opener sends
one request for each stream, for example `podnet link dial ADDRESS --peer FP --service http`. Two framings work: `CONNECT NAME:PORT`
(the reply is `200`, then the bytes pass) and the absolute form `GET http://NAME/path HTTP/1.1` (the request goes on in origin form with
`Connection: close`; the reply and the body pass). The peer is on the allow list before the stream opens, so a stranger gets exit 77 and
no service runs.

* A target is the name of a service of the listener (`--service NAME=TARGET`; `--to` is `raw`). The port of the request is not used:
  the name stands for the target of the service. A host that is no such name, and each IP address, gets 403. The proxy does no DNS lookup.
* The request head is 16 KiB at most, the head limit of `pod-core` (else 431). A `CONNECT` with a body (`Content-Length`
  other than 0, or `Transfer-Encoding`) gets 400. A request that is neither `CONNECT` nor absolute form (`GET /x`) gets 400. A
  target that does not answer gets 502 or 504.
* There is no cache and no user and password. `http` takes no target: `--service http=TARGET` exits 64.

Proof: `tests/link_http.rs`.

### The service `exec`

`--service NAME=exec:/ABS/PATH` runs one program for each stream of the service NAME. The stdin and the stdout of the program are the
stream. The stderr of the program goes to the log (`tracing`, one record for each line), never to the stream. The peer is on the allow
list before the stream opens.

```sh
podnet link listen ADDRESS --allow FILE \
  --service tool=exec:/usr/local/bin/tool --exec-arg tool=--stdio --exec-arg tool=--quiet \
  --exec-env tool=LANG --exec-user tool=nobody
podnet link dial ADDRESS --peer FP --service tool
```

* The program is an absolute path to a file. A relative path, a `..` in the path, a missing file, and a program named `sh`, `bash`,
  `dash`, `zsh`, `ash`, `ksh`, `mksh`, `csh`, `tcsh`, `fish` or `busybox` exit 64. No shell runs: the arguments are an array.
* `--exec-arg NAME=ARG` adds one argument (repeat it for each argument, in order; 64 at most, 4096 bytes each). No word splitting or
  expansion takes place.
* The environment is empty. `--exec-env NAME=VAR` passes the variable VAR of the listener (repeat it; 32 at most). A variable that the
  listener does not have is left out. The working directory is `/`.
* `--exec-user NAME=USER` runs the program as USER, with no supplementary groups. It needs root: without root the listener exits 64.
* The flags `--exec-*` for a service that has no `exec:` target exit 64.
* At most 64 programs run at one time. A stream over the limit gets the answer 4 (the opener exits 69). A program that cannot start
  gets the answer 2 (the opener exits 69).
* When the program closes its stdout, the stream ends, and the program has 10 s to end (else it is killed). When the peer ends its side,
  the stdin of the program closes. A reset stream kills the program. A program that ends with a fault is logged.

`--service NAME=exec-status:/ABS/PATH` runs the program in the same way, and the peer gets how it ended (T-403):

```sh
podnet link listen ADDRESS --allow FILE --service build=exec-status:/usr/local/bin/build
podnet link dial ADDRESS --peer FP --service build --status
```

* After the answer of the service, the listener sends records: a type byte, a length of 4 bytes (big endian, 64 KiB at
  most), the bytes. Type 1 is stdout, type 2 is stderr, type 3 is the exit status (4 bytes, signed; 128+N for the signal
  N) and is the last record. The stdin of the program is the bytes of the dialer, as for `exec:`.
* `link dial --status` writes the stdout of the program to stdout and its stderr to stderr, and exits with the exit
  status. A stream that ends with no status, or a record of another type (a service that is not `exec-status:`), exits 69.
* `exec:` does not change: its stream is the bytes of the program, and the dialer exits 0 at the end of the stream.

`--service NAME=jobs:/ABS/DIR` runs a queue of jobs at each stream of the service NAME (T-688). A sender puts each job into
the queue with `podnet offline job submit`, while no peer is there. A stream to the service runs each job of the queue one time,
with the rules of `exec:` (no shell, the environment of `--exec-env NAME=VAR` only), 1 MiB of stdout and of stderr at most
(the rest is counted) and 10 minutes at most. It sends one line for each job that ran (`ID stdout KEPT CUT stderr KEPT CUT
OUTCOME`), and ends. `podnet offline job collect DIR ID` gives the result. See [offline.md](offline.md), "The queue of jobs".

The file server serves a tree at a peer with `podnet serve DIR --at peer:FP/SERVICE --at-listen ADDRESS` (see `docs/serve.md`, "Serve at a peer"), or, through a running `link connect`, with `podnet serve DIR --ingress peer:FP/SERVICE`.

Proof: `tests/service_exec.rs`. Not proven: `--exec-user` as root (the test runs without privilege and checks the refusal).

### The service `ss`

`--service ss` makes this end a Shadowsocks server of the AEAD form (SIP004) on each stream of the service `ss` (T-294). It needs
the build feature `ss` ([build.md](build.md)): a build without it exits 69 with the reason. This is not Shadowsocks 2022 (SIP022).
podnet has no code of the protocol: the codec, the keys and the address form are `shadowsocks` of `pod-egress`.

```sh
export PODNET_SHADOWSOCKS_SERVICE_KEY_FILE=/etc/podnet/ss.key   # one line: METHOD:PASSWORD, mode 0600
podnet link listen ADDRESS --allow FILE --service ss
# On the other host: a local port to the service, and the ss:// network of podnet through it.
podnet forward -L 127.0.0.1:8388=peer:FP/ss
PODNET_SHADOWSOCKS_KEY_FILE=/etc/podnet/ss.key podnet forward -L 127.0.0.1:2222=HOST:22 --network ss://127.0.0.1:8388
```

* The key is one line `METHOD:PASSWORD` in the file of `PODNET_SHADOWSOCKS_SERVICE_KEY_FILE`, or the value of
  `PODNET_SHADOWSOCKS_SERVICE_KEY` (the file is the better choice). The methods are `chacha20-ietf-poly1305`, `aes-256-gcm` and
  `aes-128-gcm`. A missing key, both variables, a method of Shadowsocks 2022, another method and an empty password exit 64 before the
  listener listens. The line names the variable and never holds the password. `--service ss=TARGET` exits 64: the service takes
  no target.
* The peer sends a salt, then chunks. The first chunk starts with the target in the address form of SOCKS5 (an IPv4 address, a
  name or an IPv6 address, then the port). This end dials the target from this host (10 s at most) and copies the bytes both ways.
  The egress policy of this host decides on the target first, as for each other service.
* The salt of a stream goes into a replay window of 10 minutes (4096 salts at most) after its first chunk opens. A salt that
  comes again is refused.
* A stream that does not open ends with no byte back, and the log gets one line `a Shadowsocks stream is refused: ...`: another
  key, bytes of no Shadowsocks client, a replay, no address, no first chunk within 30 s, or a target that does not answer. A
  stream that ends with no byte (the reach probe of a client) gets no line.
* Each client of the AEAD form speaks to it: the `ss://` network of podnet ([egress.md](egress.md)) through `forward -L
  PORT=peer:FP/ss`, as above, or another Shadowsocks client at that port. The listener prints `shadowsocks METHOD` as the
  target of the service, and no password.
* `podnet components` lists the service `ss` as available in a build with the feature.

Proof: `tests/service_ss.rs` (the published SIP004 vectors of `pod-testkit` open at the service; each method carries a session
of the client of `pod-egress`; the `ss://` network of podnet reaches an echo target through `forward -L PORT=peer:FP/ss`; a
stream that does not open, a replay and a bad key). Not proven: a run against a client of another product (shadowsocks-rust,
outline).

### The service `trojan`

`--service trojan` makes this end a Trojan server on each stream of the service `trojan` (T-295). It needs the build feature
`trojan` ([build.md](build.md)): a build without it exits 69 with the reason. podnet has no code of the protocol: the parser of
the request and the check of the password are `trojan::accept` and `trojan::Password` of `pod-egress`.

```sh
export PODNET_TROJAN_SERVICE_PASSWORD_FILE=/etc/podnet/trojan.password   # one line, mode 0600
export PODNET_TROJAN_SERVICE_CERT=/etc/podnet/trojan.pem                 # the certificate chain (PEM)
export PODNET_TROJAN_SERVICE_CERT_KEY=/etc/podnet/trojan.key             # its private key (PEM), mode 0600
podnet link listen ADDRESS --allow FILE --service trojan
# On the other host: a local port to the service. A Trojan client dials it.
podnet forward -L 127.0.0.1:8443=peer:FP/trojan
```

* The password is the line of the file of `PODNET_TROJAN_SERVICE_PASSWORD_FILE`, or the value of
  `PODNET_TROJAN_SERVICE_PASSWORD` (the file is the better choice). The service keeps its SHA-224 alone, and compares it in
  constant time. A missing password, both variables and an empty password exit 64 before the listener listens. The line names
  the variable and never holds the password. `--service trojan=TARGET` exits 64: the service takes no target.
* TLS 1.3 only. The certificate chain and its key are the PEM files of `PODNET_TROJAN_SERVICE_CERT` and
  `PODNET_TROJAN_SERVICE_CERT_KEY`; both are required. A file that cannot be read exits 66. A file with no certificate or no key,
  and a key that does not fit the certificate, exit 64. The line names the file. The client checks the certificate for its name
  (`sni` of a `trojan://` link).
* The peer sends the TLS handshake, then the request: the SHA-224 of the password in hex, CRLF, the command, the target in the
  address form of SOCKS5, CRLF, and the payload. The command CONNECT is served: this end dials the target from this host (10 s
  at most), sends the payload, and copies the bytes both ways. The egress policy of this host decides on the target first, as
  for each other service. UDP ASSOCIATE is refused with no byte back: the service carries TCP.
* A wrong password, bytes of no Trojan client and a request cut short get the static answer `HTTP/1.1 400 Bad Request` (the same
  bytes each time: no version, no name of the service and no byte of the peer), and the log gets one line
  `a Trojan stream is refused: ...` (a wrong password: exit class 77; the others: 65). A failed TLS handshake and no request
  within 30 s end the stream with one line. A stream that ends with no byte (the reach probe of a client) gets no line.
* The listener prints `trojan (TLS 1.3)` as the target of the service, and no password.
* `podnet components` lists the service `trojan` as available in a build with the feature.

Proof: `tests/service_trojan.rs` (the published requests of `pod-testkit` open at the service; a session of 100 KB to an echo
target; one rule for each stream that does not open; the password and the PEM files of the environment; a client of TLS 1.3
reaches an echo target through `link listen --service trojan`, `link connect` and `forward -L PORT=peer:FP/trojan`, and another
password gets the static answer). Not proven: a run against a client of another product (trojan-gfw, Xray-core, sing-box).
podnet has no `trojan://` network of its own.

## The control socket

`link listen` and `link connect` run a control socket for the links they hold. It is a unix socket with the mode 0600, at
`--control PATH` (default `link-PID-NONCE.ctl` in the run directory; a host with no run directory runs with none, and the ready
document says `control: null`). The token is in `PATH.token` (mode 0600): 32 random bytes in hex, new for each run. The instance
removes both files at its stop. The token is never in the ready document, `status`, `ps` or the log.

* One JSON object for each line, not HTTP. A request is `{"token":T,"verb":V,...}` of 4 KiB at most. The answer is
  `{"ok":true,...}` or `{"ok":false,"code":EXIT,"error":TEXT}` of 64 KiB at most. A client has one command at a time. 16
  clients are served at one time; the 17th gets `code` 69. There is no TCP listener and no HTTP endpoint.
* The user of the peer (`SO_PEERCRED`) must be the user of the instance, or root (the rule of the router). Another user gets 77.
  A wrong or missing token gets 77, and the connection closes.
* Verbs:
  * `status`: `fingerprint`, `pid` and `links`, a row for each held link: `id`, `carrier`, `address`, `role`
    (`listener` or `dialer`), `peer` (the fingerprint), `state` (`up` or `ended`), `streams`, `rtt_ms`, `opened` and `accepted`
    (the streams opened here and by the peer), `refused_service` and `refused_forward` (the streams that the allow list
    refused, T-290), `since`, and `stream_ids` (the streams that a task serves, 64 at most), and at the
    top `selected` (the pinned link, or `null`). It has no seed and no token.
  * `peer` (`"peer":FINGERPRINT`): `ok` when a link that is up goes to that peer; 77 when the links go to other peers; 69 when
    the instance holds no link that is up.
  * `open` (`"peer":FINGERPRINT,"service":NAME`): opens one stream, asks for the service, and on `ok` the connection carries the
    bytes of the stream. The network `peer:FINGERPRINT/SERVICE` uses it.
  * `accept` (`"peer":FINGERPRINT,"service":NAME,"target":"unix:/ABS/PATH"`): serve the streams for NAME that the peer opens on the
    unix socket at PATH, while the client keeps the connection (`podnet serve --ingress peer:FP/NAME` uses it). The instance must
    hold a link to the peer (69 or 77 as for `open`). A name that `--service` has, or that another client holds, exits 64. The
    grant of the peer applies to the name. No other target form is taken.
  * `close-link` (`"link":ID`): end the link with a GOAWAY after the frames that wait. A link that has ended is not an error.
  * `close-stream` (`"link":ID,"stream":ID`): reset one stream. The other streams and the link stay. The ids are the
    `stream_ids` of the row of `status` (64 ids at most for each link).
  * `select` (`"link":ID` or `"link":null`): pin the link that serves the streams opened from now on (the verb `open`, so
    `peer:FINGERPRINT/SERVICE`); `null` returns to the first link that is up. The streams that run stay where they are. The
    pin ends with its link. A link that has ended exits 69. `status` shows the pin as `selected`.
  * Each of the three answers the document of `status` after the change, with `verb` set to its name. An id that is missing,
    is no number or names no link or stream gets 64. They need the token and the user check, like every verb: a refused
    request changes nothing.
  * `reconnect` (`"link":ID`): reset the streams of the link (the ids are in `reset_streams`), end the link, and dial again
    with the same key, carrier, address, allow list and settings. A reconnect always makes a new session (also with
    `--resume`: see "A resumable link"), so the streams that ran end with a reset. The dial must reach the peer that the
    old link proved; another key exits 77, and a name keeps its fingerprint (`--name`). When the dial fails, no link is left
    and the instance exits 69.
  * `rotate` (`"link":ID`): dial a new link first (make before break), pin it for the streams that open from now on (a pin on
    another link stays), and end the old link when its streams end. No stream fails. The old link stays up while a stream
    runs on it. The same key check as `reconnect` applies, and a failed dial leaves the old link as it was.
  * `reconnect` and `rotate` answer the document of `status` after the change, with `link` (the id of the new link) and
    `replaced` (the id of the old link). An instance that listens (`link listen`) does not dial: both verbs exit 69 with
    `a listener does not dial`. `link reconnect NAME [--link ID]` and `link rotate NAME [--link ID]` call the verbs for each
    link that is up, and print one line `VERB link OLD -> NEW  PEER`.
  * `dump`: the state of the instance for a bug report. It has `build` (`version`, the optional `features` that this binary
    holds, and the `carriers` with `feature` and `built`), `fingerprint`, `pid`, `settings` (`selected` and the `limits`),
    `totals` (`links`, `up`, `streams`, `opened`, `accepted`), `links` (the row of `status`, and `stream_table`: one
    `{id, owner}` for each stream, `owner` being `local` or `peer`, and `streams_cut`), the last 20 `errors` (`at`, `text`; a text
    keeps 512 characters), `routes` and `cut`. With `--announce`, `routes` is the mesh view of the verb `mesh` (`built: true`, `node`, `limits`, `counters`, `truncated`, `nodes` with the edges; at most 96 KiB, and the rows of the stream tables set its nodes and edges when the dump is cut). Without `--announce`, `routes` is `{built: false, reason}`. It has no seed, no token
    and no secret of a peer: every string passes `report::mask` (credentials in URLs, `Authorization` values, runs of 32 or more
    hex characters, the token of the instance, the text of the key file) and `report::clean` (control characters). Its answer
    may be 256 KiB; every other answer is 64 KiB at most. A table that does not fit is cut from its last rows, and `streams_cut`
    (for a link) and `cut.stream_rows` and `cut.links` (at the top) count the rows that the dump cut; the counters stay whole.
    `podnet bug-report --include-link` adds the dump of each link instance that runs.
  * An unknown verb gets 64 and the list of the verbs.

`PODNET_LINK_CONTROL` names the one socket that `peer:FINGERPRINT/SERVICE` asks. Without it, the network asks the control socket
of each link instance in the run directory, and takes the first that holds a link to the peer.

## Link groups

A link group is a group of the router engine ([router.md](router.md)) whose members are
`peer:FINGERPRINT/SERVICE`. Put the members in the `networks` and the `groups` of a router file, or build
one in code with `podnet::link_group::LinkGroup`.

* A group has 1 to 16 members. A weight is 1 to 100. The probe interval is 1 to 60 s.
* The policies are `weighted` (default), `rr`, `minrtt` and `leastload`. `minrtt` moves its head only for
  `max(5 ms, 10%)` over three probe rounds.
* A flow takes one member when it opens. The stream stays on that member.
* The control probe asks the control socket whether the link to the peer is up. A member that fails it is
  down at once.
* The data probe opens one stream to the service of the member. A member that fails it is down after
  `down_after` failures in a row (default 4). A member that is down goes through probation when a probe
  passes.
* When each member is down, the flow is refused with the class `policy`. There is no direct fallback.

## Flags of the carriers

* `--carrier NAME` selects the carrier (default `unix`). An unknown name exits 64 and lists the names. The unix carrier takes
  a path. `unix:PATH` is the same as `PATH`, as in the other unix socket options of podnet: the socket gets no name that
  starts with `unix:`. An address that starts with a URL scheme (`tcp://`, `wss://`, `quic://`) or that is `IP:PORT` exits 64, and the
  message names the carrier to give (`--carrier tcp`). The message does not show the address.
* `--up-carrier NAME` and `--down-carrier NAME` join one session over two carriers, in place of `--carrier`: see "A split
  session".
* `--link-linger DURATION` (`link listen`, `link dial`, `link connect`): the writer of the link holds small writes for at most
  DURATION after the first of them, so that they share one write to the carrier (`Nms` or `Ns`, 0 to 1s; default 0, each write
  goes at once). A full batch (64 KiB) and the end of a stream go at once; a flush does not end the wait. On a slow or lossy
  carrier a linger of some milliseconds sends fewer records: 1,000 writes of 16 bytes 1 ms apart give 1000 ARQ records with
  no linger and 48 with 20ms. A value out of the range exits 64. The wire does not change, so each end can have its own value.
* `--link-profile NAME` (`link listen`, `link dial`, `link connect`; T-687, GitHub #498): the profile of the road of the link.
  `default` keeps each present value. `degraded` is a radio or satellite road: 1 kbit/s, 5 % loss, a latency of 300 ms, a
  jitter of 100 ms, an outage of 60 s and a reconnection budget of 1 h. The profile sets the frame size, the keepalive and the
  dead time of the link, the window and the retransmission timeouts of the ARQ of the `dns` and `icmp` carriers, the chunk, the
  ping and the dead time of a session of `--resume`, and the handshake timeout of the carrier (`pod_core::Profile` of PodUtils/podcrates). No timeout is shorter
  than the time of one record under the profile, and the dead time is longer than the outage: under `degraded` a link lives
  across an outage of 60 s. A profile never makes a value shorter, and `--resume=WINDOW` keeps its window. podnet does not
  measure the road: give the same profile at both ends. An unknown name exits 64 with one line that names the profiles.
  Proof: `the_degraded_profile_carries_an_echo_across_an_outage_of_60_s` in `tests/link_arq.rs`.
* `--allow-other-uid` (unix carrier) accepts a peer of another uid. Each end checks the uid of the other end with
  `SO_PEERCRED`, so give the flag at both ends. Without it, a peer of another uid exits 69.
* `--dns-server IP:PORT` and `--dns-zone ZONE` (dns carrier): the server of the queries of a dial, and the zone of a listener. With
  another carrier they exit 64.
* `--s3-endpoint URL`, `--s3-region REGION`, `--s3-credentials FILE` and `--s3-prune` (s3 carrier): see "The S3 carrier". With
  another carrier they exit 64.
* `--allow-raw icmp` allows a carrier that opens a raw socket. The `icmp` carrier without it exits 64 and names the flag.
  Another value exits 64.
* `--ring BYTES` (memory carrier) sets the ring of each direction: 65536 to 67108864 (64 KiB to 64 MiB). Default 1048576. A
  value out of the limits exits 64.

## Query keys of an address

The address of `link listen`, `link dial` and `link connect` can end in a query: `ADDRESS?key=value&key=value`. The
code is `src/link_query.rs`. The command checks the query first, before it opens a socket.

| Key | Value | Effect |
| --- | --- | --- |
| `carrier` | a carrier name | Takes the place of `--carrier`. |
| `tls` | `on`, `off` | T-269 adds it. |
| `retry` | 0 to 16 | T-263 adds it. |
| `lb` | `weighted`, `rr`, `minrtt`, `leastload` | T-288 adds it. |
| `compress` | `none`, `snappy` | Compresses the payload of each record with snappy before the seal (T-299). It needs `--seal` (else exit 64). |
| `pad` | `on`, `off` | Pads each record to a bucket (T-300). It needs `--seal` (else exit 64). It stays the fixed-bucket path. |
| `profile` | `page-load`, `video-call`, `terminal`, `file-transfer` | The profile of the traffic that the stream imitates (T-370). It selects the padding distribution, the first-flight target, the pacer and the entropy band. It needs `--seal` (else exit 64). |
| `firstflight` | 1 to 8388608 (bytes) | The opening write of the stream (T-370). It needs `--seal`; it replaces the target of the profile. |
| `mtu` | 64 to 65535, at most the unit of the carrier | The `udp` carrier: the largest datagram of KCP, 64 to 1200 bytes (T-276). Another stream carrier has no unit: exit 64. |
| `maxhops` | 1 to 8 | T-287 adds it. |
| `poll` | 1 to 60 (seconds) | The poll carriers: the hold of a long poll that the dialer asks for (default 25 s; T-271). Another carrier: exit 64. |
| `window` | 16384 to 8388608 (bytes) | T-262 adds it. |
| `name` | 1 to 32 characters of `a-z 0-9 -` | No effect in a query: give the name with `--name` (T-308). |
| `kcp-nodelay` | `0`, `1` | The `udp` carrier: `1` turns on the nodelay of KCP with a window of 1024 segments (T-276). Another carrier: exit 64. |

* A key with no effect now is parsed and checked. Then the command exits 64 and names the entry that adds it.
* Each key is given once. A repeated key exits 64.
* An unknown key exits 64 and lists the allowed keys. The message does not show the unknown key.
* `password`, `key`, `token` and `identity` are refused with or without a value (exit 64).
* No message shows a value.
* A URL has 1024 bytes at most and 16 keys at most. A value is printable ASCII with one level of percent-encoding.
  A decoded value with `%` exits 64.
* A path of the unix carrier that holds `?` cannot be used: the first `?` starts the query.

## Carriers

| Name | Address | What it is |
| --- | --- | --- |
| `unix` | a path (1 to 107 bytes), or `unix:PATH` | A stream over `AF_UNIX`. The socket has the mode 0600. The uid of the peer is checked. It needs no network. |
| `memory` | a name | Two ends in one process, with a ring for each direction. A full ring blocks the writer. It is for tests and for programs that embed the link: no other process reaches a memory listener (a dial of `link dial` exits 69, `no listener at NAME`), and `link listen --carrier memory` waits with no warning. |
| `tcp` | `KEY@HOST:PORT` to dial, `IP:PORT` to listen | TCP with TLS 1.3 and a pinned Ed25519 key (T-268). Build feature `tcp`. See "The TCP carrier". |
| `ws` | `KEY@wss://HOST[:PORT]/PATH` to dial, `IP:PORT` to listen | A WebSocket over TLS 1.3 and a pinned Ed25519 key (T-269). Build feature `ws`. See "The WebSocket carrier". |
| `h2` | `KEY@https://HOST[:PORT]/PATH` to dial, `IP:PORT` to listen | One POST of HTTP/2 over TLS 1.3 and a pinned Ed25519 key (T-270). Build feature `h2`. See "The HTTP/2 carrier". |
| `quic` | `KEY@HOST:PORT` to dial, `IP:PORT` (UDP) to listen | One stream of a QUIC connection with TLS 1.3 and a pinned Ed25519 key (T-273). Build feature `quic`. See "The QUIC carrier". |
| `udp` | `KEY@HOST:PORT` to dial, `IP:PORT` (UDP) to listen | KCP over UDP with TLS 1.3 and a pinned Ed25519 key (T-276). Build feature `udp`. See "The UDP carrier". |
| `poll` | `KEY@https://HOST[:PORT]/PATH` to dial, `IP:PORT` to listen | A long poll of HTTP/1.1 over TLS 1.3 and a pinned Ed25519 key (T-271). Build feature `poll`. See "The poll carriers". |
| `sse` | as `poll` | POSTs up, one answer of server-sent events down (T-272). Build feature `poll`. |
| `chunked` | as `poll` | POSTs up, one chunked answer down (T-272). Build feature `poll`. |
| `httppoll` | as `poll` | POSTs up, a GET poll down: the simplex poll, the highest overhead (T-280). Build feature `poll`. |
| `dns` | `KEY@ZONE` to dial (`--dns-server`), `IP:PORT` (UDP) to listen (`--dns-zone`) | Query names up and TXT answers down, an ARQ and TLS 1.3 with a pinned Ed25519 key above (T-278). Build feature `dns`. See "The DNS carrier". |
| `s3` | `KEY@BUCKET[/PREFIX]` to dial, `BUCKET[/PREFIX]` to listen (`--s3-endpoint`) | Objects of a bucket of the S3 API each way, TLS 1.3 with a pinned Ed25519 key above (T-279). Build feature `s3`. See "The S3 carrier". |
| `icmp` | `KEY@HOST` (IPv4) to dial, an IPv4 address with no port to listen | The data of ICMP echo messages on a raw socket, an ARQ and TLS 1.3 with a pinned Ed25519 key above (T-282). Build feature `icmp`; it needs `CAP_NET_RAW` and `--allow-raw icmp`. See "The ICMP carrier". |
| `ntp` | `HOST[:PORT]` to dial (port 123), `IP:PORT` to listen | The bytes in the extension fields of NTPv4 packets, a new field type for each packet, a poll of 16 s to 64 s. Build feature `ntp`. See "The NTP and mail carriers". |
| `smtp` | `HOST:PORT` to dial (587 or 465) | One message for each batch over submission: the bytes up only. Build feature `smtp`. See "The NTP and mail carriers". |
| `imap` | `HOST:PORT` to dial (143 or 993) | `APPEND` up and `UID FETCH` down. Build feature `imap`. See "The NTP and mail carriers". |
| `serial` | `serial:PATH[,BAUD]`, or `--carrier serial:PATH[,BAUD]` | AX.25 frames in KISS framing on a serial line, 256 bytes at most; a window of 4 and a retransmission timeout from the baud rate. See "The serial and HF carriers". |
| `hf` | `hf:PATH[,BPS]`, or `--carrier hf:PATH[,BPS]` | An ARDOP or VARA modem on a serial line, 300 to 3000 bit/s, half duplex with a busy signal, the ARQ of the modem above. See "The serial and HF carriers". |

The carriers `tcp`, `ws`, `h2`, `quic`, `udp`, `poll`, `sse`, `chunked`, `httppoll`, `dns`, `s3`, `icmp`, `ntp`, `smtp` and `imap` sit behind a build feature ([build.md](build.md), Features). The default build has none of
them. The binaries of a release have the feature `release`: the carriers `unix`, `memory`, `serial`, `hf`, `tcp`, `ws`, `h2`,
`quic`, `udp`, `poll`, `sse`, `chunked`, `httppoll`, `dns`, `s3`, `icmp`, `ntp`, `smtp` and `imap` (T-428, T-609): each
carrier of the link. Build podnet with `--features` for a service (`ss`, `trojan`) or the sidecar. `podnet link carriers` lists each one with `unavailable: not built: the feature NAME is off (build with --features NAME)`
(the JSON has `built: false`, `feature` and `reason`, and no facts that a carrier would give), and a command that names the
carrier exits 69 with that reason.

`podnet components [--json]` lists each carrier and each service of this build (T-310). A row has the fields `name`, `kind`
(`carrier` or `service`), `framing`, `duplex`, `needs_privilege`, `available`, `reason`, `cost`, `feature`, `built`, `about` and
`address`. The names are stable, the list has at most 64 rows, and a row has at most 4 KiB in JSON. A row of a feature that this
build leaves out has `available: false`, `built: false` and the reason; its `framing` and `duplex` are `null`. The services are
`ss` and `trojan` (features `ss` and `trojan`). Each row is available in a build with its feature. The JSON also has `features` (each optional feature and whether it is built)
and `excluded` (each feature that is off, with its reason). `podnet man inventory` is the section of the manual for
each row, and `tests/cli/manual.rs` requires a section for each row that the build holds.

## The TCP carrier

Build with `--features tcp`. `pod-link` of PodUtils/podcrates does the work (`pod_link::tcp`); `podnet::link_tcp` is the glue.

* TLS 1.3 only. The certificate holds an Ed25519 key only. The ALPN is `podlink/1`. There is no resumption.
* Each end pins the key of the other end in the TLS handshake. The key is not proved by the hello: the hello (`podnet::hello`) does not run
  on this carrier. The streams of the link run inside the TLS session that the pinned keys made.
* A listener binds `IP:PORT` and takes a client only when its key is in the allow list (`--allow`, default deny). The list feeds
  `with_clients` of the carrier, and a change of the set applies at the next handshake. At most 64 handshakes run at once, each
  for at most 10 s, so a peer that sends nothing holds no other peer.
* A dialer gives `KEY@HOST:PORT`. `KEY` is the key of the listener: the display fingerprint that `link listen` prints, a `SHA256:`
  fingerprint, or the key in hex or base32. The dial goes through the chain of `--egress` elements (see "A chain before the carrier"), or, with none, through the way out of the process (`--proxy`). It ends in 20 s. The key
  that the listener proves must also be in the allow list of the dialer (`--peer` or `--allow`).
* A key that is not pinned exits 77, at the dialer and at the listener. The line names the key one time, in the `SHA256:` form, and
  the next step. The listener names the key that it refused on stderr and keeps its door open. A host that denies the socket (`EACCES`) exits 69: it is not a refused key.
  The line of a dial says that this host refuses the socket, and gives the step: the unix carrier, or a way out through
  `--proxy`. The same is true for `ws`, `h2` and the poll carriers.
* There is no plaintext mode. The carrier always runs TLS, also on a loopback bind. So the rule "a public bind with `--plaintext` exits
  68" has no case, and `link listen` has no `--plaintext` flag.

```sh
podnet link listen 0.0.0.0:7000 --carrier tcp --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@host.example:7000 --carrier tcp --allow servers.txt
```

Each carrier reports `framing`, `duplex`, `ordered`, `mtu`, the cost class, the rate and `available()`. The rate is the payload
rate in bytes for each second and the poll interval, where the carrier declares them. A carrier with a rate and no poll interval
is push-only or continuous, and says `poll none` in the text and `poll: "none"` with `poll_interval_ms: null` in the JSON. A
carrier with neither says `rate not measured` and gives its cost class. The cost class is one of `low`, `medium`, `high` and
`highest`, and it is the one of the carrier's facts when the build holds the carrier, so the text and the JSON name the same
class for every row; a carrier that the build leaves out names the class of its row, which is the class of its facts. A carrier
that this host cannot use gives its reason, and a command that needs it exits 69 with the reason. `podnet doctor` has a row
`carriers` with the same diagnosis. The addressing mode of each carrier is `peer`: the address names a peer, not a destination,
so a consumer of destinations does not take it.

## The NTP and mail carriers

Build with `--features ntp`, `--features smtp` or `--features imap`. `pod-link` of PodUtils/podcrates does the work
(`pod_link::ntp`, `pod_link::smtp` and `pod_link::imap`); the registry in `src/carriers.rs` holds the rows. These carriers serve a
network that permits time synchronisation and mail, and nothing else.

| Carrier | What it is | Facts | Address |
| --- | --- | --- | --- |
| `ntp` | The bytes in the extension fields of NTPv4 packets over UDP 123. | Ordered, not reliable, duplex, unit 300 bytes, cost class `highest`, rate 9 bytes for each second, poll each 32 s. | `HOST[:PORT]` to dial (port 123), `IP:PORT` to listen. |
| `smtp` | The bytes up as one message for each batch over submission, 587 with STARTTLS or 465 with TLS. | Ordered, reliable, not duplex, cost class `medium`, rate 950 bytes for each second (the rounded row value): measured on the local stand over one 300-byte message, ten runs 983 to 1007 B/s (298 to 305 ms, the 250 ms flush of the carrier in each, 2026-11-21), poll `none`. | `HOST:PORT` to dial (587 or 465); a dial gives a write-only stream. |
| `imap` | `APPEND` up and `UID FETCH` down over 143 with STARTTLS or 993 with TLS. | Ordered, reliable, duplex, cost class `high`, rate 6553 bytes for each second, poll each 5 s. | `HOST:PORT` to dial (143 or 993). |

* NTP-1 to NTP-4 hold: each packet takes another unassigned extension field type, the timestamps stay inside the tolerance of the
  server, the poll waits 16 s to 64 s, and a truncated reply is a carrier limit, not an error. Because UDP loses a request, the
  facts say `reliable: false`: put the ARQ of `pod-link` above this carrier.
* MAIL-1 to MAIL-5 hold: one message is one batch, the session ARQ sends a lost message again, the credential is a credential of the
  session (never the account password), a size limit or a refused message is a carrier limit, and port 25 is refused before any
  connection. The port gives the mode of TLS, so a test port takes a mode of its own.
* A submission carrier is one direction. Join it with a retrieval carrier to get both directions:
  `pod_link::mail_pair(up, down)` makes one byte stream of the two. The carriers of `pod-link` are for a caller of the library:
  the registry of podnet shows their facts and the host check, and a dial or a listen through `podnet link dial` or
  `podnet link listen` is a usage error (exit 64), as for each carrier that needs the key of this install. `podnet link
  carriers` shows the price of each before a caller chooses it.
* The rate of an outgoing carrier is the one that its service measured. Until a submission goes, the registry prints `rate not
  measured` with the cost class `medium`; it never prints a rate that no submission measured.
* The password of a session is the caller's. The registry makes the probe carrier with a made-up credential that signs no
  connection, and no text of podnet holds an account password.

```sh
podnet link carriers --json | jq '.carriers[] | select(.name == "ntp") | .rate'
```

## The serial and HF carriers

These two carriers are for a host whose way out is a radio. `pod-offline` of PodUtils/podcrates does the work; the registry in
`src/carriers.rs` holds the rows, and `src/offline/serial.rs` and `src/offline/hf.rs` are the glue. Both are in the default
build, with no feature.

| Carrier | What it is | Facts | Address |
| --- | --- | --- | --- |
| `serial` | AX.25 frames in KISS framing on a serial line, raw 8N1, `TIOCEXCL`, at 1200 baud by default. | Ordered, reliable, duplex, no unit, rate BAUD/10 bytes for each second. | `serial:PATH[,BAUD]`, or `--carrier serial:PATH[,BAUD]`. |
| `hf` | An ARDOP or VARA modem on a serial line, the line at 115200 baud and the radio at 300 to 3000 bit/s, 1200 by default. | Ordered, reliable, not duplex, no unit, rate BPS/8 bytes for each second. | `hf:PATH[,BPS]`, or `--carrier hf:PATH[,BPS]`. |

```sh
podnet link listen /dev/ttyUSB0 --carrier serial:/dev/ttyUSB0,1200 --allow peers.allow --to 127.0.0.1:22
podnet link dial /dev/ttyUSB1 --carrier hf:/dev/ttyUSB1,1200 --peer FINGERPRINT
```

* The line is point to point. A dial and a listen both open the device, and the two ends of one wire know each other; the hello
  of the link proves the keys above it. One line carries one peer for as long as it is held, and the second accept of a listener
  waits rather than spinning.
* A frame is an AX.25 frame with a control byte, a sequence and a payload of at most 255 bytes, inside the 256-byte maximum. A
  larger frame is refused by name (`frame-too-large`); the carrier never splits it in silence.
* The window is 4 frames (1 to 7), and the retransmission timeout is two frame times at the baud rate: about 2.13 s for one
  256-byte frame and 4.27 s of timeout at 1200 baud.
* The `hf` carrier defers to the ARQ of the modem. A frame goes once, the modem sends it again, and the session ARQ does not stack
  a second chain above it. A reception stops a transmission and a turnaround follows it. The degraded profile is mandatory: one
  frame in the window and every retransmission left to the modem.
* Neither carrier paces its bytes. The device sets the speed: the wire at `BAUD`, the radio at `BPS`. A test that writes to a pty
  must pace itself, or the bytes reach the reader far above the speed that the address names.
* The modem driver blocks on the line while it waits for the answer of the modem, and the bridge keeps that block out of the
  async runtime.

The offline side of these carriers (the spool, the bundle, discovery, pairing and replication) is in
[offline.md](offline.md).

## The TURN network

`turn://HOST[:PORT]` and `turns://HOST[:PORT]` are a network, not a carrier ([egress.md](egress.md), the networks). `pod-turn` of
PodUtils/podcrates does the work: the UDP allocation of RFC 8656 for datagrams, and the TCP relay of RFC 6062 for a TCP stream.
`src/networks/turn.rs` is the glue, and `src/networks/turn_socket.rs` runs the datagrams of one UDP allocation.

* A TCP flow makes a TCP allocation, a Connect to the peer and a ConnectionBind (RFC 6062, 4.3), then carries the bytes of the
  stream unchanged (RFC 6062, 4.5). The allocation is refreshed on its timer while the stream lives (TURN-2).
* The other direction of RFC 6062 works too: a peer connects to the relayed address, the server sends a ConnectionAttempt, and
  `pod_turn::Client::accept` binds it (RFC 6062, 4.2). podnet's caller is `networks::turn::listen`; a test carries the bytes of
  the peer and of the caller both ways over it, on plain TCP and on TLS. No command uses this direction.
* `turn://` uses plain TURN over TCP for a TCP stream: RFC 6062 needs a byte stream. Its datagrams still go over UDP. `turns://`
  uses TLS on TCP for both. The default ports are 3478 (`turn`) and 5349 (`turns`).
* The status of a network gives `lifetime_s` and `rate_limit` (TURN-6). TURN carries no rate limit attribute: the value is the
  policy of the caller (`PODNET_TURN_RATE_LIMIT`). `podnet net doctor --json --network turn://...` shows the status.
* The credential is in `PODNET_TURN_USER` and `PODNET_TURN_PASSWORD_FILE` (mode 0600, one line) or `PODNET_TURN_PASSWORD`,
  never in `argv`, a spec, a log line or `--json` (TURN-5). The realm is `PODNET_TURN_REALM`.
* The TURN server is a third-party dependency ([egress.md](egress.md), TURN servers).

```sh
PODNET_TURN_USER=me PODNET_TURN_PASSWORD_FILE=./turn-password \
  podnet link p2p --peer 203.0.113.9:22 --relay turn://turn.example:3478 --check
```

## The WebSocket carrier

Build with `--features ws` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::ws`, with the accept loop of
`pod_ws::serve`); `podnet::link_ws` is the glue. It has the same calls as `podnet::link_tcp`.

* A WebSocket (RFC 6455) runs over TLS 1.3 with the ALPN `http/1.1`. The bytes of the link go in binary messages. Each end pins the key
  of the other end in the TLS handshake, as the `tcp` carrier does. The hello does not run on this carrier.
* A listener binds `IP:PORT` and takes any path of the request. It takes a client only when its key is in the allow list (`--allow`,
  default deny). The listener sends the 101 after it checked the key, so a refused key is an error of the dial. The accept loop
  limits the time of each stage and the count of the connections that wait.
* A dialer gives `KEY@wss://HOST[:PORT]/PATH`. The request goes to `PATH` with the `Host` of the URL, so a front that routes by path
  or by name and does not end the TLS can carry it. The dial goes through the way out of the process (`--proxy`). The key that the
  listener proves must also be in the allow list of the dialer (`--peer` or `--allow`). `--egress` is for the `tcp` carrier only.
* A key that is not pinned exits 77 at the dialer. The accept loop of the listener cuts a connection that fails a stage and goes on, so the listener gets no error for it and keeps its door open. A host that denies the socket exits 69.
* The subprotocol is `podnet/1` (GitHub #467). The dial offers it; a listener refuses a dial without it (426) and names it in the 101.
  A text message ends the link (Close 1003). Each end sends a Ping each 20 s and ends the link when no frame comes within 10 s of it.

```sh
podnet link listen 0.0.0.0:7000 --carrier ws --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@wss://host.example:7000/link --carrier ws --allow servers.txt
```

## The HTTP/2 carrier

Build with `--features h2` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::h2`); `podnet::link_h2` is the
glue. It has the same calls as `podnet::link_tcp`.

* The dialer opens one POST of HTTP/2 over TLS 1.3 with the ALPN `h2`. The request body carries the bytes of the dialer and the
  response body carries the bytes of the listener. Both stay open for the life of the link. END_STREAM is the half close.
* Each end pins the key of the other end in the TLS handshake. The listener sends its SETTINGS after it checked the key of the dialer,
  so a refused key is an error of the dial. The hello does not run on this carrier.
* A listener binds `IP:PORT` and takes a client only when its key is in the allow list (`--allow`, default deny). At most 64
  handshakes run at once, each for at most 10 s.
* A dialer gives `KEY@https://HOST[:PORT]/PATH`. The dial goes through the way out of the process (`--proxy`). The key that the
  listener proves must also be in the allow list of the dialer. `--egress` is for the `tcp` carrier only.
* A key that is not pinned exits 77. A host that denies the socket exits 69.

```sh
podnet link listen 0.0.0.0:7000 --carrier h2 --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@https://host.example:7000/link --carrier h2 --allow servers.txt
```

## The QUIC carrier

Build with `--features quic` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::quic`, over `pod-quic`);
`podnet::link_quic` is the glue.

* One bidirectional stream of a QUIC connection carries the link. TLS 1.3 with the ALPN `podlink/1` (as the `tcp` carrier), no
  resumption, no 0-RTT. Each end pins the key of the other end in the TLS handshake. The hello does not run on this carrier.
* A listener binds `IP:PORT` on UDP and takes a client only when its key is in the allow list (`--allow`, default deny). After its
  handshake the listener opens the stream, so a refused key is an error of the dial. At most 64 handshakes run at once, each for at
  most 10 s.
* A dialer gives `KEY@HOST:PORT`. The dial sends from a UDP socket of the system: the way out of the process (`--proxy`) carries
  no datagrams, and `--egress` is for the `tcp` carrier only. The key that the listener proves must also be in the allow list of the
  dialer (`--peer` or `--allow`).
* A name of the address resolves through the resolver chain of podnet: the pins of `--resolve HOST=IP` apply. A name that does not
  resolve exits 68 with the step of the `dns` hop, as on `tcp`.
* The dial sends from a UDP socket that is connected to the listener. A port with no socket (ICMP port unreachable) ends the dial
  at once with exit 69: the line names the address and `no listener answers at the port`. An address with no route ends it with
  exit 69 and `no route reaches the address`. A host that sends no ICMP gives the time limit of the handshake (exit 124).
* The connection ends after 30 s of silence; each end sends a keepalive each 10 s.
* A key that is not pinned exits 77. A host that denies UDP sockets exits 69, and `podnet link carriers` gives the reason.

```sh
podnet link listen 0.0.0.0:7000 --carrier quic --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@host.example:7000 --carrier quic --allow servers.txt
```

## The UDP carrier

Build with `--features udp` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::udp`, KCP of the crate
`kcp`); `podnet::link_udp` is the glue.

* KCP runs in stream mode over UDP: datagrams of 1200 bytes at most, segments of 1 KiB (no IP fragmentation), a window of 256
  segments, the congestion window of KCP. TLS 1.3 with the ALPN `podlink/1` runs above KCP, and each end pins the key of the other
  end in the handshake. TLS seals each byte, so a datagram of a stranger can end a link but not change it.
* A listener binds `IP:PORT` on UDP and takes a client only when its key is in the allow list (`--allow`, default deny). A dialer
  gives `KEY@HOST:PORT` and sends from a UDP socket of the system: the way out of the process (`--proxy`) carries no datagrams, and
  `--egress` is for the `tcp` carrier only.
* A name of the address, a port with no listener and an address with no route give the exit codes and the lines of the `quic`
  carrier: 68 with the step of the `dns` hop, 69 at once.
* The session ends after 20 s of silence of the peer.
* The query key `kcp-nodelay=1` turns on the nodelay of KCP (an RTO of 30 ms at least, no congestion window) with a window of 1024
  segments. It is not the default: it is unfair to the other flows of a path. It recovers faster from a high loss. Give it at
  both ends. The query key `mtu=N` sets the largest datagram (64 to 1200 bytes).
* A key that is not pinned exits 77. A host that denies UDP sockets exits 69: the carrier sends no datagram, and `podnet link
  carriers` gives the reason.

```sh
podnet link listen '0.0.0.0:7000?kcp-nodelay=1' --carrier udp --allow allowed.txt --to 127.0.0.1:22
podnet link dial 'SERVER-FINGERPRINT@host.example:7000?kcp-nodelay=1' --carrier udp --allow servers.txt
```

## The poll carriers

Build with `--features poll` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::poll`); `podnet::link_poll`
is the glue. The link goes in requests of HTTP/1.1 over TLS 1.3 with the ALPN `http/1.1`, and each end pins the key of the other end in
the TLS handshake of each connection. No request lives as long as the link, so a proxy that ends idle connections, or a front of
HTTP/1.1 that does not end the TLS, can carry it.

| Carrier | Bytes down | Overhead | Entry |
| --- | --- | --- | --- |
| `poll` | A POST `PATH/down?since=N` that the listener holds up to the hold (default 25 s; the query key `poll=1..60`). | medium | T-271 |
| `sse` | One answer of `GET PATH/push?since=N` as server-sent events: base64, 8 KiB for each event, a `: ping` comment each 15 s. | high | T-272 |
| `chunked` | One chunked answer of `GET PATH/push?since=N`: the raw bytes. | medium | T-272 |
| `httppoll` | A `GET PATH/out?since=N` at once (204 when the listener has nothing), again after a backoff of 100 ms to 5 s. 64 KiB for each request. | highest | T-280 |

* The dialer opens a session with `POST PATH/open?s=ID` (201). The answer comes after the listener checked the key of the dialer, so
  a refused key is an error of the dial. The bytes up go in `POST PATH/up?s=ID&seq=N&ack=M` (202 and `Pod-Ack`), one in flight, at
  most 256 KiB (64 KiB for `httppoll`). The offsets make a request again after a lost answer give no byte twice.
* A listener binds `IP:PORT` and serves each form, so one listener takes a dialer of each carrier name. It takes a client only when
  its key is in the allow list (`--allow`, default deny). It holds at most 256 sessions and 64 MiB down for its sessions; past that it
  answers 429. The third 429 in a row ends a dial. A session with no request for 60 s ends.
* A listener that refuses a push answers 406, and a dialer of `sse` or `chunked` takes the long poll.
* A dialer gives `KEY@https://HOST[:PORT]/PATH`; PATH has no query. The dial goes through the way out of the process (`--proxy`).
  A lane that loses its connection connects again with a backoff of 100 ms to 5 s; a lane that fails for 60 s ends the link.
* `podnet link carriers --json` gives the overhead class of each carrier (`overhead`: `low`, `medium`, `high` or `highest`).
* A key that is not pinned exits 77. A host that denies the socket exits 69.

```sh
podnet link listen 0.0.0.0:7000 --carrier poll --allow allowed.txt --to 127.0.0.1:22
podnet link dial 'SERVER-FINGERPRINT@https://host.example:7000/link?poll=50' --carrier poll --allow servers.txt
podnet link dial SERVER-FINGERPRINT@https://host.example:7000/link --carrier sse --allow servers.txt
```

## The DNS carrier

Build with `--features dns` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::dns`, with the TXT codec of
`pod-dns`); `podnet::link_dns` is the glue. It is a carrier of the last resort for a host whose only way out is DNS.

* The dialer sends each datagram up in base32 labels of a query name under the zone (253 bytes at most, labels of 63 bytes), and reads
  the datagrams down from the TXT records of the answer (1232 bytes with EDNS0). It starts at most 20 queries a second, 8 in flight,
  and polls with a backoff of 5 ms to 2 s when it has nothing to send, so the listener can send its bytes down.
* The queries lose, reorder and repeat datagrams, so the selective-repeat ARQ of `pod-link` runs over them, and TLS 1.3 with the ALPN
  `podlink/1` over the ARQ. Each end pins the key of the other end in the TLS handshake; a query of a stranger can end a link but not
  change it.
* A listener is the authoritative server of the zone `--dns-zone ZONE` on UDP `IP:PORT` (a listener with no zone exits 64). Delegate
  the zone to it (an `NS` record) so that a resolver sends it the queries. It takes a client only when its key is in the allow list.
* A dialer gives `KEY@ZONE` and sends its queries to `--dns-server IP:PORT` (a resolver or the listener itself), else to the first
  `nameserver` of `/etc/resolv.conf` with an address at port 53 (the zone of `fe80::1%eth0` gives the interface). With neither,
  the dial exits 64. A handshake with no answer in 20 s exits 124;
  the line names the zone and the server that got the queries (`--dns-server` or the nameserver), and the step.
* `--dns-server` and `--dns-zone` with another carrier exit 64. The overhead class is `highest`.
* A key that is not pinned exits 77. A host that denies UDP sockets exits 69.

```sh
podnet link listen 0.0.0.0:53 --carrier dns --dns-zone t.example.com --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@t.example.com --carrier dns --allow servers.txt
```

## The ICMP carrier

Build with `--features icmp` (it holds `tcp`). `pod-link` of PodUtils/podcrates does the work (`pod_link::icmp`);
`podnet::link_icmp` is the glue. It is a carrier for a host whose only way out is ICMP echo.

* Each datagram rides in the data of one ICMP echo message: the dialer sends echo requests, the listener sends echo replies. The
  payload is 1400 bytes. A session id in the data tells one link from another on one socket, and a mark tells the bytes of the
  dialer from the bytes of the listener. A message of another session, and the reply of the kernel to a request, are dropped.
* The echoes lose, reorder and repeat datagrams, so the selective-repeat ARQ of `pod-link` runs over them, and TLS 1.3 with the
  ALPN `podlink/1` over the ARQ. Each end pins the key of the other end in the TLS handshake; an echo of a stranger can end a link
  but not change it. The overhead class is `high`.
* The socket is a raw ICMPv4 socket (`SOCK_RAW`). It needs `CAP_NET_RAW` or uid 0; the binary is not setuid. A datagram ICMP
  socket (`ping_group_range`) cannot send an echo reply, so the carrier does not use one. IPv4 only.
* Give `--allow-raw icmp` at each end. Without it the command exits 64 before a socket opens.
* The checks come in this order: the build feature (exit 69), `--allow-raw icmp` (exit 64), the address (exit 64), the raw socket
  (exit 69, with the reason `a raw ICMP socket needs CAP_NET_RAW or uid 0`), the key (exit 77).
* A listener takes an IPv4 address with no port (`0.0.0.0`, `127.0.0.1`); a port exits 64. Each listener on one address takes
  each echo request to that address: run one listener for each address. A dialer gives `KEY@HOST`.
* The kernel of the listener host answers each echo request too. Set `net.ipv4.icmp_echo_ignore_all=1` there to stop the second
  reply; the dialer drops it in each case.
* `podnet doctor` (the `carriers` rows) and `podnet link carriers` say whether a raw ICMP socket opens on this host.

```sh
podnet link listen 0.0.0.0 --carrier icmp --allow-raw icmp --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@203.0.113.7 --carrier icmp --allow-raw icmp --allow servers.txt
```

To test the carrier on one host, run these lines as root in an empty directory. Each end has its own state directory
(its key), and each allow list holds the key of the other end. The dial with `--check` opens the link and closes it.

```sh
PODNET_STATE_DIR=./a podnet link status --create | awk '/^identity/ { print $2 }' > a.key
PODNET_STATE_DIR=./b podnet link status --create | awk '/^identity/ { print $2 }' > b.key
PODNET_STATE_DIR=./a podnet link listen 127.0.0.1 --carrier icmp --allow-raw icmp --allow b.key --to 127.0.0.1:22 &
sleep 2
key=$(cat a.key)
PODNET_STATE_DIR=./b podnet link dial "$key@127.0.0.1" --carrier icmp --allow-raw icmp --allow a.key --check
kill "$!"
```

## The S3 carrier

Build with `--features s3` (it holds `tcp` and `poll`). `pod-link` of PodUtils/podcrates does the work (`pod_link::s3`);
`podnet::link_s3` is the glue. It is a carrier for a host whose only way out is an object store of the S3 API.

* Each end writes its bytes as objects of one bucket that both ends reach, and reads the objects of the other end. Under the
  prefix of a link: `open/SESSION` (an empty object: the dialer opens a session), `up/SESSION/SEQ` (the bytes of the dialer) and
  `down/SESSION/SEQ` (the bytes of the listener). An empty object ends the bytes of its direction.
* TLS 1.3 with the ALPN `podlink/1` runs over the objects. Each end pins the key of the other end in the TLS handshake, and TLS
  seals each byte: a reader of the bucket learns nothing, and a writer of the bucket can end a link but not change it.
* Each `PUT` has `If-None-Match: *`, and each `GET` has `If-Match` with the ETag of the listing. An object holds 256 KiB at most,
  8 requests are in flight on each side, and a reader with no new object polls again after 100 ms, doubled up to 5 s. A page of a
  listing has 1000 keys. The objects of one end of a session hold 1 GiB at most (a warning at 80 %). The overhead class is
  `highest`.
* A listener takes the sessions that open after its bind. It takes a client only when its key is in the allow list.
* `--s3-endpoint http[s]://HOST[:PORT][/PATH]` gives the endpoint of the S3 API. There is no default: podnet knows no host of a
  provider. With no endpoint, the command exits 64. An endpoint of `https` uses the roots of podnet (`--ca-file`,
  `SSL_CERT_FILE`, `podnet-ca.pem` beside the binary, the system bundle). The requests go through the way out of the process
  (`HTTPS_PROXY`, `--egress`). The bucket is in the path of each request (path style).
* `--s3-region REGION` gives the region of the signature (SigV4). Default `us-east-1`.
* The key of the bucket never comes from `argv`. `--s3-credentials FILE` names a profile file (an INI file with
  `aws_access_key_id`, `aws_secret_access_key` and `aws_session_token`; the section `AWS_PROFILE`, else `default`), and podnet
  reads that file only. Without the flag: `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY` (and `AWS_SESSION_TOKEN`), else the
  profile file of `AWS_SHARED_CREDENTIALS_FILE`, else `$HOME/.aws/credentials`. No key exits 77, and the message shows no value.
* `--s3-prune` removes each object after its read, and the open object of each session that a listener takes. It is off by
  default, because the bucket can be shared.
* The flags `--s3-*` with another carrier exit 64.
* A key that the bucket refuses (403) exits 77. A bucket that does not exist (404) exits 69. A key of a peer that is not pinned
  exits 77.
* The carrier is proven against a stand-in of the S3 API on the loopback only (`tests/link_s3.rs`), not against a provider.

```sh
export AWS_ACCESS_KEY_ID=... AWS_SECRET_ACCESS_KEY=...
podnet link listen links/office --carrier s3 --s3-endpoint https://s3.example.net --allow allowed.txt --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@links/office --carrier s3 --s3-endpoint https://s3.example.net --allow servers.txt
```

## A split session

`--up-carrier NAME --down-carrier NAME` join one session over two carriers (T-302). `pod-link` of PodUtils/podcrates does the
work (`pod_link::split`); `podnet::link_split` is the glue. The bytes of the dialer go up on the up carrier, the bytes of the
listener come down on the down carrier, and the link above sees one byte stream: for example a fast down carrier and a slow up
carrier, or a carrier that only one way of a firewall lets through.

* The address is `UP|DOWN`: the address of each half in the form of its carrier (a path of `unix`, `KEY@HOST:PORT` of `tcp`,
  `KEY@ZONE` of `dns`). An address with no `|` exits 64. Each half takes the flags of its carrier (`--dns-zone`, `--s3-endpoint`
  and the others); a half of `dns` with no `--dns-server` sends its queries to the first `nameserver` of `/etc/resolv.conf`.
* `--up-carrier` needs `--down-carrier`, and the reverse (exit 64). They take the place of `--carrier`. An unknown half exits 64; a
  half whose feature is off exits 69.
* The dialer dials both halves and the listener joins them into one session. The hello of the link ("The hello") proves the key
  of each end on the session, whatever the halves are: a half that pins keys pins them too.
* The credits and the acknowledgements of the bytes of one direction ride on the other half. Flow control counts each direction
  apart, and the slower half sets the throughput of its direction.
* Each direction sends a beat after 10 s of silence. A half that is silent for 30 s, fails, or ends before the bytes of its peer
  ended, ends the session at each end with `up-carrier lost` or `down-carrier lost`. `link dial` then exits 69 with that text;
  `link listen` prints `peer gone FINGERPRINT: up-carrier lost: ...` and takes the next peer; `link connect` prints the loss and
  exits 69 when no link is left.
* No half takes over the bytes or the control of the other half: there is no fallback and no silent promotion (the ruling of
  2026-11-14, [decisions.md](decisions.md), "The split session: a lost half ends the session"). A session that must outlive the
  loss of a carrier runs over the resumable layer: see "A resumable link".
* A chain of `--egress` elements is for the `tcp` carrier only: a split session with `--egress` exits 64.
* The direction split of the router (`splits:` of a group, [router.md](router.md)) puts the two directions of a UDP flow on two
  uplinks. With `tcp=FINGERPRINT@UP|DOWN` it also dials a split session to a far host that runs `link listen 'UP|DOWN'
  --service socks5`: each half goes through the way of one member of the group (the carriers `tcp`, `ws`, `h2`, `quic`, `udp`,
  `dns` and the poll carriers take a way; `podnet::link_split::half`), and each TCP flow of the group is one stream of the
  session (T-611).

```sh
podnet link listen '/run/up.sock|/run/down.sock' --up-carrier unix --down-carrier unix --allow allowed.txt --to 127.0.0.1:22
podnet link dial 'SERVER-FINGERPRINT@t.example.com|SERVER-FINGERPRINT@203.0.113.7:443' --up-carrier dns --down-carrier tcp \
    --dns-server 10.0.0.2:53 --allow servers.txt
```

## A resumable link

`--resume[=WINDOW]` of `link listen`, `link dial` and `link connect` runs the link over the resumable session of `pod-session`
(T-685, GitHub #498). The far end keeps a session whose carrier is lost for the window. The dialer dials a new carrier in that
time, proves the secret of the session, and each side sends again from the offset of the other. The streams of the link go on with
no byte lost and no new session.

* WINDOW is `N`, `Ns`, `Nm` or `Nh` (seconds, minutes, hours). `--resume` with no value is `10m`. Use `--resume=WINDOW`, with the
  `=`. The range is 10 minutes to 72 hours (the ceiling of `pod-session`). A window out of the range, or another form, exits 64
  with one line. The line names the window with no rounding: `the window of 599 s is out of the range 10 min to 72 h`.
* Give `--resume` at both ends. The listener names its window in the first record, and the dialer waits as long as the listener
  keeps the session. With `--resume` at one end only, the link does not start, and the dialer exits 69 with one line (T-701):
  * A dialer with `--resume` and a listener without it: `the listener has no --resume: it did not open a resumable session; give
    --resume at both ends`.
  * A listener with `--resume` and a dialer without it: `the listener did not start pod-link (it sent 0xHEX): it runs
    --resume, or it is no podnet link; give --resume at both ends, or check the address` (T-760). HEX is the first bytes
    that came, 16 at most. The listener logs `a carrier could not join a session`.
* The hello ("The hello") runs once, above the session. A carrier that pins keys also pins them at each dial.
* The state that a resume needs is bounded: the replay buffer of each side (`replay::MAX_CAPACITY` of `pod-session`) and the
  unacknowledged bytes, not the whole stream.
* When the window ends with no new carrier, or the far end forgot the session, `link dial` ends with `the resume window of N s
  ended` (`ResumeExpired`): exit 74 when a byte of stdin or stdout moved, else 69. The listener forgets a session each 30 s after its window ended.
* No relay with a cap is between the two ends, so the session does not move to a new carrier while its carrier lives.
* `reconnect` and `rotate` of `link connect` make a new session, as without `--resume`.
* `--resume` and `--up-carrier` exit 64: a split session does not run over the resumable layer.

A list of carriers in `--carrier` gives the session more than one road (T-686). The first carrier of the list opens the session.
A list holds names only: a value with `:` (`serial:PATH,BAUD`, `hf:PATH,BPS`) is one carrier with its address, and its comma is
not a list.
After a loss, the session resumes on the cheapest carrier that answers: the cost class of `link carriers` (`low` to `highest`),
then the order of the list for an equal class. This is not the connection migration of QUIC: each carrier is its own connection,
of any kind.

* `--address CARRIER=ADDRESS` gives the address of each carrier that is not the first, in the form of that carrier. A carrier of
  the list with no `--address`, an `--address` of a carrier that is not in the list, a name twice in the list, or a list without
  `--resume` exits 64. The query of the address (`?key=value`) sets the flags of each carrier of the list.
* The listener opens one door for each carrier of the list, and a resume on any door joins its session. The ready document has
  `resume_s` and `carriers` (each `carrier` and `address`). The ready event and the detached document put the address of each
  door in `listens`, in the order of the list; `listen` is the first (T-720). `podnet ps` shows the first door in its column and
  each other door on a row `listen ADDRESS`.
* The lost carrier rests for the backoff of `pod_core::backoff` (1 s, then 2 s, 4 s and on to 30 s, each with a random factor),
  and so does a carrier whose dial failed. A dial has 20 s. When no carrier answers, the session tries again after its backoff,
  until the window ends.
* A resume on another carrier is a handover. The dialer prints one line `podnet: link: handover from tcp to ws after LOSS: N bytes
  sent again`; the listener prints `podnet: link: handover from tcp to ws after the loss of the carrier: the dialer resumed the
  session`. A resume on the same carrier prints `link: resumed on tcp after LOSS: N bytes sent again`.
* LOSS is in the words of podnet: a TCP close with no TLS close_notify is `the far end closed the connection with no TLS close`.
  The text of the TLS library goes to the debug log (`RUST_LOG=debug`).
* The row of each link of `status` (the control socket, `link status`) has `session`: `window_s`, `carrier` (the carrier that
  carries the session now), `resumes`, `handovers`, `last_loss` and `last_handover`. It is `null` without `--resume`. The text of
  `link status` adds `session on CARRIER (window N s) resumes N handovers N`.
* The session stays on its new carrier until that carrier is lost.

```sh
podnet link listen 203.0.113.7:443 --carrier tcp,ws --address ws=203.0.113.7:8443 --resume=12h --allow allowed.txt \
    --to 127.0.0.1:22
podnet link dial SERVER-FINGERPRINT@203.0.113.7:443 --carrier tcp,ws --address ws=SERVER-FINGERPRINT@wss://203.0.113.7:8443/link \
    --resume=12h --allow servers.txt
```

Proof: `tests/link_resume.rs` (a window of 10 minutes, 1 hour and 12 hours: a gap of the window less 5 s carries 1 MiB with an
equal digest, a gap of the window and 1 s ends with `ResumeExpired`; a carrier cut in the middle of 1 MiB hands the session over to
the next cheapest carrier, with one session at the far end and the handover in the status and the log) and `tests/cli/link.rs`.

## The ARQ under a link

`pod_link::arq` of PodUtils/podcrates is the selective-repeat ARQ: it makes one ordered byte stream of datagrams that a carrier can
lose, reorder or repeat. The carriers `dns` and `icmp` run it inside `pod-link`, under their TLS. The `udp` carrier runs KCP, its
own ARQ, and not this one. `podnet::link_arq` is the glue for a carrier of datagrams that has no ARQ (a
`pod_link::datagram::Datagrams` of a program that embeds podnet). It has no command. (T-277)

* A write of the link is one record. The ARQ cuts a record into fragments of 1 KiB at most. Each fragment has a 32-bit sequence, a
  16-bit index and the count of the record. Each datagram fits the unit of the carrier.
* An `ACK` has a bitmap of 256 frames. At most 256 frames are in flight. The ARQ sends each lost fragment again by itself. The RTO
  is 200 ms to 8 s. A frame gets 8 retries.
* The ARQ is below the link and knows no stream. A stream that ends or that its peer resets closes alone; the link and its other
  streams go on. When a frame of the link gets no acknowledgement after its 8 retries, the carrier is gone: the ARQ ends with
  `arq-timeout`, and the link ends with it (exit 124). The keepalive of the link (30 s) can end the link first.
* The sequence does not wrap to 0 with no rekey. The ARQ asks for a rekey before the wrap, and new frames wait at the wrap until
  the rekey is done. `Rekey::Above` lets the sequence wrap: the TLS of a carrier and the record layer of a sealed stream seal each
  byte with their own nonces, and the sequence of the ARQ is not one of them. `Rekey::With(hook)` runs the hook first; a hook that
  fails keeps the frames at the wrap, and the link ends.
* `podnet::link_arq::arq_fault` gives an error of the ARQ its exit code: a setting out of its limits 64, `arq-timeout` 124, a
  broken protocol 65, a failed carrier 69.

## A chain before the carrier

`podnet link dial` and `podnet link connect` take each `--egress SPEC` as one element of a chain before the `tcp` carrier. Only the
`tcp` carrier opens a network connection: a chain with another carrier exits 64. A `--egress` beside `--proxy`, `--no-proxy`,
`--transport` or `--relay` exits 64.

* The elements apply in order. The first element is the first hop from this host. The last element reaches the carrier address.
  There is no `direct` at the end: give `direct` as the first element if you want it.
* An element is `direct` (first only), a proxy (`socks5://`, `socks5h://`, `http://`; a proxy on a unix socket is first only), or
  `peer:FINGERPRINT/SERVICE` (first only). A `peer:` stream is the connection to the next element or to the carrier address, so
  the service of the peer must lead there ([egress.md](egress.md)). Each other network of the registry exits 64.
* The chain is a `Chain` of `podnet::network`: each element comes up over the way of the element below it.
* At most 8 elements (else exit 64) and 10 s for each element, to come up and to dial. A duplicate element, two elements at one place
  (`socks5://H:1` and `socks5h://H:1`), or an element at the place of the carrier address (a cycle) exits 78.
* A chain that cannot be built (a name that does not resolve, a unix socket that is not there, no running link for a `peer:` element)
  exits 69 and names the element with its number. It exits before the carrier opens. The line shows no password.
* `--check` resolves each element and dials it once, then connects and checks the peer, prints the result and ends. The dial of
  element `n` goes through elements 1 to `n` to the place of element `n + 1` (the last one: to the carrier address) and ends at once.
  Each line is `podnet: element N of M  SPEC  resolved ADDRESS  dialed in T ms`; with `--json` the document has `elements`. A
  failed element exits 69 and is named. `link connect --check` holds no link, starts no control socket, takes no name and leaves
  no listener.

```sh
podnet link dial KEY@host.example:7000 --carrier tcp --allow servers.txt \
  --egress socks5://127.0.0.1:1080 --egress socks5://hop2.example:1080 --check
```

## Identity and allow list

* The key of an install is one Ed25519 key in `<state directory>/link-identity.key`, made with the mode 0600 on first use. A
  key file with a wider mode exits 71. A missing key, where a command needs an existing one, exits 66. The seed is never
  printed, never logged and never in JSON.
* The fingerprint is base32 in five groups with a checksum. `podnet link status` prints it. The OpenSSH form (`SHA256:...`) and
  a key in hex are also accepted in a file.
* An allow list is a text file: one peer on each line. A word after the peer is a comment, and a line that starts with `#` is a
  comment. The list holds 4096 entries at most (else exit 78). It is default deny: a list with no entry admits no peer. The file
  must belong to this user and must not be writable by others (else exit 71). A missing file exits 66.
* A peer line can have a grant (per-hop access control, T-290): `KEY services=raw,echo forward=yes`. `services=` is a list
  of 1 to 64 service names, or `*` for every service. `forward=yes` lets the peer have this node relay a stream to another
  node (the service `fwd`); `forward=no` does not. A peer that is not in the list gets no grant at all. The first line that
  admits a key is its grant.
  * A bare key, with no option (it can have comment words), keeps the old behaviour: every service, and forwarding. No file
    breaks.
  * A key with an option is restricted: what is not named is denied. `services=raw` alone allows `raw` and no forwarding.
    `forward=yes` alone allows forwarding and no service of this node. `services=*` with no `forward` allows every service and
    no forwarding. A word after the key that does not start with `services=` or `forward=` is still a comment, and a word that
    starts with `#` ends the options.
  * A bad service name, an empty list, more than 64 services for one peer, or a `forward=` value that is not `yes` or `no`
    exits 78.
* One decision is made for each `OPEN`, at the listener (and at the dialer for a stream that its listener opens): the grant of
  the peer that opened the stream on this link. A forwarded stream is a service request at each hop, so each hop decides on
  its own neighbour: the relay checks `forward`, and the last node checks the service for the node that sent the stream. A
  stream that is refused gets the answer byte 6 (`FORBIDDEN`), the opener exits 77 (a `--node` stream exits 69 and names the
  grant), the refusal is counted in `refused_service` or `refused_forward` of the row of the link in `link status`, and the
  link stays up. The streams of `--announce` are not a service: an admitted peer always sends them.

## The hello

The first stream of a link carries the hello. It runs before the link offers any service.

1. The dialer sends the tag, its public key and a nonce.
2. The listener sends its public key, a nonce and its signature over the transcript. The dialer checks the signature and checks
   the key against its list. A key that the list does not hold exits 77 at the dialer.
3. The dialer sends its signature over the transcript.
4. The listener checks the signature and its list, and sends one byte: admitted or refused. A peer that the list does not hold
   exits 77 at the dialer too.

The transcript holds both keys, both nonces and the role of the signer. A dialer that names a key but cannot sign with it is
refused. The hello ends in 10 s (else exit 124). The listener names each peer that it refuses on stderr (and in the log of an
instance).

The hello proves the keys of the two ends. It makes no key for the link and does not protect the streams after it. It is for
the unix and memory carriers, whose channel the kernel keeps on this host. A carrier that crosses a network does not rely on
it: the `tcp` carrier pins the key of the peer in its TLS handshake (T-268), and the other network carriers take the end-to-end
handshake of `pod-e2e` (T-298, see "Sealed streams").

## The route announcement

`podnet::mesh_announce` is the signed route announcement of the mesh (T-285). `--announce` on `link listen` and `link dial`
sends it over a link (`podnet::link_announce`, see "Announcements on a link" below).

* The functions do no I/O. The caller gives the time in milliseconds.
* The signed body has a fixed field order, all integers big-endian: version (2), origin key (32), `seq` (8), time of issue
  (8), expiry (8), neighbour count (2) and each neighbour (key 32, cost 4), service count (2) and each service (length 1,
  UTF-8 name). Then the signature (64). Then the path: a length n (1 to 16), and one hop for each node of the path, the
  origin first: its key (32), the cost of its link to the node before it (4; 0 for the origin), the key of the next node (32:
  the node that it sent the announcement to) and the signature of its hop (64).
* The encoding is canonical. The neighbours are in strictly ascending key order. The services are in strictly ascending byte
  order. The decoder refuses any other order and any byte after the end.
* The origin signs the label `podnet-mesh-announce-v2\0` and the body with its identity key, then the hop of the origin
  for one neighbour (`encode(identity, body, to)`). A forwarder adds its hop (`append_hop(wire, identity, cost, to)`): it
  signs the label `podnet-mesh-hop-v2\0`, the signature before it (the signature of the body for the hop of the origin), its
  key, the cost of its link to the node that sent it the announcement and the key of `to`. Each neighbour gets its own copy.
  The signatures form a chain. A hop cannot be dropped from the middle, a key cannot be changed and a cost cannot be lowered:
  the next signature covers the one before it, and `verify` checks the whole chain (`BadHopSignature`). Each hop names the
  next node of the path, and the last hop names the receiver (`BadNextHop`, `NotForMe`). Thus a node cannot cut the hops
  before its own and claim to be next to the origin: the hop of the origin names the first neighbour (T-346). The session
  with the sender authenticates the last node of the path.
* Bounds: 64 neighbours, 16 services, a service name of 1 to 64 bytes, 16 nodes in the path, 8 KiB for the body. An interval
  is 10 s, the life is at most 3 intervals (30 s), the clock skew is 120 s in each direction.
* `verify` drops an announcement for the first failed rule: shape and bounds (a version other than 2 is `BadVersion`),
  path (not from the origin, a node two times, this node), a hop that names another next node or a cost of the origin
  (`BadNextHop`), a last hop that names another node than this node (`NotForMe`), a time of issue more than 120 s ahead or
  behind, a bad lifetime, an expired announcement, a bad signature, a bad hop signature.
* `Receiver::accept` is `verify` and the seen-`seq` rule. It keeps the newest `seq` of each origin for 4096 origins. An entry
  is removed when its time of issue is more than 120 s old (a replay then fails the skew rule). At the limit, the entry with
  the oldest time of issue is removed.
* Only an announcement with the path `[origin]` is a neighbour claim (`Verified::neighbour_claims`). A multi-hop announcement
  tells reachability. `Verified::route` gives the announcement for `mesh_table`, with the sum of the signed hop costs
  (`Verified::path_cost`) as the cost from the sender to the origin.

## Announcements on a link

`link listen --announce`, `link dial --announce` (T-285) and `link connect --announce` (T-287) turn the route announcements on
for each link of the command. The
peer must run the flag too: a peer without it answers "no such service" to the stream, and the other end logs it and sends
nothing.

* Each end opens one stream of the service `announce` to the other end and sends its announcement on it at once, then each 10 s
  with a jitter of 10% either way. The announcement lists the peers of the links that are up (direct neighbours, each with the
  cost of its link) and the services of this end (the listener: the names of `--service` and `--to`; `link connect`: the names
  of `--service`; `link dial`: none). `link connect --announce-weight COST` sets the cost of its link, as on the other commands.
* A frame is a big-endian `u16` length and the wire bytes of the announcement. A length above 10369 ends the announce stream.
  The link stays up.
* Each announce stream has a bucket of signature checks (T-347): 2048 each second, 8192 at most
  (`Mesh::set_check_rate`). A frame costs one check for the body and one for each hop (17 for a path of 16 nodes:
  about 0.9 ms of one core in a release build, measured on 2026-11-14). A frame over the bucket is dropped before a
  check and counted (`limited` and `dropped` of the verb `routes`); the log gets one line for each stream in each 10 s.
  The checks run outside the lock of the route table, so a flood on one stream does not stop the others.
* The receiver takes an announcement whose path ends at the peer of the link (T-287; a path `[origin]` is a direct
  announcement). Any other announcement is dropped (`not from the peer itself`): this stops a peer from sending the
  announcement of a node that it does not speak for. Then it runs the rules of the announcement (the chain of hop signatures
  included) and the seen-`seq` rule, and gives the announcement to the route table. A dropped announcement changes no route,
  keeps no `seq`, and the link stays up. The listener and the dialer log it. An announcement of another version of the wire
  gets one log line for each stream, which names the version; the next ones are dropped with no line.
* A new announcement is forwarded: the node adds its hop (its key, the cost of its link to the peer, the key of the
  neighbour, its signature over the signature before it) and sends it on the `announce` stream of each other neighbour that
  is not in the path. Each neighbour gets a hop that names it. It forwards only
  a path that stays within the hop limit (8 nodes; `Mesh::set_hop_limit`, 16 at most). The forward queue of a link holds 64
  frames: a full queue drops the frame, and the origin sends again. Only the newest `seq` of an origin is forwarded.
* Each link of an origin gets its own `seq`, so one round of the origin comes on two paths with two `seq` (T-335). An
  announcement whose `seq` is not the newest of its origin goes to the route table only: the table takes it when its next hop
  has no newer route of that origin. It is not forwarded, and it does not change the status view. So in a diamond (A to D
  through B and through C) A keeps the two next hops after one round. When the link to the first next hop ends, the next
  stream takes the other one at once, with no new round. A replay from the same next hop is dropped (`the seq is not new`).
  The cost of a route is the cost of the link to the sender plus the signed costs of the hops.
* The first `seq` of a run is the time in ms, so a restart does not use a `seq` again.
* The cost of a link is `--announce-weight COST` (1 or more), else the RTT of the link in ms (at least 1), else 10.
* The end of a link ends the direct route of its peer at once.
* The name `announce` cannot be a `--service` of a listener that runs `--announce` (exit 64).
* The control socket of a listener has the verb `routes`: `{"verb":"routes","token":...}` gives `node`, `neighbours`,
  `received`, `dropped`, `evictions` and `routes`, the best route of each origin (`origin`, `next_hop`, `cost`, `hops`, `seq`,
  `expires_ms`, `direct`). Without `--announce` the verb exits 69. The dialer has no control socket and shows no routes.
  The control socket of `link connect --announce` has the verb `routes` too. `routes` also shows `forwarded`, the count of
  forwarded frames,
  and `limited`, the count of the frames that the bucket of a stream dropped.

## The status view of a mesh

`podnet link mesh --control unix:PATH [--json | --metrics] [--token-file FILE] [--max-nodes N] [--max-edges N]` shows the local
view of a mesh (T-289, `link_announce/status.rs`). It asks the verb `mesh` of the control socket of a listener that runs
`--announce`. The view is local: the socket is a unix socket of mode 0600, and no network endpoint serves the view. A
listener without `--announce` exits 69. A wrong token exits 77. `--control` without `unix:` exits 64.

* The default output is one line for each node and each edge. `--json` prints the document. `--metrics` prints the counters
  as Prometheus text (`podnet_mesh_nodes`, `podnet_mesh_edges`, `podnet_mesh_neighbours`,
  `podnet_mesh_announcements_received_total`, `podnet_mesh_announcements_dropped_total`,
  `podnet_mesh_announcements_forwarded_total`, `podnet_mesh_route_evictions_total`, `podnet_mesh_truncated_nodes`,
  `podnet_mesh_truncated_edges`, `podnet_mesh_truncated_bytes_nodes`).
* A node has `fingerprint`, `name`, `self`, `seq`, `hops`, `cost`, `next_hop`, `state`, `services`, `age_ms` and `edges`.
  This node is first (`self` true, hops 0); the other nodes follow in the order of their fingerprints. `seq`, `hops` and
  `cost` are those of the best route. `state` is `up`, `held` (the announcement expired and the route is held) or `down`
  (the session of the next hop closed). `age_ms` is the time since the last accepted announcement of the node. `name` is a
  local name (`Mesh::set_name`), else `null`: the announcement carries no name.
* An edge has `peer`, `cost`, `last_probe_ms` and `state`. The edges of this node are its links (`up`; `last_probe_ms` is the
  time since the last announcement of the peer, `null` if none came). The edges of another node are the neighbours that it
  signed in its last announcement (`claimed`). A claim is no proof of adjacency.
* The limits are 4096 nodes, 64 edges for each node and a document of 256 KiB (262143 bytes). `max_nodes` and `max_edges` of the
  request, or `--max-nodes` and `--max-edges`, can only lower them. A cut keeps the first nodes and the first edges. `truncated`
  has the count of what was cut: `nodes`, `edges` (the edges of cut nodes too) and `bytes` (nodes cut to fit the size).
* `counters` has the totals before the cut: `nodes`, `edges`, `neighbours`, `announcements_received`,
  `announcements_dropped`, `announcements_forwarded`, `route_evictions` and the three `truncated_*` counts.

## Forwarding a stream

A stream for a node that is not a neighbour goes through the mesh (T-287, `podnet::link_forward`). `link dial --announce --node
FINGERPRINT [--hops N] --service NAME` opens the stream: the dialer waits up to 20 s for a route to the node (the fingerprint
as `routes` shows it), then sends the stream to the next hop of the best route. A stream to a direct neighbour is the plain
request. Exit 69 when no route comes, the node has no such service, or the path is longer than `--hops`.

* The opener sends `PNSVC1 fwd`, then the header line `PNFWD1 DEST HOPS SERVICE VISITED`: the key of the destination in hex, the
  links that the stream may still cross, the service, and the keys of the nodes passed (hex, with commas).
* A node that gets it: is the destination (it serves the service as if the request came direct), or has `HOPS` 0 (answer 3, hop
  limit), or is in `VISITED` (answer 5, no route: the loop rule), or tries the usable routes to `DEST`, best first, skipping a
  next hop that is in `VISITED`. For each route it opens a stream to the next hop with `HOPS - 1` and itself in `VISITED`, and
  waits for the answer: 30 s at the first node, and about 1 s less at each later one. A stream that cannot be opened, the
  answer 4, the answer 5 and the timeout make it try the next route. The answer 4 can have one more byte: 1 (a hop did not
  answer in time) or 2 (the link to a hop ended); with no such byte, the hop has no stream to give. A node of an older version
  reads the 4 only. Any other answer goes back to the previous hop. With the answer 0 it answers 0 and
  copies the bytes both ways. The credit windows of the links give back-pressure hop by hop.
* The answers of a service request: 0 open, 1 no such service, 2 the origin did not answer, 3 hop limit used up, 4 no stream to
  give (resource limit), 5 no route.
* 8 links by default, 16 at most (`--hops`). A route longer than the hop limit of a node is not used.
* The listener runs this when it has `--announce`. The name `fwd` cannot be a `--service` then (exit 64). A dialer with
  `--announce` relays a stream that its peer sends, but it has no service of its own.
* With `--seal` at both ends, the hops see sealed records only (see "Sealed streams").
* A neighbour cannot cut the hops before its own and claim a direct link to an origin (T-346): each hop names its next
  node. A hop of the path still sees and can drop the streams that cross it: use `--seal` through hops, so that a hop sees
  sealed records only.
* `link connect --announce` is a node that dials and serves: it announces its `--service` names, and a stream that its peer
  forwards for it reaches them. So three processes make a chain: B runs `link listen --announce`, C runs `link connect --announce`
  to B with a service, and A runs `link dial --announce --node C` to B. The names `announce` and `fwd` cannot be a `--service` of
  `link connect --announce` (exit 64).

```sh
podnet link listen 0.0.0.0:7000 --carrier tcp --allow nodes.txt --announce                                   # B
podnet link connect 'B-FINGERPRINT@b.example:7000' --carrier tcp --allow nodes.txt --announce --seal --service ssh=127.0.0.1:22   # C
podnet link dial 'B-FINGERPRINT@b.example:7000' --carrier tcp --peer B-FINGERPRINT --announce --seal --node C-FINGERPRINT --service ssh   # A
```

## Sealed streams

`--seal` of `link listen`, `link connect` and `link dial` seals each stream of a service end to end (T-298, T-299, T-300,
T-301; `podnet::link_record`, over `pod-e2e` of podcrates). Give it at both ends. A listener with `--seal` serves sealed
streams only. A dialer with `--seal` opens sealed streams only. With `--seal` at one end only, the dialer exits 69 with one
line that names `--seal`, before any byte goes to the target (the answer 7 of the service request, T-759, T-763).

* The handshake runs on the stream, after the answer OPEN of the service request. It is Noise XX with the Ed25519 key of each
  end. The end that serves the stream must hold the key of the opener in its allow list (else exit 77). The opener checks the
  key of the end that serves: the listener of the link, or the node of `--node` (else exit 77). A hop of a mesh that forwards
  the stream copies the bytes of the handshake and of the records. It holds no key.
* The two ends agree on a suite: `chacha20-poly1305` (default) or `aes-256-gcm`. A suite that the two ends do not share exits
  78. The keys come from the exporter of the handshake, not from the TLS exporter of a hop.
* A record has a header of 24 bytes (`version`, `type`, `flags`, `stream`, `counter`, `length`, `pad`, `reserved`), a body and
  a tag of 16 bytes. The header is the associated data. The type `1` carries bytes. The type `2` (FIN) ends one direction. A
  stream that ends with no FIN is a cut: the reader gets an error (`UnexpectedEof`), not an end.
* The counter of each direction starts at 0. The key changes after 2^31 records, 1 GiB or 1 hour. The new key is in use before
  the old key is dropped.
* The receiver keeps a replay window of 1024 counters. A record at or below the window, or a repeat inside it, is dropped and
  counted. A record that fails its check (a changed header, `pad` or body) ends the stream with an error.
* `pad=on` (query key) pads each body to 0, 128, 512, 1024 or 2048 bytes, and above that to the next multiple of 2048. The
  receiver removes the padding. `pad` is in the associated data.
* `profile=NAME` (query key) takes the place of the fixed bucket: the shaper of `pod-shape` chooses a bucket for each record
  from the distribution of the profile, and the layer seals the body with `Records::seal_with`. A profile states when it pads
  (each record, the first N records, or a payload below a threshold). The profiles are data files of `pod-shape`:
  `page-load`, `video-call`, `terminal` and `file-transfer`.
* The opening write is coalesced to the first-flight target of the profile: 16 KiB for a page load, 8 KiB for a video call,
  4 KiB for a terminal and 64 KiB for a file transfer. At a measured rate the target is two seconds of that rate when it is
  smaller. `firstflight=BYTES` sets the target. Only the first record is coalesced; each later write is one record (PACE-2).
* The layer measures the rate before it sizes the opening write (T-371, GitHub #493). It writes one record with no payload
  and a body of 8 KiB before the send task starts, and counts the time that the write waits on the transport. The peer opens
  that record and drops it, because its payload is empty; it is a padded keepalive. A fast link accepts the write at once,
  so the sample is 0 and the profile target stands. A link that queues the write for at least 5 ms over at least 64 bytes
  gives its rate (bytes over waiting time, not wall time), and the opening write is two seconds of it. `Options::measured_bps`
  from the query takes the place of the sample and skips the probe. `Sealed::measured_bps` reads the rate that the layer used.
* `profile` turns the pacer on. Each stream has a window of 100 ms of its rate: the records that fit the window go at once, and
  a full window waits. An idle channel sends an empty record at the keepalive interval of the profile, moved by its jitter
  (about 20 percent). The session owns the pacer, so a forwarded port gets it (PACE-3).
* The padded fraction is in `link status` (text and `--json`) and in the summary of a transfer: the padded bytes over the body
  bytes, with the number of records. `Options::shape` carries the counters of a stream that the caller holds.
* `podnet doctor --shape` prints one line for each road: its profile, its declared buckets and the state `declared`,
  `observed` or `diverged`. A divergence prints a warning line and does not fail the command (DECL-2).
* `compress=snappy` (query key) compresses the payload before the seal (flag bit `0x0002`). A payload under 256 bytes, and a
  payload that does not get smaller, go with no flag. The receiver refuses a compressed payload that says more than 8 MiB or
  more than 64 times its own size: the stream ends with `decompress-limit`. The receiver reads compressed records at all
  times. Each end sets `pad` and `compress` for its own direction.
* With a profile, a data record whose chosen body is longer than the payload plus its four-byte length takes flag bit
  `0x0004` (`link_record::ENTROPY`). Its body is the payload length as four big-endian bytes, the payload, and a padding tail
  from `pod_shape::Entropy` of the profile's band. The receiver keeps the payload and drops the tail. A record with unknown
  flag bits ends the stream. `podnet doctor --shape` and `Sealed::shape_counters` report the records and bytes of the tail,
  and its lowest and highest bits per byte.
* The RESUME record (library: `Sealed::resume`): the peer sends again the payloads that the sender of the RESUME did not get
  (it keeps up to 1 MiB of sent payloads). A RESUME is used once, within 10 minutes of the last record. A copy of a RESUME is
  refused and counted.
* One resume window: `link_record::SETTINGS` sets `resume_window` of `pod-e2e` to `session::RESUME_WINDOW` (10 minutes, the
  `resume_deadline` of `pod-session`). The default `Options` of the layer use it.
* How a sealed stream resumes after the loss of its carrier:
  * Over a link of a session (`podnet::session`): the session sends again the lost bytes from offsets. The sealed stream sees
    no loss and sends no RESUME record. The stream goes on with no lost or repeated byte.
  * Over a carrier with no session below it (library: `Options::carry_over` and `Sealed::rebind`): after a cut, the stream
    waits for a new carrier for the window. Each end gives its end of the new carrier to `rebind`. Each end sends its RESUME
    record first on the new carrier, and sends no new record until the RESUME of the peer comes. Then it sends again the
    records from the counter that the RESUME names.
* Three failed RESUME records, a RESUME after the window, or no new carrier in the window end the stream with
  `ResumeExpired`. `link dial` then exits 69 (`link_record::ended`).
* Not done: the local door of `link dial --listen` and the control socket do not seal. `link dial --listen` with `--seal`
  exits 64. The CLI runs no session below a link and does not call `rebind`: a lost carrier ends a sealed stream of the CLI.

## The route table

`podnet::mesh_table` is the path-vector route table of the mesh (T-286). `--announce` fills it from the announcements of the direct peers (verb `routes`). The forwarding (T-287) and the status view (T-289, `podnet link mesh`) use it.

* The table does no I/O. The caller gives the time in milliseconds to each call, and checks the signature of an announcement
  before `RouteTable::learn`.
* The table is keyed by the origin (a `PublicKey`). An origin keeps one route for each next hop, 8 at most.
* The cost of a route is the cost of the link to the sender plus the cost in the announcement. The path lists the origin first
  and the sender last. A direct neighbour sends the path `[origin]`.
* Selection (`best`, `ranked`): a fresh route before a held route, then the lowest cost, then the fewest hops, then the newest
  `seq`.
* A path that holds this node or a node two times is refused (`Loop`). A path of more than 16 nodes is refused. An expired
  announcement is refused. A `seq` that is not above the `seq` of the same next hop is refused (`StaleSeq`). Another next hop
  can give an older `seq` of the origin; the expiry of the announcement bounds the age of that route.
* A direct route ends at its expiry. A multi-hop route is held for one expiry interval (30 s) after its expiry, and it ends
  then. `session_closed` ends the direct route of that peer at once. The multi-hop routes through that peer are not used from
  then on, and they end after one expiry interval.
* The table holds 4096 origins. At 90% (3686) each new origin evicts the worst origin first: expired or held, then the highest
  cost, then the most hops, then the oldest `seq`. A direct route is not evicted: a table that holds direct routes only refuses
  the new origin (`Full`). `evictions()` counts the evictions.

## A cover listener: `podnet cover`

`podnet cover` is a TLS listener that answers as a static site until a client proves that it holds the switch key
(T-369, GitHub #491; `src/cover.rs`, over `pod-cover` and `pod-tls`).

```sh
podnet cover --listen 127.0.0.1:8443 --site DIR --script cover.toml \
  --cert chain.pem --key key.pem --switch-key key.hex --to 127.0.0.1:8080
```

* The listener completes a real TLS handshake with the cover site. The certificate is the one of `--cert` and `--key` for each
  connection, the site and the tunnel (SWITCH-1 and SWITCH-4). The operator owns the name of the site.
* The first application bytes decide the connection. The first 56 bytes as the proof of the switch are an 8-byte timestamp, a
  16-byte nonce and a 32-byte HMAC-SHA-256 tag. The tag covers the timestamp, the nonce and the switch key; a caller that
  binds the exporter of the handshake covers it too. A valid proof
  opens the tunnel to `--to`. Each other byte goes to the cover site: the same certificate, the same connection, no close and
  no reset (SWITCH-2). A replayed proof, a proof outside the four-minute window, a wrong tag or a short frame is each of those
  bytes. The site answers the request, and the connection stays open for the next request.
* The site is a directory with `index.html`, its assets, `robots.txt` and `404.html`. A tree with no `index.html` exits 78. An
  unknown name gets the default site's own 404 page. A path with `..` is never served. The `Server` header is `nginx` unless
  `--server VALUE` gives another value; a value that names this project is refused. No response names PodUtils, the version or
  the contract.
* `--script FILE` is the measurement of the cover: its record sizes, its delays and its split policy, with the date and the
  version of the cover ("The cover script" below gives the keys). A missing script, an unknown key, a missing key and a bad
  value exit 78 at load with one line that names the key (SCRIPT-2 and SCRIPT-3). The first records of a tunnel follow the measured sizes of the script (SCRIPT-1). A client that pads its first
  record to the size of the cover's first record sends the proof, the four bytes `PAD1`, a two-byte big-endian padding
  length, that many zero bytes, then the first session bytes. The listener strips the marker and the padding. If the first
  record ends at the proof, the listener waits `FIRST_GAP` for the padding, so padding that arrives in a second TLS record
  does not reach the tunnel. Bytes after the proof that do not start with `PAD1` are session bytes.
* `--mux` carries a page load and a session over one connection through `pod-cover::Mux`. The page is the cover lane, so it
  drains before each session frame (MUX-2). The live listener has no fixed volume budget: the session continues after the
  page. `Cover::interleave` gives the same order with one budget for a caller that knows the volume of both lanes (MUX-1).
* `--switch-key FILE` holds 64 hexadecimal characters. Both ends hold the key. `--name NAME` routes the name of the handshake
  to the site.
* `--key` and `--switch-key` are secrets: each must be a regular file of this user with mode 0600 (no access for other users),
  with one name and no symbolic link. Another file exits 71 with the cause and the remedy (`chmod 600`).
* A stop signal (Ctrl-C, SIGTERM, SIGHUP) stops the listener cleanly, with exit 0.
* `--detach` runs the listener in the background; the instance name is `--instance NAME` (`--name` is the name of the
  site). The ready document gives the bound `listen` ([background.md](background.md)).
* Exit 78: the site, the script, the certificate, the key or the switch key cannot be used (for example a missing file).
  Exit 71: a key file with a wide mode, of another user, or a symbolic link. Exit 69: the listener cannot bind.

### The cover script

The script is a TOML file. These are its keys; each other key exits 78 and names the key.

| Key | Type | Necessary | What it is |
| --- | --- | --- | --- |
| `date` | string, `YYYY-MM-DD` | yes | The day of the measurement (year 2000 to 2100). |
| `cover_version` | string | yes | The version of the cover that the measurement read. |
| `seed` | integer | no (0) | The seed of the replay. Two replays of one script are equal. |
| `[[record_size]]` | tables, one or more | yes | The histogram of the record sizes: `min` and `max` (bytes of a record, 1 to 16384, `min` not above `max`) and `count` (records of the bucket, 1 or more). |
| `[[timing]]` | tables, one or more | yes | The delays after a record: `micros` (microseconds), `jitter_micros` (microseconds that a replay adds or takes, 0 to 1000000, default 0) and `count` (1 or more). |
| `[split]` | table | yes | The split of a TLS record: `min` and `max` (bytes, 16 to 16384, `min` not above `max`). |

A replay picks a bucket by its `count` (a weight), a size in `min..=max`, and a delay in `micros` plus or minus
`jitter_micros`. This script loads (the test `the_cover_script_of_the_document_loads` reads it from this file):

```toml
# cover.toml: a measurement of the cover
date = "2026-10-30"
cover_version = "1.7.2"
seed = 42

[[record_size]]
min = 512
max = 640
count = 50

[[record_size]]
min = 641
max = 1024
count = 50

[[timing]]
micros = 1200
jitter_micros = 80
count = 70

[[timing]]
micros = 2400
count = 30

[split]
min = 512
max = 1600
```

## The C library

`include/podnet.h` is the C interface of the link (T-304). `crates/podnet-capi` builds it as a shared library and a static
library ([build.md](build.md), "The C library"). Linux only.

| Function | What it does |
| --- | --- |
| `podnet_init(config_json, err)` | Starts the library. `config_json` is NULL, empty, or `{"threads": N}` (1 to 64, default 2). It is idempotent: a second call returns 0 and changes nothing. The other functions start the library with the defaults when no call did. |
| `podnet_free()` | Stops the library. It returns `PODNET_E_STATE` while a link or a stream is open. |
| `podnet_identity_fingerprint(dir, buf, len)` | Writes the fingerprint of the install key in `dir` (made when missing). A peer gives it as `peer_fp`. |
| `podnet_link_new(identity_path, peer_fp, out)` | Makes an end that has the key of `identity_path` and admits only the key of `peer_fp`. |
| `podnet_link_pair(dialer, listener)` | Joins two ends over a memory carrier (1 MiB ring in each direction) and runs the hello of each end. A key that is not the `peer_fp` of the other end returns `PODNET_E_PERMISSION`. |
| `podnet_link_open(l, service, out)` | Opens a stream to a service and waits for the answer. |
| `podnet_link_accept(l, out)` | Waits for a stream of the peer, reads its service name and answers open. |
| `podnet_stream_service(s)` | The service name of a stream. |
| `podnet_stream_read(s, buf, len)` | Blocks. Returns the count (1 to `len`), 0 at the end of the stream, or a negative code. |
| `podnet_stream_write(s, buf, len)` | Blocks until the link took all `len` bytes. Returns `len`. |
| `podnet_stream_close(s)` / `podnet_link_close(l)` | End the stream (the peer reads the end of the stream) or the link, and free the handle. |
| `podnet_last_error()` / `podnet_version()` | The text of the last failure of the thread, and the version. |

* A function returns 0 or a count, or a negative code: `PODNET_E_ARG` -1, `PODNET_E_UNAVAILABLE` -2 (exit 69),
  `PODNET_E_PERMISSION` -3 (exit 77), `PODNET_E_IO` -4, `PODNET_E_STATE` -5, `PODNET_E_LIMIT` -6, `PODNET_E_PANIC` -99.
* `podnet_last_error()` is thread-local, UTF-8 and at most 64 KiB. It stays valid until the next call on the thread. Each
  call but `podnet_last_error()` and `podnet_version()` clears it.
* Handles are opaque. The caller owns each buffer; the library never frees a caller pointer. No Rust panic crosses the
  interface: each entry point catches it and returns `PODNET_E_PANIC`. The library calls no function of the caller.
* A call takes at most 1 MiB (`PODNET_MAX_IO`); more returns `PODNET_E_LIMIT`. Use one thread for each direction of a
  stream, and do not close a handle while another thread uses it.
* Only the memory carrier is in the interface now. Two ends of one process meet with `podnet_link_pair`. A network carrier
  has no C function in this version.
* The tests are `crates/podnet-capi/tests/c_abi.rs`, `c_abi.c` and `c_abi.py`: a memory link, a service `echo`, 1 MiB, the
  digest of the bytes that came back.

## Breaking

* 2026-11-14, T-346: the route announcement is version 2. Each hop names its next node, and the origin signs one hop for
  each neighbour. A node of version 2 refuses an announcement of version 1 (podnet 0.4.0-beta.10 and older) and logs one line
  for each stream that names the version: a mesh of mixed versions learns no route across the change. Update each node of a
  mesh. The library calls changed: `mesh_announce::encode` and `append_hop` take the key of the next node, and
  `link_announce::Mesh::make` takes the key of the neighbour.

## Exit codes

| Code | Case |
| --- | --- |
| 64 | A bad flag or value: an unknown carrier, a ring out of its limits, the `icmp` carrier with no `--allow-raw icmp`, a regular file at the address, no `--peer` or `--allow`; a chain of more than 8 elements, a network that is not an element, a chain with a carrier that is not `tcp`; a `--resume` window out of 10 minutes to 72 hours, a list of carriers without `--resume`, a carrier of the list with no `--address`. |
| 66 | The allow list file is missing. |
| 68 | The name of a dial address does not resolve (`tcp`, `ws`, `h2`, `quic`, `udp`): give the address with `--resolve HOST=IP`. |
| 69 | The address is held by a live listener, no listener answers (on `quic` and `udp` at once when the host gives ICMP port unreachable), no route reaches the address, the host refuses the carrier (the `icmp` carrier with no `CAP_NET_RAW`), or a peer has another uid; an element of a chain that cannot be built or dialed; with `--seal`, `ResumeExpired` (three failed RESUME records); with `--resume`, the end of the window (`ResumeExpired`); a split session that lost a half (`up-carrier lost`, `down-carrier lost`). |
| 71 | The key file or the allow list file has a mode that others can use. |
| 77 | A peer is not in the allow list, or it did not prove its key. On `tcp`, `ws`, `h2`, `quic` and `udp`: a key that the handshake refused, in one line with the key once and the next step: the dialer checks the key of the address and `--peer`; the listener adds the key of the dialer to the file of `--allow`. On `s3`: no key of the bucket, or a key that the bucket refused (403). With `--seal`: the end of a stream is not the expected key, or its key is not in the allow list. |
| 78 | The allow list has a line that is no peer, or more than 4096 entries; a duplicate element or a cycle in a chain; with `--seal`, a suite that the two ends do not share. |
| 124 | The hello did not end in 10 s. |

## Third-party roads

Third-party roads share one interface (`podnet::roads::third_party::ThirdPartyRoad`). Every third-party road starts disabled, is switchable off, is never a default, declares a cost class, and records a UTC verification date (`YYYY-MM-DD`). Callers pass endpoint URLs at runtime; podnet stores no hardcoded third-party hostnames.

| Road | Address | Cost class | Protocol |
| --- | --- | --- | --- |
| `irc` | `irc://HOST[:PORT]/CHANNEL[?nick=NICK&stream=ID]` | `high` | `NICK`/`USER`/`JOIN` and base64 `PRIVMSG` frames (240 bytes of data in a line of at most 512 bytes) over TCP. A gap in the sequence numbers ends the session with an error. |
| `mqtt` | `mqtt://HOST:PORT/TOPIC` | `medium` | MQTT 3.1.1 `CONNECT`/`CONNACK`/`SUBSCRIBE`/`SUBACK`/`PUBLISH`/`PINGREQ` over TCP. |
| `syncthing` | `relay://HOST[:PORT]/?id=RELAY_ID[&to=DEVICE_ID][&token=TOKEN]` | `medium` | Syncthing Relay Protocol v1 (`0x9E79BC40` magic): the protocol connection on TLS, with the device ID of the relay pinned; the session connection on TCP. |
| `piping` | `https://HOST[:PORT]/PATH` | `medium` | HTTP streaming relay through a piping server. |
| `wormhole-transit` | `tcp:HOST:PORT` | `medium` | Magic-wormhole transit relay over TCP. |

* The `irc` and `syncthing` roads are the carriers `pod_link::irc::Irc` and `pod_link::syncthing::Syncthing` of `pod-link`. Both dial through a way out of the caller (`podnet::dialers`). Give the same channel and stream id at the two ends of an `irc` road. The listener joins the channel before the dialer sends.
* A `syncthing` address names the device ID of the relay in `?id=`. The listener joins the relay; the dialer adds `&to=DEVICE_ID`, the device ID of the listener (`Syncthing::device`). `syncthing://` is the same as `relay://`. The forms `syncthing+tls://` and `&tls=` are gone: a probe of such an address degrades the road with one line that names the new form.
* Run `podnet link carriers --third-party` (or `--third-party --json`) to list built-in carriers together with registered third-party roads, cost classes, and last-verified dates.
* Watch probes (`probe_road`, `probe_registry`) test configured endpoints. A failed probe sets `WatchState::Degraded` naming the road and leaves active sessions running.
* A road whose `last_verified` date is older than `stale_after_days` reports `WatchState::Stale` and fails verification checks.
* Fronted roads validate `front=` with `check_front` (timeout clamped to at most 1 s). A dead, refused, misrouted, or timed-out front returns an immediate refusal naming the front.
* Overlay network adapters (`tor`, `iroh`, `zerotier`, `tailscale`) belong to `RoadClass::FallbackAdapter`. Default road selection (`select_road` with `SelectionPolicy::default()`) never picks a fallback adapter unless an explicit flag or policy rule names it.
* `podnet status` includes `dependencies` (`DependencySummary`): deduplicated counts across seven classes (`relay_host`, `relay_domain`, `certificate_authority`, `carrier_protocol`, `carrier_destination`, `dns_resolver`, `third_party_service`, plus `total`), the `oldest_verified` date, and `stale` / `stale_roads`.

## Library

`podnet::link` opens a link over a carrier (`dial`, `listen`, `Door::accept`, `Door::accept_peer`, `unix_pair`, `memory_pair`). `podnet::session` runs
a link over a session that resumes after the loss of its carrier, in a window of 10 minutes to 72 hours (`parse_window`,
`check_window`); `podnet::session::ladder` gives it a list of carriers, the cheapest first (`Ladder`, `Rung`, `Gate`, `Status`). `podnet::carriers` is the registry (including `third_party_roads`). `podnet::roads::third_party` holds the third-party roads (`irc` and `syncthing` are the modules of `pod-link`, `mqtt`), the check of an address (`check_endpoint`), watch probes, `front=` health checks, and fallback adapter selection.
`podnet::identity` is the key and the allow list. `podnet::hello` is the hello. `podnet::mesh_announce` is the signed announcement. `podnet::mesh_table` is the route table of the mesh. `podnet::link_announce` sends and takes the announcements on a link. `podnet::link_arq` runs a link over the ARQ of `pod-link` over any lossy carrier of datagrams. `podnet::link_forward` forwards a stream through the mesh. `podnet::link_chain` checks and brings up a chain of `--egress` elements (`Plan::parse`, `open`, `check`). `podnet::link_tcp` (feature `tcp`) makes the TCP carrier from the key and the allow list (`carrier`, `carrier_via` over a chain),
listens (`listen`) and dials (`dial`, which gives the key that the listener proved). `podnet::link_ws` (feature `ws`) and `podnet::link_h2` (feature `h2`) have the same calls for the WebSocket and the HTTP/2 carrier. `podnet::link_keyed` opens the other carriers that pin the keys by name (`dial`, `listen`, `Tune`): `podnet::link_quic` (feature `quic`) `podnet::link_udp` (feature `udp`) `podnet::link_poll` (feature `poll`), `podnet::link_dns` (feature `dns`) and `podnet::link_icmp` (feature `icmp`).
The streams, the windows and the keepalive are the work of `pod-link` of PodUtils/podcrates. `crates/podnet-capi` is the C interface of the link (see The C library).
