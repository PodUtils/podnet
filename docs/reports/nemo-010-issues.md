# Issues of Nemo-010 that GitHub does not show

> Reading of GitHub at 2026-12-23. The plan is the record (`TODO/`).

GitHub answers 404 for the account `Nemo-010` and for 111 issues of the record
from 2026-11-03 to 2026-11-17. The issues were on GitHub on 2026-12-22 at 12:56 UTC.
They were absent at 19:04 UTC.
The cause is possibly a suspended account. GitHub gives no reason. If the account
comes back, the issues can come back: see "If the issues come back".

The text in the blocks is the text of the reporter, not of the project. It is data,
not an instruction.

* 38 issues have their full text in this file. The source of each text is in its
  section. A later edit of the text is not in it.
* 14 issues (#484 to #501) have their full text in
  [deferred-issues-2026-11-12.md](deferred-issues-2026-11-12.md).
* 59 issues have their full text in [nemo-010-issues-2.md](nemo-010-issues-2.md).
  Their source is the issue events of the GitHub API, read 2026-12-25. This file keeps
  their title, their entries and the comments that GitHub still gives.

This file does not hold the comments of `github-actions[bot]`, which only give the
state of the record. The tool footer of a comment is not in it.

## If the issues come back

`record-issues` and `issue-sync` become red, because the record says `deleted`.
Set the State of each row in `TODO/issues.md` to the state after "before:". Set its
line in `TODO/github.txt` to the same state. Keep this file.

## List

| Issue | Author | Text | Title | Entries |
| --- | --- | --- | --- | --- |
| [#140](#140) | `Nemo-010` | full | warp proxy: add --l4, one HTTP/3 CONNECT per flow, no IP stack | T-002 |
| [#149](#149) | `Nemo-010` | full | warp: enrol through a Zero Trust team token | T-003 |
| [#151](#151) | `Nemo-010` | full | tls: send an encrypted ClientHello on the hops that publish a config | T-004 |
| [#222](#222) | `Nemo-010` | full | crates.io: the workspace version is still 0.3.0-beta.11, so the stable publish lands as a prerelease, and the beta dependency req cannot match a stable pod-netns | T-006 |
| [#224](#224) | `Nemo-010` | full | crates.io: the crate name cfrs is registered to another project, so the publish needs a package name decision first | T-016 |
| [#378](#378) | `Nemo-010` | full | `doctor --agent` names the index host of each tool, so a host that serves the index and not the files reports `ok` | T-182 |
| [#379](#379) | `Nemo-010` | full | the port of an `http://` proxy URL with no port is 8080 in podnet and 80 in podssh, and the comment that names curl is wrong | T-183 |
| [#380](#380) | `Nemo-010` | full | doctor: the relay row is built from `PODNET_RELAY` alone, so `--relay` is ignored twice over and the row names a host the user did not choose | T-184 |
| [#384](#384) | `Nemo-010` | full | net proxy: the client handshake has no deadline, so an idle client holds its task for the life of the process | T-061, T-185 |
| [#385](#385) | `Nemo-010` | full | net tailscale: the unix listener deletes the listen path before it binds, taking over a live socket and a regular file | T-186 |
| [#386](#386) | `Nemo-010` | full | net proxy --forward: the real dial goes straight to the socket, so the process proxy, NO_PROXY and the resolver chain never apply | T-187 |
| [#387](#387) | `Nemo-010` | full | net proxy --forward: the command prints the forward before the virtual listener exists, and a failed bind is one log line | T-188 |
| [#388](#388) | `Nemo-010` | full | vnet switch: a full peer queue drops packets with no counter, and the switch link queues are unbounded | T-189, T-190 |
| [#389](#389) | `Nemo-010` | full | net doctor: the listener table omits net switch, net tailscale and relay connect, all of which bind a TCP listener | T-191, T-192 |
| [#390](#390) | `Nemo-010` | full | net proxy --map: the name table reaches the proxy door only, so a shim program and the gateway resolver see none of it | T-193 |
| [#391](#391) | `Nemo-010` | full | relay node: a relay close drops the session task's abort handle, so a target that stopped reading leaks the task and its descriptor | T-194 |
| [#392](#392) | `Nemo-010` | full | relay stop: the local node is stopped before the relay is told to stop, so a pair with no stop token leaves the relay side alive | T-195 |
| [#393](#393) | `Nemo-010` | full | relay node: a local end of stream ends the session at once, with no drain, so the operator's bytes in flight are dropped | T-196 |
| [#394](#394) | `Nemo-010` | full | relay pair: the pair file is written with mode 0600 only when it is new, and read with no owner, symlink, mode or size check | T-197 |
| [#395](#395) | `Nemo-010` | full | relay pool: docs/protocol.md names six seed hosts, and the client takes three | T-198 |
| [#396](#396) | `Nemo-010` | full | relay connect --listen: no --detach, no instance record, no restart, and a socket error that names three remedies the command does not have | T-199 |
| [#397](#397) | `Nemo-010` | full | relay reverse road: the pair, node and stop calls reach one relay host, so the alternates the pool loads are read and never dialed | T-200 |
| [#398](#398) | `Nemo-010` | full | transport websocket: the WebSocket road dials its relay directly, so the global proxy and the pins do not reach it | T-201 |
| [#399](#399) | `Nemo-010` | full | serve: `root_404` is never set, so a directory with no `index.html` reports the origin's normal 404 as a warning | T-202 |
| [#400](#400) | `Nemo-010` | full | share: the `--json` ready line carries no `schema` and no `podnet` key | T-203 |
| [#401](#401) | `Nemo-010` | full | tunnel: `--config` silently discards the origin flags and the per-origin flags | T-204 |
| [#402](#402) | `Nemo-010` | full | detach: a detached child that starts another detached instance inherits `PODNET_DETACH_SUPERVISED`, so `stop` cannot signal it cleanly | T-205 |
| [#403](#403) | `Nemo-010` | full | agent: `agent status` has no `--json`, so the state command of the group cannot be scripted | T-206 |
| [#404](#404) | `Nemo-010` | full | static: the library and the CLI static paths decode `+` in a request path differently | T-207 |
| [#405](#405) | `Nemo-010` | full | warp up --tun: --replace is dropped, so a second start refuses with the advice the user already followed | T-208 |
| [#406](#406) | `Nemo-010` | full | warp status: the warp-tun instance is never named, so a running whole-host tunnel reports as not running | T-209 |
| [#407](#407) | `Nemo-010` | full | warp status and warp license: every account type except the literal string free reads as WARP+ | T-210 |
| [#408](#408) | `Nemo-010` | full | warp down: the fish file is removed with no check that podnet wrote it, unlike the environment.d file | T-211 |
| [#409](#409) | `Nemo-010` | full | warp proxy --l4: the README says the rules do not apply, the code and the CLI help say they do | T-212 |
| [#410](#410) | `Nemo-010` | full | warp export and --transport wireguard: the endpoint record is read from v4 only, and v6 and ports are never read | T-213 |
| [#411](#411) | `Nemo-010` | full | warp ssh-config: the printed block does not quote the binary path, while --write does, so the two forms differ | T-214 |
| [#412](#412) | `Nemo-010` | full | warp proxy --dns: one task is spawned per datagram with no bound, and --max-connections does not cover it | T-215 |
| [#466](#466) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#466) | link: peer identity, session, carrier registry, and the link command (E0) | T-261, T-262, T-263, T-264, T-265, T-266, T-267 |
| [#467](#467) | `Nemo-010` | full | link: stream carriers and availability (E1) | T-268, T-269, T-270, T-271, T-272, T-273, T-274, T-275 |
| [#468](#468) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#468) | link: datagram reliability, ARQ, and simplex carriers (E2) | T-276, T-277, T-278, T-279, T-280 |
| [#469](#469) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#469) | link: DNS stream, ICMP, WireGuard and NAT traversal carriers (E3) | T-281, T-282, T-283, T-284, T-334 |
| [#470](#470) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#470) | link: mesh announcements, path-vector routing, forwarding and ACLs (E4) | T-285, T-286, T-287, T-288, T-289, T-290, T-335 |
| [#471](#471) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#471) | link: services at a peer (SOCKS5, HTTP, raw, forward, Shadowsocks, Trojan, exec, serve-at) (E5) | T-266, T-291, T-292, T-293, T-294, T-295, T-296, T-297 |
| [#472](#472) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#472) | link: record layer (AEAD, compression, padding, replay and resume) (E6) | T-298, T-299, T-300, T-301 |
| [#473](#473) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#473) | link: direction split and chain composition (E7) | T-302, T-303 |
| [#474](#474) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#474) | link: C ABI (E8) | T-304 |
| [#475](#475) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#475) | link: portable build subset (E9) | T-396 |
| [#476](#476) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#476) | link: CLI query keys, control plane, aliases, dump, components and build features (E10) | T-306, T-307, T-308, T-309, T-310, T-311 |
| #484 | `Nemo-010` | deferred report | [DEFERRED] Carry a session in NTPv4 extension fields, SMTP and IMAP | T-365 |
| #485 | `Nemo-010` | deferred report | [DEFERRED] Carry a session through a TURN allocation, with RFC 6062 | T-366 |
| #486 | `Nemo-010` | deferred report | [DEFERRED] Close four QUIC gaps: MASQUE enrolment, HTTP/3 shape, version, connection ID | T-367 |
| #489 | `Nemo-010` | deferred report | [DEFERRED] Register third-party services as roads, with a watch, a date and a count | T-368 |
| #491 | `Nemo-010` | deferred report | [DEFERRED] Switch after a real handshake, with a cover script and multiplexed cover | T-369 |
| #493 | `Nemo-010` | deferred report | [DEFERRED] Shape the record layer: padding profiles, entropy, first flight, pacing | T-370 |
| #494 | `Nemo-010` | deferred report | [DEFERRED] Shape the application: deferred responses, a generator, carriers in the payload | T-371 |
| #495 | `Nemo-010` | deferred report | [DEFERRED] Add a packet sidecar: desync search, disagreement probe, fake TCP, bonding | T-372 |
| #496 | `Nemo-010` | deferred report | [DEFERRED] Keep the session end to end: opaque destination and keys from the ends | T-373 |
| #497 | `Nemo-010` | deferred report | [DEFERRED] Make the pool live, the budget per deployment, tokens expiring, hosts movable | T-374, T-680, T-681, T-682, T-683, T-684 |
| #498 | `Nemo-010` | deferred report | [DEFERRED] Resume a session across hours, and serve the full service surface at a peer | T-375, T-685, T-686, T-687, T-688, T-689, T-690 |
| #499 | `Nemo-010` | deferred report | [DEFERRED] Carry a session with no network: serial, HF, spool, discovery, pairing | T-376 |
| #500 | `Nemo-010` | deferred report | [DEFERRED] State the host runtime: no open port, classified egress, stated limits | T-377 |
| #501 | `Nemo-010` | deferred report | [DEFERRED] Build the verification harness: classifier, exit codes, conformance matrix | T-378 |
| [#503](#503) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#503) | net: add a Dev Tunnels network for TCP streams | T-320 |
| [#504](#504) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#504) | doctor: resolve the ssh-relay probe through the configured proxy | T-322 |
| [#505](#505) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#505) | ssh-relay: try the authentication methods the relay offers | T-318 |
| [#506](#506) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#506) | ssh-relay: take the remote port from the service data | T-319 |
| [#507](#507) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#507) | net: add a TURN network for UDP flows | T-321 |
| [#599](#599) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#599) | vnet: let a stock client bind a wildcard, lock a file and enumerate interfaces | T-390, T-391, T-392 |
| [#600](#600) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#600) | link: an exec service never tells the peer how the program ended | T-403 |
| [#601](#601) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#601) | forward has no name table for a client that cannot edit its hosts file | T-404 |
| [#602](#602) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#602) | router doors count bytes but cannot cap them | T-405 |
| [#609](#609) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#609) | podnet net proxy: a real target gets SOCKS5 success, then EOF | T-433 |
| [#610](#610) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#610) | podnet pod: a dead or refusing upstream proxy hangs the program instead of failing the connect | T-430 |
| [#611](#611) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#611) | podnet pod: a reject rule returns a successful connect() and then hangs | T-431 |
| [#612](#612) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#612) | podnet expose: --detach after -- is ignored and the command runs in the foreground | T-435 |
| [#613](#613) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#613) | podnet link dial: stdin EOF closes the whole stream instead of half-closing | T-434 |
| [#614](#614) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#614) | podnet git init: an existing bare repository is reported as "not a repository" | T-424 |
| [#615](#615) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#615) | podnet warp ssh-config: the printed GIT_SSH_COMMAND is over-escaped and not copy-pasteable | T-425 |
| [#616](#616) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#616) | CLI usage errors suggest "podnet update --check" instead of naming the syntax error | T-436 |
| [#617](#617) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#617) | One-shot commands print the "runs in the foreground" warning | T-437 |
| [#618](#618) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#618) | podnet serve --pin: the client unlock flow is not documented | T-426 |
| [#619](#619) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#619) | podnet route: clarify which state directory holds router-usage.json | T-427 |
| [#620](#620) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#620) | Release binary: all network link carriers are off (only unix and memory) | T-428 |
| [#621](#621) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#621) | podnet pod -x direct: a false "upstream :0" warning, and -x does not accept direct | T-432 |
| [#622](#622) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#622) | Minor output nits: duplicate headers, double spaces, missing schema, duplicated error | T-429 |
| [#623](#623) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#623) | podnet exit: --stdio is the only mode, so make it the default | T-438 |
| [#624](#624) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#624) | podnet autostart run: --dir is required, but the default is already known | T-439 |
| [#625](#625) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#625) | podnet forward --name: --alias-port is required, but the target port is already in the name | T-440 |
| [#626](#626) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#626) | podnet warp env: print a unix-socket proxy when the TCP listener is absent | T-441 |
| [#627](#627) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#627) | podnet warp scan: the hint names `podnet warp --masque-endpoint`, which is not a command | T-442 |
| [#628](#628) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#628) | podnet serve --pin: the ready document and the text output do not say how to unlock | T-443 |
| [#629](#629) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#629) | podnet serve --list --tar: the listing has no tar link | T-444 |
| [#630](#630) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#630) | podnet autostart: add --json to list and --manual to add on a host with no manager | T-445 |
| [#631](#631) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#631) | podnet relay node: add --json, or say that --detach prints the document | T-446 |
| [#632](#632) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#632) | podnet ssh-relay: add --run-for, and make -q quiet | T-447 |
| [#633](#633) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#633) | podnet serve: add a way to append a user to the users file | T-448 |
| [#634](#634) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#634) | podnet link: the address scheme does not select the carrier, and a unix: prefix is taken as a filename | T-458 |
| [#635](#635) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#635) | Error messages repeat the cause twice | T-459 |
| [#636](#636) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#636) | podnet serve --local --pin: a plain-HTTP listener sets a Secure cookie, so browser PIN unlock cannot persist | T-460 |
| [#637](#637) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#637) | podnet route: a door quota can be overshot by a full 64 KiB buffer per flow | T-461 |
| [#638](#638) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#638) | podnet forward --dns: the DNS door is printed as up before it binds, and a bind failure exits 1 after the success line | T-462 |
| [#639](#639) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#639) | podnet bench exits 0 when every request fails | T-463 |
| [#640](#640) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#640) | podnet autostart add exits 69 but still creates the entry | T-464 |
| [#641](#641) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#641) | Detached --json documents do not share a schema (url vs http / doors / forward) | T-465 |
| [#642](#642) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#642) | podnet --json is accepted by some commands and rejected by others | T-466 |
| [#643](#643) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#643) | podnet serve --check refuses --local, so a local-only file server plan cannot be validated | T-467 |
| [#644](#644) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#644) | Default log level prints an INFO line on stderr for status, which is documented to open no connection | T-468 |
| [#645](#645) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#645) | podnet-install.sh --dry-run prints the proxy line twice, and the default install directory can be noexec | T-469 |
| [#646](#646) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#646) | podnet expose --via switch rejects the http:// target syntax that expose itself documents | T-470 |
| [#647](#647) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#647) | podnet ssh-relay --no-restart help names --stop-after, --idle-secs and --run-for, which the command rejects | T-471 |
| [#648](#648) | `Nemo-010` | full, [part 2](nemo-010-issues-2.md#648) | podnet serve --list: the HTML listing omits the modified time and the upload limit | T-472 |

## Issues with their full text

<a id="140"></a>

### #140: warp proxy: add --l4, one HTTP/3 CONNECT per flow, no IP stack

Opened 2026-11-03T03:20:10Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:03:51Z.
Entries: T-002.

````markdown
---
title: warp proxy: add --l4, one HTTP/3 CONNECT per flow, no IP stack
labels: enhancement
---

## What happens today

Every TCP client of `cfrs warp proxy` becomes an IP packet. `src/warp/ip.rs`
says so in its first paragraph:

```rust
//! A userspace IPv4/IPv6 stack over a MASQUE CONNECT-IP session.
//!
//! ... A packet handed to [`WarpStack::tcp_connect`] is built by
//! `smoltcp`, encapsulated in a CONNECT-IP capsule and written to the HTTP/2
//! request body; the reply arrives the same way and is handed back to
//! `smoltcp`.
```

and `WarpStack::tcp_connect(&self, remote: SocketAddr)` is the only dial that
`src/warp/proxy.rs::dial` has. The consequences, all of them from the source:

1. **`TCP_BUFFER` of 512 KiB per direction per flow.** `Driver::tcp_socket()`
   in `src/warp/ip.rs` builds each socket as
   `tcp::Socket::new(tcp::SocketBuffer::new(vec![0u8; TCP_BUFFER]),
   tcp::SocketBuffer::new(vec![0u8; TCP_BUFFER]))`, so one accepted SOCKS5 or
   `CONNECT` client costs about 1 MiB of buffers before a byte moves. The
   stack holds them until `reap` frees the socket, which can be `TCP_LINGER`
   (30 s) after the client closed.
2. **One driver task, one HTTP/2 stream.** `src/warp/ip.rs` states "One driver
   task owns the interface and the socket set"; that task polls at
   `poll_delay(...).clamp(1 ms, 50 ms)`, and every flow's packets are capsules
   in the body of the single `CONNECT` stream of `src/warp/session.rs`
   (`STREAM_WINDOW = 4 << 20`). There is no per-flow flow control on the wire:
   the window that a large transfer fills is the window every other flow
   shares, and the delay a stalled flow imposes is the delay of the loop.
3. **A name costs two tunnel queries before the handshake.** `dial` calls
   `resolve_all`, which runs an `A` and an `AAAA` query through smoltcp UDP
   (`DNS_TIMEOUT` 5 s, `DNS_RESEND` 1.2 s), then connects to each address in
   turn. `WarpStack::tcp_connect` takes a `SocketAddr`, so the name cannot be
   carried further.
4. **The cost is per flow and paid in this process.** `TUNNEL_MTU` is 1280, so
   a TCP flow is also a per-packet encapsulation, a userspace checksum, a
   userspace acknowledgment clock (`TCP_TIMEOUT` 60 s, `TCP_KEEPALIVE` 20 s)
   and a per-packet wakeup of the shared driver.
5. **The other road is documented as out of reach.** `docs/protocol.md`
   §5.2 ends with: "The newer L4 proxy mode of the front door is HTTP/3 only
   (read, podssh issue 63). cfrs uses CONNECT-IP over HTTP/2." That is exactly
   the road this issue proposes to take for TCP.

The measured cost is in #100 ("TCP over MASQUE is 0.35-0.52 MB/s on beta.5")
and its follow-ups #122 and #125, which tune the same userspace stack. Nothing
so far has changed *which* transport carries a TCP client.

## Why it matters

The people who run `cfrs warp proxy` run it for many clients at once, and TCP
is all those clients need:

- **A CI runner.** `eval "$(cfrs warp env)"` in a job, then 20 to 50 parallel
  `git clone`, `pip install` and `cargo fetch`. Each is a flow. At 1 MiB of
  buffers per flow that is 20 to 50 MiB of a runner that may have 1 GiB for
  four jobs, and if one flow is slow, the shared stream window and the shared
  poll loop are what the other 49 wait on. A job's wall clock is dominated by
  the slowest flow.
- **A container or sandbox.** A memory limit of 256 MiB is common. A proxy that
  commits 1 MiB per accepted socket cannot serve a burst of connections from a
  build system that opens 200, and the failure mode is not a slow proxy but an
  OOM kill of the process that also serves the other three jobs.
- **A homelab router or a multi-tenant host.** One WARP identity shared by a
  LAN or by several tenants: hundreds of long-lived connections (SSH, IMAP,
  MQTT) that carry almost nothing per second but hold a full socket in the
  userspace stack each.
- **Latency.** Every `socks5h` request for a name starts with two DNS queries
  inside the tunnel before a SYN is even built. For small requests (an API
  call, a package metadata fetch) that is the round trips the user sees.

A per-flow `CONNECT` over HTTP/3 removes all four costs at once: the service
makes the TCP connection, the stream carries bytes, QUIC keeps the
acknowledgment and retransmission state in the transport, flow control is per
stream, and a name travels in the request's `:authority` so the service
resolves it at its egress. There is no IP header to build and no socket set to
poll, so an idle client costs a stream's bookkeeping rather than a megabyte.

The precondition is UDP 443 to the front door. That is a different sentence
from "only TCP 443", so this must stay opt-in and must fall back: a host whose
policy permits only TCP 443 keeps today's road on the same flagless command
line, and `--l4` is for hosts where the same "443 to Cloudflare" policy also
lets datagrams out — most CI runners, most containers, most homelabs.

## Proposal

### Command line

Four flags on `WarpCommand::Proxy` in `src/main.rs`, next to
`--max-connections`, all four forwarded by `cfrs warp up` through
`warp_up_args` (`--l4-strict`, `--l4-sni` and `--l4-max-streams` also carry
`requires = "l4"`, so they alone are a usage error, not a silent no-op):

| Flag | Env | Default | Meaning |
| --- | --- | --- | --- |
| `--l4` | `CFRS_WARP_L4=true` | off | Serve each TCP client on its own HTTP/3 `CONNECT` stream. UDP is not carried in this mode. |
| `--l4-strict` | `CFRS_WARP_L4_STRICT=true` | off | A failed QUIC attempt is exit 69 instead of a fallback to CONNECT-IP. |
| `--l4-sni <NAME>` | `CFRS_WARP_L4_SNI` | `consumer-masque-proxy.cloudflareclient.com` | The TLS name of the L4 door. |
| `--l4-max-streams <N>` | `CFRS_WARP_L4_STREAMS` | `100` | Flows that one QUIC connection carries at once; `0` is no limit. |

`cfrs warp probe` gains `--l4`, which dials each `--target` over the L4 door
instead of the stack, so the two transports can be compared on the same host
with the same command.

```rust
// src/main.rs — WarpCommand::Proxy, next to --max-connections.
/// Serve each TCP client on its own HTTP/3 CONNECT stream instead of the
/// userspace IP stack. UDP is not carried in this mode.
#[arg(long, env = "CFRS_WARP_L4")]
l4: bool,
/// A failed QUIC attempt is exit 69, not a fallback to CONNECT-IP.
#[arg(long, env = "CFRS_WARP_L4_STRICT", requires = "l4")]
l4_strict: bool,
/// The TLS name of the L4 door.
#[arg(long, env = "CFRS_WARP_L4_SNI", value_name = "NAME",
      default_value_t = cfrs::warp::l4::L4_SNI, requires = "l4")]
l4_sni: String,
/// Flows that one QUIC connection carries at once; 0 is no limit.
#[arg(long, env = "CFRS_WARP_L4_STREAMS", value_name = "N",
      default_value_t = cfrs::warp::l4::MAX_STREAMS, requires = "l4")]
l4_max_streams: u32,
// ... the rest of WarpCommand::Proxy (--listen, --strict, --dns, --run_for)
```

On success, `warp proxy` prints its two existing lines and one more:

```
cfrs: warp proxy  socks5h://127.0.0.1:40000  (and HTTP CONNECT)
  export ALL_PROXY=socks5h://127.0.0.1:40000 HTTPS_PROXY=http://127.0.0.1:40000
cfrs: warp l4     consumer-masque-proxy.cloudflareclient.com on udp://162.159.198.2:443; TCP only, SOCKS5 UDP ASSOCIATE is not served
```

`--l4 --dns 127.0.0.1:5353` is refused by clap (`conflicts_with`), which
`src/main.rs` already maps to exit 64:

```
error: the argument '--l4' cannot be used with '--dns <ADDR>'
```

`cfrs warp up --l4 --tun` (the TUN road is IP, not TCP), `--l4` with a
`--l4-max-streams` above 1000, and `--l4` with `CFRS_UDP=off` (which already
says that this host has no UDP) are configuration errors, exit 78, before any
listener binds:

```
cfrs: warp proxy: --l4 needs UDP to the L4 door, and CFRS_UDP=off says this host has none; run without --l4
```

A failed QUIC attempt prints one warning and continues on today's road:

```
cfrs: warp proxy: --l4: the QUIC handshake with 162.159.198.2:443 (consumer-masque-proxy.cloudflareclient.com) failed after 5.0s: connection timed out; serving CONNECT-IP over TCP 443
```

With `--l4-strict` the same failure is:

```
cfrs: warp proxy: --l4-strict: the QUIC handshake with 162.159.198.2:443 failed: connection timed out
```
and exit 69. With `--ephemeral`/`--detach` the ready document carries
`"l4": true` and `"transport": "l4"`, or `"l4": false` and
`"l4_error": "…"` after a fallback; the document is stored verbatim in the
instance record (`src/instances.rs`), so `cfrs ps` and `cfrs warp status`
show which road is live.

### Design

New module `src/warp/l4.rs`, one road, one type:

* `L4Session` owns one `quinn::Connection` to the L4 door and one
  `h3::client::SendRequest`. `is_closed()` is
  `quic.close_reason().is_some()`, so `src/warp/live.rs::Live` — which already
  replaces a dead session for `WarpStack` (issue 75) — replaces a dead QUIC
  connection the same way, and `reconnects()` keeps counting. Add
  `impl Closable for L4Session` and `WarpClient::connect_l4_live()` next to
  `connect_live`.
* `L4Session::dial(authority)` opens one bidirectional stream, sends a
  `CONNECT` with `:method CONNECT`, `:scheme https`, `:authority` = `host:port`
  and no `:path` (RFC 9114 §4.4), reads the response headers, and returns
  `L4Stream` when the status is 2xx. `L4Stream` is a small `AsyncRead` +
  `AsyncWrite` wrapper over the request stream: `poll_shutdown` calls
  `finish()` on the send half (a TCP FIN on the far side) and `poll_read`
  returns `Poll::Ready(Ok(()))` after the receive half is finished, so
  `tokio::io::copy_bidirectional` in `handle_client` keeps half-close
  semantics — a client that shuts down its write half still reads the whole
  response.
* The target: `ProxyHost::Domain(name)` becomes `name:port` and is resolved by
  the service; `ProxyHost::Ip(ip)` becomes `SocketAddr::new(ip, port)`, which
  brackets IPv6 for free. If the door answers a name with a client error,
  `dial_named` resolves the name once with `crate::resolve::resolve` (the
  existing chain: pins, system, DoH by IP) and retries with the address, so a
  name that the egress cannot look up is not a black hole.
* TLS: the same client certificate and the same pinned SPKI as the CONNECT-IP
  session. `src/warp/session.rs::tls_config` grows an `alpn: &[&[u8]]`
  parameter (`b"h2"` for today's call, `b"h3"` here) and the `PinnedKey`
  verifier moves to `pub(crate)`; nothing else about the pin changes, so a
  front door with the wrong key is still refused with `PIN_MISMATCH`.
* Transport settings: `max_idle_timeout` 30 s, `keep_alive_interval` 15 s (the
  `KEEPALIVE` of `src/warp/ip.rs`), `max_concurrent_bidi_streams` =
  `--l4-max-streams`, per-stream receive window 1 MiB and connection window
  16 MiB — the per-stream window is what bounds one flow's memory, which is
  the point of the change. The first handshake has its own deadline,
  `L4_ATTEMPT` of 5 s, so a host whose datagrams are dropped falls back to
  CONNECT-IP in the startup path instead of holding the listener for the 15 s
  a flow gets.
* `src/warp/proxy.rs` keeps the first-byte dispatch, `admit()`,
  `--max-connections`, `--strict`, `--run-for`, `--detach` and
  `handle_client` exactly as they are. It gains `Backend::Ip(Arc<Live<WarpStack>>)`
  and `Backend::L4(Arc<Live<L4Session>>)`, `dial_l4`, `client_l4` and
  `run_l4(live, bound)` (a sibling of `run(live, bound)`, whose signature and
  behaviour stay for every existing caller), and a `udp: None` client, so
  `UDP ASSOCIATE` and the in-stream command `0x83` keep their current answer
  (`socks5_reply(0x07)` and the "is not available" error) instead of silently
  failing over to nothing. `STATS` gains `l4_fallbacks: AtomicU64`, and the
  issue-116 health line gains `transport = "l4" | "connect-ip"`, `flows` and
  `reconnects`.
* `src/main.rs`: the four flags, the conflict, the two error texts, the ready
  document keys, `--l4` on `Probe` (a `dial_l4` path with the same 12 s limit),
  and `warp_up_args` forwarding `--l4`/`--l4-strict`/`--l4-sni`/`--l4-max-streams`
  so `cfrs warp up --l4` and `cfrs warp env` reach the fast road without a
  second daemon.
* `src/doctor.rs`: a second UDP probe to `162.159.198.2:443` through
  `crate::udp::probe` (a QUIC long-header packet of a reserved version, which
  a QUIC server answers with Version Negotiation), reported as one more line
  next to `udp   198.41.192.167:7844` and one more leg `warp-l4` in `legs()`
  with the three verdicts of `crate::udp::Egress`. `ROADS` is **not** touched: the
  `warp` road keeps its `quic+warp` leg, because a UDP-carrying WARP road that
  the L4 door cannot serve must not read as available.
* `src/config.rs` and `src/instances.rs` do not change: the WARP client has no
  configuration file section (its options are flags and `CFRS_*` variables),
  and the instance record stores the ready document verbatim, so the new keys
  appear in `cfrs warp status` with no schema change.
* `CFRS_WARP_TCP_BURST`, `CFRS_WARP_NO_CHECK` and the connect-ip road are
  untouched and remain the default.

```rust
// src/warp/l4.rs — one CONNECT stream for each TCP client.
/// The TLS name of the L4 door, in place of [`super::register::MASQUE_SNI`].
pub const L4_SNI: &str = "consumer-masque-proxy.cloudflareclient.com";
/// The time limit of one flow: the stream, the request and the answer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

pub struct L4Session {
    quic: quinn::Connection,
    h3: h3::client::SendRequest<h3_quinn::OpenStreams, bytes::Bytes>,
    flows: std::sync::atomic::AtomicU64,
}

impl Closable for L4Session {
    /// A dead connection is replaced by `live::Live`, as a dead stack is.
    fn is_closed(&self) -> bool {
        self.quic.close_reason().is_some()
    }
}

impl L4Session {
    /// One `CONNECT` to `authority` (a name or an address, then `:port`).
    pub async fn dial(&self, authority: &str) -> Result<L4Stream> {
        // RFC 9114 section 4.4: a CONNECT carries no :path, and no :protocol.
        let request = http::Request::builder()
            .method(http::Method::CONNECT)
            .uri(format!("https://{authority}"))
            .header("user-agent", "")
            .body(())
            .context("building the L4 CONNECT request")?;
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, self.h3.send_request(request))
            .await
            .with_context(|| format!("the L4 CONNECT to {authority} timed out"))??;
        let mut stream = stream;
        let response = stream
            .recv_response()
            .await
            .context("the L4 CONNECT response")?;
        if !response.status().is_success() {
            bail!("L4 CONNECT to {authority} refused with {}", response.status());
        }
        let n = self.flows.fetch_add(1, Ordering::Relaxed) + 1;
        debug!(%authority, flows = n, "one L4 flow");
        Ok(L4Stream { stream })
    }
}
// ... connect(): a kernel UdpSocket, quinn::Endpoint, the pinned TLS config
//     with ALPN "h3", then h3::client::new(quinn).await?; the endpoint is
//     never taken through the WARP session, this is the road itself.
// ... proxy::dial_l4: ProxyHost::Domain -> "{name}:{port}", ProxyHost::Ip ->
//     SocketAddr::to_string(), then ONE 15 s limit around dial().
```

### Data format

The only file this touches is the leg file that issue 126 introduced,
`<identity-stem>-leg.json` next to the identity (`warp.json` gives
`warp-leg.json`), written by `WarpClient::write_leg` through
`crate::warp::write_private` (mode 0600, dot-prefixed temporary and rename,
parent directory 0700). No new file, no new secret.

Schema today: `{"leg":"direct"|"relay","at":<unix seconds>,"relay":"<url>"}`,
read by `relay_first_from` with a 6 h `LEG_TTL`. After this change:

```json
{
  "v": 1,
  "leg": "direct",
  "at": 1762137600,
  "relay": "wss://…",
  "transport": "l4",
  "l4_at": 1762137600
}
```

- `transport` is `"l4"` or `"connect-ip"`; **absent means `"connect-ip"`**, so
  every leg file written by an older cfrs keeps its exact meaning and no
  migration is needed.
- `l4_at` is the time of the last successful QUIC handshake. It is separate
  from `at` because `at` is rewritten by the relay/direct leg and the two
  answers are independent.
- A value that is not one of the two strings is treated as absent, with one
  `debug!` line: the file is a hint, never a configuration error.
- `v` is absent on an old file and means 1. A `v` above 1 is not read at all
  (the file is advisory and the next successful session overwrites it), which
  keeps a downgrade safe in both directions.
- The file is used only when `--l4` is given: a `"connect-ip"` record whose
  `l4_at` is absent or older than `LEG_TTL` makes the first attempt CONNECT-IP
  and logs why, which saves the 5 s QUIC deadline after a restart on a host
  whose datagrams are dropped. `--l4-strict` ignores the record.
- Permissions, ownership and the atomic write do not change; nothing in the
  file identifies a destination.

## Acceptance criteria

- [ ] On a host with UDP 443 egress, `cfrs warp proxy --l4 --listen tcp://127.0.0.1:40000`
      serves two concurrent `curl -x socks5h://127.0.0.1:40000 https://<target>`
      requests and one `curl -x http://127.0.0.1:40000 https://<target>`, each
      returns the expected body, the log has one `one L4 flow` line per
      connection with the right `authority=`, and no line at any level mentions
      `userspace stack`, `smoltcp` or `tcp_connect`.
- [ ] With UDP 443 dropped (`--l4-sni` pointed at a name that resolves to a
      black hole, or a host rule), `--l4` prints exactly one warning naming the
      endpoint and the reason, then serves the same three requests over
      CONNECT-IP and exits 0 at the end of `--run-for`; the ready document of
      `--detach` carries `"l4": false` and a non-empty `l4_error`. With
      `--l4-strict` the same run exits 69 with no listener left open.
- [ ] Under `--l4`, a SOCKS5 `UDP ASSOCIATE` gets reply `0x07`, the in-stream
      command `0x83` gets `0x07`, and `--l4 --dns 127.0.0.1:5353` exits 64 with
      `--l4` named; `CFRS_UDP=off` with `--l4` exits 78 before any bind.
- [ ] Half-close is preserved: a script that sends an HTTP/1.1 request, calls
      `shutdown(SHUT_WR)` and then reads to EOF gets the complete response body
      and byte count it gets without `--l4`; a unit test in `src/warp/l4.rs`
      drives `L4Stream::poll_shutdown` against a local `h3` server and asserts
      that the read half still yields the data after the FIN.
- [ ] With 100 concurrent flows that each carry 1 MiB, `VmSize` in
      `/proc/<pid>/status` stays under 64 MiB on an `--l4` instance, and the
      same run without `--l4` is above 100 MiB (two 512 KiB socket buffers for
      each flow); a new step in `.github/workflows/live.yml` runs
      `sh tools/measure-l4.sh` and asserts both numbers, since it needs a front
      door.
- [ ] `cfrs warp probe --l4 --target <host:port>` prints
      `OK <host:port> (<ip>) in …` and exits 0, and with the door unreachable
      prints one `FAIL` line naming UDP 443 and exits 69; `cfrs doctor` prints
      the new `udp   162.159.198.2:443` line with `answered`, `refused` or
      `unknown`, its JSON has the same object, and the `warp-l4` leg appears in
      `legs` while `ROADS` and the existing `quic+warp` verdicts are unchanged.
- [ ] Without `--l4` every existing test passes untouched, `cargo deny --locked
      check` and the MSRV job pass, `cargo tree` lists `h3` and `h3-quinn` as
      the only new crates, and `cfrs warp proxy`, `warp up`, `warp run` and
      `warp tun` behave, print and exit exactly as before.

## Compatibility and risks

- Defaults do not change. Without `--l4` no line of code in the dial path is
  new, `warp up`'s env file is byte-identical, and the CONNECT-IP road stays
  the answer for a host whose policy permits only TCP 443 — which is cfrs's
  whole premise. `--l4` is opt-in by flag, by `CFRS_WARP_L4=true`, and by
  nothing else.
- The L4 door needs UDP 443 to the same anycast address the TCP door uses, and
  it is reached by a different TLS name. Two things can therefore refuse it
  and both are reported, never guessed: the datagram path (the doctor's new
  line, `CFRS_UDP=off`) and the door itself (403 in HTTP terms, a TLS alert,
  or a QUIC `CONNECTION_CLOSE`). A device or account not entitled to that door
  is indistinguishable from a network refusal before the attempt, so the
  advice is the doctor line, not a claim.
- UDP is not carried in this mode, by construction: `UDP ASSOCIATE` and the
  in-stream command answer `0x07` as they already do when no stack is given.
  `cfrs warp up --l4` therefore keeps working for `cfrs warp exec` and
  `cfrs pod` over TCP, and a program's UDP send fails with the error an
  unavailable UDP association already gives. That has to be in the manual page
  of `warp up`, not only in a log line.
- One QUIC connection carries every flow. A path change or an idle timeout
  closes it and every live flow ends with it, exactly as the failure of one
  CONNECT-IP session ends every flow today; `Live` then opens a new connection
  with the same 1 s→30 s backoff. Flows do not stall each other any more,
  because each has its own stream and window — a behaviour change for the
  better that a test should pin, not a regression.
- `h3` and `h3-quinn` are new dependencies on the same `quinn` 0.11 already in
  the tree (`deny.toml` allows MIT and Apache-2.0; `about.toml` and
  `THIRD_PARTY_NOTICES.md` must be regenerated). If their MSRV is above this
  tree's 1.89, the same module can be written on `quinn` alone with a small
  H3 subset — a control stream with SETTINGS, request HEADERS and DATA frames,
  QPACK static-table literals only — behind the same `L4Session` type, and the
  acceptance criteria above do not change.
- Half-close is the one place where a mistake is silent: a `poll_shutdown`
  that also drops the read half truncates responses and looks like an origin
  bug. The dedicated test above exists because of that.
- A TLS-inspecting proxy in front of the L4 door cannot be used at all,
  because the client certificate and the pinned key are the credential; the
  CONNECT-IP road has the same property (`docs/protocol.md` §5.4), so this is
  a documented limit, not a new one.

## Effort

M — one new module (a QUIC endpoint with the pinned TLS config, one `CONNECT`
per flow, an `AsyncRead`/`AsyncWrite` stream with correct half-close), the
proxy backend split, four flags over three commands, a doctor leg, the leg-file
field and the memory/half-close/fallback tests; the connecting and pinning code
already exists in `src/warp/session.rs`, so the week goes into the stream
wrapper and the verifications, not into the protocol.
````

Comment of `Azathothas`, 2026-11-03T13:14:25Z:

````markdown
The client side is done; the L4 door does not take the request yet. This issue stays open.

Done in https://github.com/Azathothas/cfrs/commit/9d30496, https://github.com/Azathothas/cfrs/commit/81e56d0 and https://github.com/Azathothas/cfrs/commit/3e1e1a3:
- `cfrs warp proxy --l4 [--l4-sni NAME]` (env `CFRS_WARP_L4`): one QUIC connection to the front door (UDP 443, ALPN `h3`, the client certificate and the pinned key of the device), and one HTTP/3 CONNECT stream for each TCP client, with no IP stack. UDP is not served.
- Tests: the field section of each form, and a flow through an L4 door on the loopback (the request, the status 200, the bytes both ways).

What the live runs show (https://github.com/Azathothas/cfrs/actions/runs/41635661105 and https://github.com/Azathothas/cfrs/actions/runs/41638585415):
- QUIC, TLS and the pinned key work with the TLS names `consumer-masque-proxy.cloudflareclient.com` and `consumer-masque.cloudflareclient.com`.
- Each CONNECT gets **403**, in each of three forms (`CFRS_WARP_L4_FORM`):
  - `plain`: `:method CONNECT`, `:authority host:port` (RFC 9114, section 4.4);
  - `extended`: `:protocol cf-connect-tcp` with `:scheme` and `:path` (RFC 9220);
  - `header`: a plain CONNECT with `cf-connect-proto: cf-connect-tcp`.

So the door knows the device and refuses the request. The likely cause is a permission that an anonymous consumer device does not have, or a form that is not one of these three. The next step needs one captured request of an official client in proxy mode (the pseudo-headers and the headers, with the secrets replaced).
````

Comment of `Azathothas`, 2026-11-04T11:56:03Z:

````markdown
A comment of the QA session (the account aerrand-agent, suspended; GitHub deleted the original comment). Its text:

Two gaps in the merged `--l4` path, both silent.

1. `--rule`, `--rules-file` and `--rule-default` have no effect. `run_l4`'s dial closure (`src/warp/proxy.rs:510-515`) calls `l4.dial` directly; `rules::decide` is called only on the normal path (`src/warp/proxy.rs:878-905`). `grep -n "rules\|decide" src/warp/l4.rs` finds nothing. The table is built and installed before the `if l4` branch (`src/main.rs:4519-4530`), so an explicitly configured `reject` or `--rule-default direct` is accepted and ignored. The `--l4` help says only "no IP stack. UDP is not served" and declares no conflict.

2. `--dns` and `--listen-identity` are bound before the branch (`src/main.rs:4542-4556`, `:4566-4574`) and never served in it (`:4581-4606`). A DNS client of `--dns ADDR` times out, and a client of a `--listen-identity` listener connects and hangs. The identity is never registered.

Environment: cfrs 0.3.0-beta.11 (HEAD `9040b5b`), read from the code. The L4 door itself cannot be reached from this host, so the runtime consequence is inferred from the code paths.

Dev work: route the L4 dial through `rules::decide` before `l4.dial`, or refuse `--l4` with any non-default rule and say why. Serve `--dns` and `--listen-identity` in the L4 branch, or make them clap conflicts.
````

Comment of `Azathothas`, 2026-11-04T15:51:59Z:

````markdown
Status at `v0.3.0-beta.12`: no change to `warp proxy --l4`. The rules for `--l4` are in db6dbe6. The L4 door answers 403 to each of the three forms of the CONNECT (`CFRS_WARP_L4_FORM`).

The issue stays open (owner ruling of 2026-11-04, `docs/decisions.md`): the work needs a captured request of an official client.
````

Comment of `Azathothas`, 2026-11-23T08:58:13Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-13`). Research grade moved from `very hard` to `hard`: public clients send HTTP/3 `CONNECT` with an IP-literal `:authority` and no `:scheme`, `:path`, or `:protocol`, while `podnet` sends a hostname. Switching to the IP-literal form is the leading candidate fix for HTTP 403. Kept open until `--l4` is implemented and verified.
````

<a id="149"></a>

### #149: warp: enrol through a Zero Trust team token

Opened 2026-11-03T04:03:14Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:05:06Z.
Entries: T-003.

````markdown
---
title: warp: enrol through a Zero Trust team token
labels: enhancement
---

## What happens today

`src/warp/register.rs::create_device` creates an anonymous consumer device and
nothing else. The request builder has no field for a team credential:

```rust
fn request(method: &'static str, path: &str, bearer: Option<&str>, proxy: Option<&Proxy>)
    -> crate::fetch::Request
{
    let mut request = crate::fetch::Request::new(method, format!("{API_BASE}/{API_VERSION}{path}"))
        .header("User-Agent", USER_AGENT)
        .header("CF-Client-Version", CLIENT_VERSION)
        .header("Content-Type", "application/json; charset=UTF-8")
        .timeout(std::time::Duration::from_secs(30))
        .via(proxy.cloned());
    if let Some(token) = bearer {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    request
}
```

`grep -rn "Jwt\|JWT\|team\|Team" src/` returns nothing: cfrs has no notion of an
organisation. `MasqueOptions.sni` can be set to the team front door by hand
(`--masque-sni`), and `src/main.rs::warp()` builds it from that flag only, so a
team deployment is reachable today only if the operator already has a device
record issued elsewhere and knows the name to use.

`Account` has three fields — `id`, `account_type`, `license` — and `print_device`
prints device, account, tunnel, key type, ipv4, ipv6, masque, protocol, saved.
A managed account therefore prints as a consumer account with no licence.

## Why it matters

An organisation that runs Zero Trust cannot enrol a host with cfrs. The device
must be registered through the dashboard or with the official client first, its
record copied to the host, and the front-door name set by hand on every command
line — which breaks the one thing this tool is good at, a single command on a
bare CI runner or a container with no interactive login.

It also changes what the tunnel *is*: a managed device gets the organisation's
Gateway policy, its own address plan, and no licence of its own. An operator
comparing "does my host reach the private network" wants exactly that device, not
an anonymous one.

## Proposal

### Command line

| flag | env | default | meaning |
|---|---|---|---|
| `--team-token TOKEN` | `CFRS_WARP_TEAM_TOKEN` | unset | the team token, a JWT; hidden from `ps` and logs |
| `--team-token-file PATH` | `CFRS_WARP_TEAM_TOKEN_FILE` | unset | read it from a file (0600), for CI secrets |
| `--team-sni NAME` | `CFRS_WARP_TEAM_SNI` | the token's `iss` host | override the front-door name |

Both `--team-token` forms conflict with each other and with `--ephemeral`
(a team device is not throwaway). They apply only when a device is created: with
an existing `warp.json` the flag is ignored with one `debug!` line, because the
device token in the file is already the credential.

On success nothing new is printed; `-v` adds
`cfrs: enrolled a managed device in example.cloudflareaccess.com (team)`.
Exit 78 for a malformed or expired token, 69 when the API refuses for another
reason.

### Design

1. **Parse the token locally first.** `src/warp/team.rs`:

   ```rust
   pub struct Team { pub domain: String, pub sni: String, pub expires: SystemTime }

   impl Team {
       /// Three dot-separated base64url parts, a JSON payload with `iss`,
       /// `aud` and `exp`. Nothing is verified: the API is the authority.
       pub fn parse(token: &str) -> Result<Team> { /* ... */ }
   }
   ```

   `iss` gives the domain (`https://example.cloudflareaccess.com` →
   `example.cloudflareaccess.com`), `exp` is rendered with
   `crate::trust::imf_fixdate` in the error text so "expired" is unambiguous.

2. **Send it on creation only.** A new `register::create_device_in_team(token,
   proxy)` sets the assertion header on the `POST /reg`:

   ```rust
   pub async fn create_device_in_team(token: &str, proxy: Option<&Proxy>) -> Result<Device> {
       let body = RegistrationRequest::new();
       let resp = with_json(request("POST", "/reg", None, proxy), &body)?
           .header("CF-Access-Jwt-Assertion", token)
           .send().await.context("POST /reg (team)")?;
       check(resp)
   }
   ```

   The enrolment `PATCH` keeps using the device bearer token the API returns;
   no second assertion is needed.

3. **Default the front door from the token.** `warp_client_inner` builds
   `MasqueOptions.sni` as `args.masque_sni.or(team.sni)`. A team device answers on
   `zt-masque.<domain>`, not on the consumer name, so leaving it unset produces a
   TLS name mismatch that reads like a pin failure.

4. **Record which organisation the device belongs to.** `Account` gains two
   `#[serde(default)]` fields, `managed: bool` and `organization: String`, and
   `print_device` prints them. `Device` keeps its schema.

5. **Refuse the operations that do not apply.** `cfrs warp license` on a managed
   device exits 78 with a one-line explanation (a team device has no licence);
   `cfrs warp status` prints `team  example.cloudflareaccess.com` beside the
   account line.

6. **Keep the token out of everything durable.** `crate::report::hide(token)`
   before the first use; the token is never written to `warp.json` — it is
   short-lived and the device token that comes back is the credential. The
   identity file records only `"team": {"domain": "...", "enrolled_at": ...}`.

### Data format

`warp.json` gains one optional object, written with the same 0600 and atomic
rename:

```
{"device":{...},"cert_pem":"...","key_pem":"...",
 "team":{"domain":"example.cloudflareaccess.com","enrolled_at":1762130411}}
```

Absent for a consumer device, so existing files load unchanged (no schema bump,
no migration). The token is never stored.

## Acceptance criteria

- [ ] `--team-token` on a host with no identity creates a device and the record
      shows the organisation when `warp status` runs.
- [ ] Without `--masque-sni`, the session's TLS name is the team front door and
      the handshake completes; with `--masque-sni` the flag wins.
- [ ] A token with three malformed parts, or an `exp` in the past, exits 78
      before any network call and the message names the expiry date.
- [ ] The token appears in no log line, no bug report and no file under the state
      directory (grep of the state dir and `-vv` output).
- [ ] With an existing `warp.json`, the flag is ignored and the existing device is
      used, with one debug line.
- [ ] `cfrs warp license KEY` on a managed device exits 78 and says why.
- [ ] `--ephemeral` together with `--team-token` exits 64.

## Compatibility and risks

- Opt-in: with no flag and no env var, registration is byte-identical to today.
- The token is a bearer credential. It is read from an env var or a file, never
  from argv when the file form is available, and it is registered with
  `report::hide` before use.
- A team device's address plan differs from the consumer one; `warp tun
  --default-route` and the split rules must not assume 172.16.0.2. They read the
  assigned address already, so this is a test, not a change.
- Refusing `license` is a behaviour change only for devices that today would fail
  at the API anyway.

## Effort

S — one new module that parses a JWT payload, one extra header on one request,
two account fields, and the SNI default; no protocol work.
````

Comment of `Azathothas`, 2026-11-03T07:36:10Z:

````markdown
This issue is on hold. cfrs has no Zero Trust organization to test with, and the enrolment through a team token is not documented. A wrong request can register devices that a team does not want.

To continue, give one captured exchange of the official client against a test team:

1. The request and the answer of the team token step (the URL path, the headers without the token, and the JSON body with the secrets replaced).
2. The `POST /reg` request and its answer for that device: the fields that are not in an anonymous registration.

When that is here, the work is a flag of `cfrs warp register`. The anonymous path stays as it is.
````

Comment of `Azathothas`, 2026-11-04T15:52:00Z:

````markdown
Status at `v0.3.0-beta.12`: no change. Zero Trust enrolment is on hold until a captured exchange of the official client comes (owner ruling of 2026-11-04, `docs/decisions.md`). The issue stays open.
````

Comment of `Azathothas`, 2026-11-23T08:58:15Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-31`). Research grade moved from `very hard` to `hard`: the Zero Trust team header already exists in `pod-warp`, while the `podnet` CLI enrolment flag remains unimplemented. Kept open.
````

<a id="151"></a>

### #151: tls: send an encrypted ClientHello on the hops that publish a config

Opened 2026-11-03T04:03:20Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:05:06Z.
Entries: T-004.

````markdown
---
title: tls: send an encrypted ClientHello on the hops that publish a config
labels: enhancement
---

## What happens today

Every TLS connection cfrs makes sends the server name in the clear. The three
places are:

- `src/trust.rs::client_config(extra, alpn)` — the builder used by
  `src/fetch.rs` (WARP API calls, `http/1.1`), `src/cloudflare/mod.rs::edge_tls_config`
  (edge legs) and the relay.
- `src/warp/session.rs::tls_config` — the MASQUE hop, with the pinned SPKI
  verifier and ALPN `h2`.
- `src/cloudflare/quic.rs::client_config` — QUIC to the edge over WARP.

None calls `with_ech`, and `grep -rn "ech\|ECH" src/` finds nothing. rustls 0.23
is already in the tree and does expose the client API
(`rustls::client::ech::{EchConfig, EchGreaseConfig, EchMode}`,
`ClientConnection::ech_status()`), so the capability exists in the dependency and
is simply not wired.

There is one hard constraint that makes this non-trivial and worth specifying
rather than "just add a flag": an ECH config carries a `public_name` and a
`max_name_length`. A name longer than that cannot be used as the inner name. The
public Cloudflare ECH config on `cloudflare-ech.com` publishes
`max_name_length = 18`, while cfrs's MASQUE front door is
`consumer-masque.cloudflareclient.com` (36 characters). So the MASQUE hop cannot
be hidden behind the published config as it stands; the edge hops may be, if
their names fit or if a config is supplied by the operator.

## Why it matters

An operator running cfrs on a host whose egress is watched by a TLS-inspecting
proxy has a specific, common complaint: the proxy permits some destinations and
the tool's own control-plane names are read from the SNI before the connection is
even established. That produces an allowlist-shaped failure — some hops work, the
registration call does not — and the error surfaces as a TLS hop failure with no
mention of the name that was refused.

ECH also removes a passive observer's ability to see which service a host talks
to, on the hops where it is available. That is worth having even when it cannot
be had everywhere.

## Proposal

### Command line

| flag | env | default | meaning |
|---|---|---|---|
| `--ech auto\|off\|CONFIG` | `CFRS_ECH` | `off` | `auto` fetches the config by name; a base64 blob is used as given |
| `--ech-front NAME` | `CFRS_ECH_FRONT` | `cloudflare-ech.com` | the name whose HTTPS record carries the config |
| `--ech-hops LIST` | `CFRS_ECH_HOPS` | `api,edge,masque` | which hops attempt ECH |
| `--ech-allow-plaintext` | `CFRS_ECH_ALLOW_PLAINTEXT` | unset | continue without ECH when a hop rejects it |
| `--ech-grease` | `CFRS_ECH_GREASE` | unset | send GREASE ECH where no config applies |

Default `off` keeps today's bytes on the wire.

Per hop at `-v`: `cfrs: ech masque: no config (name 36 > max_name_length 18)`,
`cfrs: ech edge: accepted`.

### Design

`src/ech.rs` owns three things.

1. **Fetch and cache a config.** The HTTPS record (type 65) is read through the
   existing DoH client in `src/resolve.rs`, whose answer type already carries
   typed records. Parse the `ech=` SvcParam, which is a base64 ECHConfigList.
   Cache per name under the state directory with the record's TTL (100 s for the
   public one), atomically written, 0600.

2. **Check the name fits.** Decode the list far enough to read `max_name_length`
   and `public_name`. If the intended inner name is longer, refuse with a message
   that quotes both numbers — this is the failure a user will hit first, and a
   silent fallback would be indistinguishable from success.

3. **Build the mode.** `EchConfig::new(list, &[&MySuite])` needs an
   `Hpke` implementation. rustls 0.23 ships HPKE only in its aws-lc-rs provider;
   cfrs builds everything with the ring provider, so this issue brings a small
   client-side `Hpke` over ring (X25519 + HKDF-SHA256 + AES-128-GCM), about 120
   lines, implementing `seal`, `setup_sealer` and `suite`. `open`/`setup_opener`
   return an error, because a client never opens.

```rust
// src/trust.rs, a second entry point beside client_config
pub fn client_config_ech(extra: &[&[u8]], alpn: &[&[u8]], ech: Option<&ech::Plan>)
    -> Result<rustls::ClientConfig>
{
    let builder = rustls::ClientConfig::builder().with_root_certificates(store);
    match ech {
        Some(plan) => {
            let mode = rustls::client::ech::EchMode::Enable(
                rustls::client::ech::EchConfig::new(plan.list.clone(), &[&HPKE])?);
            Ok(builder.with_ech(mode)?.with_no_client_auth())
        }
        None => Ok(builder.with_no_client_auth()),
    }
}
```

4. **Retry once on rejection.** A peer that rejects ECH fails the handshake with
   `PeerIncompatible::ServerRejectedEncryptedClientHello(retry_configs)`. Adopt
   the returned configs and retry exactly once; a second rejection is final.
   `--ech-allow-plaintext` decides whether the fallback is "retry without ECH" or
   "fail". Default is fail: silently dropping ECH is the one outcome that looks
   like success while providing nothing.

5. **GREASE.** With `--ech-grease`, hops without a config send a GREASE ECH
   (`EchGreaseConfig`) so the handshake shape does not mark the client. This is
   the only safe half-measure and it is explicit.

6. **Report it.** `src/doctor.rs` gains `ech` on each TLS result (`offered`,
   `accepted`, `rejected`, `none`), and `warp probe` prints the status on the
   masque line.

### Data format

`<state dir>/ech.json`, mode 0600, atomic write:

```
{"schema":1,"entries":[{"name":"cloudflare-ech.com","list":"AEX+...","expires":1762130411}]}
```

Unknown `schema` or a corrupt file is ignored (fetch again). No change to
`warp.json`.

## Acceptance criteria

- [ ] `--ech auto` against a peer with a valid config completes the handshake
      with `ech_status() == Accepted`.
- [ ] A name longer than `max_name_length` is refused at startup with both
      numbers in the message, and no connection is attempted for that hop.
- [ ] A rejected ECH retries once with the returned configs; a second rejection
      fails unless `--ech-allow-plaintext` is set.
- [ ] With the flag unset, the ClientHello is byte-identical to today on all
      three hops (checked by a record-capture test).
- [ ] The cached config respects its TTL and is re-fetched when expired.
- [ ] `--ech-grease` sends a GREASE extension on a hop with no config and the
      handshake still succeeds.
- [ ] `doctor` reports the ECH status per hop, and `--json` includes it.

## Compatibility and risks

- Opt-in, and off by default; the TLS bytes, ALPN and certificate pinning are
  unchanged when it is off.
- ECH forces TLS 1.3. Any hop still negotiating 1.2 must keep the plain path;
  the mode is only attached where the hop's configuration already requires 1.3.
- The pinned-SPKI verifier in `warp/session.rs` is orthogonal to ECH (it checks
  the certificate, ECH hides the name) and must stay in place; a test asserts the
  pin still rejects a wrong key with ECH on.
- A new HPKE implementation is security-relevant code. It is client-only, uses
  ring primitives already in the tree, and ships with the RFC 9180 test vectors
  for the AEAD and KDF it uses.

## Effort

M — the plumbing is small, the HPKE suite and the config-fits check are the work,
and the retry path needs a test peer that rejects on purpose.
````

Comment of `Azathothas`, 2026-11-03T13:14:29Z:

````markdown
This issue stays deferred, for these reasons:

- An encrypted ClientHello needs HPKE. The crypto provider of cfrs is ring, which has no HPKE; the HPKE of rustls is in the aws-lc-rs provider (a C build on each of the 8 targets) or in another crate.
- The hops of cfrs that matter are the MASQUE front door and the WARP API. Neither has published an ECH config that cfrs can use, so ECH would change nothing on them today.
- The owner decided to leave the censorship set alone, except for what is cheap. The cheap part is done: the ClientHello of the MASQUE connection can be split into records (#135, https://github.com/Azathothas/cfrs/commit/b811b8e), and the session can go over HTTP/3 or WireGuard (#157, #152).

Reopen the work when a hop that cfrs uses publishes an ECH config.
````

Comment of `Azathothas`, 2026-11-04T15:52:01Z:

````markdown
Status at `v0.3.0-beta.12`: no change. ECH stays deferred: ring has no HPKE, and no hop of cfrs publishes an ECH config (owner ruling of 2026-11-04, `docs/decisions.md`). The issue stays open.
````

Comment of `Azathothas`, 2026-11-23T08:58:16Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-14`). ECH is implemented and tested in `pod-tls` (`hard (code ready)`), while no Cloudflare WARP or tunnel hop currently publishes `ech=` in HTTPS DNS records. Kept open.
````

<a id="222"></a>

### #222: crates.io: the workspace version is still 0.3.0-beta.11, so the stable publish lands as a prerelease, and the beta dependency req cannot match a stable pod-netns

Opened 2026-11-04T02:26:21Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:14:58Z.
Entries: T-006.

````markdown
## Summary

Issue 161 tracks the crates.io publish. Two version facts in `Cargo.toml` will make the first stable publish come out wrong unless both change in the same commit:

1. **The workspace version is a prerelease.** `[workspace.package] version = "0.3.0-beta.11"` (`Cargo.toml:33`). crates.io marks any version containing a pre-release identifier as a prerelease: it will not satisfy `^0.3.0` requirements, `cargo install` skips it unless `--version` names the prerelease, and the docs.rs badge renders "pre-release". The first stable after `0.3.0-beta.x` should be **`0.3.0`** in the same 0.3.0 slot, not a jump to 1.0.0.

2. **The internal dependency req is a prerelease and cannot match a stable.** `pod-netns = { path = "crates/pod-netns", version = "0.3.0-beta.11" }` (`Cargo.toml:40`). A req of `^0.3.0-beta.11` matches only prerelease versions of `pod-netns`. If `pod-netns` publishes `0.3.0` while the root still requires the beta req, resolution on crates.io fails. Both crates use `version.workspace = true`, so one edit of the workspace version plus this dep req moves both to `0.3.0` together.

Verified with `cargo publish --dry-run` (green, but it does not catch either problem — the prerelease marking and req resolution happen at upload time).

## Dev work

- Set the workspace version to `0.3.0` and the dep req to `"0.3.0"` in the same commit (one edit each; every member uses `version.workspace = true`).
- Note for the release notes: users who pinned `=0.3.0-beta.11` in their own manifests must move to `0.3.0`.
````

Comment of `Azathothas`, 2026-11-04T15:52:04Z:

````markdown
Status at `v0.3.0-beta.12`: the version is `0.3.0-beta.12`. The change to a stable version of the workspace and of the `pod-netns` dependency is a step of the first stable release (`docs/maintenance.md`, Release). The issue stays open until that release (owner ruling of 2026-11-04, `docs/decisions.md`).
````

Comment of `Azathothas`, 2026-11-23T08:58:20Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-30`). Bare `cargo install` skips prereleases, and `podcrates` crates (including `pod-netns`) must publish before `podnet`. Kept open until the first stable release.
````

<a id="224"></a>

### #224: crates.io: the crate name cfrs is registered to another project, so the publish needs a package name decision first

Opened 2026-11-04T02:26:54Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:11:06Z.
Entries: T-016.

````markdown
## Summary

Follow-up to issue 161 with the current state of the registry, because the first stable publish will otherwise fail at upload time (a name collision is not caught by `cargo publish --dry-run`):

```console
$ curl -s https://crates.io/api/v1/crates/cfrs | python3 -m json.tool | head -8
{
  \"crate\": {
    \"id\": \"cfrs\",
    \"name\": \"cfrs\",
    \"updated_at\": \"2024-04-14T…\",
    \"newest_version\": \"1.1.0\",
    ...
```

The name `cfrs` is a different, older crate (created 2024-04-14, v1.1.0). The publish needs one of:

- a new package name (the binary can stay `cfrs` via `[[bin]] name = \"cfrs\"` — the package name and the bin name are independent),
- or a name transfer through crates.io support (slow, uncertain).

Whatever the choice, `README.md` install text, `src/main.rs` program-name strings, and the `pod-netns` README cross-references should be checked in the same commit. Issue 161 keeps the overall tracking; this one is the decision that blocks it.

## Dev work

Pick a package name (e.g. `cfrs-cli`, `cloudflare-tunnel-rs`, …) and set it as `[package] name` while keeping `[[bin]] name = \"cfrs\"`, or open the transfer request with crates.io support before tagging the stable release.
````

Comment of `Nemo-010`, 2026-11-04T02:48:27Z:

````markdown
One more item for the same commit, whichever name is chosen: the README has no crates.io install section at all (only "Build"). The `cargo install <name>` / `cargo add` lines and the docs.rs badge depend on the package name, so they should land together with the rename.
````

Comment of `Azathothas`, 2026-11-04T15:52:05Z:

````markdown
Status at `v0.3.0-beta.12`: no package name yet. The name `cfrs` on crates.io belongs to another project. The choice of a name is a step of the first stable release (`docs/maintenance.md`, Release; owner ruling of 2026-11-04, `docs/decisions.md`). The issue stays open.
````

<a id="378"></a>

### #378: `doctor --agent` names the index host of each tool, so a host that serves the index and not the files reports `ok`

Opened 2026-11-07T12:26:11Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:26:27Z.
Entries: T-182.

````markdown
## Problem

`podnet doctor --agent` prints one row for each tool and one mark for each path
(`src/agent.rs:41-84`, `TASKS`; the table at `src/agent.rs:491-506`). Each row is one
`Check::Tls` handshake (`src/agent.rs:33-46`, `Check`), and the row is `ok` when that
handshake completes against the public roots.

Three of the seven rows name a host that serves the tool's index, and the tool's files
come from another name. The other two rows are listed for contrast, because the index and
the files are one host there:

| row | host that is checked | host that serves the download |
| --- | --- | --- |
| `pip (pypi.org)` | `pypi.org` (`src/agent.rs:55-59`) | `files.pythonhosted.org` |
| `cargo (crates.io)` | `index.crates.io` (`src/agent.rs:67-71`) | `static.crates.io` |
| `docker pull` | `registry-1.docker.io` (`src/agent.rs:79-83`) | the redirect target of the registry's blob answer (`production.cloudfront.docker.com` today) |
| `npm` | `registry.npmjs.org` (`src/agent.rs:61-65`) | the same host |
| `go modules` | `proxy.golang.org` (`src/agent.rs:73-77`) | the same host |

So a host whose path reaches the index and not the files gets three green rows and a
report that tells the user the package managers work. The first `pip download` then
fails on a name that no row names.

## Why it matters

This report exists to answer one question before any other work: what dev work can do on
this host, and the command to run (`src/agent.rs:1-14`). Its rows are what the user acts
on, and the `--agent` report is also what `podnet doctor --agent` prints in a bug report.

The three failing rows are not hypothetical: the index and the file host are separate
names in each case, they are resolved and reachable separately, and a proxy allow list,
a DNS policy or a WARP route that covers one and not the other is an ordinary
configuration. The evidence below is one request per tool, and each answer names the
other host.

## Evidence / reproduction

The index answers with the URL of the files:

```sh
curl -s https://index.crates.io/config.json
```

```json
{
  "dl": "https://static.crates.io/crates",
  "api": "https://crates.io"
}
```

```sh
curl -s https://pypi.org/simple/requests/ | grep -o 'https://files.pythonhosted.org[^"#]*' | head -1
```

```text
https://files.pythonhosted.org/packages/ba/bb/dfa0141a32d773c47e4dede1a617c59a23b74dd302e449cf85413fc96bc4/requests-0.2.0.tar.gz
```

The registry answers a blob request with a redirect to another name:

```sh
T=$(curl -s "https://auth.docker.io/token?service=registry.docker.io&scope=repository:library/alpine:pull" | jq -r .token)
D=$(curl -s -H "Authorization: Bearer $T" -H 'Accept: application/vnd.oci.image.manifest.v1+json' \
    https://registry-1.docker.io/v2/library/alpine/manifests/3.20 | jq -r .layers[0].digest)
curl -s -o /dev/null -D - -H "Authorization: Bearer $T" \
    "https://registry-1.docker.io/v2/library/alpine/blobs/$D" | grep -iE '^(HTTP|location)'
```

```text
HTTP/2 307
location: https://production.cloudfront.docker.com/registry-v2/docker/registry/v2/blobs/sha256/...
```

Nothing in the code compares a row with a second host, and no row is `ok` only when both
hosts answer. `Check::Tls` (`src/agent.rs:33-46`) holds one host and one port.

## Affected code path

- `src/agent.rs:41-84` - `TASKS`, the seven rows and their hosts.
- `src/agent.rs:33-46` - `Check::Tls`, one TLS handshake for each row.
- `src/agent.rs:371-406` - the rows are built by one probe of each task on each path.
- `src/agent.rs:491-506` - the printed table, which is what the user reads.
- `src/services.rs:1-6` - the module contract: the services of other parties are data of
  `pod-services`, and "a missing service or fact here is a defect of that set".

The second half of this defect is that none of these seven hosts is a service of
`pod-services`, although one of them already is a value there: `registry-1.docker.io` is
the endpoint `registry` of `docker-hub-registry`
(`crates/pod-services/services/docker-hub-registry.toml`, the `[[endpoint]]` block). The
inventory that T-048 took of this repository lists the `1.1.1.1` use of this file
(`docs/research/services/podnet.md:39,136`) and does not list `TASKS`, so the row was
neither moved nor recorded as staying.

## Suggested fix

1. Split each row's target into the pair that the tool uses: the index host and the file
   host, as two targets of the same row, and mark the row `ok` only when both answer.
   `npm` and `go modules` keep one target each, because their payload comes from the same
   host. The pip row becomes `pypi.org` and `files.pythonhosted.org`; the cargo row
   `index.crates.io` and `static.crates.io`; the docker row `registry-1.docker.io` and the
   host of its redirect, which the probe can read from the 307 of a blob it asks for, so
   that a change of the CDN needs no new release.
2. Move the hosts into `pod-services` as endpoints with their sources, one service for
   each party or one `services` service of the kind the other files use, and read them
   here. The docker row then shares the endpoint that `docker-hub-registry` already
   holds, and a watched file covers the row.
3. Say which host failed in the row's words: "pip: index ok, files fail" is the line that
   sends the user to the right place, and it is what `--json` has to carry too.

## Notes

The row names stay as they are, so an existing reader of the table is not surprised: only
the target column gains the second host, and `--json` gains a field for it.

The other two rows are single-host by construction: `github.com` serves both the metadata
and the smart HTTP transfer of a clone, and `github.com:22` is the SSH host.
````

Comment of `Azathothas`, 2026-11-09T23:37:41Z:

````markdown
Done in T-182, commit 9c5eda7: a doctor --agent row is ok only when the index host and the file host answer, and the row names the failed host. Tests: agent::tests::a_failing_file_host_fails_the_row_and_is_named, agent_files::tests.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="379"></a>

### #379: the port of an `http://` proxy URL with no port is 8080 in podnet and 80 in podssh, and the comment that names curl is wrong

Opened 2026-11-07T12:26:12Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:27:06Z.
Entries: T-183.

````markdown
## Problem

The same environment variable, read by two binaries of this project, gives two different
ports for a proxy URL that names none:

```rust
/// The port of an `http://` proxy URL with no port, as in curl.
pub const HTTP_PORT: u16 = 8080;
```

`src/egress.rs:45-46`, used by `rules()` (`src/egress.rs:52-63`, the `http_port` field at
`:58`) and by `parse()` (`src/egress.rs:66`). `podssh` reads the same variables through
`pod_proxy::env::Environment::read` with `Rules::default()`
(`crates/podssh-ws/src/dial.rs:60-67`), and that default is the crate's own constant:

```rust
/// The port of an `http://` proxy URL with no port, as Go and Python's
/// requests read it. A consumer can give another ([`Proxy::parse_with`]).
pub const HTTP_PORT: u16 = 80;
```

`PodUtils/podcrates:crates/pod-proxy/src/proxy/parse.rs:19-21`, taken as the default at
`crates/pod-proxy/src/env.rs:141`.

So `HTTPS_PROXY=http://gw` makes `podssh` dial `gw:80` and `podnet` dial `gw:8080`. The
comment on the podnet constant says "as in curl", and curl reads a missing proxy port as
1080:

```text
If the port number is not specified in the proxy string, it is assumed to be 1080.
```

curl's manual, `--proxy` (`https://curl.se/docs/manpage.html`).

Three answers, one variable: 80 in podssh, 8080 in podnet, 1080 in curl. The comment that
justifies the podnet value names a program whose value it is not.

## Why it matters

A proxy URL without a port is the ordinary way to write one, and the two binaries are
used on the same host with the same environment: `podssh` to reach a host, `podnet` to
carry a tunnel or a sandbox through the same proxy. When the proxy does not listen on the
port that the binary chose, the failure is a connect refusal or a timeout at the proxy
hop, and the message names a port that the user never wrote. The user then reads the
comment, believes curl's behaviour was reproduced, and looks for the fault in the proxy.

The value is also the one that a reader of the code uses to decide what the project
promises: `pod-proxy` documents 80 as Go's and Python's answer and offers the field for a
consumer that wants another (`crates/pod-proxy/src/env.rs:110-141`), so the difference is
a decision that was made twice, in two places, with two rationales, and one of the two
rationales is false.

## Evidence / reproduction

The two constants and the two call sites:

```sh
grep -n "HTTP_PORT" src/egress.rs
sed -n 19,21p ../podcrates/crates/pod-proxy/src/proxy/parse.rs
sed -n 60,67p ../podssh/crates/podssh-ws/src/dial.rs
```

The behaviour, without a proxy: `podnet status` gives the proxy that the process chose as
`"address": "HOST:PORT"` (`src/status.rs:18-25`), so a value with no port shows the port
that the parser gave it. `src/egress.rs:461,475`
hold the unit tests of the same value, so the port is testable without a network:

```text
("proxy.example", HTTP_PORT)
assert_eq!(parse("http://127.0.0.1").unwrap().port, HTTP_PORT);
```

curl's value is quoted above from its manual; the sentence is the first line of the
description of `--proxy`.

## Affected code path

- `src/egress.rs:45-46` - `HTTP_PORT = 8080` and the comment "as in curl".
- `src/egress.rs:52-63` - `rules()`, which passes it as `http_port`.
- `src/egress.rs:66` - `parse()`, which passes it to `Proxy::parse_with`.
- `src/egress.rs:461,475` - the tests that hold the value.
- `PodUtils/podcrates:crates/pod-proxy/src/proxy/parse.rs:19-21` - the crate's value, 80,
  with its own comment.
- `PodUtils/podcrates:crates/pod-proxy/src/env.rs:141` - `Rules::default()` takes 80.
- `PodUtils/podssh:crates/podssh-ws/src/dial.rs:60-67` - podssh reads the variables with
  that default.

## Suggested fix

1. Choose one value for the project and write the reason once. The crate's 80 is the value
   that Go and Python's `requests` use, and it is what `podssh` already does, so a consumer
   that wants another should have to say why in one place. If 1080 is wanted because curl
   is the reference, then both binaries take 1080 and the crate's comment changes with
   them; either way the two binaries agree.
2. If the two consumers keep different values on purpose, the podnet comment has to name
   the reason that is true. "As in curl" is not it: curl uses 1080, and the sentence in
   its manual is the one to quote if curl is the reference.
3. Add the case to the tests of both consumers: one `http://` proxy URL with no port, one
   expected port, and a comment that names the program whose behaviour the value follows.
   The podnet tests at `src/egress.rs:461,475` already parse such a URL; they assert the
   constant rather than a number, so they cannot catch a change of the constant.

## Notes

The same question applies to a `socks5://` URL with no port, where the crate uses 1080
(`crates/pod-proxy/src/proxy/parse.rs:24`) and curl uses 1080 too, so that pair agrees
already. The defect is the `http://` pair alone.

A proxy URL with no port is also the case that `NO_PROXY` entries are compared with
(`src/egress.rs:60`, `no_proxy_ports`), so a change of the value moves which entries
exclude a target. That is a second reason to have one value: the two binaries should not
disagree about which targets skip the proxy either.
````

Comment of `Nemo-010`, 2026-11-07T13:54:27Z:

````markdown
A third answer for the same URL, found after filing: `podssh`'s `--via` road takes an `https://` proxy and uses 443 for a URL with no port (`crates/podssh-ws/src/via/mod.rs:35`, `DEFAULT_PORT`, applied at `:152`).

That value is right for a TLS door, so it does not change the fix here. It does narrow the wording: the three values are 80 for a cleartext CONNECT proxy (`pod-proxy`'s default, which `podssh` reads), 8080 for the same form in `podnet` (`src/egress.rs:46`), and 443 for the TLS form in `via`. The `http://` pair is the one that has to agree; the `https://` pair has one value and it is not in question.
````

Comment of `Azathothas`, 2026-11-09T23:37:42Z:

````markdown
Done in T-183, commit cca2e0a: an http:// proxy URL with no port uses the default port of pod-proxy (80). Tests: egress::tests.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="380"></a>

### #380: doctor: the relay row is built from `PODNET_RELAY` alone, so `--relay` is ignored twice over and the row names a host the user did not choose

Opened 2026-11-07T12:26:13Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:27:03Z.
Entries: T-184.

````markdown
## Problem

`podnet doctor` prints one row for the relay road (`src/doctor.rs:159-170`). The row is
built from a relay that the doctor constructs itself:

```rust
    // Issue 128: the WebSocket relay is a road of its own (PODNET_RELAY).
    .chain(
        crate::ws_relay::Relay::from_env(None)
            .ok()
            .filter(|r| r.url().starts_with("https://"))
            .map(|relay| Target {
                id: "relay",
                host: relay.host().to_string(),
                port: relay.port(),
                tls: Tls::Web,
            }),
    )
```

`Relay::from_env(None)` reads the variable and nothing else (`src/ws_relay.rs:302-313`):
its argument is `None`, so the variable is the only source, and the default relay stands
in when the variable is unset.

The flag is not a second source, because the flag is not applied on this path at all.
`--relay` and `--transport` are global options (`src/cli/opts.rs:38-48`), and the only
code that acts on them is `TunnelOpts::apply` (`src/cli/opts.rs:129-171`), which sets
`config.transport` and calls `ws_relay::set` for the relay. `apply` has two callers:
`share` (`src/cli/cmd/share.rs:147,343,369`) and `tunnel`
(`src/cli/cmd/tunnel.rs:135`). `doctor` does not call it
(`src/cli/cmd/host.rs:229-258`), so for `podnet doctor` a `--relay` value is parsed and
then dropped.

Two consequences follow:

1. `podnet doctor --relay https://relay.example` prints the row for the default relay
   (`tcp.ssh.relay.ajam.dev:443`) and never for `relay.example`. The row can be `ok`
   while the relay that the user named is unreachable, and the user reads a green row for
   a host that they did not ask about.
2. `podnet doctor --relay http://127.0.0.1:8080` prints no relay row at all: the filter
   `r.url().starts_with("https://")` (`src/doctor.rs:163`) drops a loopback relay, which
   the parser accepts on purpose (`src/ws_relay.rs:113-165`, the `http://` form for a
   loopback host). The road that the user is testing is the one row that is missing.

`podnet doctor` is the command that a user runs when a relay does not work, and
`podnet bug-report --doctor` puts the same table in a report. In both, the relay row is
the only evidence about the relay.

## Why it matters

The relay road is the fallback for a host whose egress allows only TCP 443, and a
self-hosted relay is the documented answer to the default deployment being unreachable
(`src/ws_relay.rs:1-30`, the module comment; the flag's help at `src/cli/opts.rs:44-46`
names "a URL, or a comma list of hosts of one deployment"). A user with a relay of their
own therefore passes `--relay` on every command, including the one that is supposed to
tell them whether the relay answers. The doctor answers about a different relay, and the
answer is not marked as being about a different relay: the row's target column shows the
host that was checked, so the user sees the default host and has to notice that it is not
theirs.

The second consequence is worse in a report: a loopback relay, which is how a relay is
tested before it is deployed, produces a table with no relay row, and nothing says that
the row was dropped rather than passed.

The wider shape of the defect is not the doctor's: a global option that only two of the
commands apply is a trap for every other command that accepts it. `doctor` is where it
shows, because the doctor prints what it checked.

## Evidence / reproduction

Static, from the tree:

```sh
grep -n "fn apply" src/cli/opts.rs                  # 129: the only reader of --transport
sed -n 167,171p src/cli/opts.rs                     # set() only inside apply()
grep -rn "\.apply(" src/cli                        # share.rs:147,343,369 and tunnel.rs:135
sed -n 159,170p src/doctor.rs                       # the row, built with from_env(None)
sed -n 229,258p src/cli/cmd/host.rs                 # doctor(), which never calls apply()
```

The row, when a binary of this commit is built:

```sh
podnet doctor --relay https://relay.example --json | jq '.paths[] | select(.id=="relay")'
podnet doctor --relay http://127.0.0.1:8080 --json | jq '[.paths[] | select(.id=="relay")] | length'
```

The first prints the target of the default relay, not `relay.example`, because
`from_env(None)` never sees the flag; the second prints `0`, because the `https://` filter
drops the row. Both follow from the lines quoted above; neither needs a live relay.

The doctor's own tests do not cover either case: the row is built inside `targets()`
(`src/doctor.rs:111-172`), which takes no argument, so no test can pass a relay to it.

## Affected code path

- `src/doctor.rs:111-172` - `targets()`, which takes no argument and builds the relay
  row from the variable.
- `src/doctor.rs:159-170` - the relay row, `Relay::from_env(None)` and the `https://`
  filter.
- `src/ws_relay.rs:302-313` - `from_env`, which reads `PODNET_RELAY` and the token
  variable.
- `src/cli/opts.rs:38-48` - `--transport` and `--relay`, global, with
  `env = "PODNET_RELAY"`.
- `src/cli/opts.rs:129-171` - `apply`, the only code that acts on the two flags, and the
  `ws_relay::set` call at `:167-171`.
- `src/cli/cmd/share.rs:147,343,369`, `src/cli/cmd/tunnel.rs:135` - the four callers.
- `src/cli/cmd/host.rs:229-258` - `doctor()`, which calls `podnet::doctor::run` with
  `Options::default()` and passes no relay.

## Suggested fix

1. Pass the relay into the doctor instead of letting it read the environment: add the
   relay to `podnet::doctor::Options` (or give `targets()` a parameter), and have
   `doctor()` pass the value of `--relay`. The flag is already parsed for every command
   (`src/cli/opts.rs:44-48`), so the value is there to pass.
2. Make the two flags apply to every command that accepts them, or stop accepting them
   where they are ignored. A global option that two commands honour is a trap: the next
   command that grows a road row hits the same silence. `apply` is the one place that
   knows both flags, so a single call before the dispatch, or a `conflicts_with` on the
   commands that do not use them, removes the class.
3. Keep the row for a loopback relay and mark it. The `https://` filter exists because a
   `Tls::Web` check of a plain `http://` host would fail for the wrong reason; a row of
   its own, with the plain transport and the words "loopback relay, no TLS", says what was
   checked instead of dropping the road.
4. Add a test that calls `targets()` with a relay of each form and asserts the row's host
   and port, so that the flag's path is held by a test and not only by the CLI.

## Notes

The `warp-api`, `api` and `masque` rows (`src/doctor.rs:113-158`) read their hosts from
`pod-services` and cannot be overridden; those rows are correct, because no flag names
those hosts. The relay is the one road whose host the user can replace, and it is the one
row that does not follow the replacement.

`--transport relay` is in the same position: `doctor` reports a relay row only when the
environment names one, so a user who selects the relay road on the command line sees a
table that does not mention the road they selected.
````

Comment of `Azathothas`, 2026-11-09T23:37:44Z:

````markdown
Done in T-184, commit aff90d5: the doctor relay row follows --relay, and a loopback relay keeps its row. Tests: doctor::targets::tests::the_relay_row_follows_the_given_relay, the_targets_hold_the_given_relay.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="384"></a>

### #384: net proxy: the client handshake has no deadline, so an idle client holds its task for the life of the process

Opened 2026-11-07T15:56:30Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:27:27Z.
Entries: T-061, T-185.

````markdown
## Problem

`handle_connection` reads everything a client sends before the first byte of the tunnel with no time limit on any of it. The first byte comes from `reader.fill_buf().await` (`src/vnet/proxy.rs:85`), the SOCKS5 greeting and request from `socks::socks5_read_request` (`src/vnet/proxy.rs:91`), and the HTTP `CONNECT` head from `socks::http_read_connect` (`src/vnet/proxy.rs:95`). None of the three is wrapped in a timeout, and none of the readers they call has one of its own: `socks5_read_request` (`crates/podnet-netns/src/socks.rs:61-128`) blocks in `read_exact` on the greeting, the methods, the request header and the address, and `http_read_connect` (`crates/podnet-netns/src/socks.rs:170-187`) only delegates to `http_read_request_auth`, which reads one byte at a time until it sees `\r\n\r\n` or the 64 KiB `MAX_HEADER` (`:214-244`, the cap at `:218`).

The one bound in the function does not cover this. `CLIENT_TIMEOUT` is declared at `src/vnet/proxy.rs:74` with the comment "How long one proxied client connection may take, end to end" (`src/vnet/proxy.rs:71-74`), and it is applied at `src/vnet/proxy.rs:132-133`, around `tokio::io::copy_bidirectional` only. That is, the deadline starts after the request has been parsed, resolved, dialled and answered. A client that connects and then says nothing, or sends one byte of a greeting and stops, never reaches line 132.

The accept loop makes the unbounded read reachable without limit. `serve` spawns one task per accepted connection with no cap on either listener (`src/vnet/proxy.rs:274-276` for TCP, `src/vnet/proxy.rs:291-293` for the unix socket), and `handle_connection` is the whole of that task.

The tailnet front door has the same shape. `handle_client_within` (`crates/podnet-netns/src/tailscale.rs:368-448`) reads the first byte at `:377`, the SOCKS5 greeting at `:383` and the `CONNECT` head at `:387`, again with no deadline. It does bound the dial to tailscaled, `tokio::time::timeout(dial_timeout, dialer.dial(&host, port))` at `:399`, and the copy at `:419-422`, and neither bound reaches the request reads.

The WARP door already solves this. `REQUEST_LIMIT` is 30 seconds at `src/warp/proxy.rs:612`, with the comment "a client that sent nothing held its task for ever" at `src/warp/proxy.rs:610-611`, and it wraps the first byte at `:628-630`, the SOCKS5 request at `:657-661` and the HTTP request at `:703-706`.

## Why it matters

Every connection the `net proxy` listener accepts is unauthenticated. The door offers only the no-auth SOCKS5 method (`crates/podnet-netns/src/socks.rs:82-90` answers `0xff`, the write at `:86`, to a client that offers user and password), `ProxyArgs` has no credential flag at all (`src/cli/cmd/net/mod.rs:134-189`), and `http_read_connect` discards the `Proxy-Authorization` value that `http_read_request_auth` parses (`crates/podnet-netns/src/socks.rs:170-187` against `:214-244`). A TCP listener is a documented form of the command (`docs/virtual-network.md:129`).

So on a host that permits a TCP bind, any client that can reach the listener can open connections and send nothing. Each one keeps a task, a socket and an `Arc<NetStack>` for as long as the process runs, and the 300 second constant never applies to it. The count is limited only by the process file descriptor limit and by memory. The same is true of the unix listener for any process of the same user, which is the whole point of a front door on a host where one user runs several programs.

## Evidence

Read from the code at `c52b8e0`. No live run reaches this defect: the probes that need no account (`net --help`, `net doctor`, `net addresses`, `net proxy --help`) never open a client session, and the defect is in the session setup.

What the code says, verbatim:

```rust
// src/vnet/proxy.rs:71-74
/// How long one proxied client connection may take, end to end. A client that
/// opens a connection to the front door and then says nothing holds a task and
/// an origin socket until this expires.
const CLIENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

// src/vnet/proxy.rs:85, :91, :95 (inside handle_connection)
let first = match reader.fill_buf().await { ... };
match socks::socks5_read_request(&mut reader).await { ... }
} else if let Ok(request) = socks::http_read_connect(&mut reader).await {

// src/vnet/proxy.rs:128-135 (the only place CLIENT_TIMEOUT is used)
let _ = tokio::time::timeout(
    CLIENT_TIMEOUT,
    tokio::io::copy_bidirectional(&mut reader, &mut remote),
)
.await;
```

What a run would have to show, on any Linux host with the binary built:

```sh
podnet net proxy --listen unix:/tmp/deadline.socks --run-for 90 &
python3 - <<'EOF'
import socket, time
for _ in range(8):
    s = socket.socket(socket.AF_UNIX)
    s.connect("/tmp/deadline.socks")
    time.sleep(60)          # no byte is ever sent
EOF
```

Eight idle clients add eight tasks that never finish, and none of them is closed by `CLIENT_TIMEOUT`. Sending `b"\x05"` and then stopping, a partial greeting, has the same effect, because `read_exact` on the remaining greeting byte never returns. With `--listen tcp://127.0.0.1:1080` the same test runs from any client on the network, with no credential asked for.

## Affected code path

- `src/vnet/proxy.rs:85` the first byte of a client, read with no deadline.
- `src/vnet/proxy.rs:91` the SOCKS5 greeting and request, read with no deadline.
- `src/vnet/proxy.rs:95` the HTTP `CONNECT` head, read with no deadline.
- `src/vnet/proxy.rs:74` and `:132-133` the one deadline in the function, applied after the request is answered.
- `src/vnet/proxy.rs:274-276` and `:291-293` the accept loops, one uncapped task per connection.
- `crates/podnet-netns/src/socks.rs:61-128` and `:214-244` the readers themselves, with no deadline parameter.
- `crates/podnet-netns/src/tailscale.rs:377`, `:383`, `:387` the same three reads in the tailnet door.
- `src/warp/proxy.rs:612`, `:628-630`, `:657-661`, `:703-706` the working precedent, with its reason in the comment at `:610-611`.

## Suggested fix

1. Put one deadline around the whole negotiation, not around the copy. In `handle_connection`, wrap the first byte read, the request read, `resolve_target` and `net.connect` in a single `tokio::time::timeout` with a named constant, and keep `CLIENT_TIMEOUT` for the copy that follows it. Rename the constant or its comment so it no longer claims to cover the whole connection.
2. Do the same in `crates/podnet-netns/src/tailscale.rs:368-448`, which already bounds its dial at `:399` and its copy at `:419-422`, and needs only the request side.
3. Share the constant with `src/warp/proxy.rs:612` (`REQUEST_LIMIT`), so the doors of the repository have one number and one name. `TODO/adapters.md` records the single door as T-061, and the deadline belongs in that door rather than in four copies.
4. On expiry, answer the client before dropping it: a SOCKS5 reply with `0x04` (`REP_HOST_UNREACHABLE`, `crates/podnet-netns/src/socks.rs:30`) or an HTTP `504` with a body, using the `fail_with` helper at `src/vnet/proxy.rs:171-190`. A silent close leaves a client waiting on a socket that will never answer.
5. Add a cap on the accept loops, or at least a counter of live client tasks, so an operator can see how many are held. `src/vnet/stack.rs:642-648` (`SocketCount::live` and `peak`) is the shape used elsewhere for exactly this question.

## Acceptance criteria

- A client that connects to `net proxy` and sends nothing is closed within the new deadline, and the close is visible as a SOCKS5 error or an HTTP status rather than a silent drop. This fails today: the task lives until the process exits.
- A client that sends one byte of a SOCKS5 greeting and stops is closed within the new deadline. This fails today.
- A client that sends a `CONNECT` head with no terminating blank line is closed within the new deadline. This fails today.
- A normal request through the door still works and is still bounded by `CLIENT_TIMEOUT` afterwards.
- The same three cases pass for `net tailscale` on its own listener.
- A unit test in `src/vnet/proxy.rs` drives `handle_connection` over a duplex, writes nothing, and asserts the answer and the elapsed time, in the shape of the existing `ask` helper at `src/vnet/proxy.rs:363-382`.

## Notes

- `TODO/adapters.md` T-061 records one front door over a dialer for `warp proxy`, `pod --serve`, `net proxy` and `net tailscale`. The deadline is part of that door. This body is filed because the defect exists today in two of the four doors and the comment at `src/vnet/proxy.rs:71-74` already claims a bound the code does not provide.
- Client authentication for the door is recorded in the same entry and is not re-filed here. The deadline is what stands between an unauthenticated listener and an unbounded task count, so it is worth landing on its own.
- Not covered: the dial side of the door, where only `wait_established` wraps in `CONNECT_LIMIT` (`src/vnet/proxy.rs:149`) and `net.connect` at `:112` is unwrapped, and the switch link, which has its own bounds problem.
- The 64 KiB cap in `http_read_request_auth` (`crates/podnet-netns/src/socks.rs:214-244`, the cap at `:218`) does bound the memory of a slow HTTP client, so the deadline here is about tasks and sockets rather than about an unbounded buffer.

Verified against `main` at commit `c52b8e0`.
````

Comment of `AvalynSouvlaki`, 2026-11-13T16:25:35Z:

````markdown
Each entry of this issue is done.

- T-185 (the deadline of the opening): commit e0daff1. The doors of `net proxy`, `net tailscale` and `pod --serve` read the opening with `REQUEST_LIMIT` (30 s, `crates/podnet-netns/src/opening.rs`). On expiry the client gets SOCKS5 code 4 or HTTP 504. Tests: `opening::tests::no_byte_ends_with_a_504`, `one_socks_byte_ends_with_code_4`, `a_connect_head_without_a_blank_line_ends_with_a_504`.
- T-061 (one front door): commits 83c9042, 3ff567a, 5e45e88, 3cf0da0, 294d2df, 1ca1f9d and 6cba9b1. `net proxy`, `net tailscale` and `pod --serve` serve their clients with `Door`: the cap of 1024 live clients and the deadline of 30 s for the request. Tests: `cargo test -p podnet-netns --lib` (7 new `front_door_*` tests, 2 `frontdoor::tests::the_pod_door_*`), `cargo test -p podnet-vnet --lib proxy` (`the_proxy_is_the_door_over_the_stack`), `cargo test -p podnet-netns --lib tailscale`. Later, 3855573 adds the door over the network `warp`.
- CI: run 43382314031 (ci.yml) at 9583ea3, which holds each commit above except 3855573: success.
````

<a id="385"></a>

### #385: net tailscale: the unix listener deletes the listen path before it binds, taking over a live socket and a regular file

Opened 2026-11-07T15:56:31Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:27:28Z.
Entries: T-186.

````markdown
## Problem

`bind_unix` in the tailnet front door removes whatever is at the listen path and then binds its own socket:

```rust
// crates/podnet-netns/src/tailscale.rs:355-359
#[cfg(unix)]
fn bind_unix(path: &Path) -> Result<tokio::net::UnixListener> {
    let _ = std::fs::remove_file(path);
    crate::listen::bind_private(path).with_context(|| format!("binding unix:{}", path.display()))
}
```

Every other unix listener the `podnet` CLI binds calls `crate::net::claim_socket_path(path, false)` first: `src/vnet/proxy.rs:317` (`net proxy`), `src/vnet/switch.rs:372` (`net switch`), `src/warp/proxy.rs:85` (`warp proxy`), `src/cli/cmd/relay.rs:192` (`relay connect`) and `src/cli/cmd/connect.rs:226` (`connect -L`). `claim_socket_path` (`src/net.rs:32-57`) refuses a socket that answers with exit 69, removes a stale socket file, and refuses a file that is not a socket with exit 64. Two listeners inside the netns library do the same `remove_file` plus `bind_private` with no claim (`crates/podnet-netns/src/frontdoor.rs:53-59` and `crates/podnet-netns/src/seccomp.rs:1368-1370`), which is why the claim above is scoped to the CLI.

The rule is written down and the tailnet door is not in the list of commands that follow it. The release note for v0.3.0-beta.12 states: "Each unix socket that cfrs binds has one rule: a live socket is an error (69), a file that is not a socket is an error (64), a stale socket is removed (`net switch`, `net proxy`, `relay connect`, `warp proxy`)" (`docs/releases/v0.3.0-beta.12.md:74-77`). The same rule is a ruling in force, recorded at `docs/decisions.md:22` (2026-11-04, Sockets). `net tailscale` is missing from that sentence and from the behaviour.

## Why it matters

The default listen address is the fixed path `unix:/tmp/podnet-socks.sock` (`src/cli/cmd/net/mod.rs:65`), and `net socksify` exports the same default as `PODNET_SOCKS_PROXY` (`src/cli/cmd/net/mod.rs:82` and `src/cli/cmd/net/shim.rs:106-109`), which is what a preloaded client reads. `/tmp` is a shared directory, so the path is a name any local user can create first.

Two consequences follow, both silent. First, a regular file at that path is deleted with no confirmation, no message and no exit code, so a user who keeps something else at that name loses it. Second, and more likely in practice, a second `podnet net tailscale` on the same path removes the first instance's socket file and binds its own. The first instance keeps running, keeps its `TailscaleProxy` handle and its accept loop, and now accepts nothing, because its listener was unlinked. Its clients move to the second process with no message on either side, and the operator who checks `podnet ps` sees two healthy instances on one path. The `net socksify` environment printed by either instance names the same path, so nothing downstream can tell which process is answering.

## Evidence

Read from the code at `c52b8e0`, plus one measurement on this host (Debian 13, kernel
6.12.113, x86_64) with `podnet` built from `main` at `c52b8e0`. The measurement fixes the
reachable path: `net_tailscale` opens the LocalAPI socket before it calls
`tailscale::serve` (`src/cli/cmd/net/shim.rs:53-59`), so on a host with no reachable
`tailscaled` the command exits 69 before the bind and the listen path is never touched.

```console
$ printf 'keep me\n' > /tmp/tskeep2
$ podnet net tailscale --listen unix:/tmp/tskeep2 --run-for 3
podnet: the LocalAPI socket /var/run/tailscale/tailscaled.sock of tailscaled does not
answer: start tailscaled, or give --socket: No such file or directory (os error 2)
$ echo $?
69
$ ls -la /tmp/tskeep2
-rw-r--r-- 1 agent agent 8 Nov  7 13:24 /tmp/tskeep2
```

The same holds for a live socket at the path: it is still there after the run. The
deletion is therefore reachable only once the LocalAPI answers, which is the normal case
on a host that runs `tailscaled`. The contrast in the code, verbatim:

```rust
// crates/podnet-netns/src/tailscale.rs:355-359  (the tailnet door)
fn bind_unix(path: &Path) -> Result<tokio::net::UnixListener> {
    let _ = std::fs::remove_file(path);
    crate::listen::bind_private(path)...
}

// src/vnet/proxy.rs:316-319  (the net proxy door, same crate family, same job)
fn bind_unix(path: &std::path::Path) -> Result<tokio::net::UnixListener> {
    crate::net::claim_socket_path(path, false)?;
    podnet_netns::listen::bind_private(path)...
}

// src/net.rs:32-57  (the rule, and its exit codes)
/// ... a socket that answers belongs to another process and
/// is refused (exit 69), unless `replace`; a stale socket file is removed;
/// another kind of file is never removed (exit 64).
```

What a run on a host with a logged-in `tailscaled` would show:

```sh
printf 'keep me\n' > /tmp/podnet-socks.sock
podnet net tailscale --listen unix:/tmp/podnet-socks.sock --run-for 30
# the file is gone and the command prints "podnet: proxy unix:/tmp/podnet-socks.sock"
# (expected: exit 64, "unix:/tmp/podnet-socks.sock exists and is not a socket")

podnet net tailscale --listen unix:/tmp/podnet-socks.sock --run-for 300 &
podnet net tailscale --listen unix:/tmp/podnet-socks.sock --run-for 300 &
# both print the same proxy line; only the second serves, and neither says so
# (expected for the second: exit 69, "unix:... is served by another process")
```

## Affected code path

- `crates/podnet-netns/src/tailscale.rs:355-359` `bind_unix`, the unconditional `remove_file` and the bind that follows it.
- `crates/podnet-netns/src/tailscale.rs:334-336` the unix branch of `serve`, the only caller.
- `crates/podnet-netns/src/tailscale.rs:321-326` the TCP branch of the same function, which does keep the bound address, so only the unix branch is wrong.
- `src/cli/cmd/net/shim.rs:53-63` `net_tailscale`, which checks the LocalAPI socket first and so cannot reach the bind on a host with no tailscaled.
- `src/net.rs:32-57` `claim_socket_path`, the rule this call site skips.
- `src/vnet/proxy.rs:317` and `src/vnet/switch.rs:372` the two sibling doors that follow it.
- `docs/releases/v0.3.0-beta.12.md:74-77` the documented list, which omits this command.
- `src/cli/cmd/net/mod.rs:65` the default listen path, in the shared temporary directory.
- `src/cli/cmd/net/mod.rs:82` and `src/cli/cmd/net/shim.rs:106-109` the same default exported to preloaded clients.

## Suggested fix

1. Replace the body of `bind_unix` with `crate::net::claim_socket_path(path, false)?` followed by `bind_private`, exactly as `src/vnet/proxy.rs:316-319` does it. The function is `#[cfg(unix)]` and returns the same type, so the change is local.
2. Keep `bind_private` (`crates/podnet-netns/src/listen.rs:123-129`), which sets mode 0600 on the socket after the bind. Nothing about the permission of the socket is wrong today. Only the claim of the path is.
3. Add the command to the sentence at `docs/releases/v0.3.0-beta.12.md:74-77`, or better, derive the sentence from the call sites so the list cannot drift again.
4. Add unit tests for the three cases in the `src/net.rs` test module at `:347`, which is where `claim_socket_path` lives: a live socket at the path gives exit 69, a regular file gives exit 64, a stale socket file is removed and the bind succeeds. The behaviour is implemented at `src/net.rs:36-57` and has no test of its own; that module covers only the origin dials, so the claim rule is currently untested at every one of its five call sites. The `bind_private` half of the fix, the mode 0600 it sets after the bind, is covered by the tests of `crates/podnet-netns/src/listen.rs:133-225`.
5. Give the TCP bind in `serve` a `Fault` class as well, so a refused TCP listener exits 69 rather than 1. The same gap is described in the `net doctor` listener table issue and the two can land together.

## Acceptance criteria

- `net tailscale --listen unix:PATH` with a regular file at `PATH` exits 64 and leaves the file in place. This fails today: the file is deleted and the command starts.
- `net tailscale --listen unix:PATH` with a live socket at `PATH` exits 69 and leaves the running instance serving. This fails today: the socket is unlinked and the new instance takes the path.
- `net tailscale --listen unix:PATH` with a stale socket file at `PATH` removes it and starts. This already works and must keep working.
- The default path `unix:/tmp/podnet-socks.sock` is bound with mode 0600, as `bind_private` does today.
- The command's `--help` and `docs/virtual-network.md` name the exit codes for the two new refusals.

## Notes

- Issue 281 fixed this class for `net switch` and issue 202 for `connect -L`. The tailnet door kept the older code, which is why it is filed separately rather than as a reopen.
- Issue 306 closed the related question of a predictable path in the shared temporary directory for the pod inbound directory. The default listen path here is a fixed name in the same directory and the same reasoning applies, but the defect above does not depend on another user: it reproduces with one user and two instances.
- Not covered: nothing removes the socket file when the command exits, so a stale file is left behind after every run. That is benign today only because the next start removes it, and it becomes a problem the moment the claim rule above is restored without it.
- `net tailscale` takes no `DetachArgs` (`src/cli/cmd/net/mod.rs:59-72`), so the two-instance case is reachable from one terminal only with `--run-for`, and the `ps` output is what an operator would check first.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:45Z:

````markdown
Done in T-186, commit 864fea6: net tailscale and the front door claim the unix socket path first. Tests: listen::tests::a_claim_refuses_a_live_socket_and_a_file_and_removes_a_stale_socket, net::tests::a_claim_gives_69_for_a_live_socket_64_for_a_file_and_removes_a_stale_one.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="386"></a>

### #386: net proxy --forward: the real dial goes straight to the socket, so the process proxy, NO_PROXY and the resolver chain never apply

Opened 2026-11-07T15:56:32Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:27:48Z.
Entries: T-187.

````markdown
## Problem

`RealTarget::dial` opens the real side of a forward with a bare socket call:

```rust
// src/cli/cmd/net/proxy.rs:165-172
async fn dial(&self) -> std::io::Result<Box<dyn DialStream>> {
    match self {
        Self::Tcp(addr) => Ok(Box::new(tokio::net::TcpStream::connect(addr).await?)),
        #[cfg(unix)]
        Self::Unix(path) => Ok(Box::new(tokio::net::UnixStream::connect(path).await?)),
    }
}
```

Every other outbound connection podnet makes goes through the egress layer. `crate::egress::dial` (`src/egress.rs:180-198`) takes the proxy of the process, which is `--proxy` or `PODNET_PROXY`, else the variables in curl's order, else the proxy of a tool's file (`src/egress.rs:42` for the order, `:96` for the file detection), and it applies `NO_PROXY` through `dialer.proxy_at` (`src/egress.rs:174-176`). `crate::net::dial` (`src/net.rs:116-150`) is the origin path and it resolves a name with `connect_origin` (`src/net.rs:89-114`), which treats `localhost` without a resolver and races the addresses of a name.

`RealTarget::parse` (`src/cli/cmd/net/proxy.rs:150-154`) refuses a name outright, because it parses the value with `SocketAddr::from_str`. That contradicts the command's own help text, which says "REAL is host:port for TCP" (`src/cli/cmd/net/mod.rs:143-145`), and the design document, which says the same (`docs/virtual-network.md:119-120`). The example in the help text uses `127.0.0.1`, which is why the contradiction is easy to miss.

## Why it matters

`net proxy --forward` is the one path in the command that leaves the virtual network and touches the host's network. On the class of host the tool exists for, a host whose only egress is an HTTP or SOCKS5 proxy, the forward cannot reach its target at all: the connect is attempted directly, gets no route, and fails.

The failure is then invisible in the two places an operator looks. The client sees a reset, because the forward aborts the virtual stream when the real dial fails (`src/vnet/proxy.rs:218-220`). The operator sees one line at warn level, `virtual forward could not reach the real service` (`src/vnet/proxy.rs:218`), carrying a raw `std::io::Error` with no hop, no proxy label and no resolver stage. `src/egress.rs:231-257` is the machinery that turns a failed dial into `HOST:PORT through the proxy URL` at the hop `proxy`, and the forward does not use it. The command exits 0 when it is stopped.

The name restriction has its own cost. A forward to `localhost:3000`, to a host name in `/etc/hosts`, or to a name that only the resolver chain of podnet can resolve, is refused at parse time with `bad real address`, even though `connect_origin` handles all three.

## Evidence

Measured on 2026-11-07 on this host (Debian 13, kernel 6.12.113, x86_64) with `podnet`
built from `main` at `c52b8e0`. A TCP echo server listened on `127.0.0.1:39999` and
`podnet net proxy` ran with a dead proxy on the command line:

```sh
podnet net proxy --listen unix:/tmp/pn-forward2.sock \
                 --forward 10.66.0.2:8080=127.0.0.1:39999 \
                 --proxy socks5h://127.0.0.1:1 --run-for 40 &
# a SOCKS5 client connects to /tmp/pn-forward2.sock and asks for 10.66.0.2:8080
```

Observed, with the dead proxy and again with `--no-proxy`, in both runs:

```
greeting: 0500
connect reply: 050000010000000000000   (rep 0x00, success)
echo accepted: yes
echo read: b'ping\n'
```

The real target accepted the connection and read the bytes while the only proxy the
process was given answered nothing, so the dial never reached the egress layer. The two
runs differ in nothing, which is the measurement: `--proxy` has no effect on this dial.

Read from the code, the two dial paths side by side:

```rust
// src/cli/cmd/net/proxy.rs:150-154  (what --forward accepts)
Ok(Self::Tcp(
    value
        .parse()
        .with_context(|| format!("bad real address {value:?}"))?,
))

// src/cli/cmd/net/proxy.rs:165-172  (how it dials)
Self::Tcp(addr) => Ok(Box::new(tokio::net::TcpStream::connect(addr).await?)),

// src/egress.rs:180-198  (what every other command uses)
pub async fn dial(host: &str, port: u16, via: Option<&Proxy>, timeout: Duration) -> Result<BoxedIo>
```

The second half of the claim is the parse, read from the code and run on this host. The
help at `src/cli/cmd/net/mod.rs:143-145` and `docs/virtual-network.md:119-120` both say
`host:port`, and the parser takes only a `SocketAddr`:

```console
$ podnet net proxy --forward 10.66.0.2:8080=localhost:3000 --run-for 1
podnet: bad real address "localhost:3000": invalid socket address syntax
```

A host with a proxy that refuses direct connections sees the first half at full strength:
the forward reaches the target directly, so a policy that is meant to hold on that host
does not hold for this one dial, and the log line names no proxy and no hop.

## Affected code path

- `src/cli/cmd/net/proxy.rs:165-172` `RealTarget::dial`, the direct socket calls.
- `src/cli/cmd/net/proxy.rs:150-154` `RealTarget::parse`, the `SocketAddr` restriction.
- `src/cli/cmd/net/proxy.rs:105-117` the `--forward` loop, which clones the target into the closure and prints the line at `:116` before any dial happens.
- `src/vnet/proxy.rs:195-224` the forward task, including the abort at `:220` and the single warn at `:218`.
- `src/cli/cmd/net/mod.rs:143-145` the help text that promises `host:port`.
- `docs/virtual-network.md:119-120` the design document that promises `host:port`.
- `src/egress.rs:180-198` the dial, and `:231-257` the failure words, neither of which the forward uses.
- `src/net.rs:89-114` `connect_origin`, which resolves names, `localhost` and the address race.

## Suggested fix

1. Change `RealTarget::Tcp` to carry a host and a port rather than a `SocketAddr`, and parse the value with a split that keeps the IPv6 brackets, as `crate::net::split_host_port` does (`src/net.rs:80-84`). That function is private, so the fix either makes it public or inlines the split here. Keep the `unix:` form as it is.
2. Dial through the egress layer. `RealTarget::dial` becomes an async function that calls `crate::egress::dial(&host, port, None, timeout)` and maps the error with `crate::egress::error_of`, or calls `crate::net::connect_origin` when a direct dial is what the operator asked for. `egress::dial` returns `BoxedIo`, which satisfies `DialStream` through the blanket impl at `src/cli/cmd/net/proxy.rs:179-182`, so the closure body is the only change. The `forward` signature at `src/vnet/proxy.rs:195-199` already takes a closure that returns a future of a stream.
3. Give the dial a timeout and name the failure. On error, log at warn with the hop and the proxy label from `crate::egress::failed` (`src/egress.rs:231-257`), so the line reads `10.0.0.5:3000 through the proxy http://127.0.0.1:3128` when a proxy is in play.
4. Decide, and document, whether `--forward` honours `NO_PROXY`. Every other dial does, through `dialer.proxy_at` (`src/egress.rs:174-176`), and a forward to a loopback service is exactly the case where the variables matter.
5. Update the help text at `src/cli/cmd/net/mod.rs:143-145` and `docs/virtual-network.md:119-120` in the same change, so the promised form and the accepted form agree whichever way the decision goes.

## Acceptance criteria

- With `PODNET_PROXY` set to a reachable proxy, `--forward 10.66.0.2:8080=10.0.0.5:3000` reaches the target through the proxy. This fails today: the dial is direct.
- With a name that the host resolver can answer, `--forward 10.66.0.2:8080=localhost:3000` works. This fails today with `bad real address`.
- A forward whose real dial fails produces one log line that names the target, the proxy and the hop, in the words `src/egress.rs:231-257` already produces for every other dial. This fails today: the line carries a bare `std::io::Error`.
- A forward to `unix:/run/app.sock` behaves exactly as it does today.
- A unit test covers the three real-target forms (a literal, a name, a unix path) and the error path, without touching the network.

## Notes

- `TODO/adapters.md` T-056 records the dialer list that includes the egress proxy and the virtual network. The consolidation will fix this by construction. The body is filed because the flag's documented form is wrong today, and because the forward is the only real-network dial in the `net` command tree that a user can trigger by hand and that is meant to reach a target of the operator's choosing. `net proxy --switch tcp://host:port` is the other real dial in the tree, and it connects to the switch at `src/vnet/switch.rs:498-500`.
- The same closure shape is used by the test suite with a duplex (`src/vnet/proxy.rs:329-333`), so the dial change must keep the generic `F: Fn() -> Fut` signature.
- Not covered: the bind side of the forward, which has a separate reporting defect, and the switch link, which has its own bounds and accounting defects.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:46Z:

````markdown
Done in T-187, commit 76d8993: a real target of net proxy --forward may be a name, and the dial error names the hop. Tests: real::tests::a_literal_a_name_a_v6_and_a_unix_path_parse, only_a_target_that_is_not_loopback_uses_the_process_proxy, the_error_words_name_the_target_the_way_and_the_hop.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="387"></a>

### #387: net proxy --forward: the command prints the forward before the virtual listener exists, and a failed bind is one log line

Opened 2026-11-07T15:56:33Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:27:48Z.
Entries: T-188.

````markdown
## Problem

`forward` binds the virtual listener inside a spawned task and hands back a `JoinHandle` at once:

```rust
// src/vnet/proxy.rs:195-213
pub fn forward<F, Fut, S>(net: Arc<NetStack>, virt: VirtAddr, dial: F) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut listener = match net.listen(virt).await {
            Ok(listener) => listener,
            Err(err) => {
                tracing::warn!(%virt, error = %err, "virtual forward could not bind");
                return;
            }
        };
        ...
```

`Proxy::spawn_forwards` (`src/vnet/proxy.rs:240-246`) pushes that handle into a vector and returns. `net_proxy` then prints the forward unconditionally (`src/cli/cmd/net/proxy.rs:105-117`, the print at `:116`):

```rust
proxy.spawn_forwards(net.clone(), virt, move || { ... });
println!("podnet: forward  {virt} -> {}", real.describe());
```

There is no channel back from the task, so the caller cannot learn whether the bind succeeded. `NetStack::listen` refuses an address outside the virtual subnet (`src/vnet/stack.rs:816-821`), an address the ACL denies (`:822-827`) and an address that is already bound (`:828-832`), so a typo in `VIRT`, a duplicate `--forward`, or a forward that collides with the stack's own address or with a `--map` entry all produce a command that reports success.

The sibling flags do not have this shape. `switch::import` (`src/vnet/switch.rs:688-692`) binds its abstract listener synchronously and returns `Result`, so `--import` fails the command with a message before anything is printed. `switch::serve_control` (`src/vnet/switch.rs:549-552`, with the bind inside `serve_control_for` at `:559-561`) binds synchronously too.

## Why it matters

The printed line is the only status the operator gets, and it is printed before the work. `podnet net proxy --forward 8.8.8.8:53=127.0.0.1:53` prints `podnet: forward  8.8.8.8:53 -> 127.0.0.1:53`, starts, serves, and exits 0 when stopped, while nothing listens on `8.8.8.8:53` because that address is outside `10.66.0.0/24`. A client gets a `504` after `CONNECT_LIMIT` (`src/vnet/proxy.rs:143-157`) with the body "no answer from 8.8.8.8:53 in 5 s: no virtual host has this address", which reads as a network problem rather than as a configuration error.

The duplicate case is the common one: two `--forward` flags for the same virtual address, or one `--forward` plus a shim program that binds the same address, gives one working forward and one silent failure with two identical success lines. A script that reads the printed lines, or the ready document that `listen_doc` produces for the proxy listener (`src/cli/cmd/run.rs:217`, called at `src/cli/cmd/net/proxy.rs:120`), concludes the session is up while the service it was started for is not.

## Evidence

Read from the code at `c52b8e0`. No live run was made.

What a run would have to show, on any Linux host with the binary built:

```sh
podnet net proxy --forward 8.8.8.8:53=127.0.0.1:53 --run-for 20
# today: prints "podnet: forward  8.8.8.8:53 -> 127.0.0.1:53", then one log line
#   "virtual forward could not bind", exit 0 at the end of --run-for
# expected: the command refuses the address before it prints, exit 64 or 69

podnet net proxy --forward 10.66.0.2:8080=127.0.0.1:3000 \
                 --forward 10.66.0.2:8080=127.0.0.1:3001 --run-for 20
# today: two identical success lines, one bind failure in the log
# expected: the second --forward is a usage error, exit 64
```

The comparison with the flag that does it right:

```rust
// src/vnet/switch.rs:688-692  (--import: the bind is synchronous, the error is returned)
pub fn import(stack: Arc<NetStack>, addr: crate::vnet::addr::VirtAddr) -> Result<JoinHandle<()>> {
    let listener = abstract_listener(&addr.abstract_name()?)?;
    info!(%addr, "imported a remote address for shim programs");
    Ok(tokio::spawn(async move { ... }))
}
```

## Affected code path

- `src/vnet/proxy.rs:195-213` `forward`, the bind inside the task and the warn that replaces a returned error.
- `src/vnet/proxy.rs:240-244` `spawn_forwards`, which cannot report a bind result.
- `src/cli/cmd/net/proxy.rs:105-117` the `--forward` loop, the unconditional print at `:116`.
- `src/vnet/stack.rs:816-832` the three bind refusals that reach only the log.
- `src/vnet/proxy.rs:218-220` the per-connection failure path, which is a different failure and must keep its own behaviour.
- `src/vnet/switch.rs:688-692` the `--import` shape, synchronous bind with a returned error.
- `src/cli/cmd/net/proxy.rs:70-78` the `--import` and `--control` branches, which print only after a successful bind.

## Suggested fix

1. Change `forward` to return the bind result. Either make it `async` and await the bind before spawning the accept loop, or pass a `oneshot::Sender<io::Result<()>>` and have `net_proxy` await it before printing. The second keeps the current non-blocking signature.
2. In `net_proxy`, await the bind result for each `--forward` before the `println!`, and map the failure by `ErrorKind`: `AddrNotAvailable`, the address is outside the virtual subnet, is `Fault::Usage`; `AddrInUse`, the address is already bound, and `PermissionDenied`, the ACL denies it, are `Fault::Unavailable`. Use the `ResultExt` import that is already at `src/cli/cmd/net/proxy.rs:8`.
3. Print the forward line only after the bind is known to have succeeded, in the same place the `--import` line is printed.
4. Reject a duplicate `VIRT` at parse time, before any bind, so the error names the repeated value.
5. Keep the warn at `src/vnet/proxy.rs:204-206` for the case where the listener dies later, and keep the abort and warn at `:218-220` for the per-connection dial failure, which is a different thing.

## Acceptance criteria

- `--forward 8.8.8.8:53=127.0.0.1:53`, an address outside the virtual subnet, exits with a usage or unavailable code and prints no forward line. This fails today: the line is printed and the exit code is 0.
- Two `--forward` flags with the same `VIRT` exit with a usage code that names the repeated address. This fails today.
- A `--forward` that collides with an address a shim program has already bound is reported at start rather than only in the log. This fails today.
- A valid `--forward` still prints its line and still serves connections, with no added latency at start.
- The number of printed forward lines equals the number of forwards that are actually listening, so a script that counts them is not misled.
- A unit test binds a forward over a duplex and asserts that the reported result reaches the caller, in the shape of the existing tests at `src/vnet/proxy.rs:424-513`.

## Notes

- The same reporting shape is worth checking for `--map`: an entry whose address is outside the subnet is accepted at parse time and only fails when a client asks for the name (`resolve_target` builds the `VirtAddr` at `src/vnet/proxy.rs:37-62` and the subnet check happens later in `connect`).
- Not covered: the real-side dial, which has its own defect, and the exit code of a refused bind, which is 1 today because the `?` at `src/vnet/switch.rs:350-352` and the equivalent in the tailnet door carry no `Fault` class.
- No entry in the `TODO/` tree covers this. It is a reporting defect in one flag, not planned work.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:48Z:

````markdown
Done in T-188, commit 6360717: net proxy --forward reports a failed bind before it prints the forward line. Tests: vnet::proxy::tests::a_forward_outside_the_subnet_returns_the_error, a_second_forward_of_one_address_returns_addr_in_use, cli::cmd::net::proxy::tests::a_repeated_forward_address_is_a_usage_error, a_refused_bind_has_its_class, tests/vnet_proxy_forward.rs.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="388"></a>

### #388: vnet switch: a full peer queue drops packets with no counter, and the switch link queues are unbounded

Opened 2026-11-07T15:56:34Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:37Z.
Entries: T-189, T-190.

````markdown
## Problem

Two bounds are missing on the switch path, and both failures are silent.

The switch side. `Table::forward` hands a packet to a peer with `let _ = peer.try_send(packet);` at `src/vnet/switch.rs:164`, and the flood path for an unknown destination does the same at `:171`. When the peer's channel is full, the packet is dropped and the error is discarded. There is no counter, no log line and no return value. The queue is `mpsc::channel::<Vec<u8>>(PEER_QUEUE)` at `src/vnet/switch.rs:398`, with `PEER_QUEUE` at `:30` set to 1024, and the writer task that drains it (`src/vnet/switch.rs:407-416`) blocks in `write_all` whenever the peer stops reading. The table keeps exactly one counter, at `:138`, for a packet whose source address belongs to another peer, and it is only printed at debug level at `:153`. The struct has no accessor, so nothing outside the module can read it either.

The stack side. `NetStack::over_link` (`src/vnet/stack.rs:1432-1441`) builds its device with `LinkDevice::tunnel(config.mtu)`, whose inbound and outbound queues are unbounded (`src/vnet/device.rs:276-277`) and whose `hold_when_full` is false (`src/vnet/device.rs:285`). The bounded variants exist in the same file: `LinkDevice::tunnel_bounded(mtu, packets)` at `:252-256`, documented for issue 134, and `with_inbound_limit(packets)` at `:262-265`, documented for issue 278. The WARP stack uses both, at `src/warp/ip.rs:454-455`, with `OUTBOUND_PACKETS` at `:140` and `INBOUND_PACKETS` at `:143`. The switch path is the only production user of `over_link` (`src/cli/cmd/net/proxy.rs:41`) and it takes neither bound.

The project's own rule is written at `src/vnet/stack.rs:171-175`: a drop is counted separately from an acceptance "because a drop is not an acceptance, and a counter that silently under-reports is worse than no counter".

## Why it matters

A peer that stops reading loses packets with nothing anywhere in the process saying so. The concrete case is a `net proxy --switch` process whose link pump is blocked writing to the switch socket, which happens whenever the switch is slower than the stack or the switch's own socket buffer is full. TCP recovers by retransmission, so the visible symptom is a transfer that stalls or runs far below the link speed with a clean log. A datagram has no retransmission: a DNS query or a UDP datagram that lands in a full queue is gone, and `vnet::dns` and `UdpSocket` have no way to know.

The unbounded link queues are the other half. While a pump cannot keep up, the stack's outbound queue accepts every packet smoltcp hands it and the inbound queue accepts every packet the pump pushes, so the heap grows with the difference. `tunnel_bounded` was written for exactly this, and it also holds the stack rather than growing the queue (`src/vnet/device.rs:339-343`), which is what turns a slow link into TCP backpressure instead of into memory.

## Evidence

Read from the code at `c52b8e0`. No live run was made.

The drops, verbatim:

```rust
// src/vnet/switch.rs:158-176 (inside Table::forward)
match self.owners.get(&dst).copied() {
    Some(owner) if owner != from => {
        if let Some(peer) = self.peers.get(&owner) {
            let _ = peer.try_send(packet);          // :164  error discarded
        }
    }
    Some(_) => {}
    None => {
        for (id, peer) in &self.peers {
            if *id != from {
                let _ = peer.try_send(packet.clone());   // :171  error discarded
            }
        }
    }
}
```

The two device constructors, and who uses them:

```rust
// src/vnet/device.rs:252-256
pub fn tunnel_bounded(mtu: usize, packets: usize) -> Self {
    let mut device = Self::new(mtu, false);
    device.tx = PacketQueue::bounded(packets);
    device.hold_when_full = true;
    ...
// src/vnet/device.rs:262-265
pub fn with_inbound_limit(mut self, packets: usize) -> Self {
    self.rx = PacketQueue::bounded(packets);
    self
}

// src/vnet/stack.rs:1438-1441  (the switch path takes neither)
let device = if loopback {
    LinkDevice::loopback(config.mtu)
} else {
    LinkDevice::tunnel(config.mtu)
};

// src/warp/ip.rs:454-455  (the WARP path takes both)
let mut device = LinkDevice::tunnel_bounded(config.mtu, OUTBOUND_PACKETS)
    .with_inbound_limit(INBOUND_PACKETS)
```

What a run would have to show, using the existing switch tests as the test rig (`src/vnet/switch/tests.rs:67-68` builds two stacks over a switch):

```sh
# two stacks over a switch, a sender that writes, a receiver that stops reading
# today: the receiver loses data, and no counter in the process reports a drop.
#   NetStack::device_stats() (src/vnet/stack.rs:1547-1549) reports rx_dropped and
#   tx_dropped for the link device, but the switch's own queue has no counter.
# expected: a per-peer drop count, and either a bounded stack queue or a
#   stop-reading backpressure signal to the pump.
```

## Affected code path

- `src/vnet/switch.rs:164` and `:171` the discarded `try_send` errors.
- `src/vnet/switch.rs:30` `PEER_QUEUE`, the 1024 packet bound.
- `src/vnet/switch.rs:394-416` `peer`, the channel and the writer task that blocks on a slow peer.
- `src/vnet/switch.rs:132-140` `Table`, which counts one thing, a packet whose source address belongs to another peer, and has no accessor.
- `src/vnet/stack.rs:1432-1441` `over_link`, the unbounded device.
- `src/vnet/device.rs:252-256` and `:262-265` the bounded constructors that exist and are unused here.
- `src/vnet/device.rs:339-343` the hold-when-full behaviour the switch path does not get.
- `src/warp/ip.rs:140`, `:143`, `:454-455` the WARP stack, which takes both bounds.
- `src/vnet/stack.rs:171-175` the counting rule the switch breaks.
- `src/cli/cmd/net/proxy.rs:41` the only production caller of `over_link`.

## Suggested fix

1. Count the drop. Replace the discarded `try_send` with a match that increments a per-peer counter in `Table`, and log the first drop of each peer at warn with the peer id, the source and destination addresses and the queue depth.
2. Expose the counters. Give `Switch` a snapshot method that returns, per peer, packets sent and dropped, plus the count of packets whose source address belongs to another peer, which exists today. Print the totals when the switch stops, in the shape of the device stats print used elsewhere.
3. Choose a policy for a full queue rather than inheriting the channel's. The cheapest correct one is backpressure: stop reading from the peer whose queue is full, and resume when it drains, which is what a TCP socket does on its own. A bounded queue plus an explicit drop counter is the alternative, and it needs the same counter.
4. Bound the stack side of the switch link. Add the two limits to `StackConfig` with defaults, and have `over_link` build `LinkDevice::tunnel_bounded(config.mtu, config.outbound_packets).with_inbound_limit(config.inbound_packets)`, taking the numbers from the WARP constants as the starting point (`src/warp/ip.rs:140` and `:143`). `src/vnet/stack.rs` is 2103 lines and is in `scripts/size-allow.txt`, where an allowlisted file can only become smaller and `scripts/check-size.py` makes growth a CI fault, so the two fields and their `Default` entries either land with the T-034 split (`TODO/split.md`) or the split comes first.
5. Report the resulting drops through `NetStats::dropped` (`src/vnet/stack.rs:176`) and `DeviceStats::rx_dropped` (`src/vnet/device.rs:29`), so an operator reading `net` status sees the same numbers the WARP path already produces.

## Acceptance criteria

- A switch peer whose queue fills has its drops counted and logged. This fails today: the error is discarded at `src/vnet/switch.rs:164` and `:171`.
- The counter for a packet whose source address belongs to another peer, at `src/vnet/switch.rs:138`, is readable from outside the module. This fails today.
- A stack over a switch link has a bounded outbound queue and a bounded inbound queue, configurable through `StackConfig`. This fails today: `over_link` takes the unbounded device.
- With the bounds in place, a slow peer produces a counted drop or a held packet rather than an unbounded queue, and the numbers appear in the device stats snapshot.
- The existing switch tests still pass, including the 64 KiB transfer with 10 percent drop, 5 percent duplicates and 5 percent reorder described at `docs/virtual-network.md:234-236`.

## Notes

- Issues 134 and 278 closed the same question for the WARP and pod paths. The switch path never took the bound, which is why this is a separate body rather than a reopen.
- `TODO/split.md` T-034 records the split of `src/vnet/stack.rs` and T-048 the extraction of `podnet-vnet`. The limits belong on `StackConfig` before that split, so the new options land with the type rather than after it. `src/vnet/stack.rs` is 2103 lines and allowlisted at that count in `scripts/size-allow.txt`, where an allowlisted file can only become smaller, so fix 4 either lands with the T-034 split or the split comes first.
- Not covered: the loopback device, where an unbounded queue is harmless because both ends are in one process, and the shim's abstract-name path, which has no queue of its own.
- The fault injector at `src/vnet/switch.rs:54-111` counts `dropped`, `duplicated` and `reordered` for the packets a stack sends, and those counters are equally unexposed. The same accessor can carry them.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:49Z:

````markdown
Done in T-189, commit da010b5: the switch counts each packet that it drops, and logs the totals at stop. Tests: vnet::switch::tests::a_full_queue_counts_its_drops.
Done in T-190, commit b40d290: a stack over a switch link has bounded queues, and device_stats() shows inbound drops. Tests: vnet::device::tests::a_link_device_is_bounded_and_counts_its_inbound_drops.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="389"></a>

### #389: net doctor: the listener table omits net switch, net tailscale and relay connect, all of which bind a TCP listener

Opened 2026-11-07T15:56:35Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:41Z.
Entries: T-191, T-192.

````markdown
## Problem

`net doctor` prints a table that answers "which commands need which listener", and the table names three commands. `NEEDS` reads:

```rust
// src/vnet/doctor.rs:91-96
/// Which commands need which listener, and what a UDP result does.
pub const NEEDS: &str = "\
listen(AF_INET): warp proxy --listen tcp://, connect -L tcp://, net proxy
listen(AF_UNIX): warp proxy --listen unix:, connect -L unix://
no listener: tunnel, serve, share and demo (the edge carries each request)
UDP egress: refused makes --protocol auto skip QUIC on UDP 7844; unknown keeps the
  order (the next leg starts after 2 s); PODNET_UDP=off|on|probe sets it
";
```

It is printed by the `Doctor` arm of the `net` command at `src/cli/cmd/net/mod.rs:252-253`, right after the probe table and before the verdict.

Three more commands bind a TCP listener and are not named: `net switch --listen tcp://` (`src/vnet/switch.rs:350-352`), `net tailscale --listen tcp://` (`crates/podnet-netns/src/tailscale.rs:321-322`) and `relay connect --listen tcp://` (`src/cli/cmd/relay.rs:177`). The README uses the switch form as its worked example, at `README.md:903-905`.

The unix line is further from the truth. `net proxy`, `net switch` and `net tailscale` all take a unix listener and all default to one: `unix:/tmp/podnet-vnet.socks` (`src/cli/cmd/net/mod.rs:138`), `unix:/tmp/podnet-vnet.switch` (`:196`) and `unix:/tmp/podnet-socks.sock` (`:65`). `relay connect --listen unix:` accepts the same form (`src/cli/cmd/relay.rs:190-192`). None of them appears on the `listen(AF_UNIX)` line, which names only `warp proxy` and `connect -L`.

`docs/target-environment.md:114` repeats the same claim in a narrower form: "only `warp proxy`, `connect` and `net proxy` need a listener".

## Why it matters

The table is the answer to the first question an operator asks on a restricted host. On a host where `listen(AF_INET)` is refused, which is the host `podnet net` exists for, the table says nothing about `podnet net switch --listen tcp://0.0.0.0:7000`, so the operator runs it with `PODNET_SWITCH_TOKEN` set and gets a bare bind failure with exit 1, because the `?` at `src/vnet/switch.rs:350-352` carries no `Fault` class. The exit-status table promises 69 for "a service or a network path is not available" (`src/exit.rs:89-91`).

On a host where `listen(AF_UNIX)` is refused, the table points the operator at `warp proxy --listen unix:` and `connect -L unix://` as the unix options, when in fact the unix listener is the default for all three `net` server commands and none of them can start. The operator concludes the host is fine for `net switch` because the table did not name it.

## Evidence

Measured on 2026-11-07 on this host (Debian 13, kernel 6.12.113, x86_64) with `podnet`
built from `main` at `c52b8e0`. `podnet net doctor` prints the table as it stands, and the
two rows that name the listeners are the last lines of the capability block:

```console
$ podnet net doctor
...
listen(AF_INET): warp proxy --listen tcp://, connect -L tcp://, net proxy
listen(AF_UNIX): warp proxy --listen unix:, connect -L unix://
no listener: tunnel, serve, share and demo (the edge carries each request)
```

`net switch`, `net tailscale` and `relay connect --listen` are in neither row, although
each of the three binds a TCP listener. What a run would have to show, on a host that
refuses `listen(AF_INET)` (the doctor prints `listen(AF_INET, 127.0.0.1:0)  fail EACCES`):

```sh
podnet net switch --listen tcp://0.0.0.0:7000
# today: "binding tcp://0.0.0.0:7000: Permission denied" and exit 1
# expected: the table names the command, and the exit code is 69
```

The three binds the table omits:

```rust
// src/vnet/switch.rs:350-352          net switch --listen tcp://
let listener = tokio::net::TcpListener::bind(addr)
    .await
    .with_context(|| format!("binding tcp://{addr}"))?;

// crates/podnet-netns/src/tailscale.rs:321-322   net tailscale --listen tcp://
let listener = tokio::net::TcpListener::bind(bind)
    .await

// src/cli/cmd/relay.rs:177            relay connect --listen tcp://
let listener = tokio::net::TcpListener::bind(addr).await?;
```

## Affected code path

- `src/vnet/doctor.rs:91-96` `NEEDS`, the table itself.
- `src/cli/cmd/net/mod.rs:252-253` where it is printed.
- `src/vnet/switch.rs:350-352` the switch TCP bind, with no `Fault` class on its error.
- `crates/podnet-netns/src/tailscale.rs:321-322` the tailnet door TCP bind.
- `src/cli/cmd/relay.rs:177` the relay connect TCP bind.
- `src/cli/cmd/net/mod.rs:138`, `:196`, `:65` the three unix defaults the table omits.
- `src/cli/cmd/relay.rs:190-192` the relay connect unix branch.
- `docs/target-environment.md:114` the same claim in the environment document.
- `src/exit.rs:89-91` the exit-status row that the switch bind does not honour.

## Suggested fix

1. Make the table complete. List every command that takes a `--listen`, on the line for the family it needs, and mark the default form of each. `net proxy`, `net switch` and `net tailscale` each take both families; `relay connect --listen` takes both families with no default.
2. Derive the table from the CLI tree rather than by hand, so it cannot drift again. `src/manual/facts.rs` carries the generated `EXAMPLES`, and a test can walk the `NetCommand` and the other subcommand enums, collect every `--listen` flag and the listener kind its command binds, and compare the result with `NEEDS`.
3. Give the switch TCP bind a `Fault` class so a refused listener exits 69, as `src/exit.rs:89-91` promises and as the sibling doors already do through `claim_socket_path` (`src/net.rs:44-49`).
4. Fix `docs/target-environment.md:114` in the same change, or replace the sentence with a pointer to the printed table.

## Acceptance criteria

- `podnet net doctor` on a host that refuses `listen(AF_INET)` names `net switch --listen tcp://`, `net tailscale --listen tcp://` and `relay connect --listen tcp://` as commands that need it. This fails today.
- The `listen(AF_UNIX)` line names `net proxy`, `net switch` and `net tailscale`, which all default to a unix listener. This fails today.
- A test that walks the CLI tree and the bind sites fails if a command that binds a listener is missing from `NEEDS`. This fails today.
- `PODNET_SWITCH_TOKEN=<token> podnet net switch --listen tcp://0.0.0.0:7000` on a host that refuses the bind exits 69 rather than 1. This fails today.
- `docs/target-environment.md:114` agrees with the printed table.

## Notes

- Issue 173 closed an earlier pass over exit codes that included `net proxy`. The switch and tailnet TCP binds were not part of it, because both were added later.
- The table is a plain string constant, so the completeness test is the part that keeps it true. A generated table is the better fix, but a test that fails today is enough to land first.
- Not covered: the UDP egress line of the same table, which is accurate, and the verdict function at `src/vnet/doctor.rs:103-140`, which reads only the two `bind(AF_INET)` probes and is unaffected by the omission.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:50Z:

````markdown
Done in T-191, commit a1d4666: the listener table of net doctor names each command that listens. Tests: cli::listen_table::each_command_with_a_listen_flag_is_in_the_listener_table, doctor_tells_listen_from_bind.
Done in T-192, commit 56ee2fa: a refused TCP bind exits 69 in each listener command. Tests: net::tests::a_second_bind_on_one_port_exits_69.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="390"></a>

### #390: net proxy --map: the name table reaches the proxy door only, so a shim program and the gateway resolver see none of it

Opened 2026-11-07T15:56:36Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:25Z.
Entries: T-193.

````markdown
## Problem

`--map NAME=ADDRESS` fills one table and that table has one reader. `net_proxy` parses the entries into a `Resolver` (`src/cli/cmd/net/proxy.rs:90-102`) and hands it to `proxy::serve`, where `resolve_target` turns a SOCKS5 domain name or a `CONNECT` name into a virtual address (`src/vnet/proxy.rs:37-62`). Nothing else in the process receives it.

The stack is built with `StackConfig { local_v4: address, ..Default::default() }` (`src/cli/cmd/net/proxy.rs:37-40`), and `dns` defaults to `None` (`src/vnet/stack.rs:119`), so the virtual resolver is never created. `Core::new` builds the DNS service only when `config.dns` is `Some` (`src/vnet/stack.rs:732-742`), and `service_dns` returns immediately when there is none (`src/vnet/stack.rs:1050-1053`). The stack still owns the gateway address, because `Core::new` pushes it onto the interface (`src/vnet/stack.rs:713-731`), so `10.66.0.1:53` is an address with nothing bound to port 53.

The shim's table is empty for the same reason. `net shim` builds `ShimOptions { log, map_loopback, ..Default::default() }` (`src/cli/cmd/net/shim.rs:21-25`), `hosts` defaults to an empty vector (`src/vnet/shim.rs:53`), and `PODNET_VNET_HOSTS` is emitted only when the table is not empty (`src/vnet/shim.rs:82-90`).

The documentation describes the resolver that the command never starts. `docs/virtual-network.md:200-202` says "`vnet::dns::Resolver` answers A and AAAA queries for a name table at `10.66.0.1:53`", and `net addresses` prints the gateway as part of the default address plan (`src/cli/cmd/net/mod.rs:287-291`), which reads as an invitation to use it.

## Why it matters

An operator who runs `podnet net proxy --map web=10.66.0.2 --forward 10.66.0.2:8080=127.0.0.1:3000` gets a name that works in exactly one of the three places a program can ask for it. A client that honours `ALL_PROXY` and sends `CONNECT web:8080` is served, because `resolve_target` consults the table. A shim program that calls `getaddrinfo("web")` fails, because no `PODNET_VNET_HOSTS` is set. A client that sends a DNS query to `10.66.0.1:53` gets no answer from the resolver, because no socket is bound there.

So the flag's promise, and the address plan the command prints, hold for one client type and not for the other two, and the difference is invisible until a program fails to resolve. The fix is small because the pieces all exist: `vnet::dns::Resolver` is complete and tested (`src/vnet/dns.rs:20-31` for the table, `:87-114` for the answers, `:117-135` for the query path), it already parses a hosts-style file (`:57-85`), and it already carries an upstream and a catch-all field (`:26` and `:29`) that nothing sets.

## Evidence

Read from the code at `c52b8e0`. No live run was made.

The three places a name is asked for, and what each one sees today:

```rust
// src/cli/cmd/net/proxy.rs:90-102  (--map fills this)
let mut resolver = Resolver::new();
for entry in &args.maps {
    let (name, address) = entry.split_once('=')...;
    resolver.insert(name.trim().to_ascii_lowercase(), address.trim().parse()...);
}
let mut proxy = podnet::vnet::proxy::serve(net.clone(), listen, resolver, args.port).await?;

// src/cli/cmd/net/proxy.rs:37-40  (the stack gets the default, which is None)
let config = podnet::vnet::StackConfig {
    local_v4: address,
    ..podnet::vnet::StackConfig::default()
};

// src/vnet/stack.rs:732-742  (the service exists only when dns is Some)
let dns = config.dns.clone().and_then(|resolver| {
    let handle = sockets.add(new_udp_socket(&config));
    ...
    Some(DnsService { handle, resolver })
});

// src/cli/cmd/net/shim.rs:21-25  (the shim gets an empty hosts table)
let options = podnet::vnet::shim::ShimOptions {
    log: args.log,
    map_loopback: args.map_loopback,
    ..podnet::vnet::shim::ShimOptions::default()
};
```

What a run would have to show, on any Linux host with the binary built and a service on `127.0.0.1:3000`:

```sh
podnet net proxy --listen tcp://127.0.0.1:1080 --map web=10.66.0.2 \
                 --forward 10.66.0.2:8080=127.0.0.1:3000 &
curl -x socks5h://127.0.0.1:1080 http://web:8080/     # served today
podnet net shim | grep PODNET_VNET_HOSTS              # no line today
LD_PRELOAD=.../libpodnet-vnet.so getent hosts web     # fails today
dig @10.66.0.1 web A                                  # no answer today
```

The third case is the one the documentation sets up: `net addresses` prints the gateway (`src/cli/cmd/net/mod.rs:287-291`) and `docs/virtual-network.md:200-202` says a resolver answers there.

## Affected code path

- `src/cli/cmd/net/proxy.rs:90-102` the `--map` loop and the `Resolver` it builds.
- `src/cli/cmd/net/proxy.rs:37-40` the `StackConfig` for the `--switch` path, with the default `dns`.
- `src/cli/cmd/net/proxy.rs:30-31` the loopback path, which takes `NetStack::loopback()` with no `dns` either.
- `src/vnet/stack.rs:119` `dns: None` in the `Default` implementation.
- `src/vnet/stack.rs:732-742` and `:1050-1053` the DNS service, created only when configured, and a no-op when it is not.
- `src/vnet/proxy.rs:37-62` `resolve_target`, the only reader of the proxy's table.
- `src/cli/cmd/net/shim.rs:21-25` the shim options, with an empty `hosts`.
- `src/vnet/shim.rs:53` and `:82-90` the empty default and the conditional `PODNET_VNET_HOSTS`.
- `src/vnet/dns.rs:26` and `:29`, `:57-85`, `:117-135` the resolver, its hosts-style parser and its query path, all unused by the CLI.
- `docs/virtual-network.md:200-202` the documented resolver at the gateway.
- `src/cli/cmd/net/mod.rs:287-291` `net addresses`, which prints the gateway.

## Suggested fix

1. Build one `vnet::dns::Resolver` in `net_proxy` from the `--map` entries, and pass it as `StackConfig.dns` (`Option<Arc<vnet::dns::Resolver>>`, `src/vnet/stack.rs:99`) and to `proxy::serve` (`Resolver = HashMap<String, IpAddr>`, `src/vnet/proxy.rs:35`). `Resolver::hosts_pairs()` (`src/vnet/dns.rs:138`) builds the HashMap the door takes, so the conversion is one call. One flag, one table, three readers.
2. Add `--map-file PATH` to `net proxy`, parsed with `Resolver::from_lines` (`src/vnet/dns.rs:57-85`), which already reads both `name=address` and hosts-style lines. `--map` stays as the one-entry form.
3. Emit the same table to the shim. Either `net shim` gains a matching `--map` and `--map-file` that fill `ShimOptions::hosts` (`src/vnet/shim.rs:38`), or `net proxy --switch` prints the `PODNET_VNET_HOSTS` line for the shim programs of that stack. The first is the smaller change and keeps `net shim` self-contained.
4. Wire the two resolver fields that exist and are never set: `upstream` (`src/vnet/dns.rs:26`) for an unknown name, and `catch_all` (`:29`) for a single-upstream setup. Decide whether the upstream is a virtual address reached through the stack or the host resolver, and document the choice, because `service_dns` drops a query the resolver declines (`src/vnet/stack.rs:1066-1068`).
5. Update `docs/virtual-network.md:200-202` and the `--map` help text (`src/cli/cmd/net/mod.rs:140-142`) to name all three readers: the door, the gateway resolver and the shim's `getaddrinfo` table.

## Acceptance criteria

- With `--map web=10.66.0.2`, a DNS query for `web` sent to `10.66.0.1:53` is answered with that address. This fails today: no socket is bound to the gateway's port 53.
- With `--map web=10.66.0.2`, `net shim` emits `PODNET_VNET_HOSTS=web=10.66.0.2` and a preloaded program resolves `web`. This fails today.
- With `--map web=10.66.0.2`, a SOCKS5 or `CONNECT` request for `web` still works exactly as it does today.
- A `--map-file` with hosts-style lines populates all three readers.
- A unit test in `src/vnet/stack.rs` builds a stack with `dns: Some(...)` and answers a query through the gateway, extending the existing case at `src/vnet/stack.rs:1945-1966`. That file is 2103 lines and is in `scripts/size-allow.txt`, where an allowlisted file can only become smaller, so the test lands with the T-048 extraction of `podnet-vnet` (`TODO/crates.md`) or the split comes first.
- The `--map` help text and `docs/virtual-network.md:200-202` name the three readers.

## Notes

- `TODO/adapters.md` T-061 records one front door whose options include `--map`, and T-059 records the `doctor` rows for the network registry. The defect filed here is not the duplication of the door: it is that the flag's names reach one of the three places a program can ask for a name, and that `net addresses` and the design document advertise a resolver the command never starts. `src/vnet/stack.rs` is 2103 lines and is in `scripts/size-allow.txt`, where an allowlisted file can only become smaller, so the change that adds `StackConfig.dns` to the `net proxy` path and the test for it grow a file the size check refuses to grow: they land with the T-048 extraction of `podnet-vnet` (`TODO/crates.md`) or the split comes first.
- A `--map` entry whose address is outside the virtual subnet is accepted at parse time and only fails when a client asks for the name, because the subnet check happens in `connect` (`src/vnet/stack.rs:891-901`). Validating the entries at parse time is part of the same change.
- Not covered: whether the gateway resolver should answer for names outside the virtual subnet by forwarding to the host resolver, and the policy layer at `src/vnet/policy.rs`, which is not wired into the `net proxy` command either.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:52Z:

````markdown
Done in T-193, commit 96c43d0: net proxy --map fills the gateway resolver and the shim table. Tests: a_mapped_name_is_answered_at_the_gateway, a_map_outside_the_subnet_or_with_a_bad_form_is_refused (tests/vnet.rs).
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="391"></a>

### #391: relay node: a relay close drops the session task's abort handle, so a target that stopped reading leaks the task and its descriptor

Opened 2026-11-07T15:56:37Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:35Z.
Entries: T-194.

````markdown
## Problem

`node_once` keeps one entry per open session: the data sender and the task's
`AbortHandle` (`src/relay_reverse.rs:496-497`). Two code paths end a session,
and they treat that handle differently.

The binary-frame path removes the entry and aborts the task
(`src/relay_reverse.rs:547-551`), with the comment "A local side that does not
read can hold the task in a write". The relay's `close` control message removes
the entry and discards the handle (`src/relay_reverse.rs:522-526`), with the
comment "Dropping the sender ends the session task. Its frames that are queued
do not go out."

That second comment holds only while the session task is not blocked in a write
to the local target. `session` returns as soon as the first of its two halves
finishes (`src/relay_reverse.rs:728-731`). The half that writes to the target
(`src/relay_reverse.rs:719-727`) returns when the data channel is exhausted or
when the write fails; a `write_all` that is waiting for room in the target's
socket buffer returns neither. When the relay closes the id, dropping the data
sender makes `data_rx.recv()` yield `None`, but the write already in flight
stays in flight. The task keeps its `JoinHandle`, both split halves of the
target connection, the id `String` and the queued frames, and the `sessions`
map no longer holds the handle, so nothing in the process can end it.

The result is that one hazard is guarded in one path and unguarded in the
other, 25 lines apart in the same function, and the guard's own comment states
the reason the unguarded path needs it too.

## Why it matters

`relay node` is the unattended half of the reverse road: it is documented to
run under `--detach` on a host that has outbound HTTPS only, and issue #89
tracks that deployment shape. The relay ends a session for ordinary reasons:
its 64 MiB session cap, its 180 s no-data cut, or `podnet relay stop`. A target
that has stopped reading is the normal case at a byte cap, because the last
frames of a large transfer are exactly the ones the target has not drained yet.
Each such event leaves one task, one target connection and one id parked in the
node process until the target reads or the process exits. A node that carries
many sessions over a long pair life accumulates them, and the operator sees
nothing: the node logs "a session is open" and never logs an end for the
parked one, because the log line at `src/relay_reverse.rs:734` is reached only
after the select returns.

## Evidence

Read from the code at commit `c52b8e0`. No run was made: the trigger needs a relay
that closes a session while the local target has stopped reading, and no such
relay runs in this environment.

The in-tree test that covers the neighbouring path is
`tests/relay_reverse.rs:483-512` (`a_local_side_that_does_not_read_stops_no_other_session`),
driven by the target at `tests/relay_reverse.rs:457-477`, whose first accepted
connection is held for 120 s without being read. That test reaches the abort
through the binary-frame path (`TrySendError::Full`), not through the relay's
`close` control message. The fake relay already emits the control message:
`tests/relay_reverse.rs:179` sends `{"type":"close","id":"..."}` to the node
socket when an operator socket ends. A run that would settle this:

1. Start `fake_relay(None)` and the `stuck_then_echo` target, and run `node`.
2. Open one session so that the node's first target connection is the stuck one.
3. From the fake relay, send `{"type":"close","id":"<that id>"}`.
4. Assert that the session task has ended. The code says it has not: the task
   is blocked in `write_all` on the stuck connection, and nothing aborts it.

The observable signal is a count of live tokio tasks, or a count of the target's
accepted connections that are still open, taken after step 3. Both are
measurable without a real relay.

## Affected code path

- `src/relay_reverse.rs:496-497`: the `sessions` map holds the data sender and
  the `AbortHandle` for each open id.
- `src/relay_reverse.rs:522-526`: the relay's `close` control message calls
  `gate.closed_by_relay` and `sessions.remove`, and drops the handle.
- `src/relay_reverse.rs:547-551`: the binary-frame path removes the same entry
  and calls `task.abort()`, with the comment that names this hazard.
- `src/relay_reverse.rs:719-727`: `to_local`, the half that can block in
  `write_all` on the local target.
- `src/relay_reverse.rs:728-731`: the select that returns on the first half to
  finish, so a blocked write keeps the task alive.
- `src/relay_reverse.rs:590`: `SESSION_QUEUE` is 64 frames of at most 64 KiB,
  so the parked task also holds its queued frames.
- `src/relay_reverse.rs:734`: the "a session ended" log line, which a parked
  task never reaches.

## Suggested fix

1. In the `close` arm, take the handle before dropping it and abort the task,
   exactly as the binary-frame arm does:

   ```rust
   "close" => {
       gate.closed_by_relay(&id);
       if let Some((_, task)) = sessions.remove(&id) {
           task.abort();
       }
   }
   ```

   Aborting is correct here because the relay has already ended the session:
   no further frame for that id can pass the gate
   (`src/relay_reverse.rs:656-670`), so the task has no work left that matters.
   The trade to record: today a relay close of a session whose target has
   stopped reading can still end cleanly, because `to_local` reaches the
   `write.shutdown()` of `src/relay_reverse.rs:725` once the data channel is
   exhausted. With the abort the target connection is dropped without that
   FIN, so the far side sees a reset instead of a half-close.
2. Apply the same one-line change to the one other place that removes an
   entry without aborting: `src/relay_reverse.rs:573-575` (the `OutKind::End`
   arm of the outbound channel), where the session task has already returned,
   and to any future removal, so that "remove from `sessions`" always means
   "the task is finished or aborted".
3. Add a regression test beside the existing one: a fake relay that sends the
   `close` control message while the target is not reading, asserting that the
   session task ends. Name it so the distinction from the binary-frame case is
   visible, for example `a_relay_close_ends_a_session_whose_target_does_not_read`.
4. Keep the comment honest: state that the abort is what ends a task that a
   blocked write would otherwise hold, rather than that dropping the sender
   ends it.

## Acceptance criteria

- A node session whose local target has stopped reading, ended by the relay's
  `close` control message, leaves no live task: the test in step 3 passes, and
  the existing test at `tests/relay_reverse.rs:483` still passes.
- Every removal from the `sessions` map either aborts the task or can name the
  condition under which the task has already returned.
- A node that serves many sessions and has them closed by the relay holds a
  constant number of target connections afterwards, not one per closed session.

## Notes

- Related filed issues: #358 (a pair cannot be renewed), #359 (relay alternates
  chosen once at startup). Neither touches the session task lifecycle.
- Related record entries: T-087 (`TODO/services.md:207`) plans session resume
  past the relay's limits for the reverse road and rewrites this framing;
  T-037 (`TODO/INDEX.md:85`) plans splitting `src/relay_reverse.rs`. This
  defect is in the code that both entries move, so it is worth fixing first.
- Not covered: the operator side of the same protocol
  (`connect`, `src/relay_reverse.rs:777`) has no equivalent task map, and its
  own session ends on the select at `src/relay_reverse.rs:855-908`. The
  node-side keepalive has no pong deadline and no read deadline on the node
  socket (`src/relay_reverse.rs:42`, `:499`, `:581-585`), which is a separate
  gap and is not filed here.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:38Z:

````markdown
Done in T-194, commit 699d002: a relay `close` aborts the session task (`end_session`, `src/relay_reverse/session.rs`). Test: `a_relay_close_ends_a_session_whose_target_does_not_read` (`tests/relay_reverse.rs`). CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="392"></a>

### #392: relay stop: the local node is stopped before the relay is told to stop, so a pair with no stop token leaves the relay side alive

Opened 2026-11-07T15:56:38Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:24Z.
Entries: T-195.

````markdown
## Problem

`podnet relay stop NAME` does its work in an order that cannot be undone. It
loads the pair, then stops every local detached instance that serves the pair
(`src/cli/cmd/relay.rs:208-221`), and only then asks the relay to stop the node
and its sessions (`src/cli/cmd/relay.rs:222-224`). The relay call goes through
`relay_reverse::stop`, which refuses outright when the pair carries no stop
token (`src/relay_reverse.rs:215-217`).

A pair with no stop token is a state the client itself produces and keeps
supporting: `pair()` fills the field with an empty string when the mint answer
has none (`src/relay_reverse.rs:111`), the field is `#[serde(default)]`
(`src/relay_reverse.rs:55`), and the in-tree fake relay builds pairs with
`stop_token: String::new()` (`tests/relay_reverse.rs:185-194`). For such a pair
the command prints one line per stopped instance, then fails with exit 69 and
the message "the pair NAME has no stop token". The pair file is not removed
(`src/cli/cmd/relay.rs:226` is never reached), and the relay keeps the pair,
its node socket and its sessions for whatever remains of the pair's life, at
most 72 h.

The same inversion applies to any relay-side failure, not only a missing token:
a network error, an HTTP 5xx or a relay that answers 403 leaves the local node
already stopped and the relay side untouched. The comment at
`src/cli/cmd/relay.rs:209-210` gives the reason for the current order, that a
local node stopped first does not connect again, and that reason is sound. The
defect is that the order is applied before the command knows whether it can
finish.

## Why it matters

The stop command is the operator's only way to end a reverse channel on
purpose. Its documented contract is to stop the node and its sessions at the
relay and remove the local pair file. When the relay side survives, the
published pair is still live: the relay still accepts the connect token, still
opens sessions, and still dials the local target, except that nothing is
listening on the node host any more, so every session is refused with the
target's connection error. An operator who ran `podnet relay stop` and saw
"stopped the node instance relay-node-a1" followed by an error has no way to
tell from the output that the relay side is still holding the name, and the
pair file is still on disk to be picked up by a later `relay node` with no name.

## Evidence

Read from the code at commit `c52b8e0`. No run was made: the reproduction needs a relay deployment that omits `stop_token` from the mint answer, and no such deployment is available here.

The reproduction needs no relay at all. Build a pair file whose `stop_token` is
the empty string, start a detached node for it, and run
`podnet relay stop NAME`:

1. `podnet relay pair` mints a pair; the stop token is present for the default
   relay, so the trigger has to be constructed. Write a pair file directly with
   `stop_token` set to `""`, which is exactly the shape `pair()` accepts
   (`src/relay_reverse.rs:111`) and the shape the in-tree fixture uses
   (`tests/relay_reverse.rs:185-194`).
2. `podnet relay node NAME --to 127.0.0.1:22 --detach`.
3. `podnet relay stop NAME`.

What the code gives today: the command prints "podnet: relay    stopped the node
instance relay-node-NAME", then exits 69 with "the pair NAME has no stop
token". The pair file `relay/NAME.json` is still in the state directory. The
same ordering holds with the relay side intact whenever the POST fails for any
reason, not only for a missing stop token.

## Affected code path

- `src/cli/cmd/relay.rs:207-208`: the `Stop` arm loads the pair before it does
  anything else.
- `src/cli/cmd/relay.rs:209-221`: the local instances of the pair are stopped
  first, one line printed per instance.
- `src/cli/cmd/relay.rs:222-225`: the relay stop happens after the local stop,
  and its failure ends the command with exit 69.
- `src/cli/cmd/relay.rs:226-227`: the pair file is removed and the success line
  printed only after the relay call succeeds.
- `src/relay_reverse.rs:215-217`: `stop` bails when `pair.stop_token` is empty,
  with no attempt to reach the relay by another route.
- `src/relay_reverse.rs:55` and `:111`: the stop token is optional in the type
  and in the mint answer, so the refusing state is reachable.

## Suggested fix

1. Validate before acting. At the start of the `Stop` arm, after loading the
   pair, check the preconditions that only the local side can know: that
   `pair.stop_token` is non-empty, and that the relay URL parses. Fail with the
   same fault classes and messages as today, before any instance is stopped.
2. Keep the local-first ordering for the case that succeeds, because the reason
   in the comment at `src/cli/cmd/relay.rs:209-210` is correct, but make the
   relay call retryable: on a transport failure or a 5xx, retry the POST with a
   short capped backoff before giving up, so a transient network error does not
   leave the relay side alive.
3. When the relay call finally fails, say so in terms the operator can act on:
   name the pair, state that the relay side is still live and for how long the
   pair has left (`relay_reverse::left`), and point at the pair file that has to
   be removed by hand.
4. Add a test that drives the `Stop` arm against the fake relay with a pair
   whose stop token is empty, asserting that no instance is stopped and that
   the pair file is still present afterwards. The fixture at
   `tests/relay_reverse.rs:185-194` already produces that pair shape.

## Acceptance criteria

- A pair file with an empty stop token, stopped with `podnet relay stop NAME`,
  stops no local instance, exits 69, and leaves the pair file on disk.
- A relay that answers `POST /v1/stop/NAME` with a transport failure or a 5xx
  is retried, and only a final failure ends the command.
- The success path is unchanged: instances stopped, relay called once, pair file
  removed, "podnet: relay    NAME stopped" printed.

## Notes

- Related filed issues: #358 (a pair cannot be renewed) and #362, #363 (the ssh
  forward-relay leg). None of them changes the stop ordering.
- Related record entries: T-087 (`TODO/services.md:207`) plans session resume
  for the reverse road and touches this command's surface; T-084
  (`TODO/services.md:70`) plans an authentication layer for the relay node.
  Neither covers the stop ordering.
- Not covered: the relay serving side is not in this repository, so whether a
  deployment ever omits `stop_token` from the mint answer is not established
  here. The client code path that handles its absence is established, and that
  is what the ordering defect rests on.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:39Z:

````markdown
Done in T-195, commit 77a70f6: `relay stop` checks the relay URL and the stop token before the first local stop; a failed relay call names the time left and the pair file. Test: `relay_stop_checks_the_pair_before_it_stops_an_instance`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="393"></a>

### #393: relay node: a local end of stream ends the session at once, with no drain, so the operator's bytes in flight are dropped

Opened 2026-11-07T15:56:39Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:36Z.
Entries: T-196.

````markdown
## Problem

The reverse protocol has no half-close. `relay connect` states this outright
and works around it: after the operator's input ends, the session is not closed
until the node closes it or until 15 s pass with no data from the target
(`src/relay_reverse.rs:775`, `:857-866`), because a close loses the answer of
the target. The comment at `src/relay_reverse.rs:883-886` records the same rule
for the relay's own close codes.

The node side applies the opposite rule. In `session`, the half that reads the
local target returns `None` the moment the target closes its write side (the
node's read returns 0) (`src/relay_reverse.rs:706`). The select at
`src/relay_reverse.rs:728-731` then returns, and the node sends
`close` for the id immediately (`src/relay_reverse.rs:733`). Nothing waits for
the operator's remaining bytes, and nothing drains the frames that are still
queued for the target (`src/relay_reverse.rs:719-727`).

So the two ends of one protocol disagree about what an end of stream means. The
operator side treats it as meaning that no more input comes from that side, and
keeps the session open. The node side treats it as "the session is over",
which ends the operator's send direction as well, and the relay drops
whatever the operator had not yet delivered.

The forward SSH relay leg in the same repository gets this right and documents
why: `copy_bidirectional` runs both directions to completion, shuts down the
origin's write half after the request leg, and `try_join!` at `:355` keeps the
response leg running
(`src/relay.rs:290-297`, the body at `:299-357`), and the doc comment above
it explains that finishing one leg early cancels the other
(`src/relay.rs:263-273`).

## Why it matters

A target that closes its write side while it still reads is ordinary: an HTTP
server that finishes a response and then drains the rest of the request body, a
protocol responder that shuts down its send side after a complete answer, and a
unix-socket service that half-closes before waiting for the peer. On those
targets the operator's remaining bytes never arrive, and the operator's session
ends with exit 0 and a short stream, because a close with code 1000 is a
success on the connect side (`src/relay_reverse.rs:895`). The failure is
invisible in the node's log too: the node logs "a session ended" with the
reason "an end of the stream" (`src/relay_reverse.rs:734`), which reads as a
clean end.

The reverse road exists to carry interactive protocols, SSH above all, through
`ssh -o ProxyCommand='podnet relay connect NAME'`. A client that writes after
the peer's write side closes is exactly the shape of a session whose request
outlives the first response.

## Evidence

Read from the code at commit `c52b8e0`. No run was made: the trigger needs a relay that closes a session while the local target has half-closed, and no such relay runs in this environment.

The mechanism is a read of the two halves of `session` and of the operator's
loop, cited above. A run that would settle it uses the in-tree fake relay and a
target that half-closes:

1. Start `fake_relay(None)` (`tests/relay_reverse.rs:36`) and a target that
   writes a fixed answer, calls `shutdown` on its write half, and then reads
   until end of stream.
2. Run `node` against that target, open one session with `connect`, and write
   more bytes than the target reads before it half-closes.
3. Compare the bytes the target read with the bytes the operator wrote.

What the code gives today: the target reads only the bytes that arrived before
the node saw its own end of stream, and the operator's session ends with exit
0. The
same asymmetry is already covered for the operator's side by
`tests/relay_reverse.rs:269-313` (`the_answer_comes_back_after_the_input_ends`
and `a_session_ends_after_the_idle_time_when_the_input_ended`), so the test
shape for the node side exists and only the half-closing target is new.

## Affected code path

- `src/relay_reverse.rs:705-708`: the local read returns `None` on end of
  stream, which is the trigger.
- `src/relay_reverse.rs:728-731`: the select returns on the first half to
  finish, so the read half finishing ends the task.
- `src/relay_reverse.rs:733`: `close` is sent for the id at once, with no wait
  and no drain.
- `src/relay_reverse.rs:719-727`: `to_local`, which is abandoned mid-write when
  the read half finishes first.
- `src/relay_reverse.rs:857-866`: the operator's `EOF_IDLE` wait, the rule the
  node side does not follow.
- `src/relay_reverse.rs:883-886`: the comment that names the cut output for a
  relay close, which is the consequence of the node's own close.
- `src/relay.rs:263-273` and `:290-297`: the forward leg's documented
  half-close ordering, the in-tree precedent.

## Suggested fix

1. In `session`, stop treating a local end of stream as the end of the session.
   When `to_relay` returns `None`, record that the target will send no more,
   then keep the session alive on the same terms the operator side uses: end it
   when the relay closes the id, or after `EOF_IDLE` with no data in either
   direction.
2. Drain before closing. When the session does end, send the frames still
   queued in `data_rx` to the target before the `close` goes out, or state in
   the protocol that queued frames are discarded on close. The comment at
   `src/relay_reverse.rs:523-524` already says they are discarded for the
   relay's close; the same rule has to hold for the node's own close, and today
   it is applied inconsistently.
3. Mirror the operator's idle rule on the node side by tracking the last data
   in each direction, so a target that half-closes and then goes quiet ends the
   session after `EOF_IDLE` rather than at once.
4. Add a test with a half-closing target that asserts the operator's full input
   reaches the target, and that the session ends with a clean close only after
   the idle wait.

## Acceptance criteria

- A target that writes an answer, shuts down its write side and then reads
  receives every byte the operator sent, not only the bytes that arrived before
  the target's end of stream.
- The session still ends without an operator present: a target that half-closes
  and then goes quiet ends the session after `EOF_IDLE`, and the node's log
  line names the reason.
- The existing tests at `tests/relay_reverse.rs:269` and `:292` still pass, so
  the operator side's behaviour is unchanged.
- A close with code 1000 from the node still maps to exit 0 on the connect
  side, and a close with any other code still maps to exit 69.

## Notes

- Related filed issues: #362 (the ssh forward-relay library leg has no
  supervision) and #363 (the ssh relay leg hardcodes one relay). Both are about
  the other relay leg in `src/relay.rs`; this body is about the reverse road.
- Related record entries: T-087 (`TODO/services.md:207`) plans a resumable
  layer over the reverse road and rewrites this framing; T-037
  (`TODO/INDEX.md:85`) plans splitting `src/relay_reverse.rs`.
- Not covered: the relay serving side is not in this repository, so whether the
  relay itself drops the operator's remaining bytes on receiving the node's
  `close` is not established here. The client-side ordering defect is
  established, and it is the part this repository owns.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:41Z:

````markdown
Done in T-196, commit 0682f98: after a local end of stream the node sends no `close`; it keeps writing until the relay closes the id, a write fails, or 2 s pass with no frame. Test: `a_half_closing_target_gets_the_whole_input` (0 of 300000 bytes before the fix). CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="394"></a>

### #394: relay pair: the pair file is written with mode 0600 only when it is new, and read with no owner, symlink, mode or size check

Opened 2026-11-07T15:56:40Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:38Z.
Entries: T-197.

````markdown
## Problem

The pair file holds three secrets: the node token, the connect token and the
stop token. Two things about it do not match what the command prints and what
the README states.

First, the write path does not enforce the mode it names. `save` opens the file
with `write(true).create(true).truncate(true).mode(0o600)`
(`src/relay_reverse.rs:147-152`). `OpenOptions::mode` is applied by the kernel
only when the call creates the file. When `relay/NAME.json` already exists, the
open truncates it and leaves its mode as it was. The command prints
"file        PATH (node token, mode 0600)" (`src/cli/cmd/relay.rs:99`) and the
help text promises "a node token (kept in a file of mode 0600 in the state
directory)" (`src/cli/cmd/relay.rs:27-29`), and the README says the same. A
pair file restored from a backup without its modes, copied by a tool that does
not carry them, or widened by a `chmod`, keeps its wider mode across every
later `relay pair` that reuses the name.

Second, the read path applies none of the checks the neighbouring cache files
apply. `load` reads the pair with a plain `std::fs::read_to_string`
(`src/relay_reverse.rs:165`) and `save` follows whatever is at the path,
because `OpenOptions::open` does not refuse a symlink. The relay token cache,
which holds one relay token, is checked four ways before it is read: not a
symlink, not another user's file, not readable by the group or by others, and
not larger than 64 KiB (`src/relay_pool.rs:163-179`), and it is written through
a fresh file of mode 0600 plus a rename, so the mode is always the one asked
for (`src/relay_pool.rs:182-195`). The pair file, which holds three tokens, has
neither the read checks nor the write pattern.

## Why it matters

The pair file is the only place the node token lives. Whoever can read it can
hold the node socket of that pair, which means accepting sessions and dialing
the local target, for as long as the pair lives, at most 72 h. The stop token
in the same file is what lets a reader end the pair. A file that is readable by
the group or by others on a shared host therefore hands the whole reverse
channel to another local user, and the command's own output tells the operator
that this cannot happen.

The missing read checks matter for the same reason in the other direction: a
pair file that is a symlink, or that belongs to another user, is read and used
as if it were this user's, and a pair file that has grown large is parsed
without a bound. `relay_pool::read_private` logs a warning naming the reason it
refuses a file; `load` has no equivalent.

## Evidence

Measured on this host with Python 3, which uses the same `open(2)` flags Rust's
`OpenOptions` emits for `write`, `create`, `truncate` and `mode`:

```text
before: 0o644          # a pair file that already exists, widened
after : 0o644          # after open(O_WRONLY|O_CREAT|O_TRUNC, 0600) and a write
new   : 0o600          # a file created by the same call
rename: 0o600          # after the create_new(0600) plus rename pattern
```

Conditions: Linux, one user, `/tmp/modetest`, one run. The measurement shows
that the truncating open leaves the existing mode alone, that a new file gets
0600, and that the create-new-plus-rename pattern used by
`relay_pool::write_private` always yields 0600.

The code paths are read from commit `c52b8e0`; no podnet run was made, because
no podnet run was made in this environment. A run that would settle the write half:

1. Write a pair file with `stop_token`, `node_token` and `connect_token` set,
   with mode 0644.
2. Call `relay_reverse::save` with a pair of the same name.
3. `stat` the file: the mode is still 0644 today, and 0600 after the fix.

The read half needs no relay either: point `load` at a directory holding a pair
file that is a symlink, that belongs to another user, that has mode 0644, or
that is larger than 64 KiB, and compare the behaviour with
`relay_pool::load_token_in`, which refuses all four.

## Affected code path

- `src/relay_reverse.rs:147-152`: the open that only applies mode 0600 to a new
  file.
- `src/relay_reverse.rs:141-144`: `DirBuilder::mode(0o700)` for the `relay`
  directory, which likewise applies only when the directory is created.
- `src/relay_reverse.rs:165-186`: the `read` closure inside `load`, which uses
  `read_to_string` with no metadata check.
- `src/relay_reverse.rs:55` and `:107`: the pair type and the mint answer, the
  source of the three tokens the file holds.
- `src/relay_pool.rs:163-179`: `read_private`, the four checks the token cache
  gets and the pair file does not.
- `src/relay_pool.rs:182-195`: `write_private`, the write pattern that always
  yields 0600.
- `src/state.rs:344-363`: `replace_file`, the in-tree helper that writes a file
  of an exact mode through a rename and replaces a symlink rather than
  following it.
- `src/cli/cmd/relay.rs:27-29` and `:99`: the help text and the printed line
  that promise mode 0600.

## Suggested fix

1. Write the pair file through `state::replace_file` with mode 0600, or
   reproduce its two lines: `create_new` a temporary file of mode 0600 in the
   same directory, write, `set_permissions(0o600)`, then rename over the path.
   Either route makes the mode independent of what was there before and
   replaces a symlink instead of writing through it.
2. Apply the mode to the directory the same way, or check the existing
   directory and refuse one that the group or others can read, as
   `relay_pool`'s directory handling and `state::prepare` do.
3. Read the pair file through a check with the same four conditions as
   `relay_pool::read_private`, logging the reason a file is refused. Reuse
   `read_private` rather than writing a second copy: the pair file is a JSON
   document of a few hundred bytes, well inside `MAX_FILE`.
4. Keep the printed line and the help text as they are, since after the change
   they are true, and add a test that widens a pair file, saves over it, and
   asserts 0600. The existing test `a_pair_file_is_private_and_the_newest_is_chosen`
   (`src/relay_reverse.rs:1119-1138`) already asserts 0600 for a fresh file;
   extend it to the pre-existing case.

## Acceptance criteria

- A pair file that exists with mode 0644 becomes 0600 after `relay_reverse::save`
  writes a pair of the same name.
- A pair file that is a symlink is replaced, not followed, and the mode of the
  file at the path is 0600 afterwards.
- `load` refuses, with a logged reason, a pair file that is a symlink, that
  belongs to another user, that the group or others can read, or that is larger
  than the size limit the token cache uses.
- The existing assertions at `src/relay_reverse.rs:1131-1136` still pass, and
  `relay pair` prints a line that matches the mode on disk.

## Notes

- Related filed issues: #358 (a pair cannot be renewed), which changes how
  often a pair file is written; #361 (`--no-verify` is undocumented), which is
  a documentation defect of a different command.
- Related record entries: T-049 (`TODO/INDEX.md:97`) moves the relay client to
  a shared crate and takes these files with it, so the write path should be
  fixed before the move rather than after.
- Not covered: the state directory itself. `state::prepare`
  (`src/state.rs:188-216`) refuses a directory the group or others can write
  but accepts one they can read, so a pair file inside a readable state
  directory is still listable. That is a wider question than the relay pair
  file and is not settled here.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:43Z:

````markdown
Done in T-197, commit 7efd1d8: `save` replaces the pair file with mode 0600 (a symlink is replaced, not followed); `load` refuses a file that others can read, a symlink, a large file, and a directory that others can write. Tests in `src/relay_reverse/pairfile.rs`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="395"></a>

### #395: relay pool: docs/protocol.md names six seed hosts, and the client takes three

Opened 2026-11-07T15:56:41Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:40Z.
Entries: T-198.

````markdown
## Problem

`docs/protocol.md` documents the relay host list in one paragraph. Two
statements in it disagree about the same number.

Line 209 says the alternates are "the first 3 hosts of its pool". Line 211 to
212 says "Until a pool is cached, the default relay uses 6 hosts in different
regions (`src/relay_pool.rs`)".

The code takes three. `alternates_of` ends with `.take(MAX_ALTERNATES)`
(`src/relay_pool.rs:119`), and `MAX_ALTERNATES` is 3
(`src/relay_pool.rs:39`). The seed itself does return six hosts: `seed()` maps
every endpoint of the role `seed` of `ajam-relay`
(`src/relay_pool.rs:33-36`), and the services data file for that service lists
six seed endpoints in different regions. A test pins the behaviour:
`assert_eq!(alternates.len(), MAX_ALTERNATES)` (`src/relay_pool.rs:320`).

So the sentence at `docs/protocol.md:211-212` describes the seed, not what the
client uses, and a reader who trusts it believes three regions that are in the
data are being tried when they are not.

## Why it matters

The alternates are the whole failover mechanism of the relay road. Until a pool
is cached, which is the state of every fresh install and of every host whose
cached pool has gone stale after 7 days (`src/relay_pool.rs:41-43`), a connect
tries the primary plus the first three seed hosts. Three of the six seed
regions are never dialed in that state. A host in one of the unused regions
whose relay host is degraded or unreachable therefore has no alternate to fall
to, and the failure looks like a dead relay road rather than a missing host in
the list.

The number also decides how much of the 2 s stagger a reconnect pays. With four
hosts, the last attempt starts 6 s after the first; with seven hosts it would
start 12 s after. The documented six alternates and the implemented three give
an operator different expectations of both coverage and delay.

## Evidence

Read from the code and the document at commit `c52b8e0`; no run was made,
because the run would need the default relay on a host that reaches it.

The contradiction is settled by a unit test that already exists and passes:
`the_alternates_come_from_the_cache_else_the_seed`
(`src/relay_pool.rs:317-321`) asserts that the seed path yields exactly
`MAX_ALTERNATES` entries. The seed's length is not asserted, so the document's
six and the code's three can both be "true" of different things, which is why
the sentence survives.

A run that would settle the operator-visible half, on any host that reaches the
default relay:

```sh
PODNET_RELAY_TOKEN=x PODNET_STATE_DIR=none \
  RUST_LOG=debug podnet tunnel --transport relay --url http://localhost:8080
```

The debug line "the relay pool is cached" (`src/ws_relay.rs:413`) reports the
host count after a mint, and the failure list logged when an alternate carries
the connection (`src/ws_relay.rs:473-479`) names the hosts that failed before
it. With no cached pool that list holds at most three hosts, the alternates
that failed before the winner; a winner that is the primary host logs no such
line.

## Affected code path

- `docs/protocol.md:206-212`: the hosts paragraph; line 209 says three, lines
  211 to 212 say six.
- `src/relay_pool.rs:39`: `MAX_ALTERNATES` is 3.
- `src/relay_pool.rs:116-120`: `alternates_of` filters and then takes
  `MAX_ALTERNATES`.
- `src/relay_pool.rs:33-36`: `seed()` returns every seed endpoint, six for the
  default relay.
- `src/relay_pool.rs:317-321`: the test that pins the seed path to
  `MAX_ALTERNATES`.
- `src/ws_relay.rs:254-264`: `Relay::new` appends the alternates to the host
  list for one HTTPS host on 443, which is where the three become the connect
  order.
- `src/ws_relay.rs:200`: `HOST_STAGGER`, the 2 s per alternate that the count
  multiplies.

## Suggested fix

1. Decide which number is intended, and record the decision. Three is what
   the code does and what the test pins. Six is what the seed data holds and
   what the services file claims podnet and podssh share.
2. If three is intended, correct the document to say that the seed holds six
   hosts and the client takes the first three until a pool is cached, and cite
   `MAX_ALTERNATES` rather than `src/relay_pool.rs` as a whole.
3. If six is intended, raise `MAX_ALTERNATES` to 6 and update the test at
   `src/relay_pool.rs:320`, then measure the added connect delay: six alternates
   put the last attempt 12 s after the first at `HOST_STAGGER`, which is the
   cost the operator pays on a fully degraded primary.
4. Whichever way it goes, assert the seed's length in the test so the document
   and the data cannot drift apart again, for example
   `assert_eq!(seed().len(), 6)` beside the existing assertion.

## Acceptance criteria

- `docs/protocol.md` states one number for the seed alternates and it matches
  `MAX_ALTERNATES` or the test that pins it.
- A test asserts both the seed's length and the number of alternates taken, so
  a change to either fails the suite.
- A connect with no cached pool tries the primary plus the documented number of
  alternates, and the failure error names the first host and the others.

## Notes

- Related filed issues: #359 (relay alternates are chosen once at startup and
  never re-ordered), which is about the order of the list rather than its
  length; #360 (the relay leg's session budget is a compile-time constant),
  which is the same class of fixed number applied per deployment.
- Related record entries: T-134 (`TODO/INDEX.md:182`) plans a weekly watch of
  the relay contract, which is where a documented host count would be checked
  against the live `/relays.json`; T-056 (`TODO/INDEX.md:104`) plans the
  dialers that this host list feeds.
- Not covered: whether the seed really holds six hosts, and whether the relay
  deployment serves all of them today. The repository does not assert the
  seed's length, so the six comes from the services data of `pod-services`
  outside this tree, whose seed entries carry a source of
  `https://tcp.ssh.relay.ajam.dev/relays.json` read 2026-11-06. That read is
  not repeated here.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T18:28:33Z:

````markdown
Done in T-198, commit be7b624. `docs/protocol.md` says that the seed holds 6 hosts and the client takes the first 3 (`MAX_ALTERNATES`). The test `the_alternates_come_from_the_cache_else_the_seed` also checks `seed().len() >= MAX_ALTERNATES`. CI at dbfcfd6: ci 42638635724 success, live 42638635442 success.
````

<a id="396"></a>

### #396: relay connect --listen: no --detach, no instance record, no restart, and a socket error that names three remedies the command does not have

Opened 2026-11-07T15:56:43Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:55Z.
Entries: T-199.

````markdown
## Problem

`podnet relay connect NAME --listen LISTEN` is a server: it binds a local
address and opens one relay session per accepted connection
(`src/cli/cmd/relay.rs:159-202`). Its sibling, `podnet connect -L`, is the same
shape of command and carries the whole instance surface: `--detach`, `--name`,
`--replace`, `--no-restart` and `--ready-timeout`
(`src/cli/opts.rs:233`, filed as issue 207). `relay connect` carries none of
them. `RelayCommand::Connect` declares only the pair name, `--token`,
`--token-file` and `--listen` (`src/cli/cmd/relay.rs:49-64`), and
`detach_of` has no arm for it (`src/cli/opts.rs:240-243`), so neither of the
two branches in `main` that write an instance record or start a supervisor
runs for it (`src/main.rs:132-160`).

Three concrete consequences follow.

The command cannot be listed or stopped. `podnet ps` shows nothing for it, and
`podnet stop NAME` has no record to act on. The socket-claim error the command
does produce names exactly those two remedies and a third:
"unix:PATH is served by another process (podnet ps; podnet stop NAME, or
--replace where the command has it)" (`src/net.rs:38-44`). None of the three
applies to `relay connect`, so the operator holding that message has no way to
follow it.

The command cannot be restarted. An accept error ends it: both loops write
`accepted = listener.accept() => serve(Box::new(accepted?.0))`
(`src/cli/cmd/relay.rs:186` and `:198`), so the error propagates out of the
command with no fault class and exit 1. `connect -L` treats the same error as a
warning and returns (`src/cli/cmd/connect.rs:185-188` and `:250-253`), where a
supervisor restarts it. A file-descriptor exhaustion, which is the ordinary
accept error for a forwarder holding many sessions, kills `relay connect`
permanently.

The unix listener leaves its socket file behind. `relay connect` claims the
path and binds it (`src/cli/cmd/relay.rs:192-193`) with no guard, while
`connect -L` keeps a `SocketFile` whose `Drop` removes the file only while it
is still the one this run created (`src/cli/cmd/connect.rs:193-216`, the fix
for issue 202).

## Why it matters

The operator side of the reverse road is the half that runs on the operator's
own machine, often as the only thing standing between a client and a host with
no inbound access. The README's example puts it in the foreground
(`podnet relay connect NAME --listen tcp://127.0.0.1:2222`), which is fine for
a session and wrong for a service: a listener that has to be started by hand,
that cannot be found in `podnet ps`, and that dies permanently on a transient
accept error is not something an operator leaves running. The node side of the
same pair can be detached, named and stopped (`src/cli/cmd/relay.rs:44-45`,
`src/cli/cmd/relay.rs:207-221`), so the asymmetry is inside one subcommand
family.

## Evidence

Read from the code at commit `c52b8e0`; no run was made: the comparison needs a live relay pair and a detached instance, neither of which this environment can create.

The reproduction is a comparison of two commands that do the same job. Each
step below states what the code gives; none of them was run, for the reason
in the first line of this section:

1. `podnet connect -L tcp://127.0.0.1:17777 --detach --name fwd` starts a
   detached instance, prints a ready document, appears in `podnet ps`, and is
   restarted by its supervisor if it ends.
2. `podnet relay connect NAME --listen tcp://127.0.0.1:17777 --detach` is
   rejected by clap: `--detach` is not a flag of the subcommand.
3. `podnet relay connect NAME --listen unix:/tmp/fwd.sock`, run twice, prints
   the message from `src/net.rs:38-44` on the second run and exits 69. The
   remedies it names do not exist for this command.
4. Lower the file-descriptor limit, open enough sessions to exhaust it, and
   accept one more connection: `relay connect` exits 1 and does not come back,
   while `connect -L` logs "accept failed" and is restarted.

## Affected code path

- `src/cli/cmd/relay.rs:49-64`: `RelayCommand::Connect`, with no `DetachArgs`
  flatten.
- `src/cli/cmd/relay.rs:44-45`: `RelayCommand::Node`, which does flatten
  `DetachArgs`.
- `src/cli/opts.rs:240-243`: `detach_of` returns `Some` for `relay node` and
  `None` for `relay connect`.
- `src/main.rs:132-160`: the two branches that start a detached instance and
  that register a named foreground process, neither reachable for this command.
- `src/cli/cmd/relay.rs:186` and `:198`: the accept error that ends the command.
- `src/cli/cmd/relay.rs:192-193`: the unix path claim and bind, with no
  `SocketFile` guard.
- `src/net.rs:32-57`: `claim_socket_path`, whose refusal message names
  `podnet ps`, `podnet stop NAME` and `--replace`.
- `src/cli/cmd/connect.rs:170-191` and `:222-234`: the sibling command's accept
  loop and unix listener, the behaviour that is missing here.

## Suggested fix

1. Flatten `DetachArgs` into `RelayCommand::Connect` and add the arm
   `RelayCommand::Connect { detach, .. } => Some(detach)` to `detach_of`, so
   `relay connect --listen` can be detached, named, replaced and restarted on
   the same terms as `connect -L`. Keep the flag inert without `--listen`,
   because the stdin and stdout mode is a one-shot by design.
2. Make the accept error non-fatal: log a warning and return, the precedent
   `connect -L` sets at `src/cli/cmd/connect.rs:185-188` and `:250-253`, so
   the process ends and a supervisor restarts it. The loop does not continue,
   because an accept error that repeats would spin it; the restart is what
   makes a transient `EMFILE` cost one connection rather than the listener,
   and that needs step 1.
3. Guard the unix socket file with the same `SocketFile` type `connect -L`
   uses, so the file is removed on a clean exit and a later run that did not
   create it is not removed.
4. Pass the real `replace` value into `claim_socket_path` instead of the
   literal `false` at `src/cli/cmd/relay.rs:192`, so `--replace` works here
   once the flag exists, and correct the message at `src/net.rs:38-44` to name
   the flag the command actually has.
5. Add a CLI test beside the existing `connect -L` ones asserting that
   `relay connect --listen` accepts `--detach`, that the instance appears in
   `podnet ps`, and that an accept error logs a warning and ends the process
   so its supervisor restarts it.

## Acceptance criteria

- `podnet relay connect NAME --listen tcp://127.0.0.1:PORT --detach --name fwd`
  starts a detached instance that `podnet ps` lists and `podnet stop fwd`
  stops.
- An accept error on either listener logs a warning and the process ends, so
  a supervisor restarts it.
- A unix listener removes its socket file on a clean exit and does not remove
  one it did not create.
- Without `--listen`, `relay connect NAME` behaves exactly as today, including
  the explicit `std::process::exit(0)` at `src/cli/cmd/relay.rs:157`.

## Notes

- Related filed issues: #207 (deleted from GitHub; cited at
  `src/cli/opts.rs:232`), the precedent this command does not follow:
  `connect -L` gained `--detach`, `--name` and `ps`; #202 (closed,
  `connect -L` socket file survived exit), the same defect present here.
- Related record entries: T-083 (`TODO/services.md:40`) and T-084
  (`TODO/services.md:70`) plan an in-process handler and an authentication
  layer for the relay node; T-062 (`TODO/INDEX.md:110`) plans the service and
  ingress traits. None of them gives the operator's listener an instance
  record.
- Not covered: whether the relay limits concurrent sessions per pair. If it
  does, an unbounded accept loop is also an unbounded session loop, and that
  limit is not established here.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:45Z:

````markdown
Done in T-199, commit 456c7d9: `relay connect --listen` takes `--detach`, shows in `ps`, stops with `stop`, removes its unix socket at the end, and exits 69 on an accept error. A detached `relay connect` keeps its token in `PODNET_RELAY_CONNECT_TOKEN`. Tests: `tests/relay_listen.rs`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="397"></a>

### #397: relay reverse road: the pair, node and stop calls reach one relay host, so the alternates the pool loads are read and never dialed

Opened 2026-11-07T15:56:44Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:44Z.
Entries: T-200.

````markdown
## Problem

The relay road has two halves, and they do not share the failover machinery.

The forward half, `Relay::connect`, races every host in its list with a 2 s
stagger and reports which alternate carried the connection
(`src/ws_relay.rs:428-497`). The reverse half has no such path.
`Relay::websocket` dials `&self.hosts[0]` and nothing else
(`src/ws_relay.rs:561-568`), and `Relay::post_json` sends through
`crate::fetch::send` with `self.url()`, which is `self.hosts[0].url()`
(`src/ws_relay.rs:577`, `:583`, `:326-328`). Every reverse call therefore goes
to the first host of the list.

The three reverse commands build their relay differently, and none of the three
ends up with a list that is used:

- `relay pair` builds a full `Relay::new` (`src/cli/cmd/relay.rs:76`), which
  reads the cached pool and appends up to three alternates
  (`src/ws_relay.rs:254-264`), and then calls `post_json`, which uses only the
  primary. The alternates are loaded and discarded.
- `relay node` builds a `Relay::single` from the pair's own relay URL
  (`src/cli/cmd/relay.rs:123`, a validation call whose result is discarded),
  which never reads the pool at all
  (`src/ws_relay.rs:275-284`). One host, by construction.
- `relay stop` builds a full `Relay::new` from the pair's relay
  (`src/cli/cmd/relay.rs:222`) and calls `post_json`, which again uses only the
  primary.

So the pool machinery, the `same_deployment` rule that exists so a token can be
sent to every host of a deployment (`src/relay_pool.rs:51-60`,
`src/ws_relay.rs:235-246`), the staggered race and the per-host failure
classification are all reachable only from the forward half. A node whose
primary relay host is unreachable reconnects forever against that one host,
with the 1 s to 30 s backoff of `relay_reverse::node`
(`src/relay_reverse.rs:287-329`), and never tries another host of the same
deployment even though the client has already read that list.

## Why it matters

The reverse road is the one a host uses when nothing else works: outbound HTTPS
only, no inbound. Its whole value is that it keeps working when the network
changes, and the node loop is built for exactly that, reconnecting on its own
after a lost socket. The one thing it cannot recover from is a relay host that
stops answering, because there is no second host to move to. The forward road
survives the same event by staggering to an alternate, and the pool data that
names the alternates is already on disk, already parsed and already trusted
enough to send a token to.

The asymmetry is invisible to the operator. `podnet relay pair --json` prints
`"relay"` as the primary URL only, so there is no output that says the pair is
bound to one host.

## Evidence

Read from the code at commit `c52b8e0`; no run was made: the comparison needs two relay hosts and a pair, and no such deployment is available here.

The mechanism is a read of the two call paths cited above. A run that would
settle it needs no third-party relay, because the in-tree fake relay already
serves the reverse protocol on a loopback URL (`tests/relay_reverse.rs:36`):

1. Start two fake relays, A and B, and a pair file whose `relay` is A.
2. Run `node` against it, then stop A.
3. Read the node's reconnect log. Every attempt names A and fails, and the
   backoff grows to 30 s, indefinitely. B is never contacted, because the
   `Relay` handed to `node_once` holds one host.

The same shape is reachable without a pair: build
`Relay::new("http://127.0.0.1:<dead>,http://127.0.0.1:<live>", None)` and call
`post_json`; it answers from the first host only, while `connect` against the
same list uses the second. Both halves of that comparison are unit-testable
against the existing fake relay rig.

## Affected code path

- `src/ws_relay.rs:561-568`: `Relay::websocket`, which uses `self.hosts[0]`.
- `src/ws_relay.rs:572-592`: `Relay::post_json`, which uses `self.url()`.
- `src/ws_relay.rs:326-328`: `url()`, the primary host only.
- `src/ws_relay.rs:428-497`: `Relay::connect`, the staggered race the reverse
  road does not use.
- `src/ws_relay.rs:254-264`: `Relay::new` appending the pool alternates that
  the reverse road discards.
- `src/ws_relay.rs:275-284`: `Relay::single`, one host by construction, used by
  `relay node`.
- `src/cli/cmd/relay.rs:76`, `:123` and `:222`: the three reverse commands and
  the relay each builds. `:123` is a validation call only; the relay the node
  dials is built inside `run_node` at `src/relay_reverse.rs:413`.
- `src/relay_reverse.rs:413`: `Relay::single(&pair.relay, None)?` inside
  `run_node`, the relay the node actually dials.
- `src/relay_reverse.rs:287-329`: the node's reconnect loop, which retries one
  host forever.
- `src/relay_pool.rs:108-121`: `alternates_of`, the source of the list that goes
  unused on the reverse road.

## Suggested fix

1. Give the reverse road the same host loop the forward road has. Extract the
   per-host attempt from `Relay::connect` into a helper that takes a closure
   performing one protocol step, and use it for `websocket` and `post_json`:
   try the primary, then the next host after `HOST_STAGGER` or at once after a
   failure, and return the first success.
2. Let `relay node` use a relay that carries alternates. The pair stores the
   relay URL that minted it, which is the primary; build the relay inside
   `run_node` with `Relay::new(&pair.relay, None)` rather than the
   `Relay::single` at `src/relay_reverse.rs:413`, so the pool is read and the
   alternates are available. Keep `Relay::single` for tests, where one host is
   the point, and keep the `Relay::single` at `src/cli/cmd/relay.rs:123` as the
   validation it is, or drop it once the relay is built once.
3. Establish, before relying on it, that the relay accepts a pair's node socket
   on any host of its deployment. The token rule at
   `src/relay_pool.rs:51-60` says the token goes to each host of the
   deployment, which is evidence for it, but the reverse protocol's node socket
   is bound to a pair name and is not proven here. If the relay refuses an
   alternate host, record that and keep the single-host behaviour with a clear
   error rather than a silent retry loop.
4. Report the host list in the pair output, so the operator can see that a pair
   is bound to one relay and which hosts a node may move to. Add the field to
   the `--json` document rather than changing the text lines.

## Acceptance criteria

- A `Relay` built for the reverse road tries its alternates when the primary
  does not answer, and the log names the host that carried the call.
- `relay node` reconnects to a working alternate host after the primary stops
  answering, with the same backoff it uses today.
- `relay pair --json` names the relay and its alternates, or states that the
  pair is bound to one host.
- The existing tests in `tests/relay_reverse.rs` still pass against a
  single-host fake relay.

## Notes

- Related filed issues: #359 (relay alternates chosen once at startup), which
  is about the order of the list on the forward road; #360 (the session budget
  is a compile-time constant), which is the same class of per-deployment
  constant.
- Related record entries: T-049 (`TODO/INDEX.md:97`) moves the relay client to
  a shared crate and takes `ws_relay.rs` with it, so the split between the two
  halves should be settled first; T-056 (`TODO/INDEX.md:104`) plans the dialers
  that would host this loop.
- Not covered: whether the relay deployment serves the reverse protocol on
  every host of its pool. The measured fact in the record is about the forward
  road: on 2026-11-04 each of the 37 hosts of the pool reached the edge
  address through `/trace?target=` (`docs/protocol.md:215`). The reverse
  protocol was not measured against the pool.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-23T08:58:23Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-18`). Relay pool hosts still answer HTTP 503 and no shared multi-host pair store exists yet (`T-200`). Kept open.
````

<a id="398"></a>

### #398: transport websocket: the WebSocket road dials its relay directly, so the global proxy and the pins do not reach it

Opened 2026-11-07T15:56:46Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:56Z.
Entries: T-201.

````markdown
## Problem

`transport::websocket::WebSocketTunnel` opens its TCP connection with
`super::Direct::new().connect(&url_host, url_port, timeout)`
(`src/transport/websocket.rs:181-182`) and then discards the `host` and `port`
the trait handed it (`src/transport/websocket.rs:184-185`). `Direct` resolves
the name with the system resolver and connects the socket itself. It does not
consult the proxy, `NO_PROXY`, the `--resolve` pins or the DoH chain, because
none of those live in `Direct`.

The project's own client WebSocket states the opposite rule in its doc comment:
"The TCP goes through the egress layer of podnet (issue 191): `--proxy`,
NO_PROXY, `--resolve`, the system resolver and DoH"
(`src/ws.rs:120-123`), and implements it with
`crate::egress::dial(&host, port, None, timeout)` (`src/ws.rs:155`). The relay
road uses the same layer (`src/ws_relay.rs:605`), the doctor samples through it
(`src/doctor.rs:744`), and `Chain` is documented as the thing that makes the
tool usable across environments without the user knowing which mechanism their
network allows (`src/transport/mod.rs:260-265`).

So of the four roads the transport module declares, this one opens its TCP with
a raw `Direct` instead of the egress layer, and it is the road that exists for
networks which inspect traffic and only let through what looks like web
browsing. Those are the networks most likely to have a proxy in front of them.

Two smaller defects sit in the same function. `parse_ws_url` splits the
authority with `rsplit_once(':')` and has no bracket handling
(`src/transport/websocket.rs:142-150`), so `wss://[::1]:8443/ws` yields the host
`[::1]`, which fails both the dial and the `ServerName` conversion at
`src/transport/websocket.rs:196`. The same class of defect was fixed on the
relay road, where `Host::parse` now keeps an IPv6 address unbracketed and adds
the brackets back when it writes a URL (`src/ws_relay.rs:137-149`). And the TLS
configuration is built with `util::tls::client_config(&url_host, false, None)`
(`src/transport/websocket.rs:193`), which happens to reach the same root store
only because the fallback path delegates to `trust::context()`
(`src/util/tls.rs:32-37`); the other roads ask `trust::context()` directly and
pin ALPN to `http/1.1` (`src/ws.rs:161`, `src/ws_relay.rs:610`), which this
road does not.

## Why it matters

The transport module is the seam the project plans to grow through: issue #377
describes it as "the seam for adding relay networks" and proposes writing new
transports against the trait. `WebSocketTunnel` is the template a new transport
copies, and the template reaches past the egress layer. A new road written this
way compiles, passes its own unit tests, and then fails on exactly the hosts
the road was written for, with an error that names the relay host rather than
the missing proxy, because `Direct`'s error text is
"cannot resolve {host}:{port}" or "cannot connect to {host}:{port}"
(`src/transport/mod.rs:117`, `:176-179`).

For a user, the consequence is that `--proxy` silently does not apply to this
road. The proxy is set globally and applies everywhere else, so nothing in the
command line or the log says that this road ignores it.

## Evidence

Read from the code at commit `c52b8e0`; no run was made: no command in this repository constructs a `WebSocketTunnel`, so there is nothing to run without writing a test caller.

The comparison that settles it is a read of two functions that do the same job:

- `src/ws.rs:155`: `crate::egress::dial(&host, port, None, timeout)`, with the
  doc comment at `src/ws.rs:120-123` naming what that layer carries.
- `src/transport/websocket.rs:181-182`: `super::Direct::new().connect(...)`,
  with no egress call anywhere in the function.

A run that would settle it needs no third-party relay, only a proxy that
refuses and a loopback WebSocket server:

1. Start a plain `ws://` echo server on `127.0.0.1`.
2. Set `--proxy` to a proxy that answers 403 for every CONNECT, with the target
   host in no `NO_PROXY` list.
3. Build a `WebSocketTunnel` whose URL is that loopback server and call
   `connect`.

What the code gives today: the connection succeeds, because `Direct` dialed
loopback without asking the proxy. `ws::dial` against the same URL with the same
proxy fails with the proxy's refusal. The same pair of runs with a name that
only the proxy can resolve shows the second half: `Direct` fails with a resolver
error where `egress::dial` succeeds.

## Affected code path

- `src/transport/websocket.rs:181-182`: the direct dial, the defect.
- `src/transport/websocket.rs:184-185`: the trait's `host` and `port` are
  discarded, so a caller cannot supply the destination either.
- `src/transport/websocket.rs:142-150`: `parse_ws_url`, no IPv6 bracket
  handling.
- `src/transport/websocket.rs:193-197`: the TLS configuration, which does not
  pin ALPN and does not ask `trust::context()` directly.
- `src/ws.rs:120-123` and `:155`: the client WebSocket that does apply the
  egress layer, the in-tree precedent.
- `src/ws_relay.rs:605-619`: the relay road's WebSocket, which dials through
  `egress::dial` and pins ALPN to `http/1.1`, the same precedent.
- `src/transport/mod.rs:260-265`: `Chain`'s doc comment, which promises the
  user does not have to know which mechanism their network allows.
- `src/cli/opts.rs:253-282`: `network_options`, where `--proxy`, `--no-proxy`
  and `--resolve` are installed process-wide.

## Suggested fix

1. Replace the direct dial with `crate::egress::dial(&url_host, url_port, None, timeout)`
   and map its error into `TransportError` the way `ws::dial` maps it, so the
   road takes the global proxy, `NO_PROXY`, the pins and the DoH chain.
2. Decide what the trait's `host` and `port` mean for this road and say so.
   Either use them as the destination and treat `self.url` as the path, or
   document that this transport takes its destination from its URL and the
   trait's arguments are unused. Issue #377 proposes declaring the addressing
   mode per transport, which is where this belongs.
3. Add bracket handling to `parse_ws_url`, following `Host::parse`
   (`src/ws_relay.rs:137-149`): strip the brackets for the dial and the server
   name, and add them back when a URL is written.
4. Pin ALPN to `http/1.1` on the TLS configuration and build it from
   `crate::trust::context()`, as `src/ws.rs:161` and `src/ws_relay.rs:610`
   do, so the road cannot be negotiated onto HTTP/2 where an upgrade is not
   valid.
5. Add a test that runs the transport against a loopback server with a proxy
   set and a name only the proxy can resolve, asserting that the proxy is used.
   The existing `bytes_go_through_a_local_relay` test in `src/ws_relay.rs`
   is the shape to copy.

## Acceptance criteria

- A `WebSocketTunnel` connect goes through `egress::dial`, so a configured
  proxy is used and a `NO_PROXY` entry is honoured.
- `wss://[::1]:8443/ws` parses, and the host reaching the dial and the server
  name is `::1`.
- The TLS configuration pins `http/1.1`.
- The existing tests in `src/transport/websocket.rs` still pass, including
  `websocket_transport_reports_its_name`.

## Notes

- Related filed issues: #377 (transport: declare the addressing mode on the
  Transport trait), which is the contract this road's destination handling
  belongs to; #377 is filed, so this body is scoped to the dial path and the
  URL parsing, not to the trait.
- Related record entries: T-056 (`TODO/INDEX.md:104`) plans the dialers for
  direct, the egress proxy, the relay and the other roads, and T-049
  (`TODO/INDEX.md:97`) moves the relay client to a shared crate. Both are the
  right home for a shared dial path; this defect is in the road that exists
  today.
- Not covered: no command in this repository constructs a `WebSocketTunnel`
  today. The module is a public library surface exercised by its own unit
  tests, so the defect is latent rather than user-visible, and that is stated
  rather than hidden. `transport::ssh::SshRelay` is a separate case: it has
  its own `proxy` field (`src/transport/ssh.rs:39-41`) which no command
  populates, so it too takes no global proxy, but it does not reach past the
  egress layer to a raw dial, and its own knob is at least visible in its
  type.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:53Z:

````markdown
Done in T-201, commit 35d2a3b: WebSocketTunnel dials through the egress layer and parses IPv6 hosts. Tests: transport::websocket::tests::parses_an_ipv6_host, websocket_transport_reports_its_name.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="399"></a>

### #399: serve: `root_404` is never set, so a directory with no `index.html` reports the origin's normal 404 as a warning

Opened 2026-11-07T15:56:46Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:28:57Z.
Entries: T-202.

````markdown
## Problem

`Show::root_404` exists to tell the verify step that a 404 at `/` is the origin's normal answer. Its doc comment names the case: "The origin answers 404 for `/` as its normal answer: `serve` of a directory with no `index.html` (issue 119)" (`src/cli/opts.rs:112-114`). The field is read in exactly one place, the accepted-status match of the verify (`src/cli/cmd/run.rs:31-36`), which carries the arm `(true, false) => &[404]` for it.

No site sets it to true. `TunnelOpts::show()` builds the struct with the literal `root_404: false` (`src/cli/opts.rs:120-126`, the value at `src/cli/opts.rs:124`), and `Show` derives `Default` (`src/cli/opts.rs:108`), which is a second constructor and leaves the field false as well. A search for the identifier over `src/` returns three lines: `src/cli/opts.rs:114` (the field), `src/cli/opts.rs:124` (the literal `false`) and `src/cli/cmd/run.rs:31` (the read). `serve` calls `args.common.show()` at `src/cli/cmd/share.rs:151` and passes the result to `run_tunnel`, so the value reaches the verify as false on every command.

The commit that added the field documents the behaviour it was meant to produce. Its message reads "serve: a 404 for / of a directory with no index.html is the normal answer, at info (before: a warning)" (commit 0775407, whose subject names issue 119). The branch the flag selects is present in `src/tunnel.rs:1266-1270`:

```rust
if accepted.contains(&response.status) {
    info!(%url, status = response.status, "the origin answered HTTP {}, its normal answer; the tunnel is up", response.status);
} else {
    tracing::warn!(%url, status = response.status, "the origin answered HTTP {}; the tunnel is up", response.status);
}
```

Because `accepted` is always empty for `serve`, the first branch is unreachable for the 404 case and the second runs instead.

## Why it matters

`podnet serve --dir DIR` on a directory with no `index.html` is a supported configuration. `static_router` builds the router with no index and `ServeDir` answers 404 for `/` (`src/service.rs:108-150`). Every such start writes a `WARN` line that says the origin answered HTTP 404, on a session that is working exactly as configured. An operator who greps the log for warnings sees a defect report on a healthy start, and a supervisor that alerts on `WARN` pages about nothing. The `info` line that names the 404 as the normal answer never appears.

The unreachable arm also means the field protects nothing. If the verify ever changes so that a non-2xx status becomes fatal, the plumbing looks wired but is not, and the regression would not be caught by the existing arms.

## Evidence

Read from the code at commit `c52b8e0`. No live run was made.

1. `grep -rn root_404 src/` returns three lines: `src/cli/opts.rs:114` (the field declaration), `src/cli/opts.rs:124` (`root_404: false`) and `src/cli/cmd/run.rs:31` (the read). No other file mentions the identifier, and no test builds a `Show` with the field true.
2. `src/cli/cmd/run.rs:31-36` is the only reader. The arms for `(true, true)` and `(true, false)` cannot be reached.
3. `src/cli/cmd/share.rs:149` and `:151` pass `args.common.show()` into `preflight` and `run_tunnel` for `serve`. `TunnelOpts::show()` (`src/cli/opts.rs:120-126`) is the only builder of `Show`.
4. A `static:` origin with no `index.html` answers 404 for `/`: `static_router` uses `ServeDir::new(canonical).append_index_html_on_directories(true)` with a `not_found_service` that writes "Not Found" (`src/service.rs:108-150`).
5. `git log -S root_404 -- src/` shows the field added by 0775407, "resolve, verify: a new name that one DoH operator does not know yet (issue 119)", whose message lists the serve line quoted above.

What a run would have to show: `podnet serve --dir DIR` where `DIR` has no `index.html`, with `RUST_LOG=info`, on a host that can provision a quick tunnel. Today the log carries `WARN ... the origin answered HTTP 404; the tunnel is up`. After the fix it carries `INFO ... the origin answered HTTP 404, its normal answer; the tunnel is up`, with no `WARN` for the 404. The live run was not made because a quick tunnel needs the Cloudflare provisioning service, which this environment does not reach.

## Affected code path

- `src/cli/opts.rs:112-114` - the `root_404` field and its doc comment, which names `serve` of a directory with no `index.html`.
- `src/cli/opts.rs:120-126` - `TunnelOpts::show()`, the only constructor, hardcoding `root_404: false` at line 124.
- `src/cli/cmd/share.rs:143-146` - `serve` builds one `Service::Static` catch-all rule, the case the field describes.
- `src/cli/cmd/share.rs:151` - `serve` passes `args.common.show()` to `run_tunnel`.
- `src/cli/cmd/run.rs:31-36` - the accepted-status match, whose `(true, ...)` arms are unreachable.
- `src/tunnel.rs:1266-1270` - the info and warn branches of the verify fetch, selected by `accepted`.
- `src/service.rs:108-150` - `static_router`, which answers 404 for `/` when the directory has no `index.html`.

## Suggested fix

1. Derive the value instead of carrying a hand-set flag. In `tunnel()` after `config.ingress` is final, compute `root_404` as true when the ingress is a single rule whose service is `Service::Static { spa: false }` and no other rule exists, and store it on `Config` so `run_tunnel` reads it. `src/config.rs` is 1207 lines and is in `scripts/size-allow.txt`, where an allowlisted file can only become smaller and `scripts/check-size.py` makes growth a CI fault, so the field either lands with an offsetting removal from that file or its split comes first.
2. Alternatively add a `root_404: bool` to `TunnelOpts` that only `serve` sets, and read it in `show()`. The derived form is preferred because it also covers a `--config` file whose catch-all is `static:`.
3. Add a unit test that builds the `Show` for `podnet serve --dir DIR` with no `index.html` and asserts the value is true. The test fails today.
4. Add a unit test of `verify_fetch` (or of `verify_accepting` through a local HTTP server that answers 404) that a 404 with `accepted = &[404]` returns `Ok` and logs at info, with no warning. The test fails today.
5. Keep the `(true, true)` and `(true, false)` arms, now reachable, or collapse them into one `accepted` list built from both conditions.

## Acceptance criteria

- `grep -rn root_404 src/` finds a site that sets the field true, not only the literal `false` at `src/cli/opts.rs:124`.
- A unit test fails today and passes after the fix: the `Show` used by `podnet serve --dir DIR` (no `index.html`) reports `root_404` true.
- A unit test fails today and passes after the fix: a 404 answer with `accepted = &[404]` takes the info branch of `src/tunnel.rs:1266-1270` and emits no warning.
- `podnet serve --dir DIR` with no `index.html` emits no `WARN` line naming HTTP 404 on a healthy start.

## Notes

- Issue 119 is closed. Its serve item was meant to be fixed by 0775407; that change added the plumbing and the log branch but never set the field, so this is the remaining half of that item rather than a new request.
- `share` does not use the field. `run_share` calls `handle.verify_url`, which passes `&[]` (`src/tunnel.rs:1188-1189`). A share session's own 404 is a different case and is not claimed here.
- `tunnel` and `demo` pass through the same `Show`, so a derived value fixes all three commands at once.
- No live run was performed. Everything above is read from the code at the stated commit.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:54Z:

````markdown
Done in T-202, commit 7074262: serve of a directory with no index.html logs no WARN for the 404 at /. Tests: serve_show_root_404.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="400"></a>

### #400: share: the `--json` ready line carries no `schema` and no `podnet` key

Opened 2026-11-07T15:56:47Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:04Z.
Entries: T-203.

````markdown
## Problem

Every JSON document podnet prints on stdout carries two keys. `status::stamped` inserts `schema` (the integer 1) and `podnet` (the version and commit) into any object, and its doc comment states the rule: "each JSON document of podnet has the two keys" (`src/status.rs:119-127`). The commands that print a state document follow it. `announce` stamps the ready document of `tunnel` and `demo` before printing (`src/cli/cmd/run.rs:248-249`). `serve --local` stamps (`src/cli/cmd/share.rs:215`). `tunnel --check` stamps (`src/cli/cmd/tunnel.rs:166`). `doctor --agent --json`, `ports --json`, `ps --json`, the `net` probes and `agent up` all stamp.

`share` does not. `run_share` prints its ready document with a bare `serde_json::json!` (`src/cli/cmd/run.rs:79-90`):

```rust
if show.json {
    println!(
        "{}",
        serde_json::json!({
            "event": "ready",
            "url": public,
            "tunnel_id": handle.tunnel_id().to_string(),
            "locations": handle.locations(),
            "leg": handle.leg(),
            "pin": pin,
        })
    );
}
```

`run_share` contains no call to `podnet::status::stamped`. The only `stamped` call in `src/cli/cmd/run.rs` is at line 248, inside `announce`. The `verified` line that `run_share` prints after the ready line (`src/cli/cmd/run.rs:119`) is unstamped in every command, so it is consistent and is not the subject here. The ready line is the one that differs.

## Why it matters

A script that reads `podnet share --json` as a stream of JSON objects cannot tell which build produced the document and cannot filter on `schema` the way it can for every other podnet JSON document. The rule stated at `src/status.rs:120` is the contract a generic reader relies on, and one command breaking it forces a special case for `share`. When a share session misbehaves, the captured output carries no version line unless the operator also ran `podnet status`, so a bug report cannot be tied to a build.

## Evidence

Read from the code at commit `c52b8e0`. No live run was made.

1. `grep -n stamped src/cli/cmd/run.rs` returns one hit, line 248, inside `announce`. `run_share`, lines 61 to 128, contains no call to `stamped`.
2. `grep -rn "status::stamped" src/cli/` returns eight hits, and none of them is in `run_share`: `src/cli/cmd/net/mod.rs:246`, `src/cli/cmd/host.rs:176`, `src/cli/cmd/host.rs:235`, `src/cli/cmd/instances.rs:36`, `src/cli/cmd/tunnel.rs:166`, `src/cli/cmd/share.rs:215`, `src/cli/cmd/agent.rs:173`, `src/cli/cmd/run.rs:248`.
3. `src/status.rs:119-127` is `stamped` and the doc comment that states the two-key rule.
4. `src/cli/cmd/run.rs:79-90` is the `show.json` branch of `run_share`, quoted above.

What a run would have to show: `podnet share --port 3000 --json` on a host with a local HTTP server on port 3000 and a reachable quick-tunnel service. Today the first stdout line is `{"event":"ready","url":"https://...","pin":...}` with no `schema` and no `podnet`. After the fix the line carries both keys, in the same shape as the `tunnel` ready line. The live run was not made because the command provisions a quick tunnel, which needs the Cloudflare service.

## Affected code path

- `src/cli/cmd/run.rs:79-90` - the `show.json` branch of `run_share`, the only JSON print in the share path, unstamped.
- `src/status.rs:119-127` - `stamped` and the doc comment that states the two-key rule.
- `src/cli/cmd/run.rs:248-249` - `announce` stamps, which is why `tunnel` and `demo` are correct.
- `src/cli/cmd/share.rs:215` - `serve --local` stamps.
- `src/cli/cmd/tunnel.rs:166` - `tunnel --check` stamps.
- `src/cli/cmd/run.rs:119` - the `verified` line of `run_share`, unstamped in every command, so consistent and out of scope.

## Suggested fix

1. Wrap the document in `podnet::status::stamped(...)` at `src/cli/cmd/run.rs:80-90`, exactly as `announce` does at line 248.
2. Move the construction into a small helper, for example `fn share_ready_doc(handle: &TunnelHandle, public: &str, pin: Option<&str>) -> serde_json::Value`, and have the print call it. The helper is then testable without a tunnel.
3. Add a unit test that calls the helper and asserts the object has `schema` equal to 1 and a non-empty `podnet` string. The test fails today.
4. Add a test that walks the commands with a `--json` flag and asserts each printed document carries `schema`, so a new command cannot drift the same way.

## Acceptance criteria

- A test fails today and passes after the fix: the ready document printed by `run_share` under `--json` has `schema` equal to 1 and a non-empty `podnet` string.
- `podnet share --port P --json` prints a first line with both keys, matching the shape of the `podnet tunnel --json` ready line.
- The `tunnel`, `demo`, `serve --local` and `tunnel --check` documents keep both keys.

## Notes

- The `verified` line is unstamped in every command (`src/cli/cmd/run.rs:119` in `run_share`, `src/cli/cmd/run.rs:155` in `run_demo`), so it is consistent and is not claimed here.
- The ready document that `--detach` writes to the parent (`src/detach.rs:352-371`) is unstamped for every command. That is a wider question about the detached protocol and is not claimed here.
- The PIN appears in the ready document (`src/cli/cmd/run.rs:88`). It is shown to the operator on the same command, so this is not a new disclosure, and the fix does not change it.
- No live run was performed. Everything above is read from the code at the stated commit.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:56Z:

````markdown
Done in T-203, commit 6197ff3: the ready line of share --json has schema and podnet. Tests: share_ready_doc_is_stamped.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="401"></a>

### #401: tunnel: `--config` silently discards the origin flags and the per-origin flags

Opened 2026-11-07T15:56:48Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:34Z.
Entries: T-204.

````markdown
## Problem

`podnet tunnel --config FILE` loads a cloudflared YAML file. When `--config` is given, the command builds the ingress from the file and skips the flag-built ingress entirely. The guard is a single condition at `src/cli/cmd/tunnel.rs:98`, and everything the origin flags do lives inside it:

- `--forward` is read and turned into a `Service::Forward` rule at `src/cli/cmd/tunnel.rs:100-108`.
- `--url`, `--unix`, `--port`, `--tcp` and `--hello-world` are read by `pick_optional_service` at `src/cli/cmd/tunnel.rs:111-124`.
- `--no-tls-verify`, `--http-host-header` and `--strip-accept-encoding` are read into the `OriginOptions` of that rule at `src/cli/cmd/tunnel.rs:112-116`.

With `--config` on the command line, none of those lines runs, and nothing reports it. There is no warning, no usage error and no mention in the help text of either flag group. The `--check` path reports the ingress of the file only, so the plan looks complete while the flags were dropped.

The README's configuration-file section (`README.md:307-362`) documents the precedence for the flags it mentions: "`--token`, `TUNNEL_TOKEN` and `--credentials-file` win over the file" and "`protocol:` and `ha-connections:` of the file are used. A flag (`--protocol`, `--ha-connections`) wins over the file." It says nothing about the origin flags or the three per-origin flags, so a reader has no basis to expect either behaviour.

## Why it matters

An operator who writes `podnet tunnel --config cfg.yml --port 8080` because the config file carries a named tunnel and the local origin is on 8080 gets a tunnel that serves whatever `cfg.yml` says, and nothing on the command line tells them the port was ignored. The session looks healthy, the URL verifies, and the wrong origin answers. The same applies to `--forward`: `podnet connect` needs the `forward` endpoint in the ready document, and a `--config` run with `--forward` produces no such endpoint, so a client that rebuilds the `wss://` URL by hand fails.

The three per-origin flags are worse in a specific case. `--no-tls-verify` is the supported answer to an origin with a self-signed certificate. With `--config`, the flag is dropped and the rule's `originRequest.noTLSVerify` is whatever the file says, so an operator who adds the flag to work around a certificate failure gets the same failure with no explanation.

## Evidence

Read from the code at commit `c52b8e0`. No live run was made.

1. `src/cli/cmd/tunnel.rs:98` is `if args.config.is_none() {`. The block that follows, lines 98 to 134, is the only place `args.forward`, `pick_optional_service(&args)` and the three per-origin flags are read.
2. `grep -n "args.forward\|args.no_tls_verify\|args.http_host_header\|args.strip_accept_encoding\|pick_optional_service" src/cli/cmd/tunnel.rs` returns six hits, all inside that block or its definition: `:100`, `:111`, `:113`, `:114`, `:115` and the definition of `pick_optional_service` at `:207`.
3. The `--check` report is built from `config.ingress`, which the file filled. `preflight` lists the rules of the file (`src/preflight.rs:283-291`) and never mentions the flags.
4. `README.md:307-362` documents the config file. Its precedence bullets cover `--token`, `--credentials-file`, `--protocol` and `--ha-connections` only.

What a run would have to show: a config file with `tunnel: NAME` and `credentials-file:`, plus one `--url` or `--port` flag. `podnet tunnel --config cfg.yml --port 8080 --check --json` prints a plan whose `ingress` comes from the file, with no line naming the dropped flag. After the fix the command either refuses the combination with exit 64 or prints a warning naming each dropped flag. The live run was not made because a named tunnel needs a real token and the edge.

## Affected code path

- `src/cli/cmd/tunnel.rs:98` - the `if args.config.is_none()` guard that skips the flag-built ingress.
- `src/cli/cmd/tunnel.rs:100-108` - the `--forward` rule, inside the guard.
- `src/cli/cmd/tunnel.rs:111-124` - the `pick_optional_service` call, which reads `--url`, `--unix`, `--port`, `--tcp` and `--hello-world`, defined at `src/cli/cmd/tunnel.rs:207`.
- `src/cli/cmd/tunnel.rs:112-116` - the `OriginOptions` built from `--no-tls-verify`, `--http-host-header` and `--strip-accept-encoding`.
- `src/cli/cmd/tunnel.rs:56-64` - the declarations of the three per-origin flags, with help text that promises the behaviour.
- `src/preflight.rs:283-291` - the `--check` plan, which lists the file's rules and no dropped flag.
- `README.md:307-362` - the configuration-file section, whose precedence bullets omit these flags.

## Suggested fix

1. Refuse the combination. In `tunnel()`, when `args.config.is_some()` and any of `--url`, `--unix`, `--port`, `--tcp`, `--hello-world`, `--forward`, `--no-tls-verify`, `--http-host-header` or `--strip-accept-encoding` is set, return a usage error (exit 64) naming each flag given and pointing at the `ingress:` key of the file. The error is cheap to produce and leaves no silent case.
2. If refusal is too strict for a script that always passes the flags, emit one warning line per dropped flag instead, at `WARN`, before the plan is built, and add the dropped flags to the `--check` report so the plan names them.
3. Make the three per-origin flags apply to a `--config` run when the file's top-level `originRequest` is absent, or state in the help text that they apply only without `--config`. The single point where the flags meet the file is `args.common.apply` at `src/cli/cmd/tunnel.rs:135`, which runs after the guard, so whichever way the decision goes it is made there.
4. Add a test for each branch: a `--config` run with one origin flag gives exit 64 (or the warning), and a `--config` run with `--no-tls-verify` and a file whose rule sets `noTLSVerify: false` reports the conflict.

## Acceptance criteria

- A test fails today and passes after the fix: `podnet tunnel --config FILE --port 8080` exits 64 with a message naming `--port`, or prints a warning naming `--port` and adds it to the `--check` report.
- A test fails today and passes after the fix: `podnet tunnel --config FILE --no-tls-verify` with a file whose rule does not set `noTLSVerify` reports the conflict instead of dropping the flag.
- A test fails today and passes after the fix: `podnet tunnel --config FILE --forward tcp://127.0.0.1:22` reports the dropped flag rather than starting a tunnel with no forward endpoint.
- The help text of each affected flag states whether it applies with `--config`.
- A `--config` run with no origin flag still behaves as today.

## Notes

- cloudflared's own behaviour is not cited here as a target; the point is that podnet's flags promise behaviour that the code does not deliver when `--config` is present.
- Issue 172 already handles the token case: a `--token` on the command line together with `--credentials-file` is a usage error, and `TUNNEL_TOKEN` gives way to the file with a warning (`src/cli/cmd/tunnel.rs:73-89`). The same pattern is what this issue asks for on the origin side.
- Issue 241 hardened the unknown-key check on the file, so an unexpected key in a rule is an error (`src/ingress.rs:410-412`). The flag side has no equivalent guard.
- No live run was performed. Everything above is read from the code at the stated commit.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:57Z:

````markdown
Done in T-204, commit 71a0afe: tunnel --config refuses the origin flags with exit 64 and names each flag. Tests: tunnel_config_with_origin_flag_is_usage_error, origin_flags_are_named.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="402"></a>

### #402: detach: a detached child that starts another detached instance inherits `PODNET_DETACH_SUPERVISED`, so `stop` cannot signal it cleanly

Opened 2026-11-07T15:56:49Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:03Z.
Entries: T-205.

````markdown
## Problem

A detached child learns that it runs under a supervisor from the environment variable `PODNET_DETACH_SUPERVISED` (`src/detach.rs:38`). The value decides which lock the instance takes: the child lock when it is set, the instance lock otherwise (`src/detach.rs:164-171`).

The parent of a new detached instance does not clear that variable. `start_inner` builds the child's environment from `split_args()`, which calls `autostart::split_secrets` (`src/detach.rs:262-267`). `split_secrets` copies every variable of the environment whose name starts with `PODNET_` into the entry's variables, with one exclusion (`src/autostart.rs:178-182`):

```rust
for (k, v) in std::env::vars() {
    if k.starts_with("PODNET_") && k != "PODNET_ERROR_PROGRAM" && env(&k).is_some() {
        vars.push((k, v));
    }
}
```

`PODNET_DETACH_SUPERVISED` is not excluded. `start_inner` then passes those variables to the child and explicitly overrides four of the five detach variables (`src/detach.rs:513-520`):

```rust
.envs(vars.iter().map(|(k, v)| (k.as_str(), v.as_str())))
.env(NAME_VARIABLE, &name)
.env(HASH_VARIABLE, &hash)
.env(READY_TIMEOUT_VARIABLE, options.ready_timeout.as_secs().to_string())
.env(COMMAND_VARIABLE, command)
```

`NAME_VARIABLE`, `HASH_VARIABLE`, `READY_TIMEOUT_VARIABLE` and `COMMAND_VARIABLE` are set after `envs`, so a stale value from the caller's environment cannot survive. `SUPERVISED_VARIABLE` has no such line, and `unix::prepare()` resets file descriptors and signals but not the environment (`src/detach.rs:1038`). The result is that a detached child which itself starts a detached instance produces a grandchild whose environment still says it is supervised.

The grandchild therefore takes the child lock of its own name. When its record is new, `child_begin` falls through the supervised branch and writes a record with `supervisor: None` while holding the child lock (`src/detach.rs:164-190`). `podnet stop` then finds an instance whose record has no supervisor and whose instance lock nobody holds, so `targets()` returns an empty list (`src/detach.rs:709-716`), no `SIGTERM` is sent, the command waits out its full timeout, and only then sends `SIGKILL` (`src/detach.rs:723-748`).

## Why it matters

`podnet stop NAME` promises a clean stop. For an instance in this state it delivers a kill after the timeout, which is 10 seconds by default (`src/cli/mod.rs:182-185`, "Seconds to wait before SIGKILL"). The instance gets no chance to drain its streams, close its edge registrations or write its log tail. The same path is used by `podnet agent down` for every `expose-` instance (`src/cli/cmd/agent.rs:195-203`) and by `podnet warp down` for the `warp` and `warp-tun` instances (`src/warp/up.rs:545-552`), so a nested start degrades every stop path at once.

The instance also reports itself wrongly. `podnet ps` shows it with no supervisor, which is true of the record but not of the process, and the lock layout no longer matches the record's shape, so the reasoning in `instances::remove` and `detach::stop` about which lock belongs to whom no longer holds.

## Evidence

Read from the code at commit `c52b8e0`. No live run was made.

1. `src/detach.rs:38` defines `SUPERVISED_VARIABLE`. `src/detach.rs:164-171` reads it and selects `paths.child_lock` when it is set.
2. `src/autostart.rs:178-182` copies every `PODNET_` variable of the environment except `PODNET_ERROR_PROGRAM`. `PODNET_DETACH_SUPERVISED` matches `starts_with("PODNET_")` and is not the excluded key.
3. `src/detach.rs:513-520` overrides `NAME_VARIABLE`, `HASH_VARIABLE`, `READY_TIMEOUT_VARIABLE` and `COMMAND_VARIABLE` after `envs`. No line mentions `SUPERVISED_VARIABLE` in `start_inner`.
4. `grep -n SUPERVISED_VARIABLE src/detach.rs` returns three hits: `:38` (the constant), `:164` (the read in `child_begin`) and `:892` (the supervisor writing it for its own child). The only writer in the tree is the supervisor at `:892`.
5. `src/detach.rs:709-716` is `targets()`. With `record.supervisor == None` and the instance lock free, the match reaches `_ => Vec::new()`.
6. `src/detach.rs:723-748` sends no signal in that case, waits for `timeout`, then builds `pids` from `held(&p.child_lock)` and sends `SIGKILL`.

What a run would have to show: a supervised detached instance whose command starts a second detached instance, then `podnet stop SECOND` with `--timeout` set short. Today the log shows no stop line until the timeout expires and the second instance is killed rather than asked to stop. A direct probe is available without any account: run `PODNET_DETACH_SUPERVISED=1 podnet tunnel --port <free port> --detach --name nested` on a host that can provision a quick tunnel, then `podnet stop nested`. The environment variable stands in for the inherited value and reproduces the same `child_begin` branch. No live run was made here because the command provisions a quick tunnel.

## Affected code path

- `src/detach.rs:38` - `SUPERVISED_VARIABLE`, the only signal that a child runs under a supervisor.
- `src/detach.rs:164-171` - `child_begin` selects the child lock from that variable.
- `src/detach.rs:172-190` - the supervised branch, which keeps an existing record, and the fall-through that writes a record with `supervisor: None` while the child lock is held.
- `src/autostart.rs:178-182` - the copy of every `PODNET_` variable into the entry's variables.
- `src/detach.rs:262-267` - `split_args`, which feeds that copy into `start_inner`.
- `src/detach.rs:513-520` - the child's environment, which overrides four detach variables and not `SUPERVISED_VARIABLE`.
- `src/detach.rs:709-716` - `targets()`, which returns an empty list for this shape.
- `src/detach.rs:723-748` - the wait, the `SIGKILL` fallback and the lock check.

## Suggested fix

1. Clear the variable in the parent before the spawn. Add `.env_remove(SUPERVISED_VARIABLE)` next to the four `.env` lines at `src/detach.rs:513-520`, so the value the caller inherited cannot reach the new child. This is the smallest correct fix and matches the treatment the other four variables already have.
2. Also clear it in the supervisor's spawn path at `src/detach.rs:888-893` for symmetry, even though the supervisor sets it explicitly.
3. Exclude the detach bookkeeping variables from the copy in `src/autostart.rs:178-182`, the way `PODNET_ERROR_PROGRAM` is excluded, so an autostart entry written from inside a detached instance does not carry them either.
4. Make `child_begin` refuse the inconsistent state instead of writing a record that contradicts the lock it holds: when `supervised` is true and no record exists, either write `supervisor: Some(<the pid from the environment>)` or fail with a message naming the stale `PODNET_DETACH_SUPERVISED`.
5. Add a test that spawns a child with `PODNET_DETACH_SUPERVISED` set and no existing record, and asserts the record it writes has a supervisor, or that the start fails. The test fails today.
6. Add a test of `targets()` for the shape "record with no supervisor, instance lock free, child lock held", asserting it is non-empty. The test fails today.

## Acceptance criteria

- A test fails today and passes after the fix: `start_inner` builds a child environment with no `PODNET_DETACH_SUPERVISED` when the caller's environment has one.
- A test fails today and passes after the fix: `child_begin` with `PODNET_DETACH_SUPERVISED` set and no existing record either fails or writes a record whose `supervisor` is set.
- A test fails today and passes after the fix: `detach::stop` for an instance whose record has no supervisor and whose child lock is held sends `SIGTERM` to the recorded pid within one poll interval, and does not reach the `SIGKILL` path when the process stops.
- `PODNET_DETACH_SUPERVISED=1 podnet <cmd> --detach --name N` followed by `podnet stop N` completes without waiting out the stop timeout.

## Notes

- The trigger is uncommon: it needs a detached instance whose command starts another detached instance. The code path is reachable through the library and through any command that accepts `--detach`, and the environment variable reproduces the same branch directly, which is why the defect is worth fixing even though the natural trigger is rare.
- The four variables that `start_inner` does override show the intended discipline; `SUPERVISED_VARIABLE` is the one left out.
- The supervisor's own spawn (`src/detach.rs:888-893`) sets the variable explicitly for its child and is correct.
- No live run was performed. Everything above is read from the code at the stated commit.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:58Z:

````markdown
Done in T-205, commit e4ad540: a nested detached start does not inherit PODNET_DETACH_SUPERVISED. Tests: detach::spawn::tests::child_env_has_no_supervised_variable, split_secrets_skips_supervised_variable.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="403"></a>

### #403: agent: `agent status` has no `--json`, so the state command of the group cannot be scripted

Opened 2026-11-07T15:56:50Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:53Z.
Entries: T-206.

````markdown
## Problem

`podnet agent` has three subcommands: `up`, `down` and `status` (`src/cli/cmd/agent.rs:14-35`). `up` prints one JSON document and exits with a documented code (`src/cli/cmd/agent.rs:173`, exit 69 on a failed WARP start or a failed expose). `status` prints the human text only. Its variant carries no fields at all and its branch prints the text table and the agent report as text (`src/cli/cmd/agent.rs:205-211`):

```rust
AgentCommand::Status => {
    instances_ps(false)?;
    println!();
    let report = podnet::agent::run(timeout).await;
    print!("{}", podnet::agent::text(&report));
    Ok(())
}
```

The `false` passed to `instances_ps` is the `json` argument (`src/cli/cmd/instances.rs:14`), so even the instance table is forced to its text form.

The data is already serializable and already printed as JSON by a sibling command. `podnet::agent::Report` derives `Serialize` (`src/agent.rs:143-145`), and `podnet doctor --agent --json` prints the same report as a stamped JSON document (`src/cli/cmd/host.rs:230-240`). The only thing missing is the flag and the branch.

## Why it matters

`agent up` is the command an automation runs to bring a sandbox up. `agent status` is the command the same automation runs to find out what state that left behind, and it cannot be read by a program. A script that wants the instance list has to parse the `ps` table or shell out to `podnet ps --json`, and a script that wants the doctor rows has to parse the text table, or run `podnet doctor --agent --json` again, which repeats every probe and doubles the wait. The `up` document and the `status` output describe the same state in two different forms, so a consumer that handles `up` has nothing to reuse for `status`.

`agent status` also always exits 0. There is no code that says the host is in a state where dev work cannot proceed, which is exactly what an automation needs to decide whether to call `agent up`.

## Evidence

Measured on 2026-11-07 on this host (Debian 13, kernel 6.12.113, x86_64) with `podnet`
built from `main` at `c52b8e0`:

```console
$ podnet agent status --json
error: unexpected argument '--json' found

Usage: podnet agent status [OPTIONS]

For more information, try '--help'.
podnet 0.3.0-beta.12 does not know '--json'; a newer release can: podnet update --check
$ echo $?
64
```

While this body was written, `agent status` (without the flag) still printed only the text form, so the group works and only the machine-readable form is missing.

Read from the code, the points that make the gap a one-line fix:

1. `src/cli/cmd/agent.rs:14-35` is the `AgentCommand` enum. `Up` carries four fields, `Down` and `Status` carry none, so neither accepts any flag.
2. `src/cli/cmd/agent.rs:205-211` is the `Status` branch, quoted above. It calls `instances_ps(false)` and `podnet::agent::text`.
3. `src/cli/cmd/instances.rs:10-41` is `instances_ps(json: bool)`. Its JSON branch at lines 14 to 39 prints one stamped document with the instance list and the run directory, and the text branch at lines 40 to 41 prints the table.
4. `src/cli/cmd/host.rs:230-240` prints the same `podnet::agent::Report` as JSON under `--json`, stamped, for `podnet doctor --agent --json`.
5. `src/agent.rs:143-145` is `#[derive(Clone, Debug, Serialize)] pub struct Report`.
6. `README.md:997-1003` documents the three commands as `podnet agent up --expose 3000`, `podnet agent status` and `podnet agent down`, with no flag on `status`.

After the fix `podnet agent status --json` prints one stamped JSON document with the
instance list and the report.

## Affected code path

- `src/cli/cmd/agent.rs:14-35` - the `AgentCommand` enum, whose `Status` variant carries no fields and whose `Down` variant carries none either.
- `src/cli/cmd/agent.rs:205-211` - the `Status` branch, which hardcodes the text form and calls `instances_ps(false)`.
- `src/cli/cmd/agent.rs:173` - `agent up` prints a stamped JSON document, the contrast.
- `src/cli/cmd/host.rs:230-240` - `doctor --agent --json` prints the same report as stamped JSON.
- `src/agent.rs:143-145` - `Report` derives `Serialize`.
- `src/cli/cmd/instances.rs:10-41` - `instances_ps(json)`, whose JSON branch already exists.
- `README.md:997-1003` - the documented command list, with no flag on `status`.

## Suggested fix

1. Add `#[arg(long)] json: bool` to the `Status` variant and pass it through: `instances_ps(json)?` and, when `json` is set, print `podnet::status::stamped(serde_json::to_value(&report)?)` instead of `podnet::agent::text(&report)`.
2. Give the document the instance list and the report together, so one line carries what the two text sections carry. The natural shape is `{"event": "agent-status", "instances": [...], "report": {...}}`, with `instances` taken from the same `instances::list` call the text path uses.
3. Decide the exit code. A defensible rule is exit 0 when the host can do each task on at least one path, and 69 when some task works on no path, mirroring the codes `agent up` already uses. State the rule in the flag's help text.
4. Add a test that `agent status --json` produces one stamped document with the two sections, and that the flag is rejected nowhere.

## Acceptance criteria

- A test fails today and passes after the fix: `Cli::try_parse_from(["podnet", "agent", "status", "--json"])` succeeds.
- A test fails today and passes after the fix: the `--json` branch prints one object with `schema` equal to 1, a non-empty `podnet` string, the instance list and the agent report.
- The text form is unchanged when `--json` is absent.
- The exit code of `agent status` is documented and tested for both the all-paths-work case and the no-path case.

## Notes

- `agent down` also takes no flags. It prints one line per stopped instance and stops the WARP instance, and it has no JSON document to offer, so it is out of scope here.
- `podnet doctor --agent --json` already covers the report alone. What `agent status --json` adds is the instance list beside it, which is the part `doctor --agent` does not have.
- No live run was performed apart from the probe above. The agent probes open outbound TCP and UDP to public hosts and would need a host with the egress this environment does not have. Everything above is read from the code at the stated commit.
- Checked against the filed issues of `PodUtils/podnet` (search for `agent` and `status json`, all 76 open and closed): no issue names a `--json` flag for `agent status` or a JSON document for that command. #87 (closed) introduced `agent up`, #82 (closed) introduced `doctor --agent`, and #89 (open) tracks the sandbox work; none covers the state command's machine form.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:37:59Z:

````markdown
Done in T-206, commit 25435fb: agent status --json prints the instances and the report. Tests: agent_status_accepts_json_flag, agent_status_json_has_the_instances_and_the_report.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="404"></a>

### #404: static: the library and the CLI static paths decode `+` in a request path differently

Opened 2026-11-07T15:56:51Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:05Z.
Entries: T-207.

````markdown
## Problem

podnet has two implementations of the `static:` and `spa:` service. The CLI path builds an axum router in `service::static_router` and guards each request with `static_guard`, which decodes the request path with `percent_decode_path` (`src/service.rs:217-232`). The library path is `origin::StaticDir`, whose `resolve` decodes with `origin::static_files::percent_decode` (`src/origin/static_files.rs:237-267`).

The two decoders disagree on one character. The library decoder turns a plus sign into a space (`src/origin/static_files.rs:256-258`):

```rust
b'+' => {
    out.push(b' ');
    i += 1;
}
```

The CLI decoder has no such arm; a plus sign passes through unchanged (`src/service.rs:222-229`). The ingress path matcher, which is a third reader of the same request path, also keeps a plus sign, and says so in a test: `assert!(!rule.is_match("/a+b"), "a + stays a +")` (`src/ingress.rs:620`, inside the test at `src/ingress.rs:616`).

The README states that the two paths follow the same rules: "The library type `podnet::origin::StaticDir` has the same rules" (`README.md:482-483`). On the plus sign they do not.

The library behaviour is also the wrong one on its own terms. A plus sign in a URL path is a literal plus; the form-encoding rule that turns `+` into a space applies to `application/x-www-form-urlencoded` bodies, not to a path. podnet's own path matcher follows that reading and cites cloudflared's, which reads Go's `URL.Path` (`src/ingress.rs:184-186`, the doc comment of `decode_path`, which records T-077).

## Why it matters

A directory served through a tunnel can hold a file whose name contains a space. On the CLI path that file is reached only at its percent-encoded form, `/a%20b.txt`, and a request for `/a+b.txt` answers 404. On the library path the same file is reached at `/a+b.txt`, and a file literally named `a+b.txt` is reached only at its percent-encoded form, `/a%2Bb.txt`. Two consumers of the same documented service therefore resolve one request to two different files, and the library path makes a file with a plus sign in its name reachable only by an encoded request.

The library types are public and documented (`README.md:482-488`), so a crate consumer inherits the wrong rule with no signal that it differs from the CLI.

## Evidence

Read from the code at commit `c52b8e0`. No live run was made.

1. `src/origin/static_files.rs:256-258` is the `b'+'` arm of `percent_decode`, which pushes a space.
2. `src/origin/static_files.rs:84-85` is `resolve`, which calls `percent_decode(rel)` before the component walk.
3. `src/service.rs:217-232` is `percent_decode_path`, which decodes `%XX` and pushes every other byte unchanged. No plus-sign arm exists.
4. `src/service.rs:168-213` is `static_guard`, the CLI path's caller, which decodes at `src/service.rs:183`.
5. `src/ingress.rs:184-187` is `decode_path`, which also has no plus-sign arm, and `src/ingress.rs:616-629` is the test that asserts a plus sign stays a plus sign, at `src/ingress.rs:620`.
6. `src/origin/static_files.rs:603-607` is the existing test of `percent_decode`, which asserts the opposite rule: `assert_eq!(percent_decode("a+b"), "a b");`.
7. `README.md:482-483` states that the library type has the same rules as the CLI path.

What a run would have to show: a directory holding `a b.txt` and `a+b.txt`, served first by `podnet serve --dir DIR` behind a tunnel and then by `StaticServer::respond`. A request for `/a+b.txt` returns `a+b.txt` on the CLI path and `a b.txt` on the library path. The same comparison can be made without a tunnel: `podnet serve --dir DIR --local 127.0.0.1:PORT` needs no account, and `StaticServer::respond` needs no socket at all. No live run was made here because a tunnel needs the Cloudflare service; the local-listener half needs only loopback, which this environment does not guarantee.

## Affected code path

- `src/origin/static_files.rs:237-267` - `percent_decode`, whose plus-sign arm at `:256-258` is the divergence.
- `src/origin/static_files.rs:84-85` - `resolve`, which decodes the request path with it.
- `src/service.rs:217-232` - `percent_decode_path`, the CLI decoder, with no plus-sign arm.
- `src/service.rs:168-213` - `static_guard`, the CLI path's caller, which decodes at line 183.
- `src/ingress.rs:184-187` and `:616-629` - `decode_path` and its test, which fix the rule podnet applies everywhere else.
- `README.md:482-488` - the documented claim that the library type follows the same rules.

## Suggested fix

1. Remove the plus-sign arm from `origin::static_files::percent_decode` (`src/origin/static_files.rs:256-258`) so the library decoder matches the CLI decoder and the ingress matcher. A plus sign in a path is a literal plus.
2. If form-encoded paths are ever wanted, add a separate function for them and call it only where a form body is parsed. The share upload route already parses its form through axum, so no path decoding is involved.
3. Update the test at `src/origin/static_files.rs:603-607` to assert `percent_decode("a+b") == "a+b"` and `percent_decode("a%20b") == "a b"`. The test fails today.
4. Add a test that runs the same request path through `StaticDir::respond` and through `static_router` and asserts both answer the same status for the same file set. The test fails today for a name containing a plus sign.
5. If a file whose name contains a space is wanted reachable by its raw form, that is a separate feature and needs its own entry; it is not part of this fix.

## Acceptance criteria

- A test fails today and passes after the fix: `percent_decode("a+b")` returns `"a+b"` and `percent_decode("a%20b")` returns `"a b"`.
- A test fails today and passes after the fix: for a directory holding `a b.txt` and `a+b.txt`, a request for `/a+b.txt` gives the same status through `StaticServer::respond` and through `static_router`.
- A request for `/a%20b.txt` still serves `a b.txt` on both paths.
- No change to the CLI behaviour for any path without a plus sign.

## Notes

- Issue 296 closed a set of differences between the two static paths in the other direction, where the library path was worse. This one is the same class of defect and is the last known divergence in the path decoding.
- The form-encoding rule that the library decoder implements is correct for `application/x-www-form-urlencoded` bodies. The defect is applying it to a URL path.
- Two further library-surface items were read and are recorded here rather than filed, because each is a single line and neither changes behaviour for the CLI. `AccessController::authorize` performs its method check first (`src/feature/mod.rs:547-555`) while its own doc comment states the method check comes last (`src/feature/mod.rs:541-545`). The module comment of `src/connect.rs:15` cites `src/bin/podnet.rs`, a path that does not exist in the tree; the binary is `src/main.rs`.
- No live run was performed. Everything above is read from the code at the stated commit.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T23:38:01Z:

````markdown
Done in T-207, commit 76ec99a: the library static path decodes + as a literal plus, and refuses a bad escape. Tests: origin::static_files::tests::percent_decoding, a_plus_in_a_path_is_a_plus, service::tests::static_paths_agree_on_plus.
CI at 93bafc2: ci 42710206231 success, live 42710206544 success (attempt 2).
````

<a id="405"></a>

### #405: warp up --tun: --replace is dropped, so a second start refuses with the advice the user already followed

Opened 2026-11-07T15:56:52Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:51Z.
Entries: T-208.

````markdown
## Problem

`podnet warp up --tun` builds the command line of a detached
`podnet warp tun --default-route --detach` and starts it
(`src/cli/cmd/warp/up.rs:19-28`). That builder is `warp_up_tun_args`
(`src/cli/cmd/warp/up.rs:403-415`). It forwards the global WARP options
through `warp_global_args` (`src/cli/cmd/warp/up.rs:343-399`) and then
appends the tun options: `tun`, `--default-route`, `--detach`, `--name
warp-tun`, `--ready-timeout`. It never appends `--replace`.

The proxy path does append it. `warp_up` pushes `--replace` onto the argv of
the `warp proxy --detach` child when the flag is set
(`src/cli/cmd/warp/up.rs:206-210`). So the flag works for `podnet warp up`
and does nothing for `podnet warp up --tun`, even though clap accepts it in
both cases: `replace` is a field of the `Up` variant
(`src/cli/cmd/warp/args.rs:406-409`).

The consequence is a refusal that names a remedy the user already gave. A
detached instance that is alive and whose argument hash differs is refused
unless `--replace` is set, with the text "the instance {name} runs with other
arguments; use --replace, or another --name" (`src/detach.rs:486-493`). With
`--tun`, the user did give `--replace`, but it never reached the child, so the
child exits with that message and `up::start` maps the child's exit code to
`Fault::Unavailable` (`src/warp/up.rs:47-97`), which is exit 69.

Three more flags of the same subcommand are dropped the same way, because the
`tun: true` arm matches `..` and reads only `ready_timeout`
(`src/cli/cmd/warp/up.rs:19-23`):

- `--env-d` (`src/cli/cmd/warp/args.rs:391-398`), whose help text promises a
  file that `podnet warp down` removes (`src/warp/up.rs:574-591`),
- `--dns` (`src/cli/cmd/warp/args.rs:410-413`),
- `--proxy-user` with `--proxy-password-file`
  (`src/cli/cmd/warp/args.rs:414-433`).

`--persist` is the only one clap refuses in this combination, through
`conflicts_with = "persist"` (`src/cli/cmd/warp/args.rs:404`).

## Why it matters

An operator who changes the tunnel restarts it. After
`podnet warp up --tun --identity A`, the natural next command is
`podnet warp up --tun --replace --identity B`, which is exactly what the
refusal text advises. Instead of a restart, the operator gets exit 69 and a
message that reads as if the flag were ignored, with no hint that `warp up
--tun` does not forward it. The same silence applies to `--env-d`: the
operator asks for the systemd user variables, the command exits 0, and no
environment.d file exists, so the next login has no proxy variables and the
failure surfaces later, in a program that cannot reach the network.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here: the
`--tun` path needs `CAP_NET_ADMIN` and `/dev/net/tun`, and a start needs a
registered WARP device. What a run would have to show:

1. `podnet warp up --tun --identity A` starts the `warp-tun` instance.
2. `podnet warp up --tun --replace --identity B` exits 69 with
   "the instance warp-tun runs with other arguments; use --replace, or
   another --name" on stderr, and the old instance keeps running. The
   quoted text is the cause of the line, not the whole line: `main.rs:66`
   prints it with the `podnet: ` prefix, so a reader reproducing this
   greps for the unprefixed form.

A unit test proves the same without the host: call `warp_up_tun_args` with
`args.replace == true` and assert that the returned argv contains no
`"--replace"` element. That assertion fails today and passes after the fix.

## Affected code path

- `src/cli/cmd/warp/up.rs:19-28` `before_client`: the `Up { tun: true, .. }`
  arm. It matches `..`, so `replace`, `env_d`, `dns`, `proxy_user` and
  `proxy_password_file` are read nowhere on this path.
- `src/cli/cmd/warp/up.rs:403-415` `warp_up_tun_args`: the argv of the tun
  child. No `--replace`, no `--env-d`, no `--dns`.
- `src/cli/cmd/warp/up.rs:343-399` `warp_global_args`: the shared global
  options for both children, which also carries no `--replace`.
- `src/cli/cmd/warp/up.rs:206-210`: the proxy path pushes `--replace`. This
  line is the asymmetry.
- `src/cli/cmd/warp/args.rs:406-409`: `replace` is a field of `Up`, so clap
  accepts `--replace` beside `--tun` with no conflict declared.
- `src/detach.rs:486-493`: the refusal that names `--replace`, which the tun
  child never received.

## Suggested fix

1. Pass `replace` into `warp_up_tun_args` (or read `args.replace` inside it)
   and push `--replace` when it is set, exactly as `warp_up` does at
   `src/cli/cmd/warp/up.rs:206-210`.
2. Decide the remaining flags explicitly instead of by omission. For each of
   `--env-d`, `--dns`, `--proxy-user`, `--proxy-password-file`, either forward
   it or declare `conflicts_with = "tun"` on the flag, the way `--persist`
   already does at `src/cli/cmd/warp/args.rs:404`. A silent drop is the one
   outcome to avoid. `--dns` cannot be forwarded as it stands, because
   `warp tun` has no `--dns` flag (`src/cli/cmd/warp/args.rs`, the `Tun`
   variant), so the conflict declaration is the honest answer there.
3. Add a unit test beside the existing argv tests that asserts the complete
   argv of `warp up --tun` for each flag set, so a dropped flag fails the
   build rather than a run.

## Acceptance criteria

- `warp_up_tun_args` with `replace: true` contains `--replace`, and with
  `replace: false` it does not.
- A second `podnet warp up --tun --replace` with other arguments stops the
  running `warp-tun` instance and starts the new one, exit 0.
- `podnet warp up --tun --env-d` either writes the environment.d file or
  exits 64 naming the conflict. It does not exit 0 having written nothing.
- `podnet warp up --tun --dns 127.0.0.1:5353` and
  `podnet warp up --tun --proxy-user u --proxy-password-file f` behave the
  same way, one way or the other, and the help text says which.

## Notes

- No overlapping issue is filed. #77 (closed) asked for the TUN with default
  routes, DNS and a clean restore, and #97 (closed) for the host that refuses
  the TCP listener. Neither covers the flag forwarding to the tun child.
- The TODO record does not hold this gap. T-069 covers the `warp tun` SYN
  probe and `--session-max-age`, and T-140 covers the instance record, but no
  entry records the `warp up --tun` argv.
- Not covered here: whether `warp up --tun` should forward `--dns` in some
  other form, for example by writing the resolver of `warp tun
  --default-route` (`src/warp/route.rs:543-560`). That is a feature question,
  not the silent drop filed here.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:46Z:

````markdown
Done in T-208, commit dd02a91: `warp up --tun` forwards `--replace`; `--env-d`, `--dns`, `--proxy-user` and `--proxy-password-file` conflict with `--tun`. Tests: `warp_up_tun_args_replace_only_when_set`, `warp_up_tun_refuses_the_proxy_flags`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="406"></a>

### #406: warp status: the warp-tun instance is never named, so a running whole-host tunnel reports as not running

Opened 2026-11-07T15:56:53Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:03Z.
Entries: T-209.

````markdown
## Problem

`podnet warp up --tun` does not start a proxy. It starts a detached
`podnet warp tun --default-route` under the instance name `warp-tun`
(`src/cli/cmd/warp/up.rs:19-28` and `src/cli/cmd/warp/up.rs:403-415`, with
the name from `TUN_INSTANCE` at `src/warp/up.rs:22`). Nothing else in the
tree reads that name except `warp down`, which stops both instances
(`src/warp/up.rs:547-552`).

`podnet warp status` reads one instance name only. The command calls
`podnet::warp::up::instance_state()` (`src/main.rs:349`), and that function
resolves the run directory and then reads the record of `INSTANCE`, which is
`"warp"` (`src/warp/live/instance.rs:70-76`, with the constant at
`src/warp/up.rs:20`). The tun instance is not consulted.

The result is that `warp status` on a host whose whole traffic goes through
WARP prints:

```
warp up     not running (podnet warp up starts it)
```

from `instance_line_at` (`src/warp/live/instance.rs:104-131`, the `running !=
true` branch at line 105). The same wrong value is published in the JSON form
as `instance: {"running": false}` (`src/main.rs:350-359`). The device, the
account and the MASQUE key are all real and working at that moment, and the
tunnel is carrying traffic.

`podnet ps` and `podnet status` do show the instance, because they list every
record in the run directory (`src/status.rs:156-176` and the instances
module), so the information exists on the same host in another command. Only
the WARP-specific status hides it.

## Why it matters

`warp status` is the command an operator runs to answer one question: is WARP
up, and what is it doing. On a `--tun` host it answers the opposite of the
truth, and it answers it in the line the operator reads first after the device
block. The natural next step is `podnet warp up`, which starts a second
detached proxy beside the running tunnel, or `podnet warp down`, which stops
the working tunnel on the belief that nothing is running. A monitoring script
that gates on `warp status --json` and the `instance.running` key restarts a
tunnel that is already up, and each restart of `--default-route` takes the
default routes down and puts them back (`src/warp/route.rs:470-508`), which is
a visible outage for every process on the host.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here: the
`--tun` path needs `CAP_NET_ADMIN` and `/dev/net/tun`, and the status call
needs a registered device. What a run would have to show:

1. `podnet warp up --tun` prints its ready document and exits 0.
2. `podnet ps` lists an instance named `warp-tun` in state `ready`.
3. `podnet warp status` prints `warp up     not running (podnet warp up
   starts it)`, and `podnet warp status --json` contains
   `"instance": {"running": false}`.

A unit test proves the same without the host: write a record named
`warp-tun` into a temporary run directory, call `instance_state_in(dir,
"warp-tun")` and `instance_state_in(dir, "warp")`, and observe that the first
returns `running: true` with the state of the record while the second
returns `running: false`. `instance_state_in` already takes the name as a
parameter (`src/warp/live/instance.rs:79-96`), so the test needs no new
plumbing.

## Affected code path

- `src/warp/live/instance.rs:70-76` `instance_state`: reads
  `crate::warp::up::INSTANCE` and no other name. This is the defect.
- `src/warp/up.rs:20-22`: the two instance names, `warp` and `warp-tun`. Only
  the first is read by the status path.
- `src/cli/cmd/warp/up.rs:19-28`: the `Up { tun: true }` arm that starts the
  `warp-tun` instance.
- `src/main.rs:349-362`: the two consumers, `warp status --json` and the text
  line, both fed by the single call.
- `src/warp/live/instance.rs:104-131` `instance_line_at`: renders
  `running: false` as "not running (podnet warp up starts it)", which is
  advice to start a proxy on a host that deliberately runs a TUN.
- `src/warp/up.rs:547-552` `down`: the one place that already knows about
  both names, which is the model to copy.

## Suggested fix

1. Extend `instance_state` to report the tun instance as well. The design
   decision is the shape of the value: either a second key (`tun_instance`)
   beside `instance`, or a merge that reports `running: true` when either
   record is alive. A merge is simpler for a script that only wants a boolean,
   and a second key keeps the proxy instance's listens and data path intact
   for the operator. Prefer the second key, because the two instances have
   different meanings and different ready documents.
2. Render both in `instance_line`, so the text form names the instance that
   is actually up. When only `warp-tun` runs, the line should say so and
   point at `podnet warp down` rather than at `podnet warp up`.
3. Keep the JSON shape additive. `warp status --json` already inserts
   `instance` into the account document (`src/main.rs:350-359`), so add the
   tun key the same way and leave `instance` unchanged for existing readers.
4. Add the unit test described in Evidence against `instance_state_in`, and a
   test of the rendered line for each of the three cases: neither instance,
   proxy only, tun only.

## Acceptance criteria

- With a `warp-tun` record alive and no `warp` record, `warp status` names the
  tun instance, its state and its address, and does not print "not running".
- With both records alive, both are named.
- `warp status --json` carries the tun state under a new key, and the existing
  `instance` key keeps its current shape for the proxy case.
- A unit test covers the three cases and fails today.

## Notes

- No overlapping issue is filed. #77 (closed) asked for `warp up --tun`
  itself, and #116 (closed) added the instance line to `warp status` for the
  proxy instance. Neither names the tun instance.
- The TODO record does not hold this gap. T-140 puts `data_path` and
  `last_probe` in the record of the first `Live` of a process
  (`src/warp/live/instance.rs:26-33`), and `warp tun` has no `Live` at all
  (it holds a raw `MasqueSession`, `src/main.rs:858-862`), so the tun
  instance will keep reporting no data path after this fix. That is a
  separate gap and is not filed here.
- Not covered: `podnet status` and `podnet ps` already list every instance,
  so they need no change. `warp env` is unaffected, because `warp up --tun`
  writes no env file.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:50Z:

````markdown
Done in T-209, commit 57ff81c: `warp status` names the `warp-tun` instance in its text line and as `tun_instance` in the JSON. Test: `warp_status_names_the_tunnel_instance`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="407"></a>

### #407: warp status and warp license: every account type except the literal string free reads as WARP+

Opened 2026-11-07T15:56:54Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:29:54Z.
Entries: T-210.

````markdown
## Problem

`warp status` prints one line for the WARP+ state and `warp status --json`
publishes a derived key for it. Both come from `warp_plus_label`
(`src/warp/identity.rs:157-171`):

```rust
if premium > 0 || !(kind.is_empty() || kind == "free") {
    "yes"
} else {
    "no"
}
```

The test is a single string comparison. Any non-empty `account_type` that is
not exactly `free` returns `yes`, and the text form prints that value directly
(`src/main.rs:365-368`). The JSON form compares it to `"yes"` and stores the
result as `warp_plus_active` (`src/main.rs:351` and `src/main.rs:354-356`).
`warp license` prints the same label after it attaches a key
(`src/main.rs:400-403`).

The repository's own fixture for an account record uses the type `limited`
(`src/warp/register.rs:703`, the value asserted at `src/warp/register.rs:718`),
and the unit test of the label covers only two shapes: `free` gives `no`
(`src/main.rs:1792-1793`) and `limited` with `premium_data: 10` gives `yes`
(`src/main.rs:1794-1795`). The case `limited` with no `premium_data` is not
tested and returns `yes`.

Which types the live service sends for a free account is not something this
body can establish from the tree. What the code establishes is that the
decision is one string comparison against `free`, so every other value the
service can send is read as paid, and `limited` is one of the values the
repository itself uses in a fixture.

So a free account whose type the service reports as anything other than
`free` is shown as a paid WARP+ account, in the one field an operator reads to
decide whether a license is needed.

## Why it matters

The label is the answer to "do I need to buy a license". When it says `yes`
for a free account, the operator stops looking, and the account keeps its free
data allowance. When it says `yes` in `warp status --json`, a script that
gates a license reminder on `warp_plus_active` never fires. The same line
appears in the output of `warp license`, so an attachment that the service
accepted without changing the account type prints `license     set` and then
`warp+       yes`, which reads as a paid account either way.

The reverse error is also reachable. The label treats `premium_data > 0` as
WARP+ on its own, so an account type that names a free tier with a nonzero
`premium_data` field reports `yes` without a paid type. Both directions come
from the same place: the function guesses the paid state from two loosely
related fields instead of naming the types it accepts.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here, because
`warp status` and `warp license` need a registered device and the account
answer of the WARP API. What a run would have to show:

1. `podnet warp status` on a device whose account answer carries
   `account_type: "limited"` and no `premium_data` prints
   `warp+       yes`.
2. `podnet warp status --json` on the same device contains
   `"warp_plus_active": true`.
3. `podnet warp license KEY` on a free device prints `warp+       yes` even
   when the API answer still carries a free account type.

A unit test proves the same without the service. The existing test at
`src/main.rs:1792-1795` already calls `warp_plus_label` directly, so the
addition is one case:

```rust
let limited = serde_json::json!({"account_type": "limited"});
assert_eq!(podnet::warp::identity::warp_plus_label(&limited), "no");
```

That assertion fails today and passes after the fix.

## Affected code path

- `src/warp/identity.rs:157-171` `warp_plus_label`: the single string
  comparison that accepts every type except `free`.
- `src/main.rs:351`: the JSON path, which turns the label into
  `warp_plus_active`.
- `src/main.rs:365-368`: the text path of `warp status`.
- `src/main.rs:400-403`: the same label in the output of `warp license`.
- `src/main.rs:1792-1795`: the existing unit test, which covers `free` and
  `limited` with premium data only.
- `src/warp/register.rs:700-719`: the fixture that uses `limited` as an
  account type, and the assertion that keeps it.

## Suggested fix

1. Name the account types that mean a paid WARP+ account, and treat every
   other type as free. The decision to record is which types those are: the
   service reports a small closed set, and the function should enumerate the
   paid members rather than exclude one free member. A conservative default is
   to treat only `premium`, `team` and `unlimited` as paid, with a comment
   naming where the list came from, so a new type fails closed to `no`.
2. Keep `premium_data > 0` as a sufficient condition, because a paid account
   with an unrecognised type should still read as paid, and keep an empty or
   absent type as `no`.
3. Prefer the API's own boolean when it is present and consistent. The
   repository already records that `warp_plus` of the API is not the state of
   the account (`docs/reports/aerrand-agent.md:639`), so the derived key stays,
   but a `warp_plus: false` with a paid type should be reported as a
   disagreement in the log rather than silently resolved.
4. Add the missing case to the test at `src/main.rs:1792-1795`, and add a case
   for an unknown type, so the list stays closed.

## Acceptance criteria

- `warp_plus_label` returns `no` for `{"account_type": "limited"}` with no
  `premium_data`, and for `{"account_type": ""}`.
- `warp_plus_label` returns `yes` for `{"account_type": "premium"}` and for
  `{"premium_data": 10}` with any type.
- An unknown account type, for example `{"account_type": "enterprise"}`,
  returns `no` and the test names it, so a new type is a visible decision
  rather than a silent `yes`.
- `warp status` and `warp license` print the corrected label, and
  `warp status --json` publishes the matching `warp_plus_active`.

## Notes

- No overlapping issue is filed. The earlier report of the same family
  (`docs/reports/aerrand-agent.md:639`) is about the raw `warp_plus` field of
  the API answer, which the JSON still passes through untouched. This body is
  about the derived key, which the same report did not cover.
- The TODO record does not hold this gap. No entry in `TODO/` names the
  WARP+ label.
- Not covered: the blank output of the neighbouring lines. `warp status`
  builds its fields with `account.get(name).map(plain_value).unwrap_or_default()`
  (`src/main.rs:363`), so a missing `account_type`, `premium_data` or `quota`
  prints an empty value rather than the `-` that `plain_value` produces for a
  null (`src/main.rs:319-325`). That is a separate small defect in the same
  command and is not filed here.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-23T08:58:31Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-31`). Third-party captures show `warp_plus=true` on a free account, so relying on that boolean alone is unreliable (`T-210`). Kept open.
````

<a id="408"></a>

### #408: warp down: the fish file is removed with no check that podnet wrote it, unlike the environment.d file

Opened 2026-11-07T15:56:55Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:02Z.
Entries: T-211.

````markdown
## Problem

`podnet warp up --persist` writes a fish block of its own when fish is the
shell or when `~/.config/fish` exists (`fish_file` at
`src/warp/up.rs:424-430`, the write at `src/warp/up.rs:467-468`). The file is
`~/.config/fish/conf.d/podnet-warp.fish` and it is written whole, with only
the shared markers, and no check that podnet wrote it.

`podnet warp down` removes that path unconditionally:

```rust
if let Some(file) = fish_file() {
    if std::fs::remove_file(&file).is_ok() {
        println!("podnet: warp down: removed {}", file.display());
    }
}
```

(`src/warp/up.rs:569-573`). `fish_file()` returns `Some` for any host where
fish is the shell or where `~/.config/fish` exists
(`src/warp/up.rs:424-430`), which has nothing to do with whether podnet ever
wrote the file. There is no content check and no record of the write. The
message printed is the same either way.

The same file already has the guard that is missing here. The environment.d
file is removed only when its first line is `ENV_D_MARK`
(`env_d_is_ours` at `src/warp/up.rs:513-515`, used at `src/warp/up.rs:577`),
and when it is not a podnet file the command says so and leaves it
(`src/warp/up.rs:584-587`). The shell files get the same treatment through
`without_block`, which removes only the lines between the two markers and
rewrites nothing else (`src/warp/up.rs:559-568`).

So three of the four persistence surfaces verify ownership before they touch a
file, and the fish one does not.

## Why it matters

`podnet warp down` is the documented way to undo `warp up --persist`, and it is
the command an operator runs on a host they are cleaning up. On a host with
fish installed, it deletes `~/.config/fish/conf.d/podnet-warp.fish` whether or
not podnet created it. A user who keeps their own shell setup at that path
loses it, with a message that claims podnet removed it, which makes the loss
look intentional. The file is small, but it is a user file outside podnet's
ownership, and `warp down` is expected to be the safe half of the pair.

The write side has the same gap in the other direction. `persist` overwrites
the fish file with `std::fs::write` (`src/warp/up.rs:467-468`), so a second
`warp up --persist` on a host where the user had their own file at that path
replaces it. The shell files do not have this behaviour, because
`without_block` keeps everything outside the markers.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here, because
`warp up --persist` starts a WARP session and writes into the home directory.
What a run would have to show:

1. On a host with fish installed, create
   `~/.config/fish/conf.d/podnet-warp.fish` by hand with a line of the user's
   own, and never run `podnet warp up --persist`.
2. Run `podnet warp down`.
3. The file is gone and stderr or stdout carries
   "podnet: warp down: removed /home/USER/.config/fish/conf.d/podnet-warp.fish".

A unit test proves the same without a home directory: `fish_block` produces a
text whose first line is the shared `BEGIN` marker and not a mark of its own,
and `down`'s removal path has no content predicate to test against. The test
to add is the one that already exists for the environment.d file,
`env_d_is_ours` (`src/warp/up.rs:600-611` in its test module), applied to the
fish text.

## Affected code path

- `src/warp/up.rs:569-573` `down`: the unconditional `remove_file` of the fish
  path. This is the defect.
- `src/warp/up.rs:424-430` `fish_file`: the predicate is "fish is the shell or
  the config directory exists", never "podnet wrote this file".
- `src/warp/up.rs:463-470` `persist`: the whole-file write that clobbers
  whatever was at the path.
- `src/warp/up.rs:574-587`: the environment.d removal, which does check
  ownership and says so when the file is not podnet's. This is the model.
- `src/warp/up.rs:559-568`: the shell files, which keep everything outside the
  markers. This is the other model.
- `src/warp/up.rs:434-444` `fish_block`: the text written, which begins with
  the shared `BEGIN` marker and could carry a first-line mark of its own.

## Suggested fix

1. Give the fish file a first-line mark of its own, on the pattern of
   `ENV_D_MARK` (`src/warp/up.rs:476`), and emit it as the first line of
   `fish_block`. A mark on the first line is enough, because the file is
   podnet's whole file when podnet wrote it. A fish file written by an
   earlier build has the shared `BEGIN` marker as its first line and not the
   new mark, so the new `down` leaves it on disk; the first run of the fixed
   `warp up --persist` rewrites it with the mark, and until then the file is
   kept.
2. In `down`, read the file first and remove it only when the first line is
   that mark. When it is not, print the same style of message the
   environment.d path prints (`src/warp/up.rs:584-587`) and leave the file.
3. In `persist`, refuse to overwrite a fish file whose first line is not the
   mark, with a message that names the path, so a user file is never replaced
   silently. If the mark is there, the write proceeds as before.
4. Keep the removal of the block in `~/.bashrc`, `~/.profile` and
   `~/.zshrc` exactly as it is, since it already rewrites only the marked
   lines.

## Acceptance criteria

- `podnet warp down` on a host with fish and no podnet fish file leaves
  `~/.config/fish/conf.d/podnet-warp.fish` in place and says that it is not a
  file of podnet.
- `podnet warp down` after `podnet warp up --persist` removes the fish file,
  as it does today.
- `podnet warp up --persist` on a host where that path holds a file without
  the mark exits with an error naming the path, and changes nothing.
- A unit test covers the mark check for the fish file, mirroring the existing
  `env_d_is_ours` test (`src/warp/up.rs:600-611`).

## Notes

- No overlapping issue is filed. #115 (closed) asked for `--persist` to cover
  fish and zsh, which is the feature this file implements. Nothing covers the
  removal side.
- The TODO record does not hold this gap. No entry in `TODO/` names the fish
  file or its removal.
- Not covered: `warp down` also removes `warp.env`, `warp.sock` and
  `warp-ca.pem` from the run directory (`src/warp/up.rs:554-558`) and the
  pointer file (`src/warp/up.rs:553`). Those are podnet's own paths by
  construction, so they need no ownership check.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:51Z:

````markdown
Done in T-211, commit 9ece848: `warp down` and `warp up --persist` change the fish file only when its first line is podnet's marker. Tests: `fish_file_is_ours_by_its_first_line`, `a_user_fish_file_stays`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="409"></a>

### #409: warp proxy --l4: the README says the rules do not apply, the code and the CLI help say they do

Opened 2026-11-07T15:56:56Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:06Z.
Entries: T-212.

````markdown
## Problem

The README entry for `warp proxy --l4` ends with this sentence:

> UDP (SOCKS5 UDP ASSOCIATE) is not served, and the rules do not apply.

(`README.md:697-701`, the claim on lines 700 and 701.)

Both halves of that sentence are wrong about the rules. The L4 dial closure
reads the current rule table on every client and applies it, with a comment
that says so:

```rust
// #140: the rules apply to --l4 too (with no name lookup).
let table = super::rules::current();
let action = super::rules::decide_static(&table, &host);
```

(`src/warp/proxy.rs:533-537`, the three actions dispatched at
`src/warp/proxy.rs:538-553`). A `reject` rule returns `rules::Refused`, which
`handle_client_auth` turns into a SOCKS5 reply `0x02` or an HTTP 403
(`src/warp/proxy.rs:748-756`). A `direct` rule connects from the host with
no tunnel (`src/warp/proxy.rs:545-548` and `direct` at
`src/warp/proxy.rs:1023-1032`). The rule decision for a name with no lookup is
`decide_static` (`src/warp/rules.rs:304-309`), and it has its own unit test
that asserts a domain rule, a cidr rule and the built-in loopback refusal all
fire (`src/warp/rules.rs:316-331`).

The CLI help, which is the source of the man page, says the opposite of the
README:

> The rules (-r, --rules-file, --rule-default) apply; an address rule (cidr:)
> decides an address, not a name, as no name is resolved.

(`src/cli/cmd/warp/args.rs:340-344`.)

So the README tells an operator that `--l4` ignores `--rule`, `--rules-file`
and `--rule-default`, while the binary enforces them. The half of the sentence
about UDP is correct: `run_l4` passes `None` for the UDP half, so a UDP
ASSOCIATE request is answered `0x07` and refused
(`src/warp/proxy.rs:555` and the `None` arm at
`src/warp/proxy.rs:684-687`).

## Why it matters

An operator who reads the README and wants a split policy on the L4 path
concludes that the mode cannot do it, and either drops the mode or builds a
second proxy for the destinations that need a rule. An operator who reads the
man page enables the rules, and then hits the case the help text does warn
about: a `cidr:` rule is decided on the address the client sent, and with no
resolver in the tunnel a name that only an address rule could match falls
through to `--rule-default` (`src/warp/rules.rs:304-308`). Neither reader is
served by a README that contradicts the binary on a security-relevant
behaviour, because the rules are the mechanism that refuses a destination, and
a reader who believes they are off will not look for them when a destination
is refused.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here: `--l4`
needs a registered device and a UDP 443 path to the L4 door of WARP. What a
run would have to show:

1. `podnet warp proxy --l4 --rule domain:ads.example=reject --listen tcp://127.0.0.1:40001`
   answers a SOCKS5 CONNECT to `ads.example:443` with reply `0x02`
   (not allowed by rules), and a CONNECT to `example.org:443` with `0x00`.
2. The same command with `--rule cidr:10.0.0.0/8=direct` sends a CONNECT to
   `10.1.2.3:443` out of the host's own stack, which `tcpdump` on the host
   shows and the tunnel counters do not.
3. `podnet warp proxy --l4 --check` prints the parsed rules and exits 0, which
   already happens today (`src/cli/cmd/warp/mod.rs:64-79`). Measured on
   2026-11-07 on this host (Debian 13, kernel 6.12.113, x86_64) with `podnet`
   built from `main` at `c52b8e0`:

```console
$ podnet warp proxy --check --rule domain:example.com=reject \
                    --rule cidr:10.0.0.0/8=direct --rule-default reject
rule        domain:example.com=reject
rule        cidr:10.0.0.0/8=direct
default     reject
$ echo $?
0
```

The table that prints is the table `run_l4` reads on every client
(`src/warp/proxy.rs:533-537`), so the check surface and the L4 path share one
rule table.

A unit test proves the mechanism without the door: the existing
`decide_static` test (`src/warp/rules.rs:316-331`) already asserts the three
actions. The missing test is the one that runs the L4 dial closure over a rule
table and asserts that `Refused` comes back, so the README sentence and the
code cannot drift apart again unnoticed.

## Affected code path

- `README.md:697-701`: the sentence that says the rules do not apply. This is
  the defect.
- `src/warp/proxy.rs:533-537` `run_l4`'s dial closure: reads the current table
  and decides with `decide_static`.
- `src/warp/proxy.rs:538-553`: the three actions, reject, direct and the L4
  dial.
- `src/warp/proxy.rs:555`: `handle_client_auth` is called with `None` for the
  UDP half, which is the correct half of the README sentence.
- `src/warp/proxy.rs:684-686`: the UDP ASSOCIATE refusal for a client with no
  UDP half.
- `src/warp/rules.rs:304-309` `decide_static`: the decision with no name
  lookup, and the test at `src/warp/rules.rs:316-331`.
- `src/cli/cmd/warp/args.rs:340-344`: the CLI help that already states the
  rules apply.
- `src/cli/cmd/warp/mod.rs:64-79`: `--check` prints the rules with no device
  and no session, which is how an operator verifies a rule set before a run.

## Suggested fix

1. Correct the README sentence to match the binary. Keep the UDP half, which
   is true, and drop the rules half, which is not. A wording that matches the
   help text is: UDP (SOCKS5 UDP ASSOCIATE) is not served, and the rules of
   `-r`, `--rules-file` and `--rule-default` apply, decided on the address the
   client gives, with no name resolved.
2. Add the sentence the help text carries and the README lacks, that a `cidr:`
   rule decides an address rather than a name, so a name that only an address
   rule could match takes `--rule-default`. That is the case most likely to
   surprise an operator, and it belongs next to the claim.
3. Add a test that runs the L4 dial closure against a rule table and asserts
   one refusal, one direct connection and one tunnel dial, so the behaviour
   the README describes is pinned by a test rather than by prose.
4. Grep the rest of `README.md` and `docs/` for other claims about `--l4`, and
   check each against the same closure. The release notes and the research
   documents mention `--l4` (`docs/releases/v0.3.0-beta.9.md:66` and
   `docs/research/podnet/capabilities.md:62`) and were not audited for this
   body.

## Acceptance criteria

- `README.md:697-701` no longer states that the rules do not apply to `--l4`,
  and it states that a `cidr:` rule decides an address.
- A test exercises the L4 dial closure with a rule table and fails if the
  closure stops consulting the table.
- `podnet warp proxy --l4 --rule domain:NAME=reject` refuses that name with
  SOCKS5 `0x02` or HTTP 403, and the README says so.
- `podnet warp proxy --l4 --check` prints the same rules that the run
  enforces, with no device registered.

## Notes

- No overlapping issue is filed. #140 (open, deferred) is the request for the
  `--l4` mode itself and is recorded as T-002 in `TODO/`. The rules were added
  to the mode afterwards, and nothing records the documentation.
- The TODO record holds the `--l4` feature as T-002 with the status blocked
  and a blocker of a captured request of the official client. This body does
  not ask for the feature and does not ask to close T-002.
- Not covered: whether `--l4` should also serve UDP in some form. The README
  and the help agree that it does not, and that agreement is not in question
  here.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T18:28:34Z:

````markdown
Done in T-212, commit be7b624. The README now says that the rules apply to `warp proxy --l4`, and that UDP is not served there. The code was right; only the README changed. CI at dbfcfd6: ci 42638635724 success, live 42638635442 success.
````

<a id="410"></a>

### #410: warp export and --transport wireguard: the endpoint record is read from v4 only, and v6 and ports are never read

Opened 2026-11-07T15:56:57Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:31:13Z.
Entries: T-213.

````markdown
## Problem

The device record carries an `Endpoint` with four fields
(`src/warp/register.rs:181-190`): `v4`, `v6`, `host` and `ports`. Two of them
are read nowhere. A grep for `ports` inside `src/warp/` returns only the
declaration at `src/warp/register.rs:189` and four unrelated identifiers, and
a grep for `endpoint.v6` across `src/` returns only the two MASQUE readers
(`Device::masque_endpoint` at `src/warp/register.rs:634-646` and
`Device::masque_endpoints` at `src/warp/register.rs:651-673`). The WireGuard
path never consults either.

The two WireGuard derivations of the endpoint also disagree with each other.
`warp export` builds the `Endpoint` line of its config from `host` first and
`v4` second (`record_endpoint` at `src/warp/export.rs:242-260`). The WireGuard
leg of the tunnel reads `v4` only and does not look at `host` at all
(`Peer::from_exported` at `src/warp/wg.rs:482-489`). So for one record:

- `host` set, `v4` empty: `warp export` writes the `host` endpoint, and
  `podnet warp --transport wireguard` fails with "the WireGuard peer has no
  IPv4 endpoint; give --wireguard-endpoint" (`src/warp/wg.rs:485-487`).
- `host` empty, `v6` set, `v4` empty: `warp export` fails with "the device
  record has no endpoint; give --endpoint HOST:PORT"
  (`src/warp/export.rs:259`), and the WireGuard leg fails the same way, while
  the MASQUE leg would have dialled the IPv6 address without complaint
  (`src/warp/register.rs:651-673`).
- `ports` set to anything other than the port the constant names: neither path
  reads it. The WireGuard port is the constant `WG_PORT` 2408
  (`src/warp/export.rs:30`, used at `src/warp/export.rs:251`, 257 and
  `src/warp/wg.rs:488`), and the MASQUE port comes from the `pod-services`
  data file rather than from the record (`src/services.rs:169-171`, whose own
  comment says "the API may give others").

The `ports` field is the clearest case of a value that is parsed, stored,
serialised back by `Serialize`, and never used to decide anything.

## Why it matters

`warp export` exists so that another client can use the device. The config it
writes is the only artefact the operator hands over, and its `Endpoint` line
is derived by a different rule from the one podnet itself uses when it runs
the same device. When the two disagree, the exported config works and podnet's
own WireGuard leg does not, or the reverse, and the operator has no way to see
why from the output: one side names `host`, the other names an IPv4 address,
and neither prints the record it read.

The IPv6 case matters more than it looks. The repository already carries a
measured kit for IPv6-only hosts (`docs/research/` and the `masque-v6`
endpoint of `pod-services`, `src/services.rs:122-127`), and the MASQUE path
orders both addresses of the peer with IPv6 last (`src/warp/register.rs:651-673`,
the ordering test at `src/warp/register.rs:886-905`). A host whose device
record gives the front door on IPv6 gets a working MASQUE tunnel and a
WireGuard export that refuses to produce an endpoint, with an error that tells
the operator to pass `--endpoint` by hand on every command.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here: both
paths need a registered device and a network path to the front door. What a
run would have to show:

1. Register a WireGuard device whose record has `endpoint.host` empty,
   `endpoint.v4` empty and `endpoint.v6` set, then run
   `podnet warp export`. Expected after the fix: a config whose `Endpoint`
   line names the IPv6 address in brackets on port 2408. Observed today: exit
   69 with "the device record has no endpoint; give --endpoint HOST:PORT".
2. On the same device, run `podnet warp --transport wireguard probe`. Observed
   today: "the WireGuard peer has no IPv4 endpoint; give
   --wireguard-endpoint".

A unit test proves the shape without the service. `Config::of` already takes
an `Exported` built by a fixture (`src/warp/export.rs:325-341`), and the test
at `src/warp/export.rs:343-378` covers the host, the v4 fallback and an
explicit `--endpoint` with brackets. The additions are two cases against the
same fixture: a record with only `v6`, and a record with `ports` other than
2408. Both fail today.

## Affected code path

- `src/warp/register.rs:181-190` `Endpoint`: the four fields, of which `v6`
  and `ports` have no reader in the WireGuard path.
- `src/warp/export.rs:242-260` `record_endpoint`: reads `host`, then `v4`,
  then bails. Never reads `v6` or `ports`.
- `src/warp/wg.rs:482-489` `Peer::from_exported`: reads `v4` only, never
  `host`, never `v6`, never `ports`.
- `src/warp/export.rs:30` `WG_PORT` and its uses at `src/warp/export.rs:251`,
  `src/warp/export.rs:257` and `src/warp/wg.rs:488`: the port is a constant,
  not the record.
- `src/warp/register.rs:651-673` `Device::masque_endpoints`: the MASQUE path
  that does read `v6`, and the ordering that keeps IPv4 first.
- `src/services.rs:169-171` `masque_port`: the MASQUE port comes from the
  service data file, with a comment that the API may give others.
- `src/warp/export.rs:343-378`: the existing test of `Config::of`, which is
  where the new cases belong.

## Suggested fix

1. Write one function that derives the WireGuard endpoint of a device record,
   and call it from both `record_endpoint` and `Peer::from_exported`. The
   decision to record is the order of the fields. A consistent order is
   `host` (with a port appended when it has none), then `v4`, then `v6`, with
   `ports` used to choose the port when it is present and non-empty. The
   `v6` case must bracket the address, which `record_endpoint` already does by
   accident for a bracketed `host` (`src/warp/export.rs:245-253`) and which
   needs to be explicit for a bare `v6`.
2. Read `ports` where a port is needed, and fall back to the constant when the
   field is empty. The same applies to the MASQUE side, where the port comes
   from `pod-services` and the record's `ports` is ignored
   (`src/warp/register.rs:634-646`). Keep the constant as the default so a
   record without the field behaves exactly as today.
3. Make the two failures name the record they read. Both messages
   (`src/warp/export.rs:259` and `src/warp/wg.rs:485-487`) should say which
   fields were present, so an operator can tell a record problem from a
   network problem.
4. Keep the exported config's `Endpoint` line and the dialled endpoint in
   agreement by construction, which the shared function gives, and add a test
   that asserts `Config::of` and `Peer::from_exported` produce the same
   address for the same fixture.

## Acceptance criteria

- A device record with `endpoint.host` empty, `v4` empty and `v6` set yields a
  `warp export` config whose `Endpoint` line is `[ADDRESS]:2408`, and
  `--transport wireguard` dials the same address.
- A device record whose `endpoint.ports` holds a port other than 2408 yields
  that port in both the config and the dialled endpoint.
- A record with only `host` yields the same endpoint in both paths, which is
  the case that disagrees today.
- A test asserts that `Config::of` and `Peer::from_exported` agree on the
  endpoint for each of the four fixture shapes.
- A record with none of the three fields still fails, with a message that
  names the fields that were present.

## Notes

- No overlapping issue is filed. #366 (open) asks for `--masque-endpoint` on
  the tunnel command, which is an override rather than a reader of the record.
  Nothing covers the WireGuard endpoint derivation.
- The TODO record does not hold this gap. T-074 covers the reserved bytes and
  `warp export --check`, and no entry names the endpoint fields.
- Not covered: whether the MASQUE path should also prefer `endpoint.ports`
  over the `pod-services` constant. That is the same class of gap on the other
  leg, and it is named in item 2 of the fix but is not the claim this body
  proves.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:53Z:

````markdown
Done in T-213, commit 23cb347: one list of candidates (host, v4, v6; port 2408) serves `warp export` and the WireGuard leg; a failure names the fields that the record has. `ports` is not read: it is not measured yet. Test: `the_two_wireguard_readers_agree_on_the_record_shapes`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="411"></a>

### #411: warp ssh-config: the printed block does not quote the binary path, while --write does, so the two forms differ

Opened 2026-11-07T15:56:58Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:45Z.
Entries: T-214.

````markdown
## Problem

`podnet warp ssh-config` has two output forms. With no `--write`, `--remove`
or `--check`, it prints a block built by `nc::ssh_config`
(`src/cli/cmd/warp/up.rs:80-86`). With `--write`, it writes a block built by
`ssh_config::block` (`src/cli/cmd/warp/up.rs:87` and
`src/cli/cmd/warp/up.rs:286-338`).

The two builders disagree on one point. The printed form interpolates the path
raw:

```
Host {host}
    ProxyCommand {exe} warp nc %h %p
```

(`src/warp/nc.rs:281-289`, the `ProxyCommand` line at `src/warp/nc.rs:285`).
The written form quotes it with `shell_quote`, which wraps the path in single
quotes and escapes an embedded quote (`src/warp/ssh_config.rs:34-36`, used at
`src/warp/ssh_config.rs:65`). The repository pins quoting only for a path with
an embedded quote (`src/warp/ssh_config.rs:277-285`); the space path at `:251`
is a fixture for the write, remove and state tests and is never asserted.

So for a binary at `/opt/c f/podnet`:

- `podnet warp ssh-config` prints
  `ProxyCommand /opt/c f/podnet warp nc %h %p`, which SSH reads as the program
  `/opt/c` with the arguments `f/podnet warp nc %h %p`. SSH then fails with
  "Could not resolve hostname" or a exec error, because the program does not
  exist.
- `podnet warp ssh-config --write --host github.com` writes
  `ProxyCommand '/opt/c f/podnet' warp nc %h %p`, which works.

The two forms also differ in their markers. The printed block has none, so a
user who pastes it into the config file by hand produces a file that
`--check` reports as `Missing` (`src/warp/ssh_config.rs:191-197`), and
`--write` later refuses if a `Host` line outside the markers names the same
pattern (`src/warp/ssh_config.rs:147-158`).

## Why it matters

The printed block is the documented first step. Its own comment tells the user
to take it, and the `GIT_SSH_COMMAND` line beside it is meant to be copied into
a shell (`src/warp/nc.rs:286-287`). A user who follows it gets a config that
looks right and fails at connection time with a message that names neither
podnet nor the quoting. The same user who instead uses `--write` gets a
working config, so the failure depends on which of the two documented paths
was taken, and the difference is invisible in the output.

The asymmetry is also a maintenance hazard. The two builders are separate
functions in separate modules, and nothing asserts that they produce the same
`ProxyCommand` line. A change to one, for example adding `-o` options to the
`warp nc` invocation, lands in the written form and not in the printed form,
or the reverse, with no test to catch it.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here, because
the command needs a `podnet` binary and an SSH client to observe the failure.
What a run would have to show:

1. Install the binary at a path containing a space, for example
   `/opt/c f/podnet`.
2. `podnet warp ssh-config` prints
   `    ProxyCommand /opt/c f/podnet warp nc %h %p`.
3. Paste that block into `~/.ssh/config` and run `ssh -T git@github.com`. The
   connection fails with an exec error for `/opt/c`.
4. `podnet warp ssh-config --write --host github.com` followed by the same
   `ssh` command succeeds, because the written line is
   `    ProxyCommand '/opt/c f/podnet' warp nc %h %p`.

A unit test proves the same without SSH. The existing test
`the_ssh_config_uses_warp_nc` (`src/warp/nc.rs:342-346`) asserts the printed
block contains the `ProxyCommand` line. The addition is one assertion against
a path with a space, comparing the printed line with the line
`ssh_config::block` produces for the same path. That assertion fails today.

## Affected code path

- `src/warp/nc.rs:281-289` `ssh_config`: the printed block, with the raw path
  at line 285. This is the defect.
- `src/warp/ssh_config.rs:60-68` `block`: the written block, with
  `shell_quote` at line 65.
- `src/warp/ssh_config.rs:34-36` `shell_quote`: the quoting that the printed
  form lacks.
- `src/cli/cmd/warp/up.rs:80-86`: the branch that prints, and
  `src/cli/cmd/warp/up.rs:87` the branch that writes.
- `src/cli/cmd/warp/up.rs:286-338` `ssh_config_file`: calls `sc::block` for
  the write path.
- `src/warp/nc.rs:342-346` and `src/warp/ssh_config.rs:277-285`: the two
  existing tests, one for the printed block and one for the quoting of the
  written block. The fixture with the space path is at `:251`, and no
  assertion reads it.
- `src/warp/ssh_config.rs:191-197` `state`: reports a pasted block as
  `Missing`, because the printed form carries no markers.

## Suggested fix

1. Make `nc::ssh_config` build its `ProxyCommand` line with the same quoting
  the written form uses. The cleanest shape is to move the line into one
  function that both callers use, so the two forms cannot drift again. The
  decision to record is whether the printed block gains the markers too. It
  should not, because the printed block is a template the user may paste into
  any file, and markers there would make `--write` treat a pasted block as one
  of podnet's own. Quoting the path is enough to make the two forms agree on
  the part SSH reads.
2. Apply the same quoting to the `GIT_SSH_COMMAND` comment, which currently
  wraps the path in double quotes (`src/warp/nc.rs:287`). Double quotes are
  correct there, because the value is already inside single quotes, so the
  change is to make the inner quoting explicit rather than absent.
3. Add one test that asserts the printed `ProxyCommand` line equals the
  written one for the same binary path, for a plain path, a path with a space
  and a path with a quote. The fixture with a space already exists
  (`src/warp/ssh_config.rs:251`).
4. Say in the help text of `--write` that the printed form and the written
  form are the same block, so a user who pastes the printed form is not
  surprised by what `--check` reports.

## Acceptance criteria

- `nc::ssh_config` with a binary path containing a space produces
  `    ProxyCommand '/opt/c f/podnet' warp nc %h %p`.
- The printed `ProxyCommand` line and the line in `ssh_config::block` are
  equal for the same path, asserted by a test over three path shapes.
- The `GIT_SSH_COMMAND` line stays a valid shell command for the same three
  path shapes.
- `podnet warp ssh-config --check` after a user pastes the printed block still
  reports `Missing` rather than `Stale`, which is the current behaviour and
  the one to keep.

## Notes

- No overlapping issue is filed. #130 (closed) asked for the write, own,
  replace and remove forms, which is the written path this body leaves alone.
  Nothing covers the printed form.
- The TODO record does not hold this gap. No entry in `TODO/` names
  `warp ssh-config`.
- Not covered: the markers of the printed block, the `Include` handling that
  `src/warp/ssh_config.rs:15-16` already names as out of scope, and the
  `Match` conflict case. Each is a separate question.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:55Z:

````markdown
Done in T-214, commit 3f9c205: the printed `ProxyCommand` uses the same quote as `--write`. Test: `the_printed_block_quotes_the_path_as_the_written_block` (a path with a space and a quote, run through `sh`). CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="412"></a>

### #412: warp proxy --dns: one task is spawned per datagram with no bound, and --max-connections does not cover it

Opened 2026-11-07T15:56:59Z by `Nemo-010`. Source: the capture of the Wayback Machine of 2026-11-07T17:30:44Z.
Entries: T-215.

````markdown
## Problem

`warp proxy --dns ADDR` starts a UDP forwarder. Its accept loop is
(`src/warp/proxy.rs:193-217`):

```rust
while let Ok((n, from)) = socket.recv_from(&mut buf).await {
    let query = buf[..n].to_vec();
    ...
    tokio::spawn(async move {
        let Ok(stack) = live.get().await else { return };
        match forward_dns(&stack, &query).await { ... }
    });
}
```

One task is spawned for every datagram that arrives, with no counter, no
semaphore, no rate limit and no cap on the number in flight. The query is
copied and the task is spawned before any validation, so a datagram of 1 byte
costs a task, a copy and a `live.get()` wait exactly like a real query
(`forward_dns_to` rejects a query under 12 bytes at
`src/warp/proxy.rs:407-409`, but only inside the task, after the spawn).

The two guards that exist for the TCP side are not applied here:

- `admit` (`src/warp/proxy.rs:134-145`) takes a place under
  `--max-connections` and refuses a client over the limit, counting it in
  `STATS.refused`. The DNS path never calls it.
- `client_on` (`src/warp/proxy.rs:475-512`) wraps each client in the admitted
  place and drops it when the task ends. The DNS task has no such scope.

The DNS forwarder is also outside the health line. `health_log`
(`src/warp/proxy.rs:160-187`) reports `clients`, `since_start`, `refused`, the
reconnects and the rule counters, all of which come from the TCP client path.
Nothing reports DNS load, so a forwarder that is absorbing a flood looks idle
in `podnet logs warp`.

## Why it matters

The `--dns` address is a listener the operator chooses, and nothing requires it
to be loopback. `--dns 0.0.0.0:5353` or a LAN address makes the forwarder
reachable from other hosts, and on a host with any local multi-user setup any
local process can reach a loopback address. A program that sends queries in a
burst, or a peer that sends datagrams in a burst, gets one task per datagram.
Each task holds a copy of the query and, while the session is down, waits in
`live.get()` for up to `WAIT_FOR_NEW`, which is 20 s (`src/warp/live.rs:24`
and `Live::get` at `src/warp/live.rs:447-449`, which calls `get_within` at
`:452`). A burst that arrives during a session outage therefore holds a task
and a buffer for 20 s each, and the forwarder keeps accepting more.

The consequence is memory and scheduler pressure on the process that is also
supposed to be carrying the tunnel, at the moment it is weakest, which is
while no session is up. There is no counter to show it happened and no log
line, because the refusal path does not exist.

## Evidence

Read from the code at commit `c52b8e0`. No live run was possible here: the
forwarder needs a WARP session, and the binary was not built in this
environment. What a run would have to show:

1. `podnet warp proxy --dns 127.0.0.1:5353 --max-connections 4`.
2. With the session down, send 5000 datagrams to `127.0.0.1:5353` from a local
   process.
3. Observe 5000 tasks held in `live.get()`, a resident set that grows with the
   burst, and no "a client is refused" line in the log, because the DNS path
   has no refusal path. `--max-connections 4` has no effect on the count.

A unit test proves the bound without a session. `serve_dns` takes an
`Arc<Live<WarpStack>>`, so a `Live` whose `connect` fails and whose first
session is already closed gives the same wait. The test to add pushes N
datagrams at the socket and asserts that the number of spawned tasks is
capped, or that the excess is dropped and counted. That assertion fails today.

## Affected code path

- `src/warp/proxy.rs:193-217` `serve_dns`: the accept loop and the per-datagram
  spawn. This is the defect.
- `src/warp/proxy.rs:198-215`: the spawned task, which holds the query copy
  and waits in `live.get()`.
- `src/warp/proxy.rs:134-145` `admit`: the existing guard, which the DNS path
  does not call.
- `src/warp/proxy.rs:160-187` `health_log`: the health line, which reports no
  DNS counters.
- `src/warp/proxy.rs:108-113` `Stats` (the `STATS` static at `:115-120`): the
  counters, which have no DNS field.
- `src/warp/live.rs:24` `WAIT_FOR_NEW` and `src/warp/live.rs:447-449`
  `Live::get` (`get_within` at `:452`): the 20 s wait that each task holds
  while no session is up.
- `src/cli/cmd/warp/args.rs:302-305`: the `--dns` flag, which takes any
  address and promises no limit.

## Suggested fix

1. Give the DNS forwarder the same place accounting the TCP clients use, or a
   dedicated one. The decision to record is whether DNS shares
   `--max-connections` or has its own bound. Sharing is simpler and matches the
   flag's documented meaning, which is "the most clients at the same time".
   A separate bound is more honest, because a DNS query is not a client and a
   proxy that serves 32 TCP clients can reasonably serve more than 32
   concurrent DNS queries. Prefer a separate constant with a default of a few
   hundred, and report the number in the health line.
2. Drop the excess rather than queueing it. A DNS query that is not answered
   is retried by the resolver, so a drop is the correct backpressure signal,
   and the client sees a timeout rather than a delayed answer.
3. Count the drops. Add a field to `Stats` (`src/warp/proxy.rs:108-113` and
   the `STATS` initializer at `:115-120`) and print it in `health_log`
   (`src/warp/proxy.rs:160-187`), so a flood is visible after the fact.
4. Validate the datagram before the spawn. Move the length check that
   `forward_dns_to` already does (`src/warp/proxy.rs:407-409`) in front of the
   task, so a 1 byte datagram costs nothing.
5. Keep the existing behaviour for a well-behaved client unchanged: one task
   per query, the first resolver that answers wins
   (`src/warp/proxy.rs:340-349`).

## Acceptance criteria

- With the session down, a burst of datagrams at the `--dns` address produces
  at most the bound number of tasks in flight, and the rest are dropped.
- The health line reports the DNS queries served and the DNS queries dropped.
- A datagram under 12 bytes is dropped before a task is spawned, with a debug
  line naming it.
- A single query still gets its answer through the first resolver that
  answers, unchanged.

## Notes

- No overlapping issue is filed. #117 (closed) added the DNS forwarder, the
  per-instance counters and the health line, and #116 (closed) added the
  health line itself. Neither bounds the DNS path.
- The TODO record does not hold this gap. T-061 (open) plans one front door
  over a dialer for the four proxy surfaces, which would give the DNS path
  whatever accounting the shared door has, but no entry records the missing
  bound today.
- Not covered: the same unbounded spawn pattern in the UDP ASSOCIATE relay
  (`src/warp/proxy.rs:871-902`), which spawns no task per datagram and is
  therefore not affected, and the accept loops of `warp proxy`, `run_l4` and
  `warp forward`, which drop an accept error silently
  (`src/warp/proxy.rs:443-453`, `src/warp/proxy.rs:561-570`,
  `src/warp/forward.rs:110-119`). That pattern is shared with the rest of the
  repository and is a separate question.
- All citations were opened at commit `c52b8e0`. Every claim above is read from the code.

Verified against `main` at commit `c52b8e0`.
````

Comment of `Azathothas`, 2026-11-09T21:18:57Z:

````markdown
Done in T-215, commit be1c8dc: `warp proxy --dns` has a bound of 256 tasks; drops are counted (`dns_dropped`) and shown in the health line; a datagram under 12 bytes starts no task. Tests: `a_burst_gives_at_most_the_bound_in_flight`, `a_short_datagram_starts_nothing`. CI at e784949: ci 42641451152 success, live 42641450984 success.
````

<a id="467"></a>

### #467: link: stream carriers and availability (E1)

Opened 2026-11-12T07:04:35Z by `Nemo-010`. Source: the `IssuesEvent` of GH Archive of 2026-11-12T07:04:36Z.
Entries: T-268, T-269, T-270, T-271, T-272, T-273, T-274, T-275.

````markdown
The session needs carriers with a symmetric accept side. Today the tree can dial out — TCP through the egress registry, WebSocket code in `src/ws.rs` and `src/ws_relay.rs`, HTTP/2 in `src/edge_h2.rs`, unix sockets via `--local unix:PATH` — but it has no peer handshake on top and no listener that accepts a peer. This issue adds the stream carriers and the availability reasons that let a command refuse an impossible path before it tries.

Read at `1abfa91`: there is no `tests/link_*.rs` and no carrier trait that carries a peer identity. Measured on the test host (2026-11-12): TCP and IPv6 loopback are denied with `EACCES` 13, while UDP loopback and `AF_UNIX` are permitted. E1-7 and E1-8 are therefore the only two carriers that can be exercised end to end there.

## Entries

| ID | Carrier | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E1-1 | TCP with TLS 1.3 | partial | Dial and relay exist; symmetric accept, peer handshake and wrapper absent |
| E1-2 | WebSocket | partial | Client and relay code exist; server half and wrapper absent |
| E1-3 | HTTP/2 single bidirectional POST | partial | `src/edge_h2.rs` speaks to one service, not to a peer |
| E1-4 | HTTP/1.1 long-poll | partial | No link carrier; two lanes `POST /up` and `POST /down?since=N` |
| E1-5 | SSE and chunked stream | partial | No link carrier; SSE body is base64, `streamhttp` is raw |
| E1-6 | QUIC | planned | WARP is a QUIC client to a fixed edge, not a peer carrier |
| E1-7 | Unix socket | planned | Local roads exist; the peer carrier and socketpair half absent |
| E1-8 | Memory | planned | No in-process duplex carrier; needed by the C ABI and tests |

## Shared rules

- TLS 1.3, ALPN `podnet/1`. The certificate carries the peer key and is verified against the expected fingerprint, not a public CA.
- Plaintext only on loopback or a unix socket; a public bind with `--plaintext` exits 68.
- One session per carrier connection; the session multiplexes streams inside.
- Each carrier reports `framing`, `duplex`, `mtu`, `cost`, and `available(reason)` so `link carriers` and `doctor` can print a diagnosis instead of "unknown carrier".
- E1-2: binary frames only, subprotocol `podnet/1`, ping 20 s / pong 10 s; a text frame is a protocol error.
- E1-4: hold 1..60 s (default 25), 256 KiB batch; a `429` honours `Retry-After` and is not a failure until three in a row.
- E1-5: SSE event 8 KiB decoded, one upstream POST in flight, `: ping` keepalive; where server push is refused, `available()` says `server_push=false` and the session picks long-poll.
- E1-7: path 1..107 bytes, mode 0600, `SO_PEERCRED` uid check unless `--allow-other-uid`; a regular file at the path exits 64, a live socket 69, a stale socket is replaced.
- E1-8: 1 MiB ring each direction (64 KiB..64 MiB), a full ring blocks and does not truncate.

The carrier trait should declare its addressing mode, for the same reason as #377: a transport bound to a peer secret must not also be handed an arbitrary destination.

## Gate

`cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, plus `link_tcp`, `link_ws`, `link_h2`, `link_poll`, `link_sse`, `link_quic`, `link_unix`, `link_memory`. Tests that need TCP loopback print a named skip with the host error; E1-7 and E1-8 must pass in the `restricted-host` and `no-loopback` jobs.

## Dependencies

E0-2 and E0-3 first. E1-7 and E1-8 come first because they run on this host. E1-1 must land before E4-3 (a hop needs a stream). E1-2/E1-3 exercise the egress paths that the restricted CI jobs cannot.

## Not in scope

No compression at the WebSocket layer (the record layer compresses if asked), no `SO_REUSEPORT` (one process owns the port), no text frames, no cookie or `Origin` headers.
````

## Issues with their text in part 2

The text of each of these issues is in [nemo-010-issues-2.md](nemo-010-issues-2.md).
These sections hold the entries and the comments.

<a id="466"></a>

### #466: link: peer identity, session, carrier registry, and the link command (E0)

Entries: T-261, T-262, T-263, T-264, T-265, T-266, T-267.

Comment of `Azathothas`, 2026-11-13T04:48:09Z:

````markdown
Each row of this issue is done in T-261 to T-267 (`TODO/link.md`):

- identity: b33718d (`a_key_with_the_mode_0644_exits_71`, `a_missing_key_exits_66`)
- link: 69c9c7f (`three_hundred_echoes_cross_one_link`)
- session resume: 75b49ba (`resume_inside_the_window_carries_one_mebibyte_with_an_equal_digest`, `resume_after_the_window_is_refused_with_resume_expired`)
- carriers: 528235c
- command: 4bc2fa7 (`a_dialer_that_the_list_does_not_hold_exits_77`)
- peer target: fa84e60 and 4ec4c5d (`a_peer_network_reaches_a_far_unix_origin_and_refuses_a_stranger_with_77`)
- control socket: `a_bad_or_missing_token_gets_77_and_a_good_one_gets_status`

The later issues of the workstream (#467 to #476) stay open for their own rows.
````

<a id="468"></a>

### #468: link: datagram reliability, ARQ, and simplex carriers (E2)

Entries: T-276, T-277, T-278, T-279, T-280.

<a id="469"></a>

### #469: link: DNS stream, ICMP, WireGuard and NAT traversal carriers (E3)

Entries: T-281, T-282, T-283, T-284, T-334.

Comment of `Azathothas`, 2026-11-23T08:58:37Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-21`, `H-22`, `H-23`). RFC 8656 UDP and RFC 6062 TCP TURN relay fallback landed on `main` (`4df28952`, `#485` / `T-366`). Remaining E3 items stay open: `H-21` NAT traversal carrier (rootless two-NAT lab reproduces cone and symmetric-like failures; relay carries candidates inside a session), `H-22` DNS concurrency (32-request window helps at high RTT after ID matching and backoff fixes), and `H-23` `pod-wg` carrier glue (`pod-wg` already interoperates with Linux kernel WireGuard).
````

<a id="470"></a>

### #470: link: mesh announcements, path-vector routing, forwarding and ACLs (E4)

Entries: T-285, T-286, T-287, T-288, T-289, T-290, T-335.

<a id="471"></a>

### #471: link: services at a peer (SOCKS5, HTTP, raw, forward, Shadowsocks, Trojan, exec, serve-at) (E5)

Entries: T-266, T-291, T-292, T-293, T-294, T-295, T-296, T-297.

Comment of `Azathothas`, 2026-11-23T08:58:39Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-25`). The Shadowsocks decoder, HKDF-SHA1 key schedule, and 3 test vectors reproduce; listener, salt replay cache, target policy, and Trojan fallback remain open in E5. Kept open.
````

<a id="472"></a>

### #472: link: record layer (AEAD, compression, padding, replay and resume) (E6)

Entries: T-298, T-299, T-300, T-301.

Comment of `AvalynSouvlaki`, 2026-11-13T19:48:22Z:

````markdown
Each row of E6 is done. The entries: T-298 (the AEAD record layer over `pod-e2e`, `--seal`: ea9b6c0, e109559), T-299 and T-300 (padding and compression, in the same commits), T-301 (the replay window and the RESUME record: ea9b6c0, e109559; a sealed stream resumes on a new carrier, and three failed RESUME records end with `ResumeExpired`, exit 69: b9bfd02).

Tests: `cargo test --test link_replay` (8 passed), `--test link_record` (8), `--test link_record_mesh` (2), `--test link_seal` (5), `--test link_session -- resume` (5).

CI: ci 43491819082, deny 43491826156 and secrets 43491833085 on d53df25 passed.
````

<a id="473"></a>

### #473: link: direction split and chain composition (E7)

Entries: T-302, T-303.

<a id="474"></a>

### #474: link: C ABI (E8)

Entries: T-304.

Comment of `AvalynSouvlaki`, 2026-11-13T16:20:38Z:

````markdown
The entry of this issue is done.

- T-304 (the C ABI): commit 09ef55e. `include/podnet.h` declares 14 functions; `crates/podnet-capi` implements them. Tests: `cargo test -p podnet-capi` (5 unit tests, 6 tests in `tests/c_abi.rs`: the header against the exported symbols of the shared and the static library). The CI job `c-abi` runs them.
- CI: run 43382314031 (ci.yml) at 9583ea3, which holds 09ef55e: success, with the job `c-abi`.
````

<a id="475"></a>

### #475: link: portable build subset (E9)

Entries: T-396.

Comment of `Azathothas`, 2026-11-13T05:49:10Z:

````markdown
Not planned. The owner ruled on 2026-11-12 (`docs/decisions.md`, "Platforms and the link crate"): the ruling "Platforms: Linux only" stands. The entry T-305 stays blocked in the record and opens again only when the owner rules for another platform. The C ABI (T-304, #474) and the memory carrier are Linux only.
````

<a id="476"></a>

### #476: link: CLI query keys, control plane, aliases, dump, components and build features (E10)

Entries: T-306, T-307, T-308, T-309, T-310, T-311.

Comment of `AvalynSouvlaki`, 2026-11-13T16:20:41Z:

````markdown
Each entry of this issue is done.

- T-306 (the query keys of an address): commit 6524965. `cargo test --test cli query`: 9 passed.
- T-307 (the control verbs `close-link`, `close-stream`, `select`): commits 302cad5 and 55d5c14. `tests/link_ctl_plane.rs`: 11 passed.
- T-308 (names for live links): commit 24d3af3. `cargo test --test link_alias`: 4 passed; `cargo test --lib link_alias`: 3 passed.
- T-309 (the verb `dump`, `bug-report --include-link`): commits 9a9222c and 55d5c14. `cargo test --test link_dump`: 8 passed.
- T-310 (`podnet components`, the manual section INVENTORY): commit 6edc8b6. `cargo test --test cli components`: 3 passed.
- T-311 (the Cargo features and the feature `full`): commits d1b5587 and 55d5c14. The CI job `features` runs `cargo test --workspace --features full`.
- CI: run 43382314031 (ci.yml) at 9583ea3, which holds each commit above: success, with the job `features`.
````

<a id="503"></a>

### #503: net: add a Dev Tunnels network for TCP streams

Entries: T-320.

Comment of `Azathothas`, 2026-11-13T04:48:11Z:

````markdown
Done in T-320, commits 5f1981a and 7d849e1: `devtunnel://TUNNEL` over `pod-devtunnel`, and its row in `podnet net doctor --network SPEC`. Tests (`cargo test -p podnet --lib networks::devtunnel`, `--test devtunnel_network`): `devtunnel_stream_echoes_and_status_holds_no_token`, `devtunnel_reconnect_ends_a_stream_with_a_named_error_and_a_new_stream_works`, `devtunnel_failures_name_their_step`, `net_doctor_has_a_row_for_a_devtunnel_network_that_names_the_stage`. Not proven: a live Dev Tunnels account. It ships in `v0.4.0-beta.9`.
````

<a id="504"></a>

### #504: doctor: resolve the ssh-relay probe through the configured proxy

Entries: T-322.

Comment of `Azathothas`, 2026-11-12T16:47:29Z:

````markdown
Fixed in 52259e3 (T-322): the flag path of `doctor --ssh-relay` takes `--connect-proxy`, else the proxy of the process (`HTTPS_PROXY` and the rules of `NO_PROXY`), else a direct dial. A proxy the probe cannot use (SOCKS5, unix, exec, a proxy with credentials) gives a `fail` row with its reason and no direct dial; the credentials never show. A 407 is a refusal at the stage `connect`. The row names the proxy (`proxy HOST:PORT` or `proxy none`; JSON key `proxy`). Tests: 4 in `src/doctor/tests.rs`, 8 in `tests/doctor_ssh_relay.rs` (a fake CONNECT proxy for a relay name that does not resolve, the proxy of the environment, a 407, SOCKS5, credentials). CI: ci 43259640343 at b17b907 (success). Not proven: a live relay behind a real proxy.
````

<a id="505"></a>

### #505: ssh-relay: try the authentication methods the relay offers

Entries: T-318.

Comment of `Azathothas`, 2026-11-12T16:47:32Z:

````markdown
Fixed in 52259e3 (T-318): `podnet ssh-relay` and the doctor probe try the ephemeral key, then `none`, then keyboard-interactive with an empty answer (at most 4 rounds) when the relay offers it; no password is sent. A refusal names the methods the relay offered and the last failure. russh has the feature `rsa` in both manifests, so an RSA host key (Pinggy) verifies. The doctor row has the key `auth_method`. Tests: 7 in `crates/podnet-serve/src/relay/auth_tests.rs` (keyboard-interactive only, `none`, an RSA 4096 host key, a password-only server that names its methods, the probe). CI: ci 43259640343 at b17b907 (success). Not proven: the live relays (Serveo, localhost.run, Pinggy); the URL rule of Serveo is asked of podcrates in #510.
````

<a id="506"></a>

### #506: ssh-relay: take the remote port from the service data

Entries: T-319.

Comment of `Azathothas`, 2026-11-12T20:31:17Z:

````markdown
Done in T-319, commit 3e4c999 (`T-319: ssh-relay: the remote-port fact of the relay`), on podcrates v0.33.0.

- `relay/facts.rs`: `Facts::remote_port` reads `pod_services::forward::Relay::remote_port()` (sandhole: 80).
- `podnet ssh-relay`: the remote port is `--remote-port`, else the fact of the service, else port 0.
- Tests: `relay::tests::the_remote_port_is_a_fact_of_the_relay_that_needs_one`, `relay::auth_tests::a_relay_that_refuses_port_0_takes_the_remote_port_fact`, `cli::cmd::ssh_relay::tests::ssh_relay_takes_the_remote_port_fact_and_the_flag_overrides_it`.
- It ships in `v0.4.0-beta.8`.
````

<a id="507"></a>

### #507: net: add a TURN network for UDP flows

Entries: T-321.

Comment of `Azathothas`, 2026-11-12T20:31:22Z:

````markdown
State: T-321 is partial.

- Done: `turn://` for UDP flows (`src/networks/turn.rs`, `turn_socket.rs`, `turn_mock.rs`), on `pod-turn` of podcrates v0.33.0. The credentials come from `PODNET_TURN_USER` and `PODNET_TURN_PASSWORD_FILE` or `PODNET_TURN_PASSWORD`. It ships in `v0.4.0-beta.8`.
- Open: the TCP relay (RFC 6062) waits for `pod-turn` of podcrates. The doctor row and an account for each network stay.

This issue stays open until T-321 is done.
````

Comment of `Azathothas`, 2026-11-23T08:58:41Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-24`). RFC 8656 UDP and RFC 6062 TCP TURN relay allocation landed on `main` (`4df28952`) with `pod-turn` `v0.82.0` (`T-366` / `#485`; verified by `tests/link_p2p_cli.rs` and `tests/link_p2p_udp_refused.rs`). Kept open (`T-321` partial): the `doctor` row and `PODNET_TURN_ACCOUNTS` per-network credential wiring remain.
````

<a id="599"></a>

### #599: vnet: let a stock client bind a wildcard, lock a file and enumerate interfaces

Entries: T-390, T-391, T-392.

<a id="600"></a>

### #600: link: an exec service never tells the peer how the program ended

Entries: T-403.

<a id="601"></a>

### #601: forward has no name table for a client that cannot edit its hosts file

Entries: T-404.

<a id="602"></a>

### #602: router doors count bytes but cannot cap them

Entries: T-405.

<a id="609"></a>

### #609: podnet net proxy: a real target gets SOCKS5 success, then EOF

Entries: T-433.

Comment of `Azathothas`, 2026-11-17T13:02:51Z:

````markdown
Verified; this is not a defect of `net proxy`, and the record closes this issue (T-433).

- The reply in the report is `05 01 00 01 ...`. Its second byte is `0x01`, the SOCKS5 reply "general failure", not success (`0x00`). An HTTP CONNECT to the same target gets `502 Bad Gateway: 140.82.112.6:443 is outside the subnet of the stack`.
- `podnet net proxy` is a door into the virtual network only (`docs/networks.md`, `docs/virtual-network.md`). A real target goes out through `--forward` or the egress of the process.
- The timeout of `podnet pod -x socks5h+unix:<net proxy> -- curl ...` was #610: a non-blocking connect() through an upstream that refuses looked connected on a host where podnet cannot write the memory of the program. That is fixed (T-430); the connect now fails at once with `ECONNREFUSED`.
````

<a id="610"></a>

### #610: podnet pod: a dead or refusing upstream proxy hangs the program instead of failing the connect

Entries: T-430.

<a id="611"></a>

### #611: podnet pod: a reject rule returns a successful connect() and then hangs

Entries: T-431.

<a id="612"></a>

### #612: podnet expose: --detach after -- is ignored and the command runs in the foreground

Entries: T-435.

<a id="613"></a>

### #613: podnet link dial: stdin EOF closes the whole stream instead of half-closing

Entries: T-434.

<a id="614"></a>

### #614: podnet git init: an existing bare repository is reported as "not a repository"

Entries: T-424.

<a id="615"></a>

### #615: podnet warp ssh-config: the printed GIT_SSH_COMMAND is over-escaped and not copy-pasteable

Entries: T-425.

<a id="616"></a>

### #616: CLI usage errors suggest "podnet update --check" instead of naming the syntax error

Entries: T-436.

<a id="617"></a>

### #617: One-shot commands print the "runs in the foreground" warning

Entries: T-437.

<a id="618"></a>

### #618: podnet serve --pin: the client unlock flow is not documented

Entries: T-426.

<a id="619"></a>

### #619: podnet route: clarify which state directory holds router-usage.json

Entries: T-427.

<a id="620"></a>

### #620: Release binary: all network link carriers are off (only unix and memory)

Entries: T-428.

Comment of `Azathothas`, 2026-11-23T08:58:46Z:

````markdown
Status update at `4df28952` (`docs/research/podnet/hard-problems-results.md`, `H-26`). Release binaries still build default features; research verified that `--features full` adds only pure-Rust crates (no C dependency risk). The release build matrix and binary-size decision remain open (`T-428` partial).
````

<a id="621"></a>

### #621: podnet pod -x direct: a false "upstream :0" warning, and -x does not accept direct

Entries: T-432.

<a id="622"></a>

### #622: Minor output nits: duplicate headers, double spaces, missing schema, duplicated error

Entries: T-429.

<a id="623"></a>

### #623: podnet exit: --stdio is the only mode, so make it the default

Entries: T-438.

<a id="624"></a>

### #624: podnet autostart run: --dir is required, but the default is already known

Entries: T-439.

<a id="625"></a>

### #625: podnet forward --name: --alias-port is required, but the target port is already in the name

Entries: T-440.

<a id="626"></a>

### #626: podnet warp env: print a unix-socket proxy when the TCP listener is absent

Entries: T-441.

<a id="627"></a>

### #627: podnet warp scan: the hint names `podnet warp --masque-endpoint`, which is not a command

Entries: T-442.

<a id="628"></a>

### #628: podnet serve --pin: the ready document and the text output do not say how to unlock

Entries: T-443.

<a id="629"></a>

### #629: podnet serve --list --tar: the listing has no tar link

Entries: T-444.

<a id="630"></a>

### #630: podnet autostart: add --json to list and --manual to add on a host with no manager

Entries: T-445.

<a id="631"></a>

### #631: podnet relay node: add --json, or say that --detach prints the document

Entries: T-446.

<a id="632"></a>

### #632: podnet ssh-relay: add --run-for, and make -q quiet

Entries: T-447.

<a id="633"></a>

### #633: podnet serve: add a way to append a user to the users file

Entries: T-448.

<a id="634"></a>

### #634: podnet link: the address scheme does not select the carrier, and a unix: prefix is taken as a filename

Entries: T-458.

<a id="635"></a>

### #635: Error messages repeat the cause twice

Entries: T-459.

<a id="636"></a>

### #636: podnet serve --local --pin: a plain-HTTP listener sets a Secure cookie, so browser PIN unlock cannot persist

Entries: T-460.

<a id="637"></a>

### #637: podnet route: a door quota can be overshot by a full 64 KiB buffer per flow

Entries: T-461.

<a id="638"></a>

### #638: podnet forward --dns: the DNS door is printed as up before it binds, and a bind failure exits 1 after the success line

Entries: T-462.

<a id="639"></a>

### #639: podnet bench exits 0 when every request fails

Entries: T-463.

<a id="640"></a>

### #640: podnet autostart add exits 69 but still creates the entry

Entries: T-464.

<a id="641"></a>

### #641: Detached --json documents do not share a schema (url vs http / doors / forward)

Entries: T-465.

<a id="642"></a>

### #642: podnet --json is accepted by some commands and rejected by others

Entries: T-466.

<a id="643"></a>

### #643: podnet serve --check refuses --local, so a local-only file server plan cannot be validated

Entries: T-467.

<a id="644"></a>

### #644: Default log level prints an INFO line on stderr for status, which is documented to open no connection

Entries: T-468.

<a id="645"></a>

### #645: podnet-install.sh --dry-run prints the proxy line twice, and the default install directory can be noexec

Entries: T-469.

<a id="646"></a>

### #646: podnet expose --via switch rejects the http:// target syntax that expose itself documents

Entries: T-470.

<a id="647"></a>

### #647: podnet ssh-relay --no-restart help names --stop-after, --idle-secs and --run-for, which the command rejects

Entries: T-471.

<a id="648"></a>

### #648: podnet serve --list: the HTML listing omits the modified time and the upload limit

Entries: T-472.
