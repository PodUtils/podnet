This file holds the entries of milestone M8: the overlay networks. The owner ruled on 2026-11-05
(`docs/decisions.md`, Tailscale): the `tailscaled` sidecar now, with a headscale harness in CI; an
in-process Tailscale later, behind a feature that is off by default (T-123, T-124). The in-process
code is `pod-ts` of `PodUtils/podcrates`. Sources: `docs/research/podnet/podssh.md`, section 2;
`docs/research/podnet/podssh-copy.md`, section 2.5 (readings).

# T-114: A headscale harness in CI for the `tailscaled` sidecar

**Source:** `docs/research/podnet/podssh.md`, section 2.3, step 3;
`docs/research/podnet/podssh-copy.md`, sections 2.5 and 3 (C11); the owner's ruling of 2026-11-05
(`docs/decisions.md`, Tailscale).
**Category:** chore
**Milestone:** M8
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The sidecar paths have no CI test with a real `tailscaled`: `net tailscale --socket`,
`pod -x tailscale:SOCK` and `net ts-shims`. CI has no Tailscale account.

## Premise

- podssh starts headscale with its embedded DERP and a CA of the run, a `tailscaled` target with
  Tailscale SSH and a userspace `tailscaled` peer, in Podman or Docker, with pre-auth keys in
  files only (`Azathothas/podssh:scripts/ts-headscale.sh`,
  `Azathothas/podssh:scripts/ts-headscale-lib.sh`,
  `Azathothas/podssh:.github/workflows/ts-headscale.yml`, and two images pinned by digest).
- The sidecar code is `crates/podnet-netns/src/tailscale.rs` and `crates/podnet-vnet/src/tailscale_ssh.rs`.

## Approach

1. Write the harness. Read first whether `pod-testkit` of PodUtils/podcrates has a headscale harness. Take it when it has. Do not copy the scripts of podssh.
2. Add runs of `net tailscale` (SOCKS5 and HTTP CONNECT to a service of a peer), of
   `pod -x tailscale:SOCK -- curl`, and of `net ts-shims` with `tailscaled --ssh`.
3. Keep the plant `TS_HS_PLANT=unknown-key`. It must fail.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Tailscale): the `tailscaled` sidecar now, with a
headscale harness in CI.

The owner, 2026-11-05 (`docs/decisions.md`, Shared crates): the shared crates of `PodUtils/podcrates` hold this code. podnet depends on the shared crate; it does not copy the code.

## Prove

```sh
POD_TESTKIT_HEADSCALE=required POD_TESTKIT_HEADSCALE_BIN=DIR cargo test -p podnet --test ts_headscale --test ts_headscale_ssh
gh workflow run ts-headscale.yml
gh workflow run ts-headscale.yml -f plant=unknown-key   # must fail
```

## Start condition

The shared crate that this entry reads has a release in `PodUtils/podcrates` (T-137; `sh scripts/agent/podcrates.sh`).

## Correction

2026-11-05, podnet copies no file of podssh (`docs/decisions.md`, Shared crates). The harness is a script and a
workflow, not a crate: the shared crate that holds it is not known (`pod-testkit` is the candidate).
Ask the podcrates session before the work. The Premise lists the harness of podssh as a reading.

2026-12-08, the Start condition holds. podcrates v0.88.0 answered COORD-130 (#760): `pod-testkit` has the
feature `headscale` (`headscale::Tailnet`, `Headscale`, `Node`, `need_headscale!`) and
`headscale-tests.sh --fetch DIR` (in its `scripts/ci`). podnet takes podcrates v0.90.0. The Blocker is removed.

2026-12-08, measured with tailscaled 1.104.7: Tailscale SSH refuses a login name that is not `root` with the
uid 0 ("tailnet policy does not permit you to SSH as user"). Under root, the test of `net ts-shims` gives the
synthetic user the uid 65534. As a user that is not root, it gives the uid of the process.
`Headscale::unknown_key` of `pod-testkit` v0.90.0 makes a key that `tailscale up` refuses as too short
("key too short, expected at least 77 chars after prefix, got 48"), before headscale reads it. The plant
fails, but at the parse of the key.

## Done

2026-12-08, commit aad91fdb (steps 1, 2 and 3).

- Step 1: the dev-dependency `pod-testkit` takes the feature `headscale`. The workflow
  `.github/workflows/ts-headscale.yml` checks out PodUtils/podcrates at `5b8b2fd` (the tag v0.90.0), checks
  the SHA-256 of its `headscale-tests.sh` and of the three scripts it calls, and runs it with
  `--fetch`. It runs the tests with `POD_TESTKIT_HEADSCALE=required`, and reads one line of each test.
- Step 2: `tests/ts_headscale.rs` (`net tailscale --socket`: SOCKS5 and HTTP CONNECT; `pod -x tailscale:SOCK
  -- curl`) and `tests/ts_headscale_ssh.rs` (`net ts-shims` with `tailscaled --ssh`, a login of `tailscale
  ssh` with a name of no passwd entry).
- Step 3: the input `plant=unknown-key` of the workflow sets `TS_HS_PLANT=unknown-key`: the nodes join with
  `Headscale::unknown_key`, and each test fails.
- Local run on 2026-12-08 (root, in a container; headscale 0.29.7 from `--fetch`, tailscaled 1.104.7 from
  the release archive of pkgs.tailscale.com, as this host has no docker daemon): `cargo test -p podnet --test
  ts_headscale --test ts_headscale_ssh` with `POD_TESTKIT_HEADSCALE=required`: 3 passed. With
  `TS_HS_PLANT=unknown-key`: 2 of 2 failed. With no programs: 3 skipped as passed. Control: with no shims in
  the `PATH` of the target, the login of `tailscale ssh` fails.
- The first CI run (48020072022 on 0488a0f) failed the login of `tailscale ssh` on the runner: "operation not
  permitted". A target `tailscaled` that is not root cannot change the user of the login. b5f5040 runs the test
  of the shims with sudo.

2026-12-08, commit b5f5040: `ts-headscale` 48021880919 (push of b5f5040) passed and printed the four
`ts-headscale:` lines; `ts-headscale` 48021879271 (`plant=unknown-key`) failed, as the plant must, as did
48020075730. #760 closes through the record.

# T-115: The tailnet as a network of the registry and of the router

**Source:** `docs/research/podnet/podssh.md`, section 2.3, step 1;
`docs/research/podnet/capabilities.md`, section 2.1.
**Category:** feature
**Milestone:** M8
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

After M4, the tailnet dialer is a `Dialer` (T-056). It is not yet a network with a spec, a row of
`doctor` and a member of a group.

## Premise

- `pod -x tailscale:SOCK` accepts the tailnet only as the only hop.
- T-081 reads the login state of `tailscaled`.

## Approach

1. Add `tailscale:SOCK` to the registry, with the login state as its row of `doctor`.
2. Accept it in `--via`, in `--net` of the router and in a group.
3. Test it in the harness of T-114.

## Prove

```sh
cargo test --workspace -- network_spec_tailscale
gh workflow run ts-headscale.yml
```

## Start condition

T-059 and T-114 are done.

## Correction

2026-11-12, the Start condition does not hold. T-059 is done. T-114 is open: it has no headscale harness, and
its own Start condition needs a release of the shared crate that holds the harness (`pod-testkit`, the
candidate; T-137). No work was done. State in the tree: `src/networks.rs` already parses `tailscale:/PATH` as a
`Kind::Hop { tailscale: true }` and reports it as `tailscale` (T-059). The Approach steps 1 and 2 (the row of
`doctor` with the login state of T-081, `--via`, `--net` of the router, groups) can start without T-114. Step 3
waits for T-114.

2026-11-12, steps 1 and 2 are done (see Done). Step 3 (the test in the harness of T-114) is left.

2026-11-26: step 3 waits for the shared headscale harness of T-114 (COORD-130, #760).

2026-12-08: T-114 has the harness (`tests/ts_headscale.rs`, `ts-headscale.yml`). Its test of `pod -x
tailscale:SOCK` uses the spec of the registry. Step 3 (a test of `--via`, `--net` of the router or a group in
the harness) can start; it waits for the first CI run of T-114.

2026-12-08, step 3 is done (see Done). `--via` of `serve` is gone (`expose --via` has no network spec), so
the `via` of a door of the router is the `--via` of step 2.

## Done

2026-11-12, commit ebd5e5c (steps 1 and 2; step 3 waits for T-114). `src/networks/tailscale.rs` reads the login
state of `tailscaled` (`tailscale_state`, `tailscale_rows`); `SpecNetwork::tailscale_socket` gives the socket
of a `tailscale:/PATH` spec.

- Row of `doctor`: `podnet net doctor [--socket PATH]` gives `fail` for a daemon that is not `Running`
  (before: `ok`). `podnet route --check` prints one `tailnet` line for each tailnet network.
- `Network::up` puts the `state` in the status of the link and prints one warning when the daemon is not
  `Running`. It does not fail.
- Spec in `-x`, `--egress` (pod), `forward --network`, `networks` of a router file and a group: the parser and
  the dial already worked (T-059). Tests now prove it with a fake `tailscaled` (LocalAPI on a unix socket).
- `cargo test --workspace -- network_spec_tailscale`: 6 passed. Before the code, 4 of 5 library tests failed
  (state, socket, link state, rows); `network_spec_tailscale_is_a_network_of_the_router_and_of_a_group` and the
  `way_tests` case passed, as they test code that existed.
- Docs: `docs/egress.md`, `docs/router.md`, `docs/networks.md`, `docs/doctor.md`; `llms-full.txt`.
- Not proven: a live tailnet (a real `tailscaled` and a login). The `--egress tailscale:` form for a command
  that is not `pod` stays refused. Step 3 (the harness, `gh workflow run ts-headscale.yml`) waits for T-114.

2026-12-08 (step 3). `tests/ts_headscale.rs`, test
`route_and_forward_through_a_tailnet_network_reach_a_service_of_a_peer`, against headscale 0.29.7 and two real
`tailscaled` 1.104.7 nodes (`pod-testkit`, feature `headscale`):

- `podnet route --check` with a file of a `tailscale:SOCK` network `tail`, a `direct` network and a group
  `g: tail*1` prints `podnet: route  tailnet tail: socket=SOCK BackendState=Running tailnet=...`.
- `podnet route` with a door `via: tail` and a door `via: g`: SOCKS5 and HTTP CONNECT through each door
  reach an HTTP service of the target node.
- `podnet forward --network tailscale:SOCK -L unix:PATH=ADDR:PORT` reaches the same service.
- The workflow `ts-headscale.yml` must read three new lines: `ts-headscale: route --check read the tailnet
  network as Running`, `ts-headscale: route gave a tailnet network and a group of it to a service of a
  peer`, `ts-headscale: forward --network tailscale reached a service of a peer`. Its paths now include
  `src/router/**`, `src/cli/cmd/route.rs` and `src/cli/cmd/forward.rs`.
- Local run (this host, programs of `headscale-tests.sh --fetch` and pkgs.tailscale.com):
  `POD_TESTKIT_HEADSCALE=required cargo test -p podnet --test ts_headscale`: 3 passed, the six lines
  printed. CI: `ts-headscale` 48064934488 (push of c966369) passed and printed the seven lines.
- Not proven: a router with a daemon that is not `Running` against a real node (the fake LocalAPI test
  covers it).

# T-116: WireGuard: read a wg-quick file into a peer, with optional reserved bytes

**Source:** `docs/research/podnet/podssh.md`, section 2.3, step 2.
**Category:** feature
**Milestone:** M8
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The WireGuard code of podnet speaks to WARP only. Its reserved bytes are fixed, and its
configuration comes from a WARP registration. A user cannot use a self-hosted peer or the export
of a VPN.

## Premise

- `src/warp/wg.rs` is an own initiator of Noise IKpsk2, with BLAKE2s and the AEAD of ring. It
  takes the reserved bytes from the `client_id` of the device.
- `src/warp/wg.rs` has a responder for its tests (`respond`).

## Approach

1. Parse a wg-quick file: `[Interface]` (PrivateKey, Address, DNS, MTU) and `[Peer]` (PublicKey,
   PresharedKey, Endpoint, AllowedIPs, PersistentKeepalive).
2. Make the reserved bytes optional, with zeros by default.
3. Read a private key from a file path only.

## Prove

```sh
cargo test --workspace -- wg_quick_file_parses wg_reserved_bytes_are_zero_by_default wg_handshake_with_the_test_responder
```

## Correction

2026-11-05, The wg-quick reader and the reserved bytes belong to the WireGuard code, which moves to `pod-wg`
(wave 2 of PodUtils/podcrates) from `src/warp/wg.rs`. Do this work in `pod-wg` after the take, or as an
issue in PodUtils/podcrates. podnet only takes the crate (T-137).

2026-11-10, read in the tree: the reader of the format is not WireGuard code. It lands in
`crates/podnet-vnet/src/wg_quick.rs` and changes no file of `src/warp/` (the files that go to
`pod-warp` and `pod-wg` take fixes only). Step 2 needs no change of `src/warp/wg.rs`: its `Keys`
takes the reserved bytes from the caller (`Keys::reserved`, now of `pod-wg`:
`PodUtils/podcrates:crates/pod-wg/src/handshake.rs`), and the reader gives zeros when
the file has no `Reserved`. The handshake test builds a `Peer` of `src/warp/wg.rs` from the file
in a test module of the root crate (`src/wg_quick_tests.rs`). When `pod-wg` exists, the reader
can move there with the take (T-137).

- The new dependency of `podnet-vnet` is `base64 = "0.23"`, for the keys. The root crate has the
  same version, so the tree gets no new crate.
- The WireGuard code uses a zero preshared key (`Initiation::finish`, now of `pod-wg`:
  `PodUtils/podcrates:crates/pod-wg/src/handshake.rs`). The reader keeps
  `PresharedKey`; T-117 must refuse a file with a `PresharedKey` until the WireGuard code takes
  one.

## Done

2026-11-09, commit 1d44c85. `crates/podnet-vnet/src/wg_quick.rs` reads a wg-quick file;
`src/wg_quick_tests.rs` makes a handshake with a peer from a file. The network form (`wg:FILE`)
stays for T-117.

- `cargo test --workspace -- wg_quick_file_parses wg_reserved_bytes_are_zero_by_default
  wg_handshake_with_the_test_responder`: 3 passed.
- New tests (5): `wg_quick_file_parses`, `wg_reserved_bytes_are_zero_by_default`,
  `wg_quick_file_errors_name_the_line`, `wg_quick_file_reads_by_path` (in
  `crates/podnet-vnet/src/wg_quick.rs`), `wg_handshake_with_the_test_responder` (in
  `src/wg_quick_tests.rs`, with `need_loopback!`).
- `sh scripts/agent/check.sh`: exit 0. `unshare -n -- cargo test --offline --workspace
  --no-fail-fast`: exit 0. `sh scripts/restricted-host.sh --no-fail-fast`: exit 0. CI: at the
  merge.

# T-117: WireGuard: `wg:FILE` as a network over UDP or over a carrier

**Source:** `docs/research/podnet/podssh.md`, section 2.3, step 2.
**Category:** feature
**Milestone:** M8
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

A peer of T-116 needs a network form: a dialer over its tunnel, a spec and a carrier for hosts
with no UDP.

## Premise

- WireGuard needs UDP to its endpoint. A host behind an HTTP proxy has no UDP.
- MASQUE CONNECT-IP of WARP carries UDP (`src/warp/ip.rs`). The relay carries TCP only.

## Approach

1. Put the peer on a smoltcp stack, as the WARP leg does.
2. Send its UDP direct when a probe finds UDP, else through a WARP chain (`--via`).
3. Add `wg:FILE` to the registry.

## Prove

```sh
cargo test --workspace -- wg_network_reaches_a_service_behind_the_peer
```

A userspace responder on the loopback serves an HTTP service behind the peer.

## Start condition

T-116 and T-059 are done.

## Correction

2026-11-05, The stack is `pod-netstack` and the WireGuard code is `pod-wg` (wave 2). Step 1 puts the peer on
the smoltcp 0.14 stack of `pod-netstack`, not on a smoltcp 0.12 stack of podnet.

2026-11-12, Partial. Steps 1 and 3 are done. Step 2 is done for the direct UDP and for the carrier by the
datagrams of any way below the network (`Ctx::below`); the WARP chain is not done. What is left:

- The WARP carrier. `warp` is not a network of the registry, and the datagram path of MASQUE CONNECT-IP is
  in `src/warp/`, which podcrates will hold as `pod-warp` (not taken; fixes only). The task ends when
  `pod-warp` is taken and gives a `Dial` with `datagrams`.
- `podnet pod -x wg:FILE` and `--egress wg:FILE` for a pod. The pod runs before the async runtime exists, so
  it cannot start the tunnel. Both give one line that names `forward --network` and `podnet route`.
- A target name through the tunnel (DNS from the `DNS` line of the file). The network takes IP addresses.
- `PresharedKey` (refused with one line until `pod-wg` takes one).

2026-11-12, GitHub #469 (row E3-3). The `wg:` network of this entry is the base of the WireGuard carrier of the link (T-283).

2026-11-14, read in the tree: the WARP carrier needs no new code of `pod-warp`. `warp` is a network of the registry
(`src/networks/warp.rs`), and its way gives `Dial::datagrams` (the datagrams of the session of `pod-warp`'s `Live`).
What was missing is a spec that puts `warp` below `wg:FILE`. The calls of the session (the owner is away):

- `--via` is gone (`docs/decisions.md`, 2026-11-11, Way out and way in). The chain is a spec of the registry:
  `TOP over BELOW` (`src/networks/chain.rs`), in the order of `Chain::label` of `podnet-core`. One spec works in
  each place that takes a spec (`forward --network`, a `networks:` entry of a router file, the control socket of
  the router, `net doctor --network`), with no new flag. At most 8 layers. A spec with `+exec:` is one layer (a
  command can hold the word `over`). `--egress` of a process command and of `pod` refuse a chain with one line
  (the pod runs before the async runtime exists).
- The registry has a row `chain` (form `SPEC over SPEC`); a chain gives the caps of its top layer.
- Names: the network resolves a target name at the first address of the `DNS` line of the file, with DNS over
  TCP through the tunnel (`crate::router::resolving::Resolving`, the resolver of a member of the router). With no
  `DNS` address, a name is one line that names the fix (`DNS = ADDRESS`).
- `podnet pod -x wg:FILE` and `--egress wg:FILE` stay refused with one line that names `forward --network` and
  `podnet route` (the pod runs before the runtime: a design call, not left work).
- `PresharedKey` stays refused: the preshared key is in the handshake of `pod-wg` (protocol code of the crate).
  It is an ask for podcrates (the lead opens the COORD issue): `Keys` takes an optional preshared key, and
  `Initiation::finish` mixes it in (Noise IKpsk2, the WireGuard paper, section 5.4.3). T-337 takes it.

The Prove adds the WARP chain on the loopback: the stand-in of `pod-warp`'s edge (`tests/warp_edge/mod.rs`) with a
UDP route to the WireGuard peer of the test.

```sh
cargo test --workspace -- wg_network_reaches_a_service_behind_the_peer wg_network_over_warp_reaches_a_service_behind_the_peer network_spec_a_chain wg_network_resolves_a_name_at_the_dns_of_the_file
```

## Done

2026-11-14, commit 2f8180c (the take of podcrates v0.45.0: T-137, e84ebdf; their entry 589, PodUtils/podnet#552). `NetStack::bind_udp`
of `pod-netstack` with port 0 takes a free port of the dynamic range (49152 to 65535; a port that a socket holds moves
the choice to the next port). `WgDialer::datagrams` (`src/networks/wg.rs`) and `VnetDialer::datagrams`
(`crates/podnet-vnet/src/dialer.rs`) bind port 0; podnet's own picker (`FIRST_UDP_PORT`, `UDP_PORT_TRIES`,
`next_port`) is gone. `podnet wg serve` (T-125) had no picker: its host socket is the `ListenPort` of the file, and the
UDP of a peer goes out through the way. Tests: `wg_serve_carries_the_udp_of_a_peer` (the UDP socket of `wg:FILE`
has a port of 49152 or more; a plant with `< 49152` failed), `dialer_vnet_carries_tcp_and_udp_between_two_stacks` of `podnet-vnet` (two sockets,
two ports of the range), `wg_network_sends_its_udp_over_the_datagrams_of_the_way_below`: passed.

2026-11-14, commit 81ad10f. The WARP chain: `wg:FILE over warp` (a chain spec of the registry,
`src/networks/chain.rs`) sends the UDP of the tunnel through the datagrams of a WARP session. A target name resolves
at the `DNS` of the file through the tunnel. Each call is in the Correction of 2026-11-14.

- The Prove of the Correction (`cargo test --workspace -- wg_network_reaches_a_service_behind_the_peer
  wg_network_over_warp_reaches_a_service_behind_the_peer network_spec_a_chain
  wg_network_resolves_a_name_at_the_dns_of_the_file`): 6 passed.
- New tests (5): `wg_network_over_warp_reaches_a_service_behind_the_peer` (the stand-in edge of `pod-warp` with a
  UDP route to the WireGuard peer of the test; the far end of WARP saw the UDP to the `Endpoint`; the status names
  the carrier `WARP`), `network_spec_a_chain_comes_up_layer_over_layer`,
  `network_spec_a_chain_is_checked_layer_by_layer`, `wg_network_resolves_a_name_at_the_dns_of_the_file`
  (`src/networks/wg_tests.rs`), `network_spec_a_chain_is_refused_by_the_pod_and_by_a_process_command_with_one_line`
  (`src/cli/way_tests.rs`).
- Plant: `wg::carrier` with the way below ignored. `wg_network_over_warp_reaches_a_service_behind_the_peer` failed
  (no handshake answer in 15 s); the chain over `direct` passed, as the plant does not change it. The plant is gone.
- `sh scripts/agent/check.sh`: fmt, clippy, record, size, doc and layers 0. The tests: one failure,
  `router::guest::tests::guest_wire_unix_socket_serves_a_guest_and_the_next` (it passed alone 3 times: a load
  flake). `cargo test --workspace --no-fail-fast`: `llms_files_are_current` failed before
  scripts/gen-llms.py (done in the commit) and passed after; `quick_tunnel_standin_serves_a_visitor_over_http2`
  failed once and passed alone 3 times (a known flake). `cargo check --workspace --target i686-unknown-linux-musl`:
  exit 0.
- Not proven: a live WARP session, a real UDP-blocked host, `PresharedKey` (T-337).

2026-11-12, commit 9f3b0a8 (partial). `wg:FILE` is a row of the registry (`src/networks.rs`,
`src/networks/wg.rs`): the handshake with `pod-wg`, a stack of `pod-netstack` over the tunnel (TCP and UDP
from the `Address` of the file), the UDP of the tunnel on the datagrams of `Ctx::below`, else on a UDP socket
of this host. The handshake is the UDP probe: no answer in 15 s gives one line about a closed UDP path.
`podnet forward --network` and the `networks:` of a router file take the spec.

- `cargo test --workspace -- wg_network_reaches_a_service_behind_the_peer`: 1 passed. It failed before the
  change (`parse` refused `wg:FILE`). The peer is a userspace WireGuard responder on the loopback (the
  handshake of `pod_wg::standin::respond`, transport messages sealed in the test) with a second stack and
  an HTTP service behind it.
- New tests (4): `wg_network_reaches_a_service_behind_the_peer`,
  `wg_network_sends_its_udp_over_the_datagrams_of_the_way_below`,
  `wg_network_spec_a_bad_file_is_one_usage_line` (`src/networks/wg_tests.rs`),
  `network_spec_wg_is_refused_by_the_pod_and_by_a_process_command_with_one_line` (`src/cli/way_tests.rs`).
- `sh scripts/agent/check.sh`: exit 0.
- Not proven: a WireGuard peer of another code base (the responder shares the crypto of `pod-wg`); the
  rekey and the keepalive over the network; a UDP socket of the tunnel (`Dial::datagrams` of the dialer);
  IPv6 inside the tunnel; a host name as the `Endpoint` (the system resolver); the WARP carrier; a real
  UDP-blocked host.

CI: ci 43551002812, deny 43551006710, secrets 43551010275 and live 43551013239 on 036d23c passed (GitHub #548).

# T-118: Research: NetBird, Firezone and ZeroTier as networks

**Source:** `docs/research/podnet/podssh.md`, sections 2.1 and 2.3 (steps 5 and 6).
**Category:** research
**Milestone:** M8
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

podnet has no answer for NetBird, Firezone or ZeroTier. Each can need UDP, an account or a TUN.

## Premise

- podssh records them as research only (`Azathothas/podssh:docs/carriers.md`): NetBird relays over
  WebSocket on TCP 443 with a token of a management server; Firezone relays with TURN on UDP,
  behind an account; ZeroTier roots on UDP 9993, with a slow TCP fallback relay.
- Not verified: a netstack mode of NetBird with a SOCKS5 listener and no TUN; the need of the
  Firezone headless client for a TUN.

## Approach

1. For each overlay, find whether a client runs with no TUN and no root, and exposes SOCKS5 or a
   dial API; which ports it needs; and which account it needs.
2. Write the result in `docs/research/` with the commands that ran.
3. Write an entry for each overlay that passes: as a `socks5://` sidecar, or as an adapter.

## Prove

```sh
cargo todo check
```

The new entries and the research note pass the checker.

## Done

2026-11-11, commit e501467. Research note: `docs/research/podnet/overlays.md`. Each fact is marked read or
inferred, with URL and date. Nothing was run and no account was used.

- NetBird: passes. Netstack mode (`NB_USE_NETSTACK_MODE=true`, SOCKS5 on `127.0.0.1:1080`, TCP only, peers
  by IP address only, no authentication) fits the `proxy` row today. Client BSD-3-Clause; management,
  signal and relay AGPLv3; self-hostable. Proposed entries (the lead opens them): E1 `netbird:[PORT]` spec
  as sugar for the SOCKS5 listener (S); E2 docs and a doctor row (XS); E3 live proof on a proxy-only host
  (M, blocked until a key exists).
- Firezone: no entry. The headless client opens `/dev/net/tun` and needs `CAP_NET_ADMIN`. The data path is
  UDP (WireGuard, TURN). Production self-hosting is not supported. The portal is ELv2. Recheck when a
  userspace or proxy client ships.
- ZeroTier: no entry. The daemon needs a TUN. The only no-TUN path is libzt (BSL 1.1, FFI, lwIP). The data
  path is UDP 9993 with a slow TCP relay. The controller license is non-commercial only. Recheck on a
  maintained SOCKS5 sidecar or a license change.
- Not proven: netstack mode on a real host; use of `HTTPS_PROXY` by the NetBird client; `netbird up -F`
  with no root.
The lead opened E1 and E2 as T-246, and E3 as T-247 (blocked: a NetBird account).

# T-243: `net tailscale`: `--tailnet NAME` refuses to start or to dial when the daemon is in another tailnet, a doctor row shows the status, and the docs name `TS_FORCE_NOISE_443` (GitHub #434)

**Source:** GitHub #434 (https://github.com/PodUtils/podnet/issues/434); donor review, tailsplit.md block 7
(idy/tailsplit at 0bd3a74, GPL-3.0-or-later)
**Category:** feature
**Milestone:** M8
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

`podnet net tailscale` opens a SOCKS5 and HTTP CONNECT door that dials through the LocalAPI of the
`tailscaled` that answers on the socket. It reads `BackendState` and warns once. It never asks which
tailnet the daemon is logged in to. Tailscale addresses are allocated inside a tailnet, so the same address
can name another machine in another tailnet (Inferred in the issue). Add `--tailnet NAME`: the door starts
only when the daemon is `Running` in that tailnet, and it refuses new dials when the tailnet changes. Add
the facts to a doctor row. Document `TS_FORCE_NOISE_443` for the hosts that reach only the port 443 (the
control connection tries the port 80 first, and a middlebox can accept it and stall; Inferred from the
upstream comment, not reproduced). The check that proves the fix: with a fake LocalAPI that answers
`{"BackendState":"Running","CurrentTailnet":{"Name":"lab"}}`, `podnet net tailscale --tailnet office`
exits 78 before it binds the listener, and the message names both tailnets.

## Premise

- Implement from the description, not from the donor source (the donor is GPL-3.0-or-later). The upstream
  facts about `ipnstate.Status` and `TS_FORCE_NOISE_443` come from the Tailscale source, not from the donor.
- `crates/podnet-netns/src/tailscale.rs:122-144` (`Dialer::backend_state`) and
  `crates/podnet-netns/src/tailscale.rs:151-170` (`backend_state_of`) read `/localapi/v0/status?peers=false`
  and keep only the string `BackendState`. `crates/podnet-netns/src/tailscale.rs:172-191` (`state_warning`,
  `check_state`) is called at the start and after a failed dial (`crates/podnet-netns/src/tailscale.rs:317`
  and `crates/podnet-netns/src/tailscale.rs:413`); it warns once and never refuses.
- `src/cli/cmd/net/shim.rs:80-116` (`net_tailscale`) reads no tailnet. `docs/networks.md:82` says only that
  `tailscaled` must run with `--tun=userspace-networking`. The test with a fake LocalAPI:
  `crates/podnet-netns/src/tailscale.rs:569-600`.
- `Fault::Config` (exit 78) and `Fault::Unavailable` (exit 69) are in `crates/podnet-core/src/exit.rs`.
- T-081 (done) did the warning and left its step 3 ("the state in a doctor of the door") undone
  (`TODO/fixes.md:1108`). This entry closes that step. A done entry is not reopened. T-114 (open, the
  headscale harness) and T-115 (open, a tailnet as a network) are context. T-123 (`pod-ts`) is another path.
- Not run: any real `tailscaled`. `CurrentTailnet` in the status is from the upstream source of the `main`
  branch, not pinned. Old daemons carry only the top-level `MagicDNSSuffix`, so read both.

## Approach

1. Replace `backend_state()` with `status()` that returns `{ backend_state, tailnet_name?,
   magic_dns_suffix? }`, with the bounds that exist (3 s, 4 MiB). A body that is too large or is not JSON
   gives "unreadable status", never `Ready`.
2. `guard(expected, status)`: not `Running` gives `Wait`; no expected name gives `Ready`; no name and no
   suffix yet gives `Wait`; an expected name equal (case-insensitive) to the name or to the suffix gives
   `Ready`; else `Mismatch`.
3. `--tailnet NAME` (and `PODNET_TAILNET`): at the start, poll `guard` for up to 20 s (a choice, not a
   measurement). `Ready` opens the door. `Mismatch` exits 78: `the daemon is in tailnet "lab", not "office";
   nothing was bound`. A wait that ends exits 69 and names the last `BackendState`.
4. After the start, run `guard` before each dial that follows a failed dial, and each 30 s. On `Mismatch`
   the door answers new CONNECT requests with the SOCKS5 reply "connection not allowed" and with HTTP 403,
   and logs one line. Open connections stay.
5. Add a doctor row for the door: the socket, `BackendState`, the name and the suffix of the tailnet, and the
   value of `TS_FORCE_NOISE_443` as the podnet process sees it (the environment of the daemon cannot be
   read). The row says `unknown` when the daemon does not answer.
6. Docs: under `docs/networks.md:82`, add that a host whose outbound traffic is limited to the port 443 starts
   `tailscaled` with `TS_FORCE_NOISE_443=true`. The help text says that the DNS suffix is the safer value
   of the flag (Inferred).
7. The check reads the status only. It never changes the login, the exit node or the prefs. The hop
   `pod -x tailscale:SOCKET` is not covered.

## Decision

Area and milestone: the triage proposed `TODO/fixes.md` (M5, a follow-on of T-081) or this file (M8, next
to T-114). The lead session chose M8.

## Prove

```sh
cargo test -p podnet-netns --lib -- tailscale_tailnet_mismatch_refuses_before_the_bind tailscale_tailnet_match_opens_the_door
cargo test -p podnet-netns --lib -- tailscale_needs_login_ends_with_69 tailscale_tailnet_change_refuses_new_dials tailscale_unreadable_status_is_not_ready
cargo test -p podnet-netns --lib -- tailscale_front_door_warns_when_logged_out
```

With no `--tailnet`, the behaviour is unchanged (the existing warning test passes). A fake LocalAPI in
`office` (by name, or by the suffix `office.ts.net`) opens the door. `NeedsLogin` for longer than the wait
exits 69. A fake that changes to `lab` after the start: the next dial gets the refusal and one log line, and
a connection opened before stays up.

## Done

2026-11-11, commit d65b676. `podnet net tailscale --tailnet NAME` (or `PODNET_TAILNET`) waits up to 20 s
for `tailscaled` to be `Running` in NAME (the tailnet name or the DNS suffix, case-insensitive), before it
binds. Another tailnet exits 78 with `the daemon is in tailnet "lab", not "office"; nothing was bound`. A
daemon that is not ready exits 69 and names the last `BackendState`. After the start, the door reads the
status each 30 s and after each failed dial. In another tailnet it answers new dials with SOCKS5 code 2 and
HTTP 403, logs one line, and keeps open connections. A status that is too large, not JSON or not 200 is an
error, never `Ready`. `podnet net doctor` has the row `tailscaled (LocalAPI)` (socket, `BackendState`, name,
suffix, `TS_FORCE_NOISE_443`; `unknown` when the daemon does not answer). The README names
`TS_FORCE_NOISE_443`. The code is in `crates/podnet-netns/src/tailscale/status.rs`.

Tests (`crates/podnet-netns/src/tailscale/guard_tests.rs`, fake LocalAPI on a unix socket):
`tailscale_tailnet_mismatch_refuses_before_the_bind`, `tailscale_tailnet_match_opens_the_door`,
`tailscale_needs_login_ends_with_69`, `tailscale_tailnet_change_refuses_new_dials`,
`tailscale_unreadable_status_is_not_ready`, `tailscale_guard_rules_and_describe`. With the guard disabled,
three of the first four fail.

Not proven: any real `tailscaled`; the `CurrentTailnet` field name (from upstream source, not pinned); the
exit codes 78 and 69 end to end through the binary (the tests prove the error type that the command maps);
the stall of port 80 (not reproduced). The hop `pod -x tailscale:SOCKET` has no guard.

# T-246: NetBird: the network spec `netbird:[PORT]` over the SOCKS5 listener of netstack mode

**Source:** T-118, `docs/research/podnet/overlays.md` (proposed entries E1 and E2).
**Category:** feature
**Milestone:** M8
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

NetBird joins a host with no TUN in netstack mode (`NB_USE_NETSTACK_MODE=true`). The daemon then gives a
SOCKS5 listener on `127.0.0.1:1080`, with TCP only, the peers by IP address only and no authentication. podnet
can use it as `socks5://127.0.0.1:1080`, but nothing names it, and a name target fails with an unclear
error.

## Premise

- Read: `docs/research/podnet/overlays.md` (the NetBird row, 2026-11-11). Not measured: no NetBird account was
  used (T-247).
- `src/networks.rs` parses the specs of the registry; `tailscale:` is a network of the same kind (a local
  daemon of an overlay).

## Approach

1. Add `netbird:[PORT]` (default 1080) to the registry: a SOCKS5 way to `127.0.0.1:PORT` that dials an
   address only. A name target fails with one line that names the limit of netstack mode.
2. Add a row of `podnet net doctor` for the listener: it answers the SOCKS5 greeting, or not.
3. Document netstack mode and its limits (no DNS, TCP only, no authentication) in the README.

## Prove

```sh
cargo test --workspace -- network_spec_netbird netbird_refuses_a_name
```

## Start condition

T-059 is done.

## Done

2026-11-11, commit aebf853. `netbird` and `netbird:[PORT]` (default 1080) are a row of the registry
(`src/networks.rs`, `src/networks/netbird.rs`): a dialer to the SOCKS5 listener at `127.0.0.1:PORT`, TCP only.
An address target dials the listener. A name target fails with one line (`NetBird netstack mode has no DNS and
takes the IP address of a peer only`) and sends nothing to the listener. `podnet net doctor` has the row
`NetBird (SOCKS5 listener)`: a SOCKS5 greeting to `NB_SOCKS5_LISTENER_PORT`, else 1080; no answer is
`unknown`. `--egress netbird:PORT` with `podnet pod` becomes the hop `-x 127.0.0.1:PORT`. The README has the
section "NetBird in netstack mode" (limits: TCP only, IP addresses only, no authentication). The manual lists
`NB_SOCKS5_LISTENER_PORT`.

- Tests (all in the lib): `network_spec_netbird_takes_a_port_and_has_a_row`,
  `network_spec_netbird_dials_an_address_through_the_listener` (fake SOCKS5 listener on the loopback),
  `netbird_refuses_a_name_with_one_line_and_no_dial`,
  `network_spec_netbird_doctor_greeting_answers_or_names_the_fault`,
  `egress_alias_pod_takes_netbird_as_a_socks5_hop_on_the_loopback`: 5 passed. Before the change the tests did
  not compile (no `netbird_greeting`).
- `sh scripts/agent/check.sh`: exit 0.
- Not proven: a real NetBird daemon (T-247). The fake listener follows RFC 1928, not the NetBird code. The
  `--egress netbird:PORT` form works with `podnet pod` only; a command of the process gets the usage error
  "a hop of podnet pod".

# T-247: NetBird: measure netstack mode on a proxy-only host

**Source:** T-118, `docs/research/podnet/overlays.md` (proposed entry E3).
**Category:** measurement
**Milestone:** M8
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

T-246 rests on documents only. No run shows that the NetBird client joins through `HTTPS_PROXY`, runs with
no root (`netbird up -F`), and carries a TCP flow through its SOCKS5 listener on a host of
`docs/target-environment.md`.

## Premise

- Read: `docs/research/podnet/overlays.md`. The measure needs a NetBird account or a setup key, and a peer.

## Approach

1. Run the client in netstack mode as a user with no root, with only an HTTP proxy for egress.
2. Dial a peer through `netbird:` (T-246) and record the result in `docs/reports/`.

## Prove

```sh
sh scripts/agent/check.sh
```

## Start condition

T-246 is done, and a NetBird setup key is a secret of the live job.

## Done

2026-11-27, commit `28948f1`. Measured NetBird `v0.84.0` in netstack mode (`NB_USE_NETSTACK_MODE=true`) against a
self-hosted `ghcr.io/netbirdio/netbird-server:latest` (`v0.84.0`, management, signal and WebSocket relay on an
isolated Docker bridge `172.29.0.10:18080`, STUN off), with both peers running as non-root with no TUN device
(`docs/reports/netbird-netstack-2026-11-27.md`, `docs/networks.md`).

- Bare `HTTP_PROXY` / `HTTPS_PROXY` failed in a route-less network namespace: `netbird up -F` dials gRPC via
  `nbnet.NewDialer().DialContext`, sending zero requests to the proxy and exiting with `network is unreachable`.
- Wrapping `netbird up -F` in `podnet pod -x http://PROXY` (against a `CONNECT`-only proxy allowing only
  `172.29.0.10:18080`) succeeded end to end: management gRPC, signal gRPC and the WebSocket relay
  (`rel://172.29.0.10:18080`) crossed `CONNECT`, `podnet net doctor` reported `ok`, `podnet forward --network netbird:11082`
  read Peer A's SSH banner 3/3 times (18.4 to 19.7 ms), `podnet --egress netbird:11082 pod` read it in 30.8 ms,
  and a peer name was refused at once with one line.
- Fixed `crates/podnet-netns/src/upstream.rs` (`Proxy::parse`) so `podnet pod -x netbird:[PORT]` and
  `podnet pod --egress netbird:[PORT]` expand to `127.0.0.1:PORT` (`netbird_spec_parses_to_loopback_socks5`,
  1 passed).

# T-337: WireGuard: take the preshared key of `pod-wg`

**Source:** T-117 (its Correction of 2026-11-14).
**Category:** feature
**Milestone:** M8
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`wg:FILE` refuses a wg-quick file with a `PresharedKey` with one line. A peer that has a preshared key cannot
be a network of podnet.

## Premise

- `pod-wg` v0.41.0 makes the handshake with a zero preshared key (`Initiation::finish`, the README of the crate:
  "Noise IKpsk2 with no pre-shared key"). `Keys` has no field for a preshared key.
- The reader of the file keeps the key (`crates/podnet-vnet/src/wg_quick.rs`, `preshared_key`).
- The mix of the key is protocol code of the crate. podnet does not write it.

## Approach

1. Ask podcrates (a COORD issue, the lead): `Keys` takes an optional preshared key, and the initiation and its
   `finish` mix it in (Noise IKpsk2, the WireGuard paper, section 5.4.3).
2. Take the release that has it (T-137). Give the key of the file to `Keys` in `src/networks/wg.rs`, and remove
   the refusal.
3. Test: the peer of `src/networks/wg_tests.rs` with a preshared key on both ends.

## Prove

```sh
cargo test --workspace -- wg_network_takes_a_preshared_key wg_network_refuses_a_preshared_key_that_differs wg_network_spec_a_bad_file_is_one_usage_line
```

## Correction

2026-11-14, podcrates v0.43.0 (PodUtils/podcrates#149) has `Keys::preshared` (the entry 561 of podcrates) and the
stand-in `standin::respond_preshared`. podnet takes it (T-137). The calls of the session (the owner is away):

- A response that fails the psk step (`pod_wg::Error::ResponseNotAuthentic`) ends the handshake at once, with no
  more tries. The peer took the initiation, so it has the key of the file: only the preshared key (or a forged
  response from a host on the path) gives that error, and a later try gets the same answer.
- Its class is `Refused`, and `podnet forward --network` exits 77 (`EX_NOPERM`, as a key that a link refuses,
  T-273), not 76 (the class `Protocol` of the crate): the two ends have another credential. The text is the text
  of the crate, then "the PresharedKey of the two ends is not the same, or one end has none".
  `podnet::networks::up_fault` maps the class of a failure of `Network::up` (64 for `Usage`, 77 for `Refused`).
- A bad value (not 32 bytes in base64) is a usage line, exit 64, as each other key of the file (the reader
  `crates/podnet-vnet/src/wg_quick.rs` refuses it).

## Done

2026-11-14, commit 71b2e32 (the take of v0.43.0: c8ccc40, T-137). The `PresharedKey` of a `wg:FILE` goes to
`Keys::preshared` (`src/networks/wg.rs`); the refusal of the file is gone. Each call is in the Correction of
2026-11-14.

- The Prove: 3 passed.
- New tests (2): `wg_network_takes_a_preshared_key` (the same key at both ends: the service behind the peer
  answers), `wg_network_refuses_a_preshared_key_that_differs` (another key, a key in the file only, a key at the
  peer only: each fails in less than 5 s with the class `Refused`, the text of
  `pod_wg::Error::ResponseNotAuthentic` and the word `PresharedKey`, and `exit::code_of` gives 77).
  `wg_network_spec_a_bad_file_is_one_usage_line` now takes a good key and refuses a short one (exit 64). The
  peer of the tests is `standin::respond_preshared` of `pod-wg`.
- Plant: `Keys::preshared` set to `None` in `read`. Both new tests failed; the plant is gone.
- `sh scripts/agent/check.sh`: fmt, clippy, size, doc, layers and the tests 0 (1956 passed, 0 failed); the record
  0 after the status `partial`. `cargo check --workspace --target i686-unknown-linux-musl`: exit 0.
- Not proven: a peer of another code base with a preshared key (the stand-in shares the crypto of `pod-wg`; the
  vector of the crate is from an independent program).

CI: ci 43567820518, deny 43567823619, secrets 43567826340 and live 43567829232 on b92c100 passed (GitHub #553).
