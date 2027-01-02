This file holds the entries of milestone M6: the services that podnet builds from its pieces. The
order is the owner's (2026-11-05): the shared parts first, then the file server, git hosting, the
router, and file transfer. `docs/research/podnet/capabilities.md` gives the design of each role.
`docs/research/podnet/podssh-copy.md` is a reading of the podssh code. podnet does not copy that code:
it comes through the shared crates of `PodUtils/podcrates` (`docs/decisions.md`, Shared crates).

# T-082: `connect --stdio` for an SSH `ProxyCommand` through `tunnel --forward`

**Source:** `docs/research/podnet/capabilities.md`, sections 1.1 and 6 (enabler 1).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`connect` has `-L` listeners only. An SSH `ProxyCommand` through `tunnel --forward` needs a
stream on stdin and stdout. Git over SSH through the tunnel needs it.

## Premise

- Read: `-L` is required in `ConnectArgs` (`src/main.rs`).
- `relay connect` has a mode on stdin and stdout already (`src/relay_reverse.rs`).
- `src/ws.rs` holds the WebSocket client of the forward.

## Approach

1. Add `connect URL --stdio`: one stream, stdin to the WebSocket and the WebSocket to stdout.
2. Exit at the end of either side. Take the Basic credentials as `-L` does.

## Prove

```sh
cargo test --test connect -- connect_stdio_carries_a_stream
```

The test runs a WebSocket forward on the loopback and pipes bytes through `connect --stdio`.

## Done

2026-11-09, commit f16a790. `podnet connect URL --stdio` carries one stream on stdin and stdout
(`src/cli/cmd/connect_stdio.rs`). The end of stdin closes the WebSocket; the close of the remote ends the
command. `cargo test --test connect -- connect_stdio_carries_a_stream`: 1 passed. Tests added:
`connect_stdio_carries_a_stream`, `connect_stdio_ends_when_the_remote_closes`,
`connect_stdio_exits_69_and_refuses_listeners`. `sh scripts/agent/check.sh`: exit 0. CI: at the merge.

# T-083: A relay node serves a handler in the process, with no socket file

**Source:** `docs/research/podnet/capabilities.md`, section 6 (enabler 2).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`relay node` serves one target: a TCP address or a unix socket. A file server, a git SSH server or
a transfer in the same process must open a socket file to be reached.

## Premise

- Read: `Target` has the variants `Tcp` and `Unix` (`src/relay_reverse.rs`).
- `tests/relay_reverse.rs` runs a node against a fake relay.

## Approach

1. Add a target that calls a handler with the stream of each session.
2. Use it for the file server (T-091), git (T-094) and the transfer (T-104).

## Prove

```sh
cargo test --test relay_reverse -- a_node_serves_an_in_process_handler
```

## Correction

2026-11-12, the take of `pod-relay` v0.30.0 (83e0c93). The crate has the handler target: `pod_relay::reverse::local::channel(depth)` gives a `ChannelHandler` and a receiver (PodUtils/podcrates#89, ask 11 of GitHub #413, podcrates T-150). The node code is generic over `Handler`, so the work in podnet is glue: `relay_reverse::run_node_with` runs a node over any handler, and `run_node` builds the handler of a target. The users of the handler (T-091, T-094, T-104) still use the unix socket. They can move to the channel when they change.

## Done

2026-11-12, commit 7e462ec (the glue and the tests) over the take 83e0c93. `relay_reverse::run_node_with(follow, pair, handler, shown)` and the re-exports `channel`, `ChannelHandler`, `Handler` and `SessionId`. `cargo test --test relay_reverse -- a_node_serves_an_in_process_handler a_closed_channel_refuses_the_session`: 2 passed. `a_node_serves_an_in_process_handler`: two operator sessions get their own pipe and their own id from the service of the process, and no socket file is made. `a_closed_channel_refuses_the_session`: the operator learns the refusal ("the service of the process is gone"). Before the change the test target does not compile (E0432: `channel` and `run_node_with` do not exist). `cargo test --test relay_reverse`: 8 passed. `sh scripts/agent/check.sh`: exit 0. Not proven: a service of podnet (T-091, T-094, T-104) that uses the channel.

# T-084: One HTTP authentication layer for the local listener, the tunnel and the relay

**Source:** `docs/research/podnet/capabilities.md`, sections 3.2 and 6 (enabler 3).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

HTTP Basic authentication lives only in the dispatch of the tunnel, and `serve --local` refuses
it. The PIN gate works only for `share`. A service on a local listener or a relay node has no
authentication.

## Premise

- Read: the Basic check is in `src/proxy.rs`, and its credentials in `PodUtils/podnet:src/proxy_auth.rs`
  (`Credentials`).
- Read: `serve --local` refuses `--auth-user` (`src/main.rs`).
- The PIN gate is `crates/podnet-serve/src/gate.rs`.

## Approach

1. Write one axum layer over `Credentials` and the gate, with the roles read and write.
2. Use it in the tunnel, on the local listener and on the relay node.
3. Let `serve --local` take `--auth-user` and `--auth-password-file`.

## Prove

```sh
cargo test --workspace -- auth_layer_ serve_local_takes_basic_auth
```

With no credentials the answer is 401. A PUT of a read user is 403. The same layer works on a
unix-socket listener.

## Start condition

T-062 is done.

## Correction

2026-11-11: T-089 gave the file server the users, the roles and the PIN on each listener (with
`--local`), and `serve --local` takes `--auth-user` and `--auth-password-file`
(`serve_local_checks_users_and_the_pin`, `tests/cli/serve.rs`): Approach 3 is done there. The tunnel keeps
its own Basic check of `src/proxy.rs` (the Cloudflare adapter moves to `pod-cloudflare`, T-052); a road
gets the layer on its router (T-062), so the tunnel road, the relay road and the vnet road take it with no
change of the edge code. The Prove filter is `auth_layer_` and `serve_local_checks_users_and_the_pin`.

## Done

2026-11-11, commit 700e2b6. `podnet_serve::files::guard(router, access)`: the access layer of the file server
for any router (401 with no right credential, 403 for a change by a read user, the PIN gate and its unlock
path, the anonymous read). `files::router` uses it; `podnet::road` and `podnet::roads` export it with
`Access`, `Users` and `Role`. Tests: `cargo test -p podnet-serve --lib auth_layer_` (2: on the local road
over a unix socket, 401, 401 with a bad password, 200 for a read, 403 for a PUT of a read user, 200 for a
PUT of a write user; an open access adds no layer), `cargo test -p podnet --test cli -- serve` (8).


# T-085: A ustar writer and reader, and a directory as one tar download of the file server

**Source:** `docs/research/podnet/capabilities.md`, sections 3.1, 3.4 and 6 (enabler 6).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

podnet has no tar writer or reader. The file server cannot give a directory as one download.

## Premise

- No crate of the lock gives tar today, and the design needs none (about 250 lines).
- `crates/podnet-serve/src/service.rs` holds the static router and its guard.

## Approach

1. Write a ustar writer and reader in `podnet-serve`: regular files and directories, long names
   with the ustar prefix, no link out of the root.
2. With `--tar`, the file server gives a directory as one tar stream.

## Prove

```sh
cargo test -p podnet-serve -- ustar_round_trip_keeps_odd_names a_directory_downloads_as_a_tar
```

The second test compares `tar -tf` of the download with the tree.

## Done

2026-11-09, commit 6fafd3f. `crates/podnet-serve/src/tar.rs`: a ustar writer and reader (files and directories,
the ustar prefix, base-256 sizes; the reader and `unpack` refuse links, absolute names and `..`).
`crates/podnet-serve/src/tar_http.rs`: `serve --tar` gives `GET /PATH/?tar` as one stream.
`cargo test -p podnet-serve -- ustar_round_trip_keeps_odd_names a_directory_downloads_as_a_tar`: 2 passed (the
second compares `tar --quoting-style=literal -tf` with the tree). Tests added: `ustar_round_trip_keeps_odd_names`,
`ustar_refuses_names_that_do_not_fit_or_leave_the_root`, `ustar_big_sizes_use_base_256`,
`unpack_writes_below_the_root_only`, `a_directory_downloads_as_a_tar`. `sh scripts/agent/check.sh`: exit 0.
No new dependency. CI: at the merge.

# T-086: Take the resumable layer, the end-to-end channel, the key identity and UDP in a stream from the shared crates

**Source:** `docs/research/podnet/podssh-copy.md`, sections 2.3, 3 (C4, C6, C7) and 5 (G1);
`docs/research/podnet/capabilities.md`, section 6 (enabler 5).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

The relay closes a session at 64 MiB in each direction, after 12 h, or after 180 s with no
traffic. podnet has no resume, so a clone, a push or a transfer over the relay that is larger
fails. The relay sees the bytes.

## Premise

- podssh has a resumable layer (`Azathothas/podssh:crates/podssh-relay/src/session/`, 7,468
  lines, 6,820 with no handover), an end-to-end channel on Noise XX (its core, about 1,700
  lines), a key identity (694 lines) and UDP in a stream (352 lines).
- A trial built the layer alone with three shims. 135 tests of 18 test files passed.
- The only new crate of the layer is `x25519-dalek 3`. `snow 0.10` brings the older RustCrypto
  line, with about 10 warnings of duplicate versions.

## Approach

1. Take `pod-session` (the layer) of PodUtils/podcrates.
2. Add the rows of the variables to `src/manual/facts.rs`.
3. Take `pod-e2e` (the channel) and `pod-identity` (the key identity). The podnet helpers for
   private files stay in podnet. UDP in a stream comes with the crate that owns it: read `pod-session`
   and `pod-relay` first.
4. The tests stay in the shared crates (each crate keeps the tests of its source). Add one
   test of podnet that runs a session over a fake relay.
5. Run `cargo deny check`.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Code of podssh and Crypto crates): copy podssh code
and change it as necessary; no wire compatibility with podssh is promised. `snow` 0.10 is
accepted. `cargo deny` stays green with no ignored advisory.

The owner, 2026-11-05 (`docs/decisions.md`, Shared crates): the shared crates of `PodUtils/podcrates` hold this code. podnet depends on the shared crate; it does not copy the code.

## Prove

```sh
cargo tree -p podnet --depth 1 | grep 'pod-session\|pod-e2e\|pod-identity'
cargo test --test relay_reverse
cargo deny check
gh workflow run release.yml --ref main   # the dry run builds the eight targets
```

## Start condition

T-049 is done.

The crate of this entry has a release in `PodUtils/podcrates`, with its hand-off `adoption/podnet/CRATE.patch` (T-137; `docs/maintenance.md`, Shared crates).

## Correction

2026-11-05, The work of the Approach is in PodUtils/podcrates. The title and the steps are changed. There is
no crate `podnet-relay`. The start condition names T-049 (the take of `pod-relay`).

2026-11-12, GitHub #466 (rows E0-1 and E0-2) and #472 (row E6-1), the `link` workstream. The link needs this take for the key identity (`pod-identity`), the resume (`pod-session`) and the end-to-end channel (`pod-e2e`). The link side of each take is its own entry, blocked on this one: T-261, T-263 and T-298. `pod-session` holds a resume layer for one byte stream. It holds no multiplexer of streams with credits: that is T-262. `pod-identity` shows the OpenSSH fingerprint, and the issue asks for base32 in five groups with a checksum. Asks for podcrates: A1 (the display form of the fingerprint), A2 (the resume window and the use of the token as settings; whether a shared multiplexer crate is wanted), A3 (the handshake hash and the transport keys of `pod-e2e` as an interface). `docs/decisions.md`, 2026-11-12, The link workstream.

2026-11-13: partial. Taken at v0.36.0: the key identity (`pod-identity`, T-261), the resumable layer (`pod-session`, T-263) and UDP in a stream (command 0x83 of `pod-proxy`, T-329). Left: the end-to-end channel `pod-e2e` (podcrates T-301, ask A3). T-298 waits for it.

2026-11-13: `pod-e2e` is a dependency of podnet since T-298 (ea9b6c0): the link record layer uses
`pod_e2e::record`. Next: check steps 2 and 4 of the Approach against the tree, then write the Done section.

## Done

2026-11-13, by the takes b33718d (`pod-identity`, T-261), 75b49ba (`pod-session`, T-263) and ea9b6c0 (`pod-e2e`, T-298).
`cargo tree -p podnet --depth 1` names `pod-identity`, `pod-session` and `pod-e2e` (tag v0.39.0). Step 2: the three
crates read no environment variable, so `src/manual/facts.rs` needs no row. Step 4: `tests/link_session.rs`,
`resume_inside_the_window_carries_one_mebibyte_with_an_equal_digest`, runs a session through a middle pipe that cuts
the carrier (the fake relay). Step 5: deny 43459879363 on bf01ac6 passed. ci 43459872995 on bf01ac6 passed. The release
dry run of the Prove comes with the next beta (T-331).

# T-087: `relay node` and `relay connect` resume a session past the limits of the relay

**Source:** `docs/research/podnet/podssh-copy.md`, sections 2.3, 3 (C5) and 5 (G2); PodUtils/podcrates#35 (cfb), ask A-N-12.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A session through the relay ends at its byte or time limit, and the stream breaks. Git over the
relay and the transfer need more than 64 MiB.

## Premise

- Both ends of the reverse road are podnet, so the layer of T-086 can run for each session above
  the framing of `src/relay_reverse.rs`.
- The forward road (`warp nc --via-relay`, the leg http2+relay, MASQUE through the relay) ends at
  the relay Worker. It cannot resume, and it reconnects as today.

## Approach

1. The node runs the far end of the layer for each session.
2. `relay connect` runs the client of the layer, with a link maker that opens
   `/v1/connect/NAME` again.
3. Move to a second link before 48 MiB or 11 h. Print each move with `-v`. Warn before the pair
   expires.
4. Run the layer alone first. Add the end-to-end channel with keys (`--key`, `--allow`) as an
   option, and ask the owner whether it is the default.
5. PodUtils/podcrates#35 (cfb), ask A-N-12, routed by PodUtils/podcrates#40: the resume must hold
   past 64 MiB and 12 h on a node that runs as a system service (T-220). Test one session of 12 h
   with a fake clock.

## Prove

```sh
cargo test --test relay_reverse -- relay_session_moves_past_the_cap
gh workflow run live.yml
```

A fake relay with a cap of 1 MiB carries 8 MiB in each direction with equal SHA-256. The live
step carries 200 MiB in each direction through the real relay.

## Start condition

T-086 is done.

## Correction

2026-11-05, The layer is `pod-session` and the channel is `pod-e2e` (T-086). The framing of the
reverse road moves with `pod-relay` (T-049): the node and the client code of `src/relay_reverse.rs` is in that crate
after the take.

2026-11-12, GitHub #466 (row E0-2). The link session (T-262, T-263) uses the same `pod-session` layer for its resume. The relay road of this entry does not change.

2026-11-12, the take of `pod-relay` v0.30.0 (83e0c93). The crate holds the node end of the layer (`reverse::Layered`, over `pod-session`), and `src/relay_reverse.rs` is glue over `reverse::run` and `operator::run` in the plain mode. The work of this entry is glue over the crate: a node over `Layered::new(handler, settings, budget)` with `run_node_with`, and a link maker for `relay connect`. The start condition stays: T-086 makes `pod-session`, `pod-e2e` and `pod-identity` dependencies of podnet itself. Read, not run: `reverse/legs.rs` and `reverse/layered.rs`. Not measured: whether the relay serves a second leg of one session. The fake relay of `tests/relay_reverse/fake.rs` serves none.

2026-11-13, the work (calls of the session; the owner can rule otherwise). (1) The layer is opt-in: `relay node --resume`
and `relay connect --resume` (`docs/decisions.md`, 2026-11-13). A node of the layer greets first, so an operator with no
layer gets bytes of the layer. A podnet operator with no `--resume` reads the `GREETING` in the first frame of the node
(`src/relay_reverse/flush_each.rs`, `LayerGuard`) and exits 78. An operator with `--resume` and a plain node keeps the
plain mode, as `pod-session` finds no `GREETING` (a target that waits for the client gets its first bytes after 30 s).
(2) The first leg keeps the wait of the plain mode after the end of its input (`eof_idle`); each later leg is a leg of
the layer, and the node ends it (`node_ends`, 35 s, as podssh). (3) The client asks for the end of one direction
(`end.v1`): the answer of the target comes after the end of the input, as in the plain mode (issue 109). (4) Moves print
at `-v` (debug); a loss and a resume print at the default level. (5) The operator warns before the end of the pair only
when it reads the local pair file; with `--token`, the end of the pair is not known. (6) `serve --ingress relay`,
`git serve --ingress relay` and `expose --via relay` keep the plain mode. (7) The fake relay (`tests/relay_reverse/fake.rs`)
serves each leg as a new relay session, and closes a session at a cap with 1009, as the relay does at 64 MiB. Measured:
with a cap of 1 MiB and moves at 256 KiB, one run opened 39 legs, and 25 of them met the cap before the move: the window
of the pair (768 KiB each way) is near the cap of the test, so a loss and a resume carry the session at the cap too. At
the relay, the margin is 16 MiB. (8) The 12 h test runs on the paused clock of tokio, over the far end of `Layered` in
memory: the crate reads the clock of tokio (`tokio::time::Instant`) for `move_age`, so no other hook is necessary.

Left: the end-to-end channel (`--key`, `--allow`, approach item 4), for later; the live step of 200 MiB through the real
relay (`gh workflow run live.yml`), for later: `.github/workflows/` does not change in this work.

2026-11-13, the lead: `.github/workflows/live.yml` has the step "200 MiB each way through the reverse relay with
--resume" (a relay node with `--resume` in front of a TCP echo, and `relay connect --resume`; `cmp` of 200 MiB). It waits
for a run (GitHub #531).

2026-11-13, the lead: the live run 43471960138 on 6f8e69e passed the step of 200 MiB each way (equal bytes, 30 s), but it
counted 0 moves: the job's `RUST_LOG` (`podnet=info`) takes priority over `-v` and hid the debug line of each move. The
step now sets `RUST_LOG=podnet=debug` for `relay connect` and fails with no move.

2026-11-14, the end-to-end channel (approach item 4; calls of the session, the owner is away):
(1) The channel is the one of the crates: the node is `pod_relay::reverse::E2e` (with a `pod_e2e::ends::Node`) under
`Layered`, and the operator is `pod_e2e::ends::operator` above the client of the layer (`carry_sealed`). This is
`pod-e2e`, as the link's `--seal` uses it, but its form for a relay node (podssh T-088): the node dials the target only
after it lets the key in, and the layer charges its replay memory only for a session that the channel let in. The
record layer of the link (`link_record`) has no admission before the target, so it is not used here.
(2) The flags are the flags of the link, not `--key`: `relay node --resume --seal --allow FILE` and `relay connect
--resume --seal (--peer FINGERPRINT | --allow FILE)`. The key is the key of the install (`podnet link`), which has
one place; a second key flag would give a second place. `--seal` needs `--resume` (exit 64).
(3) It is off by default. The question of the default goes to the owner (`TODO/PROGRESS.md`, Q1; `docs/decisions.md`,
2026-11-14), with the recommendation to keep it opt-in.
(4) The mapping of a `pod-e2e` failure to an exit code moves from `src/link_record.rs` to
`relay_reverse::e2e_fault` (the layer `relay` may not use `podnet`; the link uses it from there).
(5) The live step of 200 MiB stays without `--seal`: `.github/workflows/` does not change in this work.

2026-11-16, the owner (Q1, `docs/decisions.md`, The seal of the reverse road): `--seal` stays opt-in. Make it the
default only when `relay pair` gives the node fingerprint with the connect token.

## Done

2026-11-13, commit 030c7ae. `src/relay_reverse/resume.rs`: `run_node_resumable` (the node over
`Layered::new(handler, settings, NODE_BUDGET)` with `run_node_with`), `connect_resumable` (the client of the layer, a
leg maker that opens `/v1/connect/NAME` again for each new leg), `carry` and `Resume` (48 MiB, 11 h). The CLI flags
`relay node --resume` and `relay connect --resume` (also with `--listen`). Docs: `docs/relay.md` (Sessions past the
limits of the relay), `docs/serve.md`, the README map, the llms files.
`cargo test --test relay_reverse -- relay_session_moves_past_the_cap`: 1 passed (8 MiB each way through a fake relay
with a cap of 1 MiB, equal SHA-256). The plant `resumes: false` in `Resume::settings` (the layer carries the session on
its first leg alone): the test fails ("8 MiB back: early eof"). Tests added: `resume::relay_session_moves_past_the_cap`,
`resume::relay_session_lasts_12_h_on_a_fake_clock` (13 h on the paused clock, legs that end at 12 h: a move, no loss,
26 echoes), `resume::a_plain_operator_learns_that_the_node_resumes` (exit 78),
`resume::a_resume_operator_keeps_the_plain_mode_with_a_plain_node`; the unit tests
`the_guard_stops_only_a_greeting_of_the_layer` and `the_settings_move_under_the_limits_of_the_relay`: each passed.
`sh scripts/agent/check.sh`: each step 0 (`cargo test --workspace`: 1857 passed, 0 failed). CI: no run (a push of the
cloud session starts none).

CI: ci 43471936738, deny 43471944208, secrets 43471952954 and live 43471960138 on 6f8e69e passed (GitHub #531).

2026-11-14, commit b961540: the end-to-end channel (`--seal`). `src/relay_reverse/seal.rs` (`Seal`, `sealed`,
`layered_sealed`, `carry_sealed`, `e2e_fault`), `run_node_sealed` and `connect_sealed` in
`src/relay_reverse/resume.rs`, the flags `relay node --seal --allow` and `relay connect --seal --peer|--allow`,
`docs/relay.md` (Sealed sessions: `--seal`), the README map, `docs/decisions.md` (2026-11-14 and Q1), the llms files.
`cargo test --test relay_reverse -- seal::`: 6 passed:
`seal::a_sealed_session_moves_past_the_cap_and_the_relay_sees_no_plain_byte` (a fake relay with a cap of 1 MiB,
moves at 256 KiB; 8 MiB each way with equal SHA-256; 31 legs; the relay carried 20,701,973 bytes, and none of them
holds the marker that the payload holds at each 4 KiB), its control `seal::without_the_channel_the_relay_sees_the_payload`
(the tap holds the marker), `seal::an_operator_key_that_the_node_does_not_allow_exits_77` (and the target gets no
connection), `seal::a_node_key_that_the_operator_does_not_trust_exits_77` (and no connection),
`seal::a_sealed_operator_and_a_node_with_no_seal_fail` (exit 69, "the channel's handshake failed") and
`seal::a_plain_operator_and_a_sealed_node_get_nothing` (no echo in plain, no connection to the target). The usage
rows of `--seal` in `tests/cli/exit_codes.rs` (64 each) passed. Plant: with the admission of the node and the check of
the operator set to allow each key (`src/relay_reverse/seal.rs`), the two tests of 77 failed (no error within 60 s).
`cargo test --test link_record --test link_record_mesh --test link_seal`: 15 passed (the moved `e2e_fault`).
`CC_i686_unknown_linux_musl=clang cargo check -p podnet --target i686-unknown-linux-musl`: 0.
`sh scripts/agent/check.sh`: each step 0 (`cargo test --workspace`: 1943 passed, 0 failed, 119 targets).
The live step of 200 MiB (the Prove) passed on 3061c7c (live 43521809728) without `--seal`.
Not proven: a sealed session through the real relay; a podssh operator against a podnet node with `--seal` (the
channel is the one of podssh T-088, not run here). CI: no run (a push of the cloud session starts none).

CI: ci 43560703081 (with the step "Interop with the Python magic-wormhole": 7 passed, none skipped), deny 43560707016, secrets 43560710399 and live 43560713372 on c72c604 passed (GitHub #551).

# T-088: File server: a directory listing in HTML and JSON

**Source:** `docs/research/podnet/capabilities.md`, sections 3.1 to 3.5.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`serve` gives 404 for a directory with no `index.html`. A user cannot see the files of a
directory.

## Premise

- Read: the static router and its guard are in `crates/podnet-serve/src/service.rs`. The guard refuses a dot segment
  and a path out of the root.
- `crates/podnet-serve/src/gate.rs` has `escape_html`.

## Approach

1. Move the static router and its guard to a files module of `podnet-serve`.
2. Add a listing in HTML (each name escaped) and in JSON (with `Accept: application/json`).
3. Hide the dotfiles and each link out of the root.

## Prove

```sh
cargo test -p podnet-serve -- a_listing_escapes_names_and_hides_dotfiles a_listing_in_json
```

A name with `<script>` is escaped in the HTML listing.

## Start condition

T-062 is done.

## Correction

2026-11-10, The listing does not use the traits of T-062. It is a part of the router of the files
(`crates/podnet-serve/src/files/mod.rs`). The entry is done before T-062. `serve` takes the file server
as the new service `Service::Files` (`crates/podnet-serve/src/ingress.rs`); `static:` and `spa:` keep
`Service::Static`.

## Done

2026-11-10, commit c1d4daf. The static router and its guard are in `crates/podnet-serve/src/files/mod.rs`.
`serve --list`: a directory with no `index.html` answers a listing (`crates/podnet-serve/src/files/listing.rs`).
HTML escapes each name and percent-encodes each link; `Accept: application/json` gives
`{"path", "entries": [{"name", "type", "size", "modified"}]}`. The listing hides the dotfiles, each link out
of the root and each special file. A directory path with no `/` at its end gives 308 to the path with the `/`.
`cargo test -p podnet-serve -- a_listing_escapes_names_and_hides_dotfiles a_listing_in_json`: 2 passed. Tests
added: `a_listing_escapes_names_and_hides_dotfiles`, `a_listing_in_json`. The three tests of the static
router moved with their names. `sh scripts/agent/check.sh`: exit 0. CI: at the merge.

# T-089: File server: users with read and write roles, and a PIN, on each listener

**Source:** `docs/research/podnet/capabilities.md`, sections 3.1 to 3.3.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`serve` has one Basic user, through the tunnel only. It has no roles and no PIN.

## Premise

- The layer of T-084 gives Basic users and the PIN gate on each listener.

## Approach

1. Add `--users FILE`: lines `USER:ROLE:HASH`, or `USER:ROLE` with a password file. The roles are
   read and write.
2. Add `--pin` (the gate of `share`) and `--anon-read`.

## Prove

```sh
cargo test -p podnet-serve -- serve_users_have_roles serve_pin_unlocks
```

## Start condition

T-084 is done.

## Correction

2026-11-10, T-084 is open: the shared layer does not exist. The access of the file server is a layer of its
own router (`crates/podnet-serve/src/files/access.rs`), so it works on each listener. T-084 can make it the
shared layer. A users line with a password file is `USER:ROLE:@PASSWORD-FILE`. `--auth-user` of `serve` is a
write user of the file server: the tunnel does not check it for `serve`.

## Done

2026-11-10, commit 73e250e. `crates/podnet-serve/src/files/access.rs`: Basic users with the roles read and
write (a PBKDF2-HMAC-SHA256 hash, or a password file of mode 0600; the users file has mode 0600), the PIN
gate of `share`, and an anonymous read. 401 with a Basic challenge for no user or a wrong password; 403 for
a change by a read user. CLI: `serve --users FILE`, `--pin` (the PIN is printed, and is in the `--json`
line), `--anon-read`, `--hash-password`; `--auth-user` works with `--local`. The command moved to
`src/cli/cmd/serve.rs`. `cargo test -p podnet-serve -- serve_users_have_roles serve_pin_unlocks`: 2 passed.
`cargo test --test cli -- serve_local_checks_users_and_the_pin`: 1 passed. Tests added:
`serve_users_have_roles`, `serve_pin_unlocks`, `serve_local_checks_users_and_the_pin`.
`sh scripts/agent/check.sh`: exit 0. CI: at the merge.

# T-090: File server: uploads into the served tree with PUT and a multipart form

**Source:** `docs/research/podnet/capabilities.md`, sections 3.1 to 3.5.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A user cannot upload into the served tree. `share --mode upload` writes to its own directory with
random names.

## Premise

- Read: `upload_receive` streams a multipart body with limits and files of mode 0600
  (`crates/podnet-serve/src/share/mod.rs`).
- The tunnel takes at most 100 MB in one request body.

## Approach

1. Accept PUT (`curl -T`) and a multipart form into the tree, for the write role.
2. Write to a temporary file, then rename it. Reuse the streaming core of `upload_receive`.
3. Answer 413 before the body when it is over `--max-upload`, and leave no partial file.
4. Refuse `..` and each dot segment.

## Prove

```sh
cargo test -p podnet-serve -- put_into_the_tree_is_atomic_and_bounded
```

A PUT gives 201. A PUT over the limit gives 413 and leaves no file. A PUT with `..` is refused.

## Start condition

T-089 is done.

## Done

2026-11-10, commit 03bae2f. `crates/podnet-serve/src/files/upload.rs`: `serve --upload` takes a PUT of one
file (201 new, 204 replaced, 409 with no directory) and a multipart form POST to a directory (a name in use
gets a number; no file is replaced), for the write role. Each file goes to a hidden part file of mode 0600,
then a rename gives it its name. `--max-upload BYTES` (default 100000000): a larger `Content-Length` gets
413 before the body; a larger body gets 413 at the limit; no file and no part file stay. A dot segment
(also `..` and `%2e%2e`), a link out of the root and a read user are refused. The listing shows the form to
a write user. The streaming core reuses `next_chunk` and `create_unique` of `share`.
`cargo test -p podnet-serve -- put_into_the_tree_is_atomic_and_bounded`: 1 passed. Tests added:
`put_into_the_tree_is_atomic_and_bounded`, `a_form_uploads_into_a_directory`. `sh scripts/agent/check.sh`:
exit 0. CI: at the merge.

# T-091: `podnet serve DIR --via`, a local `share`, a directory in `share`, and the live step of the file server

**Source:** `docs/research/podnet/capabilities.md`, sections 3.2, 3.3 and 3.5.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`serve` reaches users through a tunnel or a local listener only. `share` has no local listener.
`share --mode download` takes one regular file only.

## Premise

- The relay exposure works today only by a composition of three commands
  (`docs/research/podnet/capabilities.md`, section 3.2).
- T-083 gives a node a handler in the process. T-085 gives a tar stream.

## Approach

1. Give `serve` the form `podnet serve DIR [--local ADDR]... [--via tunnel, relay or none]`, with
   `--list`, `--upload`, `--tar` and the flags of authentication.
2. `--via relay` serves through a relay node with the handler of T-083.
3. Add `share --local ADDR`, and a directory in `share --mode download` as a tar stream.
4. Extend the live step "Quick tunnel with --auth-user": the listing, a range, a PUT of 1 MiB and
   a 401; then the same through the relay.

## Prove

```sh
cargo test --test cli -- serve_dir_with_list_upload_and_users share_local_serves_a_directory
gh workflow run live.yml
```

## Start condition

T-083, T-085, T-088, T-089 and T-090 are done.

## Correction

2026-11-10, T-083 is blocked (the code of the relay node is frozen). `--via relay` does not need it: the
file server listens on a private unix socket of the run directory, and `run_node` of the frozen relay code
connects each session to it, with no change of that code (`src/cli/cmd/serve_relay.rs`). When podnet takes
`pod-relay`, a handler target can replace the socket.

Done in commit 3d9e225 (steps 1 to 3, and the text of step 4):

- `podnet serve DIR` (or `--dir DIR`), `--local ADDR` more than one time, `--via tunnel|relay|none`
  (`src/cli/cmd/serve.rs`), `--pair NAME` for the relay, with `--list`, `--upload`, `--tar` and the flags
  of T-089. `--via tunnel` or `relay` with `--local` serves the local listeners too.
- `share --local ADDR` for upload and download (`src/cli/cmd/share.rs`); `share --file DIR` gives the
  directory as one tar stream (`crates/podnet-serve/src/share/download.rs`).
- `.github/workflows/live.yml`: the steps "File server through a quick tunnel" (the listing, a range, a PUT
  of 1 MiB, a 401) and "File server through the reverse relay".
- Tests: `cargo test --test cli -- serve_dir_with_list_upload_and_users share_local_serves_a_directory`:
  2 passed; `cargo test --test relay_reverse -- serve_via_relay_answers_through_the_relay` (a fake relay):
  1 passed; `cargo test -p podnet-serve -- a_directory_downloads_as_one_tar`: 1 passed.
  `sh scripts/agent/check.sh`, `unshare -n -- cargo test --offline --workspace --no-fail-fast` and
  `sh scripts/restricted-host.sh --no-fail-fast`: exit 0.

Left: the run of `gh workflow run live.yml` on a live host. Set the entry to done after a green run of
the two new steps.

2026-11-10, the live run 42843879079 at 31d040f: the step "File server through the reverse relay" failed at once, as `scripts/live-throughput.sh` holds `127.0.0.1:18091`. The step now uses 18191 and stops its `filesrelay` instance. The entry stays partial until a live run passes.

## Done

2026-11-10: the live steps "File server through a quick tunnel" and "File server through the reverse relay" passed in the live run 42851836974 at 8383095 (ci 42851837015).


# T-092: Git: a CGI runner for `git http-backend`, and the smart HTTP router

**Source:** `docs/research/podnet/capabilities.md`, sections 5.2, 5.3 (design A) and 5.8; the
owner's ruling of 2026-11-05 (`docs/decisions.md`, Git hosting).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

podnet has no git server. A host behind a proxy cannot serve a repository to others.

## Premise

- `git http-backend` serves the smart HTTP protocol as a CGI program.
- `tokio` has the feature `process` (`Cargo.toml`).
- `git http-backend` inflates a body with `Content-Encoding: gzip`. A chunked body works with git
  2.19 or later; a test must confirm the minimum version.
- `src/proxy.rs` streams the body of an axum router behind the tunnel.

## Approach

1. Write a generic CGI runner: the environment (`GIT_PROJECT_ROOT`, `PATH_INFO`,
   `REQUEST_METHOD`, `QUERY_STRING`, `CONTENT_TYPE`, `CONTENT_LENGTH` unset for a chunked body,
   `GIT_HTTP_EXPORT_ALL`, `HTTP_GIT_PROTOCOL`, `REMOTE_ADDR`, and `REMOTE_USER` only after a good
   authentication). Parse the CGI head (`Status:`). Stream the body in both directions.
2. Write an axum router: anonymous clone and fetch; 401 for `service=git-receive-pack` with no
   credentials, so that git asks for them; protocol v2.
3. Refuse `..`, each dot segment and `/.git/config`.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Git hosting): `podnet git serve` uses the installed
`git` now (`git http-backend`). A native server comes later (T-122).

## Prove

```sh
cargo test --workspace -- git_http_clone_fetch_and_push
```

The test is skipped, with one line, when `git` is not on `PATH`. It clones, fetches with protocol
v2, and pushes with credentials. An anonymous push and a wrong password give 401. `/../` is
refused. A push of 8 MiB with `http.postBuffer=1024` (a chunked body) and an upload-pack request
over 1 KiB (a gzip body) pass.

## Start condition

T-084 is done.

## Correction

2026-11-10, the lead's call: T-084 is open (it waits on M4), and T-092 does not wait for it. The git
router uses the access layer of the file server (`crates/podnet-serve/src/files/access.rs`, T-089: the
read and write roles, the users file, `--anon-read`). The use is one call (`Access::grant`), so T-084 can
replace it.

2026-11-10, Premise: the tests ran with git 2.43.0 only. The minimum version of git for a chunked body is
not measured here.

## Done

2026-11-10, commit 60a1d80. `crates/podnet-serve/src/git/cgi.rs` is a CGI/1.1 runner: a clean environment,
the meta-variables of the request (`CONTENT_LENGTH` only with a `Content-Length`; no `Authorization` and no
`Cookie`), `REMOTE_USER` only after a good authentication, the parse of the CGI head (`Status:`), and the
body in both directions as a stream. `crates/podnet-serve/src/git/http.rs` answers only the smart protocol
(`info/refs?service=`, `git-upload-pack`, `git-receive-pack`); each other path, `..`, a dot segment and
`/.git/config` get 404. A fetch needs the read role, a push the write role; a push with no credentials or a
wrong password gets 401 with a Basic challenge. `create_repo` (for `--create-on-push` of T-094) makes a bare
repository on a push of a write user, over HTTP and SSH.

- `cargo test --workspace -- git_http_clone_fetch_and_push`: 1 passed (the git client: a clone, a fetch with
  protocol v2 and a gzip body of 100 haves, an anonymous push and a wrong password refused, a push of
  8 MiB with `http.postBuffer=1024` as a chunked body).
- Tests added (in `crates/podnet-serve/src/git/http_tests.rs`): `git_http_clone_fetch_and_push`,
  `git_http_refuses_paths_and_bad_credentials`, `git_http_create_on_push`,
  `parse_takes_the_smart_protocol_only`, `cgi_head_and_variables`.
- `sh scripts/agent/check.sh`: exit 0. CI: at the merge.

# T-093: Git: an SSH server for upload-pack and receive-pack

**Source:** `docs/research/podnet/capabilities.md`, sections 1.5, 5.4 and 5.8;
`docs/research/podnet/podssh-copy.md`, sections 2.7 and 3 (C22); the owner's ruling of 2026-11-05
(`docs/decisions.md`, Git hosting).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

podnet has no SSH server. The server module of russh is compiled in, and nothing calls it.

## Premise

- `russh 0.64` is a dependency with the feature `ring` and no `rsa` (`Cargo.toml`).
- `ssh-key` parses an `authorized_keys` file (`AuthorizedKeys`).
- podssh has a russh 0.65 server for its tests
  (`Azathothas/podssh:crates/podssh-cli/tests/ssh_harness/`), and no server in its product.
- The `rsa` feature brings an advisory (RUSTSEC-2023-0071), and `deny.toml` ignores none.

## Approach

1. Make an ed25519 host key once. Keep it in the state directory with mode 0600.
2. Check `auth_publickey` against the `authorized_keys` file. With `--anon-read`, `auth_none`
   gives read access only.
3. Keep `GIT_PROTOCOL` from `env_request`. Accept in `exec_request` only `git-upload-pack 'PATH'`,
   `git-receive-pack 'PATH'` and `git-upload-archive 'PATH'`. Run git, pump stdin, stdout and
   stderr, and send the exit status.
4. Refuse a shell, a pty, `direct-tcpip` and `tcpip-forward`.
5. Take ed25519 and ECDSA keys only.
6. Use the SSH test server of `pod-testkit` (PodUtils/podcrates) for the tests. Do not copy the
   test server of podssh.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Git hosting and Crypto crates): upload-pack and
receive-pack under a russh SSH server; `cargo deny` stays green with no ignored advisory, so no
RSA keys.

## Prove

```sh
cargo test --workspace -- git_ssh_upload_pack_matches_git git_ssh_refuses_an_unknown_key
```

The russh client of the tree runs `exec git-upload-pack` over a unix socket. Its ref
advertisement equals the output of `git upload-pack --advertise-refs`. An unknown command is
refused.

## Correction

2026-11-05, step 6: no copy of podssh code. When `pod-testkit` has no SSH server, open an issue in
PodUtils/podcrates.

2026-11-10, read in the tree:

- `russh` is 0.65.1 (`Cargo.lock`), not 0.64. `crates/podnet-serve/Cargo.toml` has it with the
  feature `ring`.
- Step 6: `pod-testkit` v0.11.0 has no SSH server (its files are `lib.rs`, `host.rs`,
  `screen.rs`). The tests need none: the server of this entry is the server under test, and the
  russh client of the tree is the client. No issue to PodUtils/podcrates is necessary.
- Step 2: an OpenSSH client sends the method `none` first. When `none` gives access for each
  user, a client with a key gets read access and cannot push. With `anon_read`, `none` gives read
  access only to the user `anonymous`, and a key that is not in `authorized_keys` gets read
  access.
- Prove: `git upload-pack --advertise-refs` is the stateless form and adds the capability
  `no-done`. The test compares the bytes with `git upload-pack DIR` on a pipe, and the refs with
  `--advertise-refs`.

## Done

2026-11-09, commit 93751c9. `crates/podnet-serve/src/git/ssh.rs` is the russh server;
`crates/podnet-serve/src/git/mod.rs` reads the exec command and maps the path under the root. The
command `podnet git serve` stays for T-094.

- `cargo test --workspace -- git_ssh_upload_pack_matches_git git_ssh_refuses_an_unknown_key`: 2
  passed.
- New tests (7, in `crates/podnet-serve/src/git/tests.rs`): `git_ssh_upload_pack_matches_git`
  (the bytes, the refs, protocol v2, receive-pack with a key),
  `git_ssh_refuses_an_unknown_key` (also `anon_read` and the user `anonymous`),
  `git_ssh_refuses_a_shell_and_other_commands`, `parse_exec_takes_the_git_commands_only`,
  `repo_dir_stays_in_the_root`, `host_key_is_made_once_with_mode_0600`,
  `authorized_keys_takes_ed25519_and_ecdsa_only`. They use a unix socket: they pass under
  `unshare -n`.
- `sh scripts/agent/check.sh`: exit 0. CI: at the merge.

# T-094: `podnet git serve`: the repository root, `git init`, `git urls`, the tunnel, the relay and the live step

**Source:** `docs/research/podnet/capabilities.md`, sections 5.5 to 5.8.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The parts of T-092 and T-093 have no command.

## Premise

- The quick tunnel takes at most 100 MB in one request body, so a larger push over HTTP fails.
  A clone is not limited.
- Until T-087, a clone or a push over the relay ends at 64 MiB.

## Approach

1. Add `podnet git serve --root DIR` with `--local ADDR`, `--ssh LISTEN`, `--via`,
   `--anon-read`, `--push-user` with `--push-password-file` or `--users FILE`,
   `--authorized-keys FILE`, `--create-on-push` and `--detach`.
2. Add `podnet git init NAME` and `podnet git urls` (the clone URLs and the fingerprint of the
   host key).
3. Map each request to a repository under the root. Refuse `..`.
4. Make `doctor` report a missing `git`. Write the limits in the manual.
5. Add a live step: through a quick tunnel, a clone and a push over HTTPS with credentials, and
   an anonymous push refused; through a relay node and `ssh -o ProxyCommand` with
   `relay connect NAME`, a clone and a push.

## Prove

```sh
cargo test --test cli -- git_serve_init_and_urls
gh workflow run live.yml
```

## Start condition

T-082, T-092 and T-093 are done.

## Correction

2026-11-10, the lead's call: T-082, T-092 and T-093 are done, so the start condition holds. `--via tunnel`
and `--via relay` reuse the glue of `podnet serve DIR --via` (T-091): the ingress service `git:` behind the
quick tunnel (the router of T-092), and a private unix socket of the run directory that `run_node` of the
frozen relay code connects to, with no change of a frozen file. `--via relay` carries the SSH server (the
live step of the Approach uses ssh through the relay); smart HTTP stays on `--local` and the tunnel.

2026-11-10, read in the tree: `git urls` cannot ask a server for its URLs. `git serve` writes a record of its
URLs (mode 0600) to `git/serve-HASH.json` in the state directory, and removes it at its end. `git urls`
reads it, lists the repositories under the root, and prints the fingerprint of the host key. `--auth-user`
of the tunnel options is refused: `--push-user` gives the push user.

Done in commit 84b5c5e (steps 1 to 4, and the text of step 5):

- `podnet git serve --root DIR` with `--local ADDR` (more than one), `--ssh LISTEN`, `--via
  tunnel|relay|none`, `--pair`, `--anon-read`, `--push-user` with `--push-password-file`, `--users`,
  `--authorized-keys`, `--create-on-push`, `--host-key` and `--detach` (`src/cli/cmd/git_serve.rs`);
  `podnet git init` and `podnet git urls` (`src/cli/cmd/git.rs`).
- `podnet doctor` reports the version of git, or that git is missing (`src/doctor/git_check.rs`). The
  limits are in the help of `git serve` (the manual) and in `README.md`, Git hosting.
- `.github/workflows/live.yml`: the steps "Git over HTTPS through a quick tunnel" and "Git over SSH through
  the reverse relay".
- Tests: `cargo test --test cli -- git_serve_init_and_urls`: 1 passed; `cargo test --test relay_reverse --
  git_serve_via_relay_gives_the_ssh_server` (a fake relay): 1 passed; `cargo test --lib --
  doctor_reports_a_missing_git`: 1 passed. `sh scripts/agent/check.sh`,
  `unshare -n -- cargo test --offline --workspace --no-fail-fast` and
  `sh scripts/restricted-host.sh --no-fail-fast`: exit 0.

Left: the run of `gh workflow run live.yml` on a live host. Set the entry to done after a green run of the
two new steps.

2026-11-10, the live run 42849917945 at 9e8d177: the step "Git over HTTPS through a quick tunnel" pushed `main` with the password, but the clone had no commit: `git init` of the runner makes the HEAD of the bare repository `master`. The server is correct. Both git steps now clone with `-b main`. The entry stays partial until a live run passes.

## Done

2026-11-10: the live steps "Git over HTTPS through a quick tunnel" and "Git over SSH through the reverse relay" passed in the live run 42851836974 at 8383095 (ci 42851837015).


# T-095: Router: several WARP identities in one process, each with its own counters

**Source:** `docs/research/podnet/capabilities.md`, section 2;
`docs/research/podnet/mwan-field.md`, sections 1.6 (mode A) and 2.2 (R1, R6).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`warp proxy --listen-identity LISTEN=PATH` gives one listener for each device, but the counters
are global, and no other command can use a second device.

## Premise

- Read: `LINK_STATS` in `src/warp/ip.rs` and `STATS` in `src/warp/proxy.rs` are global.
- Each identity keeps its device in its own file, so a device is not registered again.

## Approach

1. Keep N identities in one process, each in its own directory of the state directory.
2. Make one WARP network for each identity, with its own counters.
3. Accept `--net NAME=warp:PATH` through the registry of T-059.

## Prove

```sh
cargo test --workspace -- two_warp_identities_keep_their_counters
```

The edge stand-in of T-012 serves two identities.

## Start condition

T-057 is done.

## Correction

2026-11-13: the take of `pod-warp` moved the session and its counters into the crate, and the router meters each member
(`Balance`, `crates/podnet-core/src/network/meter.rs`, T-097). The spec of item 3 is `warp:identity=FILE` (3855573), not
`warp:PATH`. A network `warp` in a router with `state_dir` keeps its device in `state_dir/NETWORK/warp.json`.

## Done

2026-11-13, commit a10d70c. Items 1 to 3 are in 3855573 (the network `warp` and its device for each network); this
commit adds the proof. `src/router/control/tests.rs`, `two_warp_identities_keep_their_counters`: a router with two
members `warp` in one group, on the edge stand-in of `tests/warp_edge`: two devices, two identity files that differ, and
the bytes of each member count only its own flows (an echo of 1000 bytes through `a`, of 5000 bytes through `b`).
`cargo test -p podnet --lib two_warp_identities_keep_their_counters`: 1 passed.

CI: ci 43471936738, deny 43471944208, secrets 43471952954 and live 43471960138 on 6f8e69e passed (GitHub #531).

# T-096: Router: groups of networks with weights and a kill switch

**Source:** `docs/research/podnet/capabilities.md`, sections 2.1 and 2.5;
`docs/research/podnet/mwan-field.md`, sections 1.4 (D1) and 1.6; the owner's ruling of 2026-11-05
(`docs/decisions.md`, Router); GitHub #373 and #376.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

podnet has no groups, no weights and no kill switch. The kill switch of the mwan experiment leaks
to the host route.

## Premise

- `docs/research/podnet/mwan-field.md`, section 1.6: a userspace router starts each flow again on
  one uplink, so it needs no kernel route, no masquerade and no `rp_filter`.
- Balancing is per flow. One flow uses one uplink.

## Approach

1. Add a `Balance` combinator: a weighted pick for each flow; the same member for each pair of
   client and destination of UDP; a member that is down leaves the pick.
2. When no member is healthy, refuse the flow. Never fall back to direct.
3. Accept `--group NAME=a*2,b*1`.
3. A member in `Cooldown` or `Probation` (T-097) still counts as healthy. The pick refuses when no
   member is `Up` or timed (GitHub #373, #376).
4. The pick returns `Selection::{One, Replicate, None}`. `None` refuses and counts the refusal, and never
   dials direct. `Replicate` (a backup, the first answer wins) is optional.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Router): the userspace router first, per flow, with no
`CAP_NET_ADMIN`: groups, weights, TCP health checks, failover and a kill switch.

## Prove

```sh
cargo test --workspace -- router_group_splits_by_weight_and_fails_closed
```

The unit tests pick with a seed. The loopback test runs two fake SOCKS5 upstreams.

## Start condition

T-058 is done.

## Correction

2026-11-11: `Selection` has `One` and `None`; `Replicate` (optional in the Approach) waits for a measured
need. The flag `--group NAME=a*2,b*1` belongs to `podnet route` (T-099, T-100): `parse_group` reads it now,
and the command takes it with its doors. The same member for each pair of a UDP client and a destination
is the affinity of the UDP door (T-099); `Balance::datagrams` keeps one member for each socket.

## Done

2026-11-11, commit 07c21b4. `crates/podnet-core/src/network/balance.rs`: `Balance` (a `Dial`: a weighted pick
of splitmix64, seeded from `getrandom` or by `with_seed`; `set_health`; `refused`), `Member`, `Health`
(`Up`, `Cooldown`, `Probation` take flows; `Down` does not), `Selection` and `parse_group`. With no healthy
member a flow and a datagram socket get one line with the class `policy`, and no way is dialed. Tests:
`cargo test -p podnet-core --lib router_group` (3: the split 2:1 of 3000 picks within 5 %, the down member,
the kill switch with no dial; the parse; the refusals of a peer way and a weight 0) and
`cargo test -p podnet-vnet --lib router_group` (two fake SOCKS5 upstreams on unix sockets: 20 flows on both,
and no flow to either after the kill switch).


# T-097: Router: a TCP health check for each member, and `podnet route status`

**Source:** `docs/research/podnet/capabilities.md`, sections 2.1 and 2.5;
`docs/research/podnet/mwan-field.md`, sections 1.4 (D5, D6, D10), 1.6 and 2.2 (R2, R5); GitHub #373 and #374.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A group needs the state of each member. An ICMP check lies for a WARP session that carries no
TCP (T-068).

## Premise

- The probe of T-068 renews a WARP session that carries no TCP.
- `crates/podnet-core/src/metrics.rs` and `crates/podnet-core/src/decisions.rs` give counters and decision lines.
- The mwan experiment leaks a socket for each probe, keeps no round-trip time, and puts a link
  back after one good probe.

## Approach

1. Probe each member: a TCP connect to `HOST:PORT` through it, each N s. Close the socket. Keep
   the round-trip time.
2. Mark a member down after K misses, and up after R successes.
3. A failed probe of a WARP member calls the renew of T-068.
4. Add `podnet route status [--json]`: the state, the round-trip time, the flows and the bytes of
   each member. Add rows to the metrics.
5. Set K, R and the thresholds so that K > R > 1 and R > K/2 (GitHub #373). A probe that flaps must not
   re-admit a member at once.
6. Give a member the states `Up`, `Probation`, `Cooldown` and `Down`. Cooldown and probation give a
   reduced weight (`degraded_weight`). `Down` follows only a clean failure (refused, unreachable, reset)
   that a control corroborates. The renewal of a WARP member fires on `Down`.
7. Add a control probe: one extra probe for each interval, through a second member or to a second target.
   A correlated failure of all members stops the down step and the renewals. The control gates both sites
   of `tcp_dead` (src/warp/live.rs:279 at `9c1fc4b` and :387 at `9c1fc4b`).
8. The probe is a method of the member (`Uplink::probe`). It never re-enters the group pick (GitHub #374).
   The probe goes through its own member, and the resolver of that member resolves its name.
9. `ProbeResult` is `Ok`, `ConnectFailed`, `WrongEgress` or `AuthExpired`. The egress check is on for WARP
   members (the trace request of `src/warp/exit.rs`) and off by default for other members. An echo
   endpoint of a member that is not WARP is operator input. Add no hardcoded host.
10. `AuthExpired` renews the member, make-before-break, with the stored registration (`register_or_load`).
    It makes no new device for each failure.
11. The thresholds, the cooldown and the probation go in the config file of T-100. Tests inject the time.

## Prove

```sh
cargo test --workspace -- router_health_moves_flows_off_a_dead_member router_status_json_keys
cargo test --workspace -- router_health_member_with_flapping_probe_stays_in_cooldown router_probe_dials_through_its_own_member
```

## Start condition

T-096 and T-068 are done.

## Correction

2026-11-11, the call of 2026-11-10 (`docs/decisions.md`, Start conditions): the generic part needs only
`podnet-core`, so it starts before the rest of T-068 waits for `pod-warp`. Done so far (4669f9c):
`crates/podnet-core/src/network/health.rs` has the probe through the way of its own member (item 8; it
never enters the pick), `Thresholds` with the check K > R > 1 and R > K/2 (item 5), `ProbeResult` (item
9, the types), and `Tracker` with `Up`, `Cooldown`, `Probation` and `Down` (item 6: a flapping probe stays
in `Cooldown`, `Down` follows K clean misses with a passed control, item 7 for the group). `Balance`
takes each probe (`observe`), counts the flows of each member and gives `status()` (the document of item
4). The tests give the time (item 11). Tests: `cargo test -p podnet-core --lib router_` (12).

Left, each with the crate or entry that it waits for:

- Items 3, 7 (the gate of `tcp_dead` in `src/warp/live.rs`), 9 (the egress check of a WARP member) and 10
  (the renew, make-before-break): the WARP adapter, frozen for `pod-warp` (T-050).
- Item 4: the command `podnet route status` and the metrics rows need the router process (T-099, T-100);
  the bytes of each member need the meter of the doors.
- Item 11: the thresholds in the config file (T-100).

2026-11-11, the comment on GitHub #375 from the donor review (airhand.md block 4; MIT;
https://github.com/PodUtils/podnet/issues/375#issuecomment-6789133721): `Tracker` keeps a short window of passing probe times (for example the last 8 to
40, a setting) and gives `rtt_floor()`, their least, beside `rtt()`. `observe` keeps the pass or fail result
and does not read the window, so the window changes no health transition. `podnet route status` prints the
floor and the last sample. The input is for `minrtt` (T-178). Test: `observe` gives equal results with the
window on and off for one sequence of passes and fails.

2026-11-11, 10831a3: item 11 and most of item 4 are done. The key `health` of the router file (T-100) takes
`down_after` (K), `up_after` (R), `cooldown` and `timeout` beside `interval`; `Health::thresholds` checks
K > R > 1 and R > K/2, and the probe of the router uses them. The key `control: unix:/PATH` makes the
router serve `GET /route/status` (the document of `Router::status`) on a socket of mode 0600. `podnet route
--status unix:/PATH [--json]` prints each door, each group and each member (health, round-trip time,
flows, weight); it exits 69 when no router answers. Tests: `route_config_thresholds_reach_the_router`,
`router_status_json_keys_over_the_control_socket`, and new cases of `route_config_errors_name_the_key`.
2026-11-11, 184fa71 (T-178): the window of passing probe times and `rtt_floor()` are done, as is the floor in the
status document. Test: `router_health_rtt_window_changes_no_step`.
Left: the bytes of each member (the meter of the doors), the rows of the metrics, and items 3, 7, 9 and 10 (the WARP adapter, frozen for
`pod-warp`, T-050).

2026-11-12, f4dd392 and 400cd64: the bytes and the rows are done, and item 9 is done for a member that is not
WARP. (1) The bytes of a member counted TCP flows only. `Balance::datagrams` now gives the socket in a
`MeteredDatagrams` (`crates/podnet-core/src/network/meter.rs`): both directions count for the member, and with a split
`up` counts what it sends and `down` what it receives. (2) The rows: `GET /route/metrics` on the control socket and
`podnet route --status unix:/PATH --metrics` give the Prometheus text, one row for each member and metric
(`src/router/metrics.rs`; `docs/router.md`, "State"). (3) Item 9: `health.egress` (`NETWORK: HOST:PORT=IP`) is the
operator input for a member that is not WARP. `probe_egress` connects through the member to the echo endpoint of the
operator and compares the address that it names; another address is `WrongEgress`. The router names no echo service.
`WrongEgress` takes the member to `Down` at once, whatever the control says, and no direct way replaces it (T-098
item 3). Left, each with what it waits for:

- Items 3 and 10 (the renew of a WARP member, make-before-break, with the stored registration): the WARP adapter,
  frozen for `pod-warp` (T-050). `Step::renew` already tells when to renew.
- Item 7, the gate of `tcp_dead` at the two sites of `src/warp/live.rs`: frozen for `pod-warp` (T-050).
- Item 9 for a WARP member (the trace request of `src/warp/exit.rs`): frozen for `pod-warp` (T-050). The generic
  check and the step to `Down` are in place; the WARP member only has to give `WrongEgress`.

## Done

2026-11-12, partial, commits f4dd392 (UDP bytes, `probe_egress`, `health.egress`, `WrongEgress`) and 400cd64 (the
metrics rows). Tests: `group_meter_counts_udp_bytes_in_both_directions`, `group_meter_counts_split_udp_bytes_for_each_member`,
`router_probe_egress_passes_when_the_echo_names_the_expected_address`, `router_probe_egress_fails_on_another_address_or_no_address`,
`router_health_wrong_egress_leaves_the_pick_at_once`, `route_config_health_egress_errors_name_the_key`,
`route_health_wrong_egress_member_leaves_the_pick`, `router_metrics_rows_follow_the_status`,
`router_metrics_rows_hold_the_round_trip_time`, `router_metrics_over_the_control_socket` and, in `tests/detach`,
`route_status_metrics_prints_the_rows`. The UDP byte tests failed first (0 bytes counted), the tracker test failed on a stub
(the member stayed `Cooldown`), and `route_status_metrics_prints_the_rows` failed first with "unexpected argument
'--metrics'". Not proven: the echo protocol against a real echo service; `WrongEgress` from a real WARP member;
the metrics in a scrape by a Prometheus server (the text is checked by string).

2026-11-13, done, the work of the handoff (the patch wip-warprouter), rebased on b1e2b80, commit 3855573. `warp` and `warp:identity=FILE` are networks of the registry
(`src/networks/warp.rs`, over `pod-warp` `Live`). Items 3 and 10: the probe of the router renews a WARP member on `Down`,
`WrongEgress` and `AuthExpired`, make-before-break, from the stored identity file, with a gap of 30 s; a refused key
enrols a new key for the same device once (`src/router/probe.rs`). Item 7: the session of a WARP member runs with the
probe of `Live` off, so the control of the router gates the renewal; an outage of each member renews nothing. Item 9: the
egress check of a WARP member is the exit trace (`warp=on` or `warp=plus`); an entry of `health.egress` goes first.
Tests: `router_health_renews_a_member_that_goes_down`, `router_health_outage_of_each_member_renews_nothing`,
`router_health_auth_expired_renews_at_once_and_keeps_a_gap`, `router_health_does_not_renew_a_network_that_does_not_renew`,
`router_health_runs_the_egress_check_of_the_network`, `router_health_egress_of_the_operator_goes_before_the_network`,
`router_health_probes_and_renews_a_warp_member`, `warp_network_egress_check_reads_the_trace`,
`router_probe_result_of_a_failure_names_the_credential` (on the WARP edge stand-in of `pod-warp`). Not proven: a renewal
against the real WARP edge.

# T-098: Router: doors with a default network, and rules to a network, a group or a refusal

**Source:** `docs/research/podnet/capabilities.md`, sections 2.1 to 2.3; GitHub #372 and #374.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The rules of `warp proxy` have the actions tunnel, direct and reject only. A door cannot send a
flow through another network.

## Premise

- `src/warp/rules.rs` holds the rule actions. T-061 gives one door over a dialer.

## Approach

1. Add `--door LISTEN=NET` (a network or a group): SOCKS5, HTTP CONNECT, UDP ASSOCIATE and an
   optional DNS, on TCP or `unix:`.
2. Add rules `domain:` and `cidr:` to a network, a group or `reject`. The first match wins. A
   change of the rules file takes effect with no restart.
3. Each member carries its resolver (`pod_dns::Resolver`). A flow pinned to a member resolves through
   it (GitHub #374). Land it with the DNS door of T-099. A `WrongEgress` member (T-097) leaves the pick
   and no direct dial replaces it.

## Prove

```sh
cargo test --workspace -- router_rules_pick_the_network
```

The test uses unix sockets only, so it runs in the job `restricted-host`.

## Start condition

T-061 and T-096 are done.

## Correction

2026-11-11: T-061 is partial (the door over a dialer is done; the WARP door waits for `pod-warp`), and this
entry needs only the generic door. Done so far (02c4bec): `crates/podnet-vnet/src/routes.rs`, `parse` (the rules
`domain:` and `cidr:` of `pod -r` to a named way, a group or `reject`) and `RulesFile` (a `Dial`: the file is
read again when its time of change moves; a broken file keeps the last rules with a warning; an unknown
way is an error at the start). A door of T-061 over a `RulesFile` is a door of the router. Test:
`cargo test -p podnet-vnet --lib router_rules_pick_the_network` (unix sockets only). Left: the flag
`--door LISTEN=NET` belongs to the command `podnet route` (T-099, T-100); item 3, the resolver of each
member, lands with the DNS door of T-099.

2026-11-11, 463aecd: item 1 is the key `doors` of the router file (T-100), not a flag: each door has `listen`
(TCP or `unix:`), `via` (a network or a group) and `rules`. A door can have a DNS door: `dns: ADDR:PORT` and
`dns_upstream: HOST:PORT` answer on UDP and TCP over the dial of the door (`forwards::serve_dns` of T-099).
The upstream is needed in the file: the router names no resolver of another party. Item 3: a name of a
flow goes to its member (`names_inside`), and the DNS door resolves over the way that the rules give, so a
member resolves through its own network. Test: `route_door_dns_reaches_the_router`, new cases of
`route_config_errors_name_the_key`. Measured: a router with a DNS door over `direct` gave the answer of a
local upstream (id 1234, flags 8180). Left: UDP ASSOCIATE in the door (`crates/podnet-netns/src/door.rs`
answers "command not supported"; T-061), and the `WrongEgress` member of item 3 (the egress check of T-097
item 9, which waits for `pod-warp`).

2026-11-12, d80e561 and bc4b06a: every item is done. UDP ASSOCIATE: `crates/podnet-netns/src/door/udp.rs` relays the
SOCKS5 datagrams of one client over `Dial::datagrams` of the door (the group's pick, the byte meter counts them). The
first datagram fixes the client; other sources and fragments are dropped; an answer goes back only from an address that
the client sent to; the control stream ends the association (300 s idle). A way with no datagrams answers 0x07, a group
that the kill switch closed answers 0x02. A door on a TCP address answers with that address (`Door::with_udp_bind`). Item
3: `resolvers: NETWORK: HOST:PORT` (`src/router/resolving.rs`) makes a member resolve the names of its flows through its own
network: A and AAAA over DNS on TCP over the dial of the member, IPv4 first, up to 8 addresses, no fallback to the host
resolver; a way that resolves names at the far end gets the name as it is. The `WrongEgress` member leaves the pick
(T-097, f4dd392), and the group never falls back to direct. The WARP trace check that makes a WARP member give
`WrongEgress` stays in T-097 (`pod-warp`).

## Done

2026-11-12, commits d80e561 and bc4b06a. Tests: `front_door_udp_associate_carries_datagrams`,
`front_door_udp_associate_relays_answers_from_known_peers_only`, `front_door_udp_associate_replies_for_a_way_with_no_datagrams`
(`podnet-vnet`), `route_door_udp_associate_reaches_the_router`, `route_config_resolvers_errors_name_the_key`,
`route_resolver_pinned_member_resolves_through_its_network`, `route_resolver_name_resolves_through_the_member`,
`route_resolver_leaves_addresses_and_far_end_names_alone`, `route_resolver_unknown_name_is_an_error_with_no_fallback`,
`route_resolver_tries_the_next_address` and the existing `router_rules_pick_the_network`. The door tests failed first on the
old answer (0x07 for each association); `route_door_udp_associate_reaches_the_router` failed first with the door
address 127.0.0.1 in place of 127.0.0.2. Not proven: UDP ASSOCIATE with a real SOCKS5 client program (the tests speak the
protocol by hand); a member resolver against a real DNS server of a tunnel; `--door LISTEN=NET` is the key `doors` of the file
(T-100), not a flag.

# T-099: Router: `podnet forward` for each network, UDP forwards, a DNS door, and `podnet expose`

**Source:** `docs/research/podnet/capabilities.md`, sections 2.1 to 2.3;
`docs/research/podnet/mwan-field.md`, section 3 (F4b); GitHub #372.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A port forward exists for WARP only (`warp forward`, `src/warp/forward.rs`). No forward carries
UDP. The DNS door works for WARP only. Each way in to a local service is its own command.

## Premise

- `warp forward -L` dials through WARP. `warp proxy --dns` answers DNS through WARP.
- `tunnel`, `relay node` and `net proxy --forward` each expose a local service.

## Approach

1. Add `podnet forward -L LISTEN=NET:HOST:PORT` for each network. Keep `warp forward` as an
   alias.
2. Add UDP forwards, and a DNS door for each network.
3. Add `podnet expose TARGET` with a choice of the tunnel, the relay or the switch, as an alias of
   the three commands.
4. A pump that carries UDP over a byte stream keeps a pending buffer with an offset. It writes the rest on
   the next poll, bounds the queue, and pauses the flow (no failover, no close) when the queue is full. A
   full queue stops reading the source (GitHub #372). The existing writers use `write_all` and are safe.
   The smoltcp socket items are in T-176.

## Prove

```sh
cargo test --workspace -- forward_over_a_network forward_udp_echo dns_door_over_a_network expose_via_relay_is_a_relay_node
cargo test --workspace -- a_partial_stream_write_keeps_the_record_stream_aligned
```

## Start condition

T-059 and T-062 are done.

## Correction

2026-11-11: the network is a flag of its own, `--network SPEC`, not a prefix of the target: `LISTEN=NET:HOST:PORT`
cannot tell the end of a spec of a URL (`socks5h://HOST:PORT`) from the host. Done so far (1058f08): `src/forwards.rs`
(`Rule`, `serve_tcp`, `serve_unix`) and `podnet forward -L LISTEN=HOST:PORT [--network SPEC] [--run-for N]`
(`src/cli/cmd/forward.rs`). Tests: `cargo test -p podnet --lib forward_` (the parse; `forward_over_a_network`).
Measured in this sandbox: a forward on a unix socket through the HTTP proxy of the sandbox to
`api.github.com:443` answered HTTP 200 to curl. Left: `warp forward` as an alias waits for `pod-warp`
(`src/warp/forward.rs` is frozen). Left after 2026-11-11: only `warp forward` as an alias (it waits for
`pod-warp`).

2026-11-11, commits cc28071 and 81a3ecd. Item 2: `podnet forward -L udp:LISTEN=HOST:PORT` and
`podnet forward --dns ADDR:PORT [--dns-upstream HOST:PORT]` (`src/forwards/udp.rs`). Item 3: `podnet expose
TARGET [--via tunnel|relay|switch] [--as VIRT] [-- ARGS]` (`src/cli/cmd/expose.rs`) builds the arguments of
`tunnel`, `relay node` or `net proxy --forward`, parses them and runs that command. Item 4: the UDP forward
has no byte stream, so its queue is a bounded channel for each flow (64 datagrams); a full flow drops the
datagram (UDP has no flow control). The pump of the byte stream (`carry_in_stream` in
`crates/podnet-netns/src/netns/udpflow.rs`) already writes each frame with `write_all`; its test
`a_partial_stream_write_keeps_the_record_stream_aligned` passes (a stream of 5 bytes for each write, 200
datagrams in order). A name target of a UDP forward resolves with the resolver of the host, because
`Datagrams` takes an address. A SOCKS or HTTP proxy network carries no UDP: the forward logs the refusal and
ends the flow.

2026-11-12: the entry was read again with T-097 and T-098. The only item left is the alias `warp forward` (item 1). It waits
for WARP to be a network of the registry (`podnet forward --network warp` would be the alias): `src/warp/forward.rs` and the
WARP session are frozen for `pod-warp` (T-050), and the registry has no `warp` network yet (T-028). `warp forward` keeps its
own options (`--list`, the detached instances), so an alias in the CLI only would change them. Docs: `docs/forward.md` now
lists `netbird:` and `wg:FILE` as networks and says which networks carry UDP. The SOCKS5 UDP ASSOCIATE of the router
door (T-098) and the resolver of a member (T-098) are the router's answers for UDP and names through a chosen network.

2026-11-12, GitHub #466 (row E0-5) and #471 (row E5-4). The forward of a local port to a peer service (`forward -L 8080=peer:FP/http`) is T-266. This entry does not cover a peer target.

## Done

2026-11-11, commits cc28071 and 81a3ecd (partial: `warp forward` as an alias waits for `pod-warp`). Tests:
`cargo test -p podnet --lib forwards::` (5 passed: `forward_rule_parses_each_form`, `forward_over_a_network`,
`forward_udp_echo`, `an_idle_udp_flow_ends`, `dns_door_over_a_network`), `cargo test -p podnet --bin podnet
expose` (3 passed: `expose_via_relay_is_a_relay_node`, `expose_via_tunnel_picks_the_origin_flag`,
`expose_via_switch_needs_a_virtual_address`), `cargo test -p podnet-netns a_partial_stream_write_keeps_the_record_stream_aligned`
(passed on the existing code). Each new test failed first on a stub (a 10 s timeout, or an error). By hand:
`podnet forward --network direct -L udp:45353=127.0.0.1:P --dns 127.0.0.1:45354` answered an echo on both
doors. Not proven: UDP through a real WARP, relay or tailnet network (the tests use `direct`); `expose` runs
the other commands as they are (it starts no tunnel in a test). `sh scripts/agent/check.sh`: exit 0.

2026-11-13, done, the work of the handoff (the patch wip-warprouter), rebased on b1e2b80, commit 3855573. `podnet forward --network warp` takes the network `warp` of the
registry: TCP, `-L udp:...` and `--dns` through the session; `warp forward` stays the alias of `podnet forward` with the
options of `podnet warp` (`docs/forward.md`). Tests: `network_spec_warp_is_in_the_registry`,
`network_spec_warp_forms_are_checked`, `warp_network_carries_tcp_and_a_name_inside_the_tunnel`,
`warp_network_carries_udp_datagrams`.

# T-100: Router: a config file, and `podnet route` with `--detach` and autostart

**Source:** `docs/research/podnet/capabilities.md`, section 2.3;
`docs/research/podnet/mwan-field.md`, section 2.2 (R3).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The parts of T-095 to T-099 have no command. A router with several networks, groups and doors is
too long for a command line.

## Premise

- `crates/podnet-core/src/yaml.rs` reads YAML with no new crate.
- `crates/podnet-core/src/detach.rs` and `crates/podnet-core/src/autostart.rs` supervise a command and start it at boot.

## Approach

1. Add `podnet route [--config FILE]`, with the keys of the flags in the file.
2. Read the file with `crates/podnet-core/src/yaml.rs`.
3. Make `--detach --name NAME` and `autostart add` work with it.

## Prove

```sh
cargo test --workspace -- route_config_errors_name_the_key
cargo test --test detach -- route_detaches_and_lists_its_members
```

## Start condition

T-097 and T-098 are done.

## Done

2026-11-11, 5c9c9e6. `src/router.rs` reads the config file with `podnet_core::yaml`. The keys are
`networks` (NAME: SPEC of the registry), `groups` (NAME: MEMBER*WEIGHT, ...), `health` (`target`,
`interval`) and `doors` (`listen`, `via`, `rules`). An unknown key fails. An error names the key
(`doors[0].via`, `groups.NAME`, `health.target`). `podnet route --config FILE` brings up each network,
each group (a `Balance` with the probe of `health`) and each door (SOCKS5 and HTTP CONNECT, with the
rules file of T-098). `--check` reads the file only. `--detach --name NAME` gives a ready document with
the doors and the status of each group. `podnet autostart add NAME -- route --config FILE` takes the
command. Tests: `route_config_errors_name_the_key`, `route_config_reads_networks_groups_doors_and_health`,
`route_router_up_builds_groups_and_doors`, and `route_detaches_and_lists_its_members` (`ps`, `stop`, a
connection through the door, exit 64 for a bad file). Measured: a door on a unix socket over a group
answered `HTTP/1.1 200 Connection Established`, and curl through the door got HTTP 200.

# T-101: Router: the live step with WARP, the relay and direct, and a failover

**Source:** `docs/research/podnet/capabilities.md`, section 2.5;
`docs/research/podnet/mwan-field.md`, section 4 (rank 13); the owner's ruling of 2026-11-05
(`docs/decisions.md`, Live WARP devices).
**Category:** measurement
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The loopback tests use fake upstreams. Only a live run proves the router with a real WARP session
and the real relay.

## Premise

- The live job drops UDP 7844 already, with iptables (`.github/workflows/live.yml`).
- `http://1.1.1.1/cdn-cgi/trace` shows `warp=on` through WARP.
- The WARP service limits new devices for each address: live run 41987488063 got HTTP 429
  (error 1015) at the nested session step. Each device that a step registers adds to this risk.

## Approach

1. Run `podnet route` with the networks `warp`, `relay` and `direct`, a door on TCP and a group.
   Register the second device in the step that needs it, and honour the `Retry-After` of a 429
   once before the step fails.
2. Check `warp=on` through `warp` and `warp=off` through `relay`.
3. Drop TCP 443 to the MASQUE front door with iptables. Check that the group fails over to the
   relay. Restore the rule.
4. Register a second WARP device for the group, and delete it at the end of the step.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Live WARP devices): a live test of the router
registers and deletes a WARP device in each run.

## Prove

```sh
gh workflow run live.yml
```

The step "router" passes.

## Start condition

T-100 is done.

## Correction

2026-11-11: the start condition is not enough. Step 1 needs the network `warp` of the registry
(`src/networks.rs` has no WARP spec), and that network is T-057 (a dialer and datagrams for WARP), which
waits for `pod-warp` (T-050). The step with `relay` and `direct` alone proves no WARP. T-101 starts when
T-057 is done.

2026-11-13, the lead: T-057 is done (the network `warp`, 3855573), so the entry starts. `.github/workflows/live.yml` has
the step "Router with WARP, the relay and a failover": it registers its own device (one wait for a 429), runs `podnet
route` with `w: warp:identity=FILE`, `r: relay` and a group `g` (policy `protect`) with a door for each, checks
`warp=on` through `w` and `warp=off` through `r`, refuses TCP 443 to the MASQUE front door (a reset rule), waits at most
90 s for `warp=off` through `g`, restores the rule, and deletes the device. The config was checked with `direct` in
place of `warp` (the router starts; `down_after: 3`, `up_after: 2` hold K > R > 1 and R > K/2). It waits for a run
(GitHub #531).

2026-11-13: the live run 43491840609 on d53df25 failed at the step: the relay's own exit is Cloudflare, so a trace through
the relay also says `warp=on` (measured from this host with `podnet forward --network relay`). The step now tells the
members apart by the state of the router (`route --status --json`): each door answers, `w` is `up`, then with the reset
rule `w` goes `down` in 90 s at most and the group still carries a flow (c02da54). It waits for a run.

2026-11-13: the live run 43499872018 on 0dd7663 got each door's answer and both members `up`, but with TCP 443 to
162.159.198.0/24 refused, `w` stayed `up` for 90 s: the session reached the edge another way (another front door, IPv6 or
h3 over UDP 443). The step now refuses TCP and UDP 443 to 162.159.0.0/16 and to 2606:4700:100::/40 (the relay's own
addresses are outside both), and prints the connections of the router on port 443 before the block and on a failure
(5d86aee). GitHub #537. It waits for a run.

2026-11-13: the live run 43506586024 on c8a9510: the block holds (before it, the router has one connection to
162.159.198.2:443 and one to the relay; after it, none to 162.159.0.0/16), but after 90 s the status still says `w up`
(rtt 167 ms). Each miss takes a member from `Up` to `Cooldown` (`crates/podnet-core/src/network/health.rs`), so no miss
reached the tracker: the probe round of the router seems to stop while the session of `w` is down, or the probe of `w`
passes with no session. Read, not measured: the probe, the egress check and `LiveDial::session` each have a time limit;
`pod-core` gives a refused connect the class `Unavailable` (a clean miss). Next: a test on the edge stand-in (a router
with `w`, then the edge stops; `probe_round` must take `w` to `Down`), before a new live run.

2026-11-13, measured on the edge stand-in (`router_probe_of_a_warp_member_with_a_stopped_door_is_a_clean_miss`, with a new
`Edge::stop` in `tests/warp_edge/mod.rs`): when the door stops, the probe of `w` is a clean miss within 1 ms, and a
renewal returns at once (1.7 ms). The stand-in does not give the live result (`w up` 90 s after the block, so no miss
reached the tracker). A change of `LiveDial::session` (the last failure for each class) was tried and dropped: the test
passed with and without it. The live step now prints the health of `w` and `r` after each 5 s and, on a failure, the log
of the router (ids masked), so that the next run shows the cause.

2026-11-13: the cause, from the live run 43515475108 on 54f0809 (the health each 5 s and the log of the router): with the
door refused, `pod-warp` moved the WARP session of `w` onto the relay leg ("the direct MASQUE path failed [...] the relay
is tried"; "MASQUE goes through the relay"), so `w` stayed `up` with a working session. The router is right; the step was
wrong. The step now starts the router with `PODNET_RELAY=http://127.0.0.1:9` (no relay leg for WARP) and gives `r` its
relay URL (`relay:URL`, the default of `podnet relay pair --help`); checked here: `r` carries a trace with the dead
`PODNET_RELAY`. `docs/router.md` says that a WARP member takes the relay leg.

## Done

2026-11-13, commits 0041e75 (the step), 5d86aee (each MASQUE door blocked), 54f0809 (the health each 5 s and the log of
the router) and 18e6598 (no relay leg for WARP). The live run 43521809728 on 3061c7c passed the step "Router with WARP,
the relay and a failover": each door answers; with TCP and UDP 443 to the MASQUE doors refused, `w` goes `cooldown` after
10 s and `down` after about 25 s, `r` stays `up`, and the group carries the trace through `r`. The step registers its own
device and deletes it. CI: ci 43521791090, deny 43521797247, secrets 43521803788 and live 43521809728 on 3061c7c passed (GitHub #542).

# T-102: Take the mailbox client, the code words and the SPAKE2 phases from `pod-wormhole`

**Source:** `docs/research/podnet/podssh-copy.md`, sections 2.2 and 3 (C8);
`docs/research/podnet/capabilities.md`, sections 4.2 to 4.4; the owner's rulings of 2026-11-05
(`docs/decisions.md`, File transfer and Crypto crates).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

podnet has no rendezvous: no short code and no PAKE. `share` gives a long URL, and Cloudflare
sees the plain bytes.

## Premise

- podssh has the client of the magic-wormhole mailbox over a WebSocket
  (`wss://relay.magic-wormhole.io/v1`, then `wss://mailbox.mw.leastauthority.com/v1`), SPAKE2
  (`spake2 0.4`), phases sealed with SecretBox (`crypto_secretbox`), and the PGP word list
  (`Azathothas/podssh:crates/podssh-relay/src/code/`, about 1,185 lines).
- Its run and exchange files are the pairing of podssh, not a file transfer.

## Approach

1. Take `pod-wormhole` (wave 3 of PodUtils/podcrates): the mailbox client, the code words
   and the SPAKE2 phases.
2. Give the crate a dialer of podnet (`egress::dial`, later `pod-proxy`), so that the proxy applies.
3. Set the AppID of the magic-wormhole file transfer (`lothar.com/wormhole/text-or-file-xfer`).
   Add a mailbox variable with its row in `src/manual/facts.rs`.
4. The unit tests stay in `pod-wormhole`. Add a loopback test of podnet against a mailbox stand-in.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, File transfer and Crypto crates): `podnet send` and
`podnet receive` speak magic-wormhole (mailbox, SPAKE2, transit), with the public mailbox and
transit servers as the default. `spake2` 0.4 and `crypto_secretbox` are accepted.

The owner, 2026-11-05 (`docs/decisions.md`, Shared crates): the shared crates of `PodUtils/podcrates` hold this code. podnet depends on the shared crate; it does not copy the code.

## Prove

```sh
cargo tree -p podnet --depth 1 | grep pod-wormhole
cargo test --workspace -- wormhole_rendezvous_
cargo deny check
```

A wrong code fails at both ends. A loopback test runs against a stand-in of the mailbox.

## Start condition

T-049 is done.

The crate of this entry has a release in `PodUtils/podcrates`, with its hand-off `adoption/podnet/CRATE.patch` (T-137; `docs/maintenance.md`, Shared crates).

## Correction

2026-11-05, The work goes to `pod-wormhole` in PodUtils/podcrates. podnet only takes the crate (T-137). Do not do it in podnet. The title and the steps are changed. There is no crate `podnet-relay`.

2026-11-13, The take (the lead's order; `docs/decisions.md`, 2026-11-13, The transfer layer). podnet depends on
`pod-wormhole` v0.40.0 and copies none of its code. The glue is `src/transfer/mod.rs`: the `Config` of the crate
with the AppID `lothar.com/wormhole/text-or-file-xfer`, the client `podnet` and the way out of podnet
(`podnet::ws::way()`: `--proxy`, `--egress`, `NO_PROXY`, `--resolve`, `--ca-file`); the mailboxes of the kind
`mailbox` of `pod-services`, or `--mailbox` and `PODNET_MAILBOX` (its row is in `src/manual/facts.rs`); the exit
code of each `Failed`. The crate keeps its stand-in mailbox in its own tests, which a dependent crate cannot use,
and `pod-testkit` has none: the stand-in of podnet is `tests/transfer_harness/mod.rs` (an ask for podcrates: a
stand-in mailbox behind a feature). A wrong code exits 77 at both ends; no giver at a code exits 69; no receiver
within `--timeout` exits 124.

## Done

2026-11-13, commit d5c38c1. `cargo tree -p podnet --depth 1 | grep pod-wormhole` gives
`pod-wormhole v0.40.0 (https://github.com/PodUtils/podcrates?tag=v0.40.0#1335e9af)`. `cargo test -p podnet --test
transfer`: 9 passed, among them `wormhole_rendezvous_two_ends_move_a_text` and
`wormhole_rendezvous_a_wrong_code_fails_at_both_ends` (exit 77 at the two ends, the mood `scary` at the stand-in);
the unit tests `wormhole_rendezvous_the_mailboxes_come_from_the_flags_the_variable_or_pod_services` and
`wormhole_rendezvous_a_failure_has_the_exit_code_of_podnet` passed. Plant: with the check of the peer's `version`
removed from the receiver (`src/transfer/receive.rs`), `wormhole_rendezvous_a_wrong_code_fails_at_both_ends` failed
(exit 1, "the other end said nothing for 30 s", in place of 77). `cargo deny check` (cargo-deny 0.20.2, the
release of `deny.yml`, checked by its SHA-256): advisories ok, bans ok, licenses ok, sources ok; the duplicate
warnings go from 27 to 31 (`salsa20` and the crates of `crypto_secretbox` of `pod-wormhole`).
Not proven: a live meeting at the public mailboxes (T-253, T-106).


# T-103: The file-transfer protocol and the transit protocol of magic-wormhole

**Source:** `docs/research/podnet/capabilities.md`, section 4.3;
`docs/research/podnet/podssh-copy.md`, sections 2.2 (the wire choice) and 3 (C9); the owner's
ruling of 2026-11-05 (`docs/decisions.md`, File transfer).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

podssh has the mailbox and SPAKE2 parts, but not the file-transfer protocol of magic-wormhole: the
offer, the answer, the transit hints, the transit handshake and the records. Without them,
`wormhole send` and `podnet receive` cannot talk.

## Premise

- podssh has a transit carrier (`Azathothas/podssh:crates/podssh-relay/src/transit/`, 1,013
  lines). Its hello and proof are its own words after the relay line of the transit relay.
- magic-wormhole sends a directory as a zip file. No crate of the lock reads deflate.
- A host with TCP 443 only through a proxy needs the transit relay on 443 (the WebSocket relay of
  Least Authority).

## Approach

1. Write the version phase and the offer and answer phases: a text, a file and a directory.
2. Write a directory as a zip with no compression. Read a deflated zip with an inflate decoder:
   choose between own code and a pure Rust crate, and write the choice with its `cargo deny`
   result in the Decision section.
3. The transit carrier is `pod-transit` (wave 3). The transit protocol of magic-wormhole (the hints,
   the relay handshake, the sender and receiver handshakes, and the records sealed with SecretBox
   under the transit key) is in `pod-transit` or `pod-wormhole`: read both crates first.

## Prove

```sh
cargo test --workspace -- wormhole_transfer_
```

Each phase is checked against messages captured from the Python magic-wormhole. A changed record
fails.

## Start condition

T-102 is done.

## Correction

2026-11-05, The file-transfer protocol and the transit protocol are work of `pod-wormhole` and `pod-transit` in
PodUtils/podcrates. podnet takes the crates (T-137, step 3). The inflate decoder (step 2) is a call made
without a ruling: it belongs to the crate that reads the zip.

2026-11-13, The layer is in podnet (the lead's order; `docs/decisions.md`, 2026-11-13, The transfer layer): no
crate of podcrates v0.40.0 holds it (`pod-transit` does not exist; PodUtils/podcrates T-214 and T-027 are open).
Done in `src/transfer/`: `messages.rs` (the `transit`, `offer`, `answer` and `error` messages, a text, a file and
a directory; a hint of an unknown kind is ignored), `transit.rs` (the keys `transit_sender`, `transit_receiver`,
`transit_relay_token`, `transit_record_sender_key` and `transit_record_receiver_key`; the handshakes; the records
with a big-endian nonce from 0, as transit.py writes it, with a bound of 64 MiB), `connect.rs` (a listener and the
direct hints of the addresses of the host, the dials through the way of podnet, the relays after 2 s, the relay
handshake over TCP and over a WebSocket of `pod-ws` with `pod_session::ws_link`, `go` and `nevermind`),
`zip.rs` (a stored zip of a directory; stored and deflated entries read with `flate2`, its Rust backend, the one
of `pod-extract`; no zip64). The forms were read from magic-wormhole/magic-wormhole-protocols:
file-transfer-protocol.md and transit.md and from magic-wormhole/magic-wormhole:src/wormhole/transit.py,
cmd_send.py and cmd_receive.py (0.24). The Prove's "messages captured from the Python magic-wormhole" are not
available: no Python `magic-wormhole` is on this host, and it is not installed from the network. In their place:
the HKDF keys are checked against values computed with the hmac and hashlib of Python, a zip of Python's
`zipfile` (deflated) is a fixture (`tests/data/transfer/python-deflated.zip`), and Python's `zipfile` reads the
zip of podnet (`transfer_land_python_reads_the_zip_of_podnet`). The interim transit key: a podnet sender draws 32
random bytes and sends them as `podnet-transit-key-v1` in its sealed `transit` message; the two ends say
`{"podnet": {"transit-key": 1}}` in their `version`, and a podnet end that meets another client for a file stops
with a line that says why. What is left: the derivation of the key (Blocker), then the interop test (T-106).

The proof so far (2026-11-13, commit d5c38c1): `cargo test --workspace -- wormhole_transfer_` passed: the unit tests of `src/transfer/` (11, among
them `wormhole_transfer_the_keys_are_hkdf_of_the_transit_key`,
`wormhole_transfer_records_go_both_ways_and_a_changed_one_fails`, `wormhole_transfer_a_record_out_of_order_fails`,
`wormhole_transfer_hints_of_unknown_kinds_are_ignored`) and `tests/transfer.rs`:
`wormhole_transfer_a_file_lands_with_the_sha256_of_the_sender` (700,000 bytes, direct),
`wormhole_transfer_a_directory_lands_with_the_sha256_of_each_file`,
`wormhole_transfer_goes_through_the_relay_when_no_end_listens` (a stand-in TCP transit relay),
`wormhole_transfer_with_no_way_fails_with_69`, `wormhole_transfer_a_refused_offer_writes_nothing`. Plant: with the
check of the nonce of a record removed (`src/transfer/transit.rs`), `wormhole_transfer_a_record_out_of_order_fails`
failed.

2026-11-14, the transit key (calls of the session, the owner is away). podcrates v0.42.0 (T-137, 654c0f1) gives
`Wormhole::derive_key(purpose, len)`. The transit key is `derive_key("lothar.com/wormhole/text-or-file-xfer/transit-key",
32)` (`src/transfer/mod.rs`, `transit_key`, `TRANSIT_PURPOSE`) at both ends, after `confirm`. The random key of the
sender and its key `podnet-transit-key-v1` of the `transit` message are gone. The `version` of podnet says
`"transit-key": 2`. A podnet of the form 1 (0.4.0-beta.10 and older) and this podnet cannot move a file: the new end
stops with "update podnet at both ends" (breaking, beta; `docs/decisions.md`, 2026-11-14). The Blocker is gone. The Prove
"each phase is checked against messages captured from the Python magic-wormhole" is met with live Python peers in place
of captured messages: `tests/wormhole_interop.rs` runs the Python client 0.24.0 at its mailbox server 0.8.0.

## Done

2026-11-14, commit f23031f. `src/transfer/` (`transit_key`, `old_podnet`; no key in `Transit`), `docs/transfer.md`
(With magic-wormhole), `docs/decisions.md`, the llms files, the step of `.github/workflows/ci.yml` (renamed: text, file,
directory). With magic-wormhole 0.24.0 and magic-wormhole-mailbox-server 0.8.0 in a venv of the scratchpad:
`PATH=VENV/bin:$PATH cargo test --test wormhole_interop`: 7 passed at the mailbox server of magic-wormhole, among them the
four new tests `wormhole_interop_podnet_sends_a_file_to_python` (300,000 bytes), `wormhole_interop_python_sends_a_file_to_podnet`,
`wormhole_interop_podnet_sends_a_directory_to_python` (4 files at three levels, an empty file among them) and
`wormhole_interop_python_sends_a_directory_to_podnet` (a deflated zip of Python), each with the bytes of the sender.
Plant: with the purpose `.../transit-kex`, the four tests failed (no handshake of the transit; no end in 60 s) and the
three text tests passed. podnet to podnet: `cargo test --test transfer --test transfer_relay --test transfer_piping
--test transfer_land`: 9, 7, 3 and 4 passed; `cargo test --test cli -- transfer::`: 5 passed; `cargo test -p podnet
--lib -- transfer`: 16 passed (`wormhole_rendezvous_a_failure_has_the_exit_code_of_podnet` checks `old_podnet` and the
purpose). `sh scripts/agent/check.sh notest`: each step 0.

CI: ci 43560703081 (with the step "Interop with the Python magic-wormhole": 7 passed, none skipped), deny 43560707016, secrets 43560710399 and live 43560713372 on c72c604 passed (GitHub #551).

# T-104: The podnet relay as a carrier of a transfer

**Source:** the owner's ruling of 2026-11-05 (`docs/decisions.md`, File transfer);
`docs/research/podnet/capabilities.md`, section 4.3 (road 1).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

Two hosts that reach only TCP 443 through a proxy may not reach a transit relay. The owner named
the podnet relay as one more carrier.

## Premise

- T-087 resumes a relay session past the cap of 64 MiB.
- A client of magic-wormhole ignores a transit hint of a kind that it does not know.

## Approach

1. Add a transit hint of podnet's own kind. The sender pairs a relay node and sends the connect
   token inside a sealed phase.
2. The receiver connects through the relay. The layer resumes past the cap.

## Prove

```sh
cargo test --workspace -- transfer_over_the_relay_crosses_the_cap
```

## Start condition

T-087 and T-103 are done.

## Correction

2026-11-05, The transit carrier is `pod-transit`, and the relay client is `pod-relay`. The hint of podnet's own
kind is a change of `pod-transit` (PodUtils/podcrates). There is no crate `podnet-relay`.

2026-11-13, Nothing of this entry is done. The transit of magic-wormhole is now in podnet (`src/transfer/connect.rs`,
T-103): a new kind of hint is a variant of `Hint` in `src/transfer/messages.rs` and one more dial in
`connect::connect`; a client of magic-wormhole ignores it. The words of the hint `podnet-relay-v1` are in
PodUtils/podcrates T-214 (`relay`, `pair`, `resume`; the connect token in a sealed phase with the key
`podnet-relay-token`). What is left: the hint, the pair of a relay node by the sender, the connect of the receiver
through `pod-relay` with `pod-session` past the cap, and the test of the Prove.

2026-11-13, calls of the work (the owner is away):

- The hint is podnet's own kind `podnet-relay-v1` in `hints-v1` (`url`, `name`, `priority`), and the connect token is the key `podnet-relay-token` of the sealed `transit` message of the sender, out of the hints: the words of PodUtils/podcrates T-214. A client of magic-wormhole drops a hint of a kind that it does not know (`Hint::from_json` of podnet does the same) and a key that it does not know; podnet sends a file only to podnet, so the hint goes to podnet only. The change is in podnet (`src/transfer/`), not in `pod-transit`: the transit of magic-wormhole is podnet's code since T-103.
- The sender does not make a new pair for each transfer: it runs the node of a stored pair (`podnet send --relay-pair NAME`, a pair of `podnet relay pair`) for the time of the transfer, with no ready document and no expiry warnings (`relay_reverse::serve_pair`). A pair lasts 72 h, and a pair for each transfer would load the shared relay.
- Each session runs the resumable layer (T-087): the node is `relay_reverse::layered` over a channel handler, and the receiver is `relay_reverse::connect_resumable` over a memory pipe. Thus a transfer goes past the cap of one relay session.
- The podnet relay is the last way: the receiver dials it 4 s after the other hints when a direct hint or a transit relay exists (2 s after the transit relays), else at once, and again each 1 s while the node is not online.
- The end: after the ack, the sender reads to the end of the receiver for at most 2 s, waits 0.5 s, and then stops its node; the receiver waits for the end of the bytes of the sender, or of the session, for at most 15 s. Without it, the receiver of a test waited the 15 s.

## Done

2026-11-13, commit 5ff9091. `src/transfer/podnet_relay.rs` (`RelayPair`, `start`, `dial`, the stream `Carried`), `Hint::PodnetRelay` and `Transit::relay_token` in `src/transfer/messages.rs`, the sessions of the node and the dial of the receiver in `connect::connect` (`handshake` is now a function of its own), `Settings::relay_pair` and `Settings::relay_resume`, `Records::drain`, `relay_reverse::serve_pair`, `podnet send --relay-pair NAME`, `docs/transfer.md` (The podnet relay: a podnet extension) and `docs/relay.md`.

`cargo test --test transfer_relay`, 4 passed: `transfer_over_the_relay_crosses_the_cap` (the fake relay of `tests/relay_reverse/fake.rs` closes each relay session at 1 MiB with 1009; 4 MiB land with the SHA-256 of the sender; no relay session carried more than 1 MiB, at least 4 legs), `transfer_over_the_relay_when_the_direct_path_is_refused` (no end listens and the transit relay of the sender refuses; 300,001 bytes with equal SHA-256, `via` is `podnet relay testnode` at both ends), `transfer_a_direct_hint_wins_over_the_relay`, `transfer_a_relay_pair_that_is_not_stored_is_refused`. The unit test `messages::tests::transfer_podnet_relay_hint_is_its_own_kind_and_the_token_is_out_of_the_hints` passed. `cargo test --test transfer`: 9 passed. Plant: with the dial of the podnet relay hint off in `connect::connect`, the two relay tests failed (no way within the wait). `sh scripts/agent/check.sh` (with `CARGO_PROFILE_DEV_DEBUG=0` for the disk): each step 0, the tests 1904 passed, 0 failed (116 targets).

Not proven: a transfer through the public relay and a real proxy (T-106); the end of a pair during a transfer.

# T-105: `podnet send` and `podnet receive`

**Source:** `docs/research/podnet/capabilities.md`, sections 4.2, 4.5 and 4.7; the owner's ruling
of 2026-11-05 (`docs/decisions.md`, File transfer).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The parts of T-102 and T-103 have no command.

## Premise

- A code in argv is visible to other users in the process list.
- One wrong guess must end the code.

## Approach

1. Add `podnet send PATH...` with `--via`, `--mailbox URL`, `--words N` and `--text TEXT`. It
   prints the code.
2. Add `podnet receive` with `--out DIR`, `--yes` and `--via`. It reads the code from the prompt
   or from stdin, never from argv.
3. Check the SHA-256 of each file. Map each fault to an exit code of `crates/podnet-core/src/exit.rs`.

## Prove

```sh
cargo test --test cli -- send_and_receive_on_the_loopback a_wrong_code_ends_the_code
```

## Start condition

T-103 is done.

## Correction

2026-11-05, The command stays in podnet. It uses `pod-wormhole` and `pod-transit` (T-102, T-103).

2026-11-11, GitHub #436 (https://github.com/PodUtils/podnet/issues/436; donor review, tunnet.md block 6;
the donor is MPL-2.0 and serves as a counter-example: implement from the description). This entry has no rule
for the names of the received entries. Write the rules before the code, so that a later retrofit does not
change the behaviour. Add them to the Approach:

1. Run `pod_extract::safety::components` on each name. A refusal ends the whole transfer before any byte is
   written, with `refused entry "NAME": REASON`. Do not rewrite a bad name.
2. Also refuse, in podnet code: a backslash in a component, a component over 255 bytes, a path over 4096
   bytes, and two entries that are equal after ASCII case folding.
3. Refuse a symlink, a hard link, a device and a fifo. Accept regular files and directories only.
4. Land a file with `open_parent` of the output directory, then `openat` with
   `O_WRONLY|O_CREAT|O_EXCL|O_NOFOLLOW` and the mode `0666 & ~umask`, never with an executable or set-id bit.
   `EEXIST` is an error that names the file. The receiver never overwrites.
5. The top name of a directory transfer follows the same rules. If it exists, refuse unless `--into` names
   an existing directory.
6. Caps: `--max-files N` and `--max-bytes N`, checked from the zip directory before the write and again
   during the write, because a header can lie. The maintainer chooses the defaults.
7. Read the zip directory, validate each entry, then write. A hostile zip changes nothing on the disk. If a
   write fails midway, remove the files that this run created, never a file that it did not create.
8. `receive` without `--yes` shows the names and the total size, then asks on the terminal. With a stdin that
   is not a terminal and no `--yes`, refuse.

Add to the Approach: the dependency on `pod-extract` (it is not a dependency of podnet today; or the reader of
the zip of T-103 brings it), and a new exit code for refused input in `crates/podnet-core/src/exit.rs`
(EX_DATAERR is 65; the file has `Usage`, `Unavailable`, `Config`, `TempFail` and `Timeout`, and no class
for a refused archive). Add to the Prove a table test over zips built in the test, each against an empty
output directory, with the listing of the directory and of its parent compared before and after:
`../x`, `a/../../x`, `/etc/x`, `a\..\x`, a NUL in the name, a component of 300 bytes, `A` and `a` together
(each refused, nothing written); an entry `evil` that is a symlink to `/tmp` followed by `evil/f`; a zip with
an existing `f` (refused with `EEXIST`, the old bytes stay); a header that says 10 bytes with 10 MiB of data
under `--max-bytes 1048576`; two receivers that write one name at once (one wins; the planted defect `exists()`
then `create` must fail the test); and a positive control (`a/b.txt` and `c.txt` land with the bytes of the
sender and the mode `0666 & ~umask`). Not read: `safety.rs` of `pod-extract` (the issue cites its lines at
podcrates 63348de; Unverified).

2026-11-13, The calls of the commands (the lead's order; the owner is away):

1. `podnet send PATH` takes one path, as `wormhole send`: a directory goes as one zip. `--text TEXT` sends a
   text. `--timeout SECS` (default 1800) is the wait for the receiver and its answer.
2. No `--via`: the way out of a transfer is the way of podnet (`--egress`, `--proxy`, `NO_PROXY`). The carriers of
   the transit are `--listen ADDR`, `--no-listen` and `--transit-relay URL` (`none` for no relay of this end).
3. No `--words N`: `pod_wormhole::meet::opened` makes each code with `Code::make`, which takes
   `pod_wormhole::WORDS` (3) words. An ask for podcrates: a count of words in `Ends` or `Config`.
4. `podnet receive` reads the code from the terminal, or one line of stdin; never from argv (the Premise). A code
   on the command line is a usage error (64).
5. The rules of GitHub #436 (the Correction of 2026-11-11) are `src/transfer/land.rs`. The defaults of the caps
   are `--max-files 100000` and `--max-bytes 68719476736` (64 GiB). The new exit class is `Fault::DataError`, 65,
   `data-error` (`crates/podnet-core/src/exit.rs`). `--into` is not added: a top name that exists is always
   refused (EEXIST), and `--out DIR` names another directory. `pod-extract` v0.40.0 is a dependency for
   `pod_extract::safety::components`.
6. `--json` prints one object for each event on stdout (`code`, `sent`, `received`).

2026-11-13, the lead: CI on 0dd7663 failed in the jobs `no-loopback` and `restricted-host` (ci run 43499850487). The tests of the transfer bind loopback ports with no skip guard: `tests/cli/transfer.rs` panicked at "a port of the loopback: Permission denied" (`tests/transfer_harness/mod.rs`), and `tests/transfer.rs` had the same gap. The fix: `test_host::need_loopback!()` is the first line of each test that binds or connects on the loopback (4 tests of `tests/cli/transfer.rs`, the 9 tests of `tests/transfer.rs`, the 4 tests of `tests/transfer_relay.rs`). `tests/transfer_land.rs` binds no socket, and the unit tests of `src/transfer/` use memory pipes. Measured here with `unshare -n` (no loopback): `transfer` 9 passed (each one prints `skipping, this host has no loopback: ...`), `transfer_relay` 4 passed (4 skip lines), `cli transfer::` 5 passed (4 skip lines). Commit: 5ff9091.

## Done

2026-11-13, commit d5c38c1. `src/cli/cmd/transfer.rs` (`podnet send`, `podnet receive`), `src/transfer/`,
`docs/transfer.md` (with its row in the map of `README.md`, the list of scripts/gen-llms.py, and the llms files),
the exit code 65 in `docs/cli.md` and `podnet man exit-status`. `cargo test --test cli -- send_and_receive_on_the_loopback
a_wrong_code_ends_the_code`: both passed (a file of 400,000 bytes with the sender's SHA-256, a directory and a text
between two processes of podnet at a stand-in mailbox; a wrong code exits 77 at both ends, and the right code after
it exits 69). Also passed: `receive_takes_no_code_from_the_command_line` (64),
`receive_of_a_file_needs_yes_when_stdin_is_not_a_terminal` (64, the sender 1, nothing written),
`receive_refuses_a_name_that_exists_with_65`. The table test of GitHub #436, `cargo test --test transfer_land`: 7
passed (`transfer_land_refuses_each_hostile_name_and_writes_nothing`: `../x`, `a/../../x`, `/etc/x`, `a\..\x`, a NUL,
a component of 300 bytes, `A` with `a`, a symlink `evil` then `evil/f`, a fifo, a device, each refused with 65 and
the listing of the directory and of its parent unchanged; `transfer_land_a_header_that_lies_is_cut_at_its_size`: a
header of 10 bytes with 10 MiB of data under a cap of 1 MiB; `transfer_land_an_existing_name_is_refused_and_keeps_its_bytes`;
`transfer_land_two_receivers_of_one_name_one_wins`, 50 races; `transfer_land_a_good_zip_lands_with_the_bytes_and_the_mode_of_the_rules`,
mode `0666 & ~umask` for an entry of mode 04755; `transfer_land_a_deflated_zip_of_python_lands`;
`transfer_land_python_reads_the_zip_of_podnet`). Plant: with `O_EXCL` replaced by `O_TRUNC` in `Landing::file`,
`transfer_land_an_existing_name_is_refused_and_keeps_its_bytes` and `transfer_land_two_receivers_of_one_name_one_wins`
failed.
The exit code 65 is also in the connector profile (`docs/protocol.md`, section 10, and `tests/cli/profile.rs`), and
the log filter names `pod_wormhole` and `pod_extract` (`crates/podnet-core/src/report.rs`). `sh scripts/agent/check.sh`:
fmt, clippy, record, size, doc and layers 0; the tests of the root package: 1472 passed, 0 failed (102 targets); then
`cargo test -p podnet-core -p podnet-netns -p podnet-serve -p podnet-todo -p podnet-vnet -p podnet-capi`: 599
passed, 0 failed; the doc tests of podnet: 2 passed. The disk of the session filled in the first whole run, so the
packages after the root ran in a second command.
Not proven: a transfer with a client of magic-wormhole for a file (T-103, Blocker; T-106); a transfer over the
public mailbox and relay (T-106); `--into` (not added, item 5 above).

# T-106: An interop test with the Python magic-wormhole, and the live step of a transfer of 100 MiB

**Source:** `docs/research/podnet/podssh-copy.md`, sections 2.2 and 3 (C15);
`docs/research/podnet/capabilities.md`, section 4.7.
**Category:** measurement
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

Unit tests against captured messages do not prove that `wormhole send` and `podnet receive` talk.
Only a real public mailbox and the real relay prove the default path.

## Premise

- podssh runs magic-wormhole's Python library and mailbox server on the loopback
  (`Azathothas/podssh:scripts/wormhole-peer.py`,
  `Azathothas/podssh:.github/workflows/pair-code.yml`).

## Approach

1. Add a workflow: a venv with `magic-wormhole`, its mailbox server and its transit relay on the
   loopback. Run `wormhole send` to `podnet receive`, and `podnet send` to `wormhole receive`.
2. Add a live step: a random file of 100 MiB through the public mailbox and transit, and through
   the relay. Compare the SHA-256.

## Prove

```sh
gh workflow run wormhole-interop.yml
gh workflow run live.yml
```

## Start condition

T-104 and T-105 are done.

## Correction

2026-11-05, `wormhole-peer.py` and `pair-code.yml` are scripts and a workflow of podssh. Do not copy them into
podnet. Read whether `pod-testkit` or `pod-wormhole` of PodUtils/podcrates has the interop harness; when it
has not, write the harness in podnet (it is a CI file, no code of a crate).

2026-11-13, Nothing of this entry is done. No Python `magic-wormhole` is on this host, and the entry does not say to
install it from the network. A text between podnet and `wormhole send` can go now; a file or a directory waits for
the derivation of the key of `pod-wormhole` (T-103, Blocker). The stand-ins of `tests/transfer_harness/mod.rs` (a
mailbox and a TCP transit relay) serve the loopback tests; the workflow of this entry runs the server and the
relay of magic-wormhole in place of them.

2026-11-14, the text half (calls of the session, the owner is away). The Prove of the text half replaces the workflow
`wormhole-interop.yml` of the Approach: the test target `tests/wormhole_interop.rs`, and a step of the job `test` of
`.github/workflows/ci.yml` (a venv with `magic-wormhole==0.24.0` and `magic-wormhole-mailbox-server==0.8.0`; a skip line
fails the step). A new workflow would need its own runs; the job `test` already builds the binary.

```sh
python3 -m venv /tmp/wormhole
/tmp/wormhole/bin/pip install magic-wormhole==0.24.0 magic-wormhole-mailbox-server==0.8.0
PATH=/tmp/wormhole/bin:$PATH cargo test --test wormhole_interop
```

(1) The mailbox is the server of magic-wormhole (`twist wormhole-mailbox` on a free port of the loopback) when
`twist` is on the PATH, else the stand-in of `tests/transfer_harness/mod.rs`: the Python client takes its URL, and the
three tests pass with it too. (2) With no `wormhole` on the PATH, each test prints `skipping, no wormhole program on
the PATH` and passes, as the skip lines of `test_host`. (3) The text needs no transit: both ends run with no transit
relay and no listener. (4) The Python receiver gets the code in argv (a test host has no other user). (5) The packages
are pinned by version, not by hash: pip `--require-hashes` needs a hash for each package of the tree (Twisted,
autobahn and more), and a change of one of them would break the step with no change of podnet.
Measured: the version phase is sent inside `pod-wormhole` (`Wormhole::agree`), not in podnet. The plant of the
Prove ("a podnet that does not send the `version` phase") is a copy of `pod-wormhole` v0.41.0 with that send removed,
given with `cargo test --config "patch.'https://github.com/PodUtils/podcrates'.pod-wormhole.path='COPY'"`.
`wormhole receive` of Python takes the text of such a podnet sender (it does not wait for the version of the sender);
`wormhole send` of Python waits for the version of podnet, so the other two tests fail.
Left: a file and a directory between podnet and Python (T-103, Blocker: the transit key waits for `derive_key` of
`pod-wormhole`, PodUtils/podnet#535); the live step of 100 MiB through the public mailbox, transit and relay
(Approach 2).

2026-11-14, the file half (T-103, f23031f): a file and a directory go both ways between podnet and the Python
magic-wormhole: four new tests of `tests/wormhole_interop.rs` (see T-103, Done). The CI step runs them. Left: the live
step of 100 MiB through the public mailbox, transit and relay (Approach 2): the entry stays partial for it only.

2026-11-14, the stand-in mailbox (commit df08245): `pod_wormhole::standin` (the feature `standin`, a dev-dependency)
replaces podnet's copy of the mailbox in `tests/transfer_harness/mod.rs`; `Mailbox` there is a wrapper (its URL, the
moods of the closes, the nameplates of the AppID of the file transfer). The crate has no TCP transit relay, so
podnet keeps its stand-in relay in the same file. With the crate's stand-in: `cargo test --test transfer --test
transfer_relay --test transfer_piping`: 9, 4 and 3 passed; `cargo test --test cli -- transfer::`: 6 passed;
`cargo test --test wormhole_interop` with `wormhole` and no `twist` on the PATH: 7 passed at the stand-in.

2026-11-14, the live step (Approach 2; calls of a session, the owner is away). `.github/workflows/live.yml` has the
step "100 MiB by code through the mailbox, a transit relay and the podnet relay". A random file of 100 MiB goes from
podnet to podnet two times: (1) through the default mailbox of pod-services and a transit relay of pod-services, with
`--no-listen --piping none` at both ends (no direct hint and no piping server); (2) through the podnet relay with a
pair of the job (`podnet relay pair`, `podnet send --relay-pair NAME`), with `--transit-relay none` at both ends. The
receiver takes the mailbox of the sender's event `code` (`--mailbox`), against magic-wormhole issue #754. Each run
checks the SHA-256 of the received file and of the event `sent` against the SHA-256 of the file, and prints the time,
the rate and `via`. The code, the pair and its token get `::add-mask::`, and each log goes through `scrub` (each
secret replaced) before it is printed. The job `live` gets 60 minutes (it had 45). Checked here: `bash -n` of the
step and a YAML parse (`python3 scripts/check-workflows.py`: 0 faults). Commit 3654b05. A dry run here of the
script of the step (the debug binary, 5 MiB in place of 100 MiB, through the proxy of this host): transit 5.2 s via
`wss://relay.mw.leastauthority.com/`, podnet relay 3.9 s via `podnet relay <secret>`, mailbox
`wss://relay.magic-wormhole.io/v1`, the SHA-256 equal, no code in the output. The step itself runs only in a run of
`live` that the owner starts. The entry stays partial until that run passes.

## Done

2026-11-14, commit 061b172, the text half (the entry stays partial). `tests/wormhole_interop.rs`, the step
"Interop with the Python magic-wormhole (text)" of the job `test` of `.github/workflows/ci.yml`, `docs/transfer.md`
(With magic-wormhole), the llms files. With magic-wormhole 0.24.0 and magic-wormhole-mailbox-server 0.8.0 in a venv
of the scratchpad: `PATH=VENV/bin:$PATH cargo test --test wormhole_interop`: 3 passed, at the mailbox server of
magic-wormhole: `wormhole_interop_podnet_sends_a_text_to_python`, `wormhole_interop_python_sends_a_text_to_podnet`,
`wormhole_interop_a_wrong_code_fails_at_both_ends` (podnet exits 77, `wormhole send` fails). With `wormhole` alone on
the PATH (no `twist`): 3 passed at the stand-in mailbox. With no `wormhole`: 3 passed, each with the skip line. The
step of `ci.yml`, run by hand with bash `-eo pipefail`: 0 with the venv, 1 with no `wormhole` (the skip line).
`python3 -I scripts/check-workflows.py`: 0 faults. Plant (the version phase, see the Correction): the tests
`wormhole_interop_python_sends_a_text_to_podnet` and `wormhole_interop_a_wrong_code_fails_at_both_ends` failed (no end
in 60 s); `wormhole_interop_podnet_sends_a_text_to_python` passed. `sh scripts/agent/check.sh`: each step 0
(`cargo test --workspace`: 1946 passed, 0 failed, 120 targets). CI: no run; the step waits for a run of `ci.yml`.

CI: ci 43560703081 (with the step "Interop with the Python magic-wormhole": 7 passed, none skipped), deny 43560707016, secrets 43560710399 and live 43560713372 on c72c604 passed (GitHub #551).

CI: ci 43590942248, deny 43590945244, secrets 43590947996 and live 43590951009 on 9610316 passed (GitHub #554). The live step "100 MiB by code through the mailbox, a transit relay and the podnet relay" took 19 s: "transit: 100 MiB in 13.8 s (7.2 MiB/s), via relay tcp:transit.magic-wormhole.io:4001" and "podnet-relay: 100 MiB in 4.6 s (21.7 MiB/s), via podnet relay"; the SHA-256 of the received file and of the sender agreed with the source in both (the step checks both and passed).

2026-11-17: each part of the Approach is done: the interop tests of text, file and directory (the step of `ci.yml`),
and the live step of 100 MiB, which passed in live 43590951009 and in each live run of 2026-11-17 (for example
44059283697 on 3a09c01). The status is done.

# T-167: `net socksify`: route chosen destinations, not only the tailnet or all (GitHub #364)

**Source:** GitHub #364 (https://github.com/PodUtils/podnet/issues/364)
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The socks shim routes a stream `connect` to the front door only for `100.64.0.0/10` and
`fd7a:115c:a1e0::/48`, or for each connect with `PODNET_SOCKS_ALL=1` (`crates/podnet-vnet/shim/podnet-socks.c:356-374`).
A client with a hardcoded origin (`127.0.0.1:3000`, a fixed LAN address) needs only that address routed.
The abstract-name shim has no option to hand a chosen address to the SOCKS door.

## Premise

- `parse_config` reads `PODNET_SOCKS_PROXY`, `_LOG`, `_ALL`, `_MAX_FDS` (`crates/podnet-vnet/shim/podnet-socks.c:239-251`).
- `net socksify` prints a fixed environment (`src/cli/cmd/net/shim.rs:156-165`). `ShimOptions`
  (`crates/podnet-vnet/src/shim.rs:32-56`) has no hand-off list. `podnet-vnet.c:676` translates each IP of a virtual socket.
- The variable list is in `src/manual/facts.rs`. `docs/virtual-network.md` has no text on socksify
  (README.md:921 only), so item 4 of the issue needs a new section.
- Names are set by T-016 (`PODNET_SOCKS_*`).
- Not measured: the external shim of the issue.

## Approach

1. `PODNET_SOCKS_CIDRS` (CIDR or `ip:port`, comma list, fixed table). Keep the tailnet default.
2. `net socksify --cidr C` (repeatable) puts it in the printed environment.
3. `net shim --socks-route ADDR` with the front-door path, in `ShimOptions::environment`. Ship 1 and 3 together.
4. Log each route with `PODNET_SOCKS_LOG`.
5. Update `src/manual/facts.rs`; add the three-tier model to `docs/virtual-network.md`.

## Prove

```sh
cargo test --test shim_socks -- cidr_list_routes_only_listed
cargo test --test cli -- socksify_takes_cidrs
```

## Done

2026-11-09, commit 571d7b5. `PODNET_SOCKS_CIDRS` in `crates/podnet-vnet/shim/podnet-socks.c` (a fixed table of 32
routes: `tailnet`, `ADDR`, `ADDR/BITS`, `IPV4:PORT`, `[IPV6]:PORT`; the list replaces the tailnet default; each
route is logged with `PODNET_SOCKS_LOG`). `net socksify --cidr` (repeatable). `net shim --socks-route` and
`--socks-socket` give `PODNET_VNET_SOCKS` and `PODNET_VNET_SOCKS_ROUTES` (`ShimOptions::environment`); the vnet shim
sends a listed stream connect to the door. `src/manual/facts.rs` and `docs/virtual-network.md` section 5.5 (the
three tiers). `cargo test --test shim_socks -- cidr_list_routes_only_listed`: 1 passed (the IPv6 lines need an
AF_INET6 socket; this host has none, so they ran only in `vnet_shim_sends_a_socks_route_to_the_door`).
`cargo test --test cli -- socksify_takes_cidrs`: 1 passed. Tests added: `cidr_list_routes_only_listed`,
`vnet_shim_sends_a_socks_route_to_the_door`, `socksify_takes_cidrs`, `socks_routes_are_checked`.
`sh scripts/agent/check.sh`, `unshare -n -- cargo test --offline --workspace --no-fail-fast`,
`sh scripts/restricted-host.sh --no-fail-fast`: exit 0. Not measured: the external shim of the issue. CI: at the merge.

# T-168: A passwd shim for any client on a host with no `/etc/passwd` (GitHub #365)

**Source:** GitHub #365 (https://github.com/PodUtils/podnet/issues/365)
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

On a host with no `/etc/passwd`, `ssh` fails and `ssh-keygen` exits 0 and writes no key (`getpwuid`
fails). The preload `crates/podnet-vnet/shim/fakepwd.c` exists, but the only command is `net ts-shims`, named for
Tailscale and described only for Tailscale SSH.

## Premise

- `net ts-shims` already takes `--out --user --uid --gid --shell --json` and prints `LD_PRELOAD`
  (merged with an old value) and `SANDHOME_PASSWD` (`src/cli/cmd/net/shim.rs:167-208`,
  `crates/podnet-vnet/src/tailscale_ssh.rs:160-202`). It also writes `getent`, `id` and a compiled shim: more than a client needs.
- `docs/target-environment.md:146` names only the Tailscale shim for `getpwuid`. README.md:923 uses `ts-shims`.
  No doctor row names the silent `ssh-keygen`.
- `tools/ts-sshd.sh:118-128` uses the preload for `ssh-keygen`.
- Not measured: `ssh-keygen` on a host without passwd in this session.

## Approach

1. Add `net passwd-shim` as the name of the same code (`ts-shims` stays as an alias). No new build code.
2. Document the failure signature (silent exit 0 of `ssh-keygen`) in README and `docs/target-environment.md`.
3. `doctor`: one line when `/etc/passwd` has no entry for the uid.
4. Keep the name `SANDHOME_PASSWD` and the `LD_PRELOAD` merge.

## Prove

```sh
cargo test --test cli -- passwd_shim_prints_the_preload
sh -c 'podnet net passwd-shim --json | grep -q SANDHOME_PASSWD'
```

## Done

2026-11-09, commit 0c9d3ff. `podnet net passwd-shim` runs the code of `net ts-shims` (which stays): stdout has only
`export` lines (for eval) or one JSON object; `LD_PRELOAD` keeps an old value after the shim. `net doctor` has
the row `passwd entry for this uid` (`crates/podnet-vnet/src/doctor.rs` `passwd_probe`). README ("A user with no
passwd entry") and `docs/target-environment.md` give the silent exit 0 of `ssh-keygen`.
`cargo test --test cli -- passwd_shim_prints_the_preload`: 1 passed.
`sh -c 'podnet net passwd-shim --json | grep -q SANDHOME_PASSWD'` (the debug binary): exit 0. Tests added:
`passwd_shim_prints_the_preload`, `passwd_probe_names_the_shim`. `sh scripts/agent/check.sh`: exit 0.
Not measured: `ssh-keygen` on a host with no passwd entry. CI: at the merge.

# T-177: Router: `podnet route check`, a dry run of the rules (GitHub #375)

**Source:** GitHub #375 (https://github.com/PodUtils/podnet/issues/375)
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

T-098 has doors and rules with no way to ask "which member takes this flow" without traffic. mwan3 has such a simulator.

## Premise

- `src/warp/rules.rs:55-81` (`Action`: `reject` and `block` both parse), `Table::for_name`
  (:122 at `9c1fc4b`), `Table::for_ip` (:133 at `9c1fc4b`). The router rules do not exist (T-098).

## Approach

1. `route check --door D [--to HOST:PORT] [--proto tcp|udp]`: print the rule (position, pattern), the
   member or group, the seeded pick, the health row, the resolver. Exit 0 for an up member; exit 1 for
   `reject`, no member up, or a down member. No dial.
2. The check and the router share one function and one rules snapshot.
3. The output is the table of the test of the rule engine.

## Prove

```sh
cargo test --workspace -- route_check_agrees_with_the_router
```

## Start condition

T-097 and T-098 are done.

## Correction

2026-11-11: the dry run is a flag of `podnet route`, not a subcommand: `podnet route --config FILE --check
--to HOST:PORT [--door INDEX]`. `route` has no subcommands (T-100). The protocol (`--proto tcp|udp`) is not
read: the rules of T-098 match a host and a port only. The resolver is not printed: a name rule matches the
name, and the network resolves it. The health of a dry run is the state at the start (`up`): a dry run has
no probe of a running router.

## Done

2026-11-11, f56826c. `Router::plan` builds the router of the file with ways that only name each network (no
network up, no dial). `Router::up` and `Router::plan` share one build. `Router::decide(door, target)` gives
the rule, the network or the group, and the pick of the group with its health, from the rules snapshot of
the door (`RulesFile::rules`). The router dials with the same rules. `route --check --to` prints one row for
each door (door, listen, rule, way, member, health). It exits 0 when each door passes, 1 when a door
refuses the target or its group has no member up, and 64 for a bad `--to` or `--door`. Tests:
`route_check_agrees_with_the_router` (fake SOCKS5 networks record the dial; the test fails when `decide`
ignores the rules) and `route_check_picks_a_member_of_a_group`. Measured: the binary printed `reject` and
exited 1 for a domain of a `reject` rule, and exited 64 for `--door 5` of a file with 2 doors.

# T-180: Router: write-side control of the members (select, rotate, reconnect, interval) (GitHub #376)

**Source:** GitHub #376 (https://github.com/PodUtils/podnet/issues/376)
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

T-097 gives a read-only `route status`. An operator of an N-identity pool cannot pin a member, rotate
its identity, force a reconnect or change the probe interval without a restart, which drops each flow.

## Premise

- T-095 keeps one state directory for each identity. `warp rotate` and `--session-max-age` exist for one session.
- `STATS` is global (`src/warp/proxy.rs:119`). The loopback and credential gate is at
  `src/warp/proxy.rs:466-471`; the PIN gate is `crates/podnet-serve/src/gate.rs`.
- The WARP service limits new devices for each address (T-101 Premise; `docs/decisions.md`).

## Approach

1. A control listener with the same gate: `GET /route/status`, `POST /route/select`, `/route/rotate`,
   `/route/reconnect`, `PATCH /route/interval`. The JSON is the one of `route status --json`.
2. Rotate swaps make-before-break and reuses the state directory. Rate-limit and log each registration.

## Prove

```sh
cargo test --workspace -- route_control_rotate_reuses_the_state_dir route_control_needs_the_gate
```

## Start condition

T-095 and T-097 are done.

## Correction

2026-11-12: partial. The control side is done in the router; the proof with a real WARP identity waits for
the take of `pod-warp` (T-050).

* Approach 1: the control socket of T-097 (`control: unix:/PATH`, mode 0600) takes `POST /route/select`,
  `/route/rotate`, `/route/reconnect` and `PATCH /route/interval` (`src/router/control.rs`). The gate is the
  gate of the status socket: the mode of the socket, and a check of the user of the peer (the user of the
  router, or root); a peer that is not allowed gets 403 for a read and for each write. The router has no TCP
  control listener, so the loopback and credential gate of `src/warp/proxy.rs` and the PIN gate of
  `podnet-serve` do not apply. Each write answers with the status document (`route --status --json`).
  `route --control unix:/PATH` has the flags `--select GROUP=MEMBER|auto`, `--rotate MEMBER`, `--reconnect
  MEMBER` and `--interval SECONDS`. A pin is `Balance::pin`: a pinned member that is down refuses the flows.
* Approach 2: each network sits behind a `Swap` (`crates/podnet-core/src/network/swap.rs`), so a swap reaches
  each group, rule and door. A rotate and a reconnect bring up the new link, give it to the new flows, and
  end the old link after 30 s. `Ctx.state_dir` (the key `state_dir`, `DIR/NETWORK`) is the same for the first
  link and for each rotate. `Network::rotate` is the hook for an identity; its default is `up`. A rotate of a
  network keeps a gap of 60 s (429, exit 75) and each rotate and reconnect is logged on stderr.
* Left: a network of the registry has no identity, so a rotate there is a new link. WARP is not a network of
  the registry (`src/networks.rs`; `src/warp/` waits for `pod-warp`, T-050), so the rotate of a real WARP
  device with the state of T-095 is not proven. When `pod-warp` gives the WARP network, it implements
  `Network::rotate` over `Ctx.state_dir`; then add a test that two rotates register no new device on the edge
  stand-in of T-012.

2026-11-12, GitHub #476 (row E10-2) and #466 (row E0-6). The control socket of a link is a separate socket with one JSON object for each line (T-267, T-307). It follows the discipline of the router socket of this entry (mode 0600, a token, `SO_PEERCRED`). It does not share the HTTP paths.

## Done

2026-11-12, commit 31b74c0. Tests: `cargo test -p podnet --lib route_control` (3:
`route_control_rotate_reuses_the_state_dir`, `route_control_needs_the_gate`,
`route_control_select_and_interval`), `cargo test -p podnet-core --lib route_control_pin` (1),
`cargo test -p podnet-core --lib swap` (1), `cargo test -p podnet --test detach route_control_flags` (1: the
flags against a running router, exit 75 for a second rotate, 64 for an unknown member, 69 with no router).
With the state directory and the gate disabled, `route_control_rotate_reuses_the_state_dir` and
`route_control_needs_the_gate` fail; with the code, they pass. `sh scripts/agent/check.sh`: exit 0. CI: at the
merge. Not proven: the rotate of a real WARP device (see Left), and a flow that lasts past the 30 s drain of
the old link.

2026-11-13, done, the work of the handoff (the patch wip-warprouter), rebased on b1e2b80, commit 3855573. The WARP network implements `Network::rotate` over `Ctx.state_dir`:
it loads `state_dir/NETWORK/warp.json`, enrols a new MASQUE key for the stored device, saves the file and opens a session
with the new key. Tests: `route_control_rotate_of_a_warp_member_registers_no_new_device` (two rotates, one registration
on the edge stand-in), `warp_network_rotate_reuses_the_stored_device`. Not proven: a rotate against the real WARP edge.

# T-219: `podnet service install`: a hardened system unit (PodUtils/podcrates#35, A-N-11)

**Source:** PodUtils/podcrates#35 (cfb), ask A-N-11, routed by PodUtils/podcrates#40.
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

Ask A-N-11 (P1): "Install a connector as a system service: a hardened `systemd` system unit (own user, `EnvironmentFile` for `TUNNEL_TOKEN`, `LimitNOFILE` 70000, `NoNewPrivileges`, `ProtectSystem=strict`), a fixed state directory for `warp.json`, and no new WARP device at a restart."

## Premise

- Read: `crates/podnet-core/src/autostart.rs` writes a systemd user unit or a crontab line, with no root. It has no system unit and no own user.
- The library that renders and installs a unit is `pod-unit` (PodUtils/podcrates, T-102). It does not exist in a release. The unit text is code of that crate.
- Not read: how `warp.json` picks its directory (`src/warp/`, frozen for `pod-warp`).

## Approach

1. Take `pod-unit` with T-137 when it is released.
2. Add `podnet service install|remove|status NAME -- COMMAND`. It writes a system unit with: `User`, `EnvironmentFile` (mode 0600, the token), `LimitNOFILE=70000`, `NoNewPrivileges=yes`, `ProtectSystem=strict`, `StateDirectory`, `Restart=always`. `--print-unit` prints the text and writes nothing.
3. Set the state directory so that a restart reads the same `warp.json`. Test that a restart makes no new device.
4. Keep `podnet autostart` for hosts with no root.

## Prove

```sh
cargo test -p podnet-core --lib -- system_unit autostart
cargo test -p podnet --test cli -- service_print_unit_is_hardened autostart_with_cron_and_with_nothing
cargo todo check
```

## Correction

2026-12-03. `pod-unit` is released in PodUtils/podcrates `v0.87.0`, and podnet takes podcrates by that tag (T-638). The take of the crate is a step of this entry, not of T-137. Read: `crates/podnet-core/src/state.rs` (`candidates`) picks the state directory, so `warp.json`, from `PODNET_STATE_DIR`, else `$XDG_STATE_HOME`, `$HOME`, `$XDG_RUNTIME_DIR`, then `$TMPDIR/podnet-UID`. Under a unit of the system with `DynamicUser=yes` and `PrivateTmp=yes`, the last candidate is a new empty directory at each start: a restart would register a new WARP device. The unit sets `PODNET_STATE_DIR` to its `StateDirectory=`.

## Done

2026-12-03, commits a33ede72, 7ddde8a6, 7c13a537 and the documents after them (branch `pod-unit`). podnet takes `pod-unit` (`crates/podnet-core/Cargo.toml`, root `Cargo.toml`). `crates/podnet-core/src/autostart.rs`: the user unit, the crontab lines, the probe of the forms, the install and the removal are calls of `pod-unit` (`Unit`, `install::probe`, `install::install`, `install::remove`, `systemd::render`, `cron::lines`, `quote::sh_word`); podnet keeps the command line, the files `NAME.args` and `NAME.env`, the check of a binary in a cleared directory, the check that cron kept the line (issue 117), the start now of a cron entry, the hint of linger, and the removal of a crontab line of an older podnet. `crates/podnet-core/src/system_unit.rs` and `src/cli/cmd/service.rs`: `podnet service install|remove|status NAME -- COMMAND`, with `--user ACCOUNT`, `--write-path PATH`, `--print-unit` and `status --json`. The unit (`pod_unit::install::install_system`): `DynamicUser=yes` or `User=ACCOUNT`, `EnvironmentFile=/etc/podnet/NAME.env` (mode 0600, the token and a proxy password), `StateDirectory=podnet-NAME` with `PODNET_STATE_DIR=/var/lib/podnet-NAME`, `LimitNOFILE=70000`, `Restart=always`, each line of the hardening and `AF_NETLINK`. Exit codes: 77 with no root, 69 with no systemd or an unknown name, 64 for a secret in an argument, 78 for a binary under a home. `cargo test -p podnet-core --lib -- system_unit autostart`: 12 passed (`service_print_unit_is_hardened`, `service_install_keeps_no_secret_in_the_unit`, `an_install_is_refused_before_any_write`, `an_install_that_does_not_start_leaves_nothing`, `a_restart_of_a_warp_service_reads_the_same_identity`: with the fixed state directory the second start finds the `warp.json` of the first; with none it finds no identity, the fault of the ask). `cargo test -p podnet --test cli -- service_print_unit_is_hardened autostart_with_cron_and_with_nothing`: 2 passed. `cargo test -p podnet --bin podnet`: 104 passed. A new step of `live.yml`, "A hardened system service", installs a quick tunnel as a unit of the system on the runner. Not proven here: a start under systemd (this host has no systemd); the live step proves it at the merge. Asks of `pod-unit` (a COORD issue `(to podcrates)`): a field for the limits of a unit (`LimitNOFILE=` goes through `Hardening::add` now), `StartLimitIntervalSec=0` with `Restart=on-failure` (the render ties it to `restart.always`), and a read of the state of an installed unit (podnet reads the file and `systemctl show` itself).

2026-12-03, the fix after the first `ci` run: the runners check out under `/home/runner`, so `--print-unit` exited 78 there (`service_print_unit_is_hardened`). `crates/podnet-core/src/system_unit.rs`: `hidden_exe` gives the fault text; `install` refuses (78) as before; `render` does not check the place, and `src/cli/cmd/service.rs` writes the text as a warning line on stderr with exit 0. `cargo test -p podnet-core --lib -- system_unit`: 7 passed (`a_hidden_binary_is_a_warning_of_the_print_and_a_refusal_of_the_install`, a table of six paths). `docs/background.md` names the warning.

Confirmed on a runner: `live` 47069614376 (`df55b476`, 2026-12-03), the step "A hardened system service" passes: the unit starts under systemd.

2026-12-03, the second fix after `ci` 3342c207: on a runner (checkout under `/home/runner`), `service install web -- status`
with no root exited 78 (the place of the binary) before 77 (root), and `service_print_unit_is_hardened` failed.
`install` now checks root (77) and systemd (69) first, then the place of the binary (78): the first step that a user
must take comes first. Check: a copy of the binary under `/root`, as root with no systemd: exit 69. `cargo test -p
podnet-core --lib -- system_unit`: 7 passed.

# T-220: `relay node` as a system service, with no operator act (PodUtils/podcrates#35, A-N-12)

**Source:** PodUtils/podcrates#35 (cfb), ask A-N-12, routed by PodUtils/podcrates#40.
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** blocked

## Problem

Ask A-N-12 (P1): "Operator SSH with no inbound port: `relay node` as a system service for `127.0.0.1:22`, renewal of the pair with no operator act, and resume past 64 MiB and 12 h (T-087)."

## Premise

- The service needs T-219 (the unit). The renewal is T-161 (a step with this ask). The resume is T-087 (a step with this ask).
- The relay client is code of `pod-relay` (T-049). A feature there is not developed in podnet.

## Approach

1. After T-219: `podnet service install NAME -- relay node --target 127.0.0.1:22` runs the node under the system unit.
2. Test the three parts together on a fake relay: the node outlives a pair (T-161) and a session past the cap (T-087).

## Prove

```sh
cargo test -p podnet --test relay_reverse -- relay_node_service_outlives_pair_and_cap
cargo todo check
```

## Blocker

T-219 (`pod-unit`), T-161 and T-087 (`pod-relay`, PodUtils/podcrates). The entry is unblocked when these three are done.

# T-221: `podnet bench URL --json` (PodUtils/podcrates#35, A-N-15)

**Source:** PodUtils/podcrates#35 (cfb), ask A-N-15, routed by PodUtils/podcrates#40.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

Ask A-N-15 (P2): "A bench command, and a live step that runs it against podnet and `cloudflared` on the same runner."

## Premise

- Read: `podnet` has no `bench` command (`src/cli/mod.rs`). `tests/tcp_window.rs` measures a window, not a URL.
- The live step needs a Cloudflare test account and waits (`docs/decisions.md`, 2026-11-09, Test accounts).

## Approach

1. Add `podnet bench URL [--json] [--connections N] [--duration S]`. It sends requests through the chosen road and measures the latency (p50, p95, p99), the rate and the errors.
2. Print one stamped document with `schema` 1. Fix its keys with a test.
3. Test it against a local server of podnet (`serve`).
4. The live step in `live.yml` (podnet and `cloudflared` on one runner) starts when a test account exists.

## Prove

```sh
cargo test -p podnet --test commands -- bench_json_has_the_fixed_keys
cargo todo check
```

## Start condition

For the live step only: a Cloudflare test account exists (`docs/decisions.md`, 2026-11-09, Test accounts). The local part can start now.

## Correction

2026-11-11, steps 1 to 3 are done in commit 861ebc4 (`src/cli/cmd/bench.rs`). `podnet bench URL` sends GET
requests on `--connections N` (default 4) for `--duration S` (default 10) through the way out of the process:
`--egress SPEC`, `--proxy` or `--no-proxy` (the registry of networks, no host in the code). `--timeout S` limits
one request. A status below 400 is a good request. Any other status, or a failed request, is an error. The
document has the keys `schema`, `podnet`, `url`, `connections`, `duration_s`, `requests`, `ok`, `errors`,
`first_error`, `rate` (good requests for each second), `bytes` and `latency_ms` (`min`, `p50`, `p95`, `p99`,
`max`, nearest rank, `null` with no good request). Exit 0 when one request was good, else 1.
`bench_json_has_the_fixed_keys` and `bench_counts_http_errors` (`tests/commands.rs`) test it against
`podnet serve --local`. Not done: step 4, the live step in `live.yml` with `cloudflared` on one runner. It waits
for the Cloudflare test account. The keys are not in `docs/protocol.md` (the entry does not ask for it).

## Done

2026-11-27, commit `c1b97a2` (step 4). Neither `podnet tunnel --url` nor `cloudflared tunnel --url` needs a
Cloudflare account: both open anonymous `trycloudflare.com` quick tunnels against the same local
`scripts/origin-sink.py` origin. Added `scripts/live-bench-compare.sh` (verifies `cloudflared` `2026.11.2`
SHA-256 `56f13335143ec0e22772963290683a84a04114a35ec64cbc794a4d39ff9bb8cf`, masks `*.trycloudflare.com` hosts,
runs `podnet bench --json` against each tunnel, validates `schema == 1`, `requests > 0`, `errors == 0`, and
skips with `::warning::` on HTTP 429 / error 1015 quota per T-589) and wired it into `.github/workflows/live.yml`
(`Benchmark comparison, podnet vs cloudflared`). Verified with `shellcheck -s sh`, `python3 scripts/check-workflows.py`
(0 faults), and live execution on this VM (both quick tunnels opened and benchmarked side by side; quota warning
path verified live after Cloudflare per-IP 1015).

# T-236: `serve --ingress relay --detach` and `git serve --ingress relay --detach` report ready before the node is connected

**Source:** the live run 42937309964 at c0180cc, step "Git over SSH through the reverse relay".
**Category:** defect
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`git serve --ingress relay --detach` returned, and the `git push` 0.2 s later got: "the relay refused the
session to p-<hidden>: HTTP 503: reverse: node offline". The command reports its ready document before
`run_node` connects the node of the pair to the relay. `serve --ingress relay --detach` has the same order
(its live step hides it with `curl --retry`).

## Premise

- Read: `src/cli/cmd/git_serve.rs` and `src/cli/cmd/serve_relay.rs` call `detach::ready` before
  `run_node`; `node_once` (`src/relay_reverse.rs`) calls `detach::ready` when the relay has the socket of
  the node, and `ready` sends only its first call.
- `relay node --detach` reports ready at the connection: its live step has no race.
- `src/relay_reverse.rs` has 891 lines (the size allowlist): it can only shrink.

## Approach

1. `detach::ready_when_reachable(doc)`: hold the ready document of the command; the next call of `ready`
   (the connection of the node) sends it.
2. `serve` and `git serve` hold their document on the relay road.

## Prove

```sh
cargo test -p podnet-core --lib a_held_ready_document_goes_with_the_next_ready
cargo test -p podnet --test relay_reverse
```

The live step "Git over SSH through the reverse relay" passes.

## Done

2026-11-11, commit e6eda36 (`detach::ready_when_reachable`; `serve` and `git serve` on the relay road hold their
ready document until the node is connected). Tests: `a_held_ready_document_goes_with_the_next_ready`,
`cargo test -p podnet --test relay_reverse`. The live step "Git over SSH through the reverse relay" passed in
the live runs 43012672866 (25f615f), 43016924769 (52cd473) and 43021850166 (10a586c), with "SSH through the
reverse relay" and "File server through the reverse relay".


# T-242: Rules: warn when an earlier domain or cidr rule shadows a later one, and fail when the shadowed rule is a `reject` (GitHub #433)

**Source:** GitHub #433 (https://github.com/PodUtils/podnet/issues/433); donor review, tailsplit.md block 6
(idy/tailsplit at 0bd3a74, GPL-3.0-or-later)
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

Both rule engines of podnet (the `--rule` and `--rules` list of `podnet warp proxy`, and the rule list of
`podnet pod`) are first match wins. A broad `domain:` or `cidr:` rule before a narrow one makes the narrow
rule dead, with no message. When the dead rule is `reject`, the refusal that the operator wrote never
happens, and the flow goes through the action of the earlier rule. Example:

```text
domain:.example.com=direct
domain:admin.example.com=reject
```

`admin.example.com` matches the first line, so it goes direct. Check the table at load time and report each
shadowed rule with both positions. Make it an error for `reject`. The check that proves the fix: the same
file gives a start-up warning that names the second rule as shadowed by the first rule, and exit code 64 (the code of a bad
rule today) when the shadowed action is `reject` and the flag that allows it is absent.

## Premise

- Implement from the description, not from the donor source (the donor is GPL-3.0-or-later). The donor
  removes the order dependence by a sort. The issue does not propose that: first match stays.
- `src/warp/rules.rs:1-12` documents that the first rule that matches wins. `Table::build`
  (src/warp/rules.rs:100 at `9c1fc4b`) joins the flags and the file and compares nothing. `for_name`
  (src/warp/rules.rs:122-129 at `9c1fc4b`) takes `.find`.
- The pod rules: `select_chain` (`crates/podnet-netns/src/rules.rs:111-148`) is the same loop;
  `domain_matches` (`crates/podnet-netns/src/rules.rs:228-235`): `NAME` matches the name only, `.NAME`
  matches the name and each name under it.
- `warp proxy --check` is handled in `src/cli/cmd/warp/front.rs:27-49` (the flag `check: bool` is in the
  arguments of the command): it builds the table, prints each rule and exits 0, or 64 for a bad rule.
- By reading the loop, the example behaves as described. Not run: the timing of a file with 10 000 lines.
- T-177 (open, `podnet route check`) shows the match for one query and does not lint the table. T-098
  (partial) holds the router rules. T-156 and T-157 (done) are the pod `reject` action and the default
  action. No entry and no issue is about a shadowed rule.
- The WARP half (`src/warp/rules.rs`) is code that goes to `pod-warp` (T-050): a new feature there is not
  developed in podnet. It waits for the take, then a COORD issue (to podcrates) carries the ask. The pod
  half and the router rules stay in podnet.

## Approach

1. Add a pure function `shadowed(rules)` to `crates/podnet-netns/src/rules.rs`: for each pair `i < j` of
   rules of the same kind, report `(j, i)` when `covers(rule[i], rule[j])` and the actions differ.
   `covers` for domains: `.X` covers `X`, each name under `X`, and each `.Y` with `Y` equal to `X` or under
   `X`; `X` covers only `X`. For cidr: the prefix of `i` is not longer and the network bits are the same.
   A domain and a cidr rule never shadow each other. Expand `cidr:@FILE` to its prefixes first.
2. Print one line for each hit. It names the shadowed rule and the earlier rule that matches first. Use the
   number of the line of the file, and the position of the flag for the rules of the command line.
3. A shadowed rule with the same action is not reported (a harmless duplicate).
4. A shadowed `reject` is an error: exit 64, with the text that says to move the narrow rule above the
   broad one, unless `--allow-shadowed-rules` is given.
5. Run the lint in the load of the pod rules and of the router rules (T-098). Leave the WARP half for the
   take of `pod-warp`.
6. A table test in the shape of the donor: a list of (name, expected rule index) for each layout, run against
   the real lookup, so that the lint and the engine agree by construction.
7. Size: a pair loop costs time quadratic in the number of rules. Compare rules of the same kind only.
   Measure a generated file of 10 000 lines (time, machine, number of runs) before choosing the pair loop or
   a sort by prefix length or by label count.
8. Later and optional: `--rules-order specific-first`. First match stays the default.

## Decision

The exit code 64 and the flag `--allow-shadowed-rules` come from the issue. The check handles `domain:` and
`cidr:` only. It ignores the built-in refusals (loopback, link-local, `localhost`) and does not change the
order of evaluation.

## Prove

```sh
cargo test -p podnet-netns --lib -- shadowed_rule_is_reported shadowed_reject_is_an_error
cargo test -p podnet-netns --lib -- reversed_order_gives_no_report same_action_gives_no_report exact_rule_does_not_cover_a_subdomain
cargo test -p podnet-netns --lib -- rule_lint_agrees_with_the_lookup
```

The two-line file above gives the warning and exit 64. The reverse order gives no output.
`cidr:10.0.0.0/8=direct` before `cidr:10.1.0.0/16=reject` is reported and is an error.
`domain:example.com=direct` before `domain:www.example.com=reject` gives no output.

## Start condition

The pod half has none. The WARP half waits for the take of `pod-warp` (T-050).

## Correction

2026-11-11. The pod half and the router half are done. The WARP half is left: `warp proxy -r` and `--rules`
(`src/warp/rules.rs`, `Table::build`) get no lint, because that code goes to `pod-warp` (T-050). After the take,
call `podnet_netns::rules::shadow::check` from the table build, with the place `--rule N` or `FILE:LINE`, and write a COORD
issue (to podcrates) with the ask. The router file has no command flag yet: `RulesFile::open_with` takes
`allow_shadowed`, and the caller that builds the router from a command line (T-098) must pass the flag.

## Done

2026-11-11, commit e7ec95c. `crates/podnet-netns/src/rules/shadow.rs` holds the lint (`covers`, `shadowed`, `check`).
`podnet pod -r` warns for a shadowed rule and exits 64 for a shadowed `reject`; `--allow-shadowed-rules` makes it a
warning. The router file (`routes::parse_with`, `RulesFile::open_with`) does the same, with the line numbers of the file.
Tests: `shadowed_rule_is_reported`, `shadowed_reject_is_an_error`, `reversed_order_gives_no_report`,
`same_action_gives_no_report`, `exact_rule_does_not_cover_a_subdomain`, `rule_lint_agrees_with_the_lookup`,
`pod_args_shadowed_reject_is_an_error`, `router_shadowed_reject_is_an_error`. With `covers` forced to false, 3 of the
first 6 failed. Time of 10 000 rules (debug build, 4 cores, 1 run): 17 ms for domains, 92 ms for prefixes (an index by
label and by prefix, not a pair loop). Not proven: the WARP half; a prefix file of 1 000 000 lines; the
exit code 64 of the real binary (the test calls `parse_args`). `check.sh`: fmt, clippy, record, size, doc, layers 0; test:
the shim tests `shim_datagram_of_another_user_is_dropped` and `the_shim_takes_the_same_user_only` fail with
"Permission denied" (user switch in this sandbox; not run on old code), each other test passes.

2026-11-11, dc5d221: the router half has its switch. A door of the router file (T-100) takes
`allow_shadowed_rules: true`, as `pod --allow-shadowed-rules`: the file then loads with a shadowed `reject`,
with the warning. Test: `route_door_shadowed_reject_needs_the_key`. Left: the WARP half (after `pod-warp`).

2026-11-17, the commit of this line: the WARP half. `podnet::warp::rules::build` gives `pod-warp`'s `Table::build` the lint
of podnet (`podnet_netns::rules::shadow::check` over the matchers of the table) in place of `NoLint`. `warp proxy` takes
`--allow-shadowed-rules`; `--check`, the start and the reload of `--rules-file` use it (a reload with a shadowed `reject`
keeps the rules before). `docs/warp.md` says so. Tests (`cargo test -p podnet --lib warp::rules::`):
`warp_shadowed_reject_is_an_error`, `warp_shadowed_rules_with_the_flag_or_another_order_load`,
`warp_shadowed_reject_in_the_file_names_its_line`. With `NoLint` in place of the lint, 2 of the 3 fail.


# T-251: Transfer: the hosted magic-wormhole mailboxes on 443 as the default, with a choice that the code carries

**Source:** `docs/research/podnet/hosted-relays.md` (2026-11-11); the owner, 2026-11-11 (`docs/decisions.md`,
Relays and mailboxes).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`podnet send` and `receive` (T-105) need a mailbox that a proxy-only host reaches. The public mailbox of
magic-wormhole answers WSS on TCP 443 (`wss://relay.magic-wormhole.io/v1`, the default of its Python client
since 2026-05-13), and Winden runs a second one. podnet names neither.

## Premise

- Probed on 2026-11-11 from a proxy that allows only TCP 443: both mailboxes answer. Read: the operator of the
  first is one person ("free until volume or abuse makes it infeasible").
- podnet names no host of another party in its code: the hosts are facts of `pod-services` (PodUtils/podcrates).

## Approach

1. Read the mailboxes from `pod-services`: the magic-wormhole mailbox first, Winden second, podnet's own mailbox
   server (`relay serve --mailbox`) when the owner runs one.
2. The sender picks the mailbox; the code word carries a short id of it, so that the receiver uses the same one.
3. Read magic-wormhole issue #754 (different mailboxes for one nameplate) before the default ships.

## Prove

```sh
cargo test --workspace -- transfer_mailbox_choice_rides_in_the_code transfer_mailbox_falls_back
```

## Start condition

T-102 is done (the mailbox client of `pod-wormhole`).

## Correction

2026-11-13, Step 2 is replaced (the lead's agent; `docs/decisions.md`, 2026-11-13, The transfer layer): the code
carries no id of its mailbox, so that a code of magic-wormhole works as it is. The sender takes the first mailbox
that answers (`pod_wormhole::opened`); the receiver looks for the code at each mailbox in order
(`pod_wormhole::joined`: a mailbox that lists the nameplate has the giver, one that lists others has not, at one
that lists none the receiver waits 10 s for the giver). The Prove's `transfer_mailbox_choice_rides_in_the_code` is
`transfer_mailbox_choice_is_found_by_the_receiver`. Step 3: magic-wormhole/magic-wormhole#754 (read 2026-11-13;
open, no comment): two clients of the public mailbox can reach two instances that do not share their mailboxes;
then the receiver finds nobody (69). `docs/transfer.md` says so, and gives `--mailbox` as the way out. podnet's own
mailbox server waits for PodUtils/podcrates T-215.

2026-11-14, the transit relays (calls of the session, the owner is away; commit df08245). podcrates v0.42.0 adds
`magic-wormhole-transit` (TCP, port 4001) of the kind `transit` to `pod-services`. Its URL is `tcp://HOST:4001`
(`Endpoint::url`), which `Relay::parse` refused before: the take (654c0f1) dropped the relay from
`default_relays` with no line. `Relay::parse` now takes `tcp://HOST:PORT` as well as `tcp:HOST:PORT`, and refuses a host
with a `/`. The default relays are the services of the kind `transit` in their order: Least Authority's WebSocket
relay, then the TCP relay of magic-wormhole. `cargo test -p podnet --lib -- wormhole_rendezvous`: 2 passed
(`wormhole_rendezvous_the_mailboxes_come_from_the_flags_the_variable_or_pod_services` checks one relay for each
transit of `pod-services`, a TCP one among them, and `tcp://`). Plant: with the old `tcp:` prefix alone, the test
failed (one relay for two transits). `docs/transfer.md` (The transit) says so.

## Done

2026-11-13, commit d5c38c1. `transfer::default_mailboxes` reads the services of the kind `mailbox` of
`pod-services` in their order (the public mailbox of magic-wormhole, then Least Authority's), and
`transfer::default_relays` the kind `transit`. `cargo test --workspace -- transfer_mailbox_choice_is_found_by_the_receiver
transfer_mailbox_falls_back`: both passed (a dead first mailbox; a sender at the second mailbox, found by the
receiver after the first, whose nameplate it released).

# T-252: Transfer: a piping-server relay as a transit carrier of last resort

**Source:** `docs/research/podnet/hosted-relays.md` (2026-11-11).
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

The public transit relay of magic-wormhole is on TCP 4001 only. Two proxy-only hosts have no direct path and
no transit relay that they both reach. A piping-server relay carries an HTTPS byte stream on 443 between two
peers (GET and PUT on one path), and it crossed the proxy of this sandbox end to end.

## Premise

- Probed on 2026-11-11: `ppng.io` and `piping.onrender.com` (piping-server 1.12.9) answer on 443. No terms are
  published for them. The server is MIT, so the owner can host one.
- The transit layer encrypts each record with the transit key: the relay reads no plain text.

## Approach

1. Add a transit carrier "piping": the path is derived from the transit key; the sender PUTs, the receiver
   GETs, each in chunks that a buffering proxy passes.
2. Use it only when no direct path and no transit relay works, and let the user turn it off.
3. Test against a local piping-server.

## Prove

```sh
cargo test --workspace -- transit_over_piping_server
```

## Start condition

T-103 is done (the transit of `pod-transit`).

## Correction

2026-11-13, Nothing of this entry is done. The transit is now in podnet (`src/transfer/connect.rs`, T-103): a carrier
"piping" is one more dial in `connect::connect` and one more kind of hint (`piping-v1`, the words of
PodUtils/podcrates T-214). The piping servers are services of the kind `piping` of `pod-services` (`ppng-piping`,
`onrender-piping`). What is left: the PUT and the GET in chunks through the way of podnet, the path of the transit
key, the switch to turn it off, and a local piping-server for the test.

2026-11-13, calls of the work (the owner is away):

- The hint is `piping-v1` with `url`, and the base path is the first 32 hex digits of HKDF-SHA256 of the transit key with the info `podnet piping path v1`: the words of PodUtils/podnet#452 (PodUtils/podcrates T-214). A client of magic-wormhole ignores the kind; `Hint::from_json` of podnet ignores a kind that it does not know.
- #452 says "the sender PUTs, the receiver GETs". The transit needs the bytes of the receiver too (its handshake and its ack), so each end PUTs its bytes and GETs the bytes of the other end: the sender at `/BASE/s/N`, the receiver at `/BASE/r/N`, N from 0. The bytes go in numbered pieces of at most 256 KiB, not in one stream: the fact `streams-request-body = false` of `onrender-piping` in `pod-services` (the body reaches the GET only at the end of the request). An empty piece ends the bytes of an end.
- The servers: each end gives a hint for each of its servers; the two ends use the first server of the sender that the receiver names too. With no server in the two lists, the transfer does not use a piping server. The CLI takes the services of the kind `piping` of `pod-services` (`ppng-piping`, `onrender-piping`), or `--piping URL` (repeated) and `PODNET_PIPING` (commas); `--piping none` turns it off (step 2 of the Approach). The library (`Settings::new`) has no server: a caller names its servers in `Settings::piping`.
- The last way: the dial starts 6 s (3 times `RELAY_DELAY`) after the other hints when a direct hint, a transit relay or the podnet relay exists, else at once.
- A request has a bound of 60 s; a time-out goes again with no count (the other end did not send its piece yet). Five other failures in a row (an error, a status that is not 2xx) end that direction; a write then fails with `BrokenPipe`.
- The code is podnet's own (`src/transfer/piping.rs`) over the HTTP client of `pod-proxy` with the dial and the TLS of the way of the transfer. `pod-piping` (PodUtils/podcrates T-032) does not exist at v0.40.0. No new dependency.
- The Prove's filter names the tests: `cargo test --workspace -- transit_over_piping_server`.

## Done

2026-11-13, commit 43722b5. `src/transfer/piping.rs` (new: `common`, `base`, `open`, the stream `Piped`), `Hint::Piping` and `PIPING` in `src/transfer/messages.rs`, the dial of the piping server in `connect::connect` and its hints in `connect::prepare`, `Settings::piping`, `transfer::piping` and `transfer::default_piping` in `src/transfer/mod.rs`, the ability `piping-v1` of both ends, `podnet send|receive --piping URL` and `PODNET_PIPING` (`src/cli/cmd/transfer.rs`, `src/manual/facts.rs`), `docs/transfer.md` (A piping server: a podnet extension; the piping server sees only the sealed records), `README.md`, `llms-full.txt`.
`cargo test --workspace -- transit_over_piping_server`: 6 passed: the unit tests `transit_over_piping_server_the_base_path_is_hkdf_of_the_transit_key`, `transit_over_piping_server_the_server_is_the_first_of_the_sender_that_both_name`, `transit_over_piping_server_the_hint_is_its_own_kind`, and `tests/transfer_piping.rs` (new; a stand-in piping server on 127.0.0.1 that gives the body of a PUT to the one GET on its path), three runs in a row: `transit_over_piping_server_when_no_other_way_works` (no listener and no relay at the two ends: 700,001 bytes land with the SHA-256 of the sender, `via` is `piping URL` at both ends, at least 4 pieces of the sender, each piece at most 256 KiB, each path under one base of 32 hex digits, no plain mark of the file in any body), `transit_over_piping_server_waits_behind_a_direct_hint` (the receiver listens: the direct way wins and the piping server gets no request), `transit_over_piping_server_needs_a_server_that_both_ends_name` (the receiver names no server: 69 at both ends, no request). `cargo test --test transfer`: 9 passed; `cargo test --test transfer_relay`: 4 passed.
Plants: with the dial of the piping server off in `connect::connect`, `transit_over_piping_server_when_no_other_way_works` failed; with `common` that takes the first server of the sender alone, `transit_over_piping_server_needs_a_server_that_both_ends_name` failed. `sh scripts/agent/check.sh`: each step 0.
Not proven: a real piping-server (1.12.9) and a buffering proxy (the live step, T-253 and T-106); a transfer of more than 1 MiB through it; the loss of a piece between the answer of its PUT and the end of its GET (the transfer then stops at the bound of the transit).

CI: ci 43521791090, deny 43521797247, secrets 43521803788 and live 43521809728 on 3061c7c passed (GitHub #542).

# T-253: Live: probe the hosted mailboxes and relays from a proxy-only runner

**Source:** `docs/research/podnet/hosted-relays.md` (2026-11-11).
**Category:** measurement
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The facts of the hosted services rest on one probe from one sandbox. A service can go away (one of them is
a personal server). Nothing watches them.

## Premise

- `live.yml` runs on a GitHub runner; a step can drop all egress but TCP 443 through a local CONNECT proxy.

## Approach

1. Add a live step: through a CONNECT proxy that allows only TCP 443, open the magic-wormhole and Winden
   mailboxes (a WSS hello), a piping-server stream, and an n0 iroh relay (HTTPS 200).
2. Print one line for each service; a failed service warns and does not fail the run (the services are not
   podnet's).

## Prove

```sh
python3 scripts/check-workflows.py
```

The step prints a line for each service in a run of `live`.

## Start condition

None.

## Done

2026-11-11, commit 614740c. The script `scripts/ci/probe-hosted.py` (python3 standard library only) opens each
mailbox (WebSocket upgrade, then the `welcome` message), a piping-server stream (PUT and GET of 32 random
bytes on a random path; the bytes are compared) and one n0 iroh relay (HTTPS 200 on `/`). It prints one line
for each service: name, ok or fail, ms, reason. A failed service prints `::warning::`; the exit code stays 0.
`live.yml` has the step "Hosted mailboxes and relays through a proxy for TCP 443 only". It starts
`scripts/connect-proxy.py` with a new fourth argument (the allowed ports, here 443). The proxy answers 403 to
any other port and logs it with the prefix `denied `; the step fails if one such line exists.
`python3 scripts/check-workflows.py`: 0 faults. Hand run in the sandbox (proxy of the sandbox):
wormhole-mailbox ok 430 ms; winden-mailbox ok 857 ms; piping-ppng ok 1330 ms; piping-onrender ok 986 ms
(13018 ms in an earlier run); iroh-relay (`use1-1`) ok 326 ms. `euw1-1.relay.n0.iroh.link` gave 502 here, so
the script uses `use1-1`. The local proxy with port 443 only gave 200 for port 443 and 403 for port 8443.
Not proven: the run of the step on a GitHub runner; the first run of `live` after the merge proves it.

# T-327: Router: add and remove a door and a network while the router runs (N-1)

**Source:** PodUtils/podcrates#125 (podswarm), ask N-1.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

podswarm runs `podnet route` as a child, with one door for each policy and member set. It asks for calls on the
control socket that add and remove a door and a network while the router runs, with the bytes and the flows of each
door. Acceptance: a test adds a door, sends a flow through it, reads its counters and removes it, with no restart;
the flows of the other doors go on.

## Premise

- The control socket of `podnet route` (`control: unix:/PATH`) has `--select`, `--rotate`, `--reconnect`,
  `--interval`, `--status` and `--metrics` (`docs/router.md`, "Control"). It cannot add or remove a door or a network.
- The meter counts bytes and flows for each member (`crates/podnet-core/src/network/meter.rs`), not for each door.

## Approach

1. Add the verbs `add-door`, `remove-door`, `add-network` and `remove-network` to the control socket. A door takes the
   keys of a door of the router file. A network that a door or a group uses cannot be removed (exit 64).
2. Count the bytes and the flows of each door; `--status` and `--metrics` show them.
3. A removed door stops its listener; its open flows end at their own end.

## Decision

The lead (2026-11-13): an ask of a new product of PodUtils (podswarm) is P3, after podnet's own work. The ask has a
fallback in podswarm, and no milestone of podswarm waits for it. The owner can rule otherwise.

## Prove

```sh
cargo test --test router_control -- door_add_remove
```

## Done

2026-11-13, commit 361060d. The control socket of `podnet route` has the verbs `add-door`, `remove-door`,
`add-network` and `remove-network` (`src/router/change.rs`, `src/router/live.rs`), and `podnet route --control` has
the flags `--add-door`, `--remove-door`, `--add-network` and `--remove-network`. A door takes the keys of a door of the
file, as JSON or as YAML. A network of the file or an added network can be removed when no group, door or guest uses
it; else the answer is 409 and the exit code is 64. Each door counts flows, open flows and bytes
(`src/router/door_stats.rs`); `--status` and `--metrics` show them (`podnet_route_door_*`). A removed door stops its
listener; its open flows and the flows of the other doors go on. `cargo test --test router_control`: 3 passed
(`door_add_remove`, `network_add_remove`, `route_control_flags_add_and_remove`). With the verb `add-door` disabled,
`door_add_remove` fails (404). `sh scripts/agent/check.sh`: exit 0. Not proven: a door with a `dns` key added at run
time (the DNS bind error shows in the log, not in the answer); a flow through a `rules` door over an added network.

# T-328: Router: rules by port, also on the loopback (N-2)

**Source:** PodUtils/podcrates#125 (podswarm), ask N-2.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

podswarm asks for the rules `tcp:HOST:PORT=WAY` and `port:N=WAY`, also for `127.0.0.1`. Acceptance: with
`tcp:127.0.0.1:5432=home`, a connect to `127.0.0.1:5432` goes to the way `home`; a connect to another loopback port
does not.

## Premise

- A rule of a door is `domain:NAME=WAY`, `domain:.NAME=WAY`, `cidr:NET=WAY` or `cidr:@FILE=WAY`, or `reject`
  (`docs/router.md`, "Doors"). No rule matches a port. `cidr:127.0.0.1/32` matches each port of the loopback.

## Approach

1. Add `port:N=WAY` (a port or a range `N-M`) and `tcp:HOST:PORT=WAY` (`HOST` is a name or an address) to the
   rules reader of the router and of the pod. The shadow check covers them.
2. Test the acceptance case, and a rule of a port that a `cidr` rule shadows.

## Decision

The lead (2026-11-13): an ask of a new product of PodUtils (podswarm) is P3, after podnet's own work. The ask has a
fallback in podswarm, and no milestone of podswarm waits for it. The owner can rule otherwise.

## Prove

```sh
cargo test --workspace -- rules_port
```
## Correction

2026-11-13: podcrates takes the ask as its entry 475 (P3, PodUtils/podcrates#126): `RuleMatch::Port(lo, hi)` and
`RuleMatch::Tcp(host, port)` in the rules reader of `pod-warp`, with the acceptance test of podswarm. podnet changes
`shadow.rs` with the take of the tag that has it.

2026-11-13: the port rules are in `pod-warp` at podcrates `v0.38.0` (taken, c65090d): the block is gone. The doors and the
pods of podnet read the frozen `crates/podnet-netns/src/rules.rs`, not `pod-warp`'s reader: the work moves them onto
`pod_warp`'s `Table` and `RuleMatch` (the freeze of that file ends with it), and changes `rules/shadow.rs` for the kinds
`port:` and `tcp:`.

## Done

2026-11-13, commit 163ab15. The doors, the router and the pods read the matcher of `pod-warp`
(`pod_warp::rules::matcher`): `crates/podnet-netns/src/rules.rs` re-exports `RuleMatch`, `Net`, `TcpHost`,
`load_nets`, `domain_matches` and `in_cidr`, and keeps only the action, the rule and `select_chain`. This ends
the freeze of that file (the file of `pod-warp`): there is one reader. A CONNECT passes its port to
`RuleMatch::matches`; a datagram flow passes `None` (`select_chain_udp`, `Matcher::matches_datagram` of
`podnet-core`, used by the UDP flows of a router guest). `Rule.matcher` is an `Option` (`None`: the rule of
`--default-action reject`). `rules/shadow.rs` covers `port:` and `tcp:`: a `cidr:` or `domain:` rule covers a
`tcp:` rule of an address or a name it contains; a port range covers a port or a smaller range in it; `tcp:` covers
the same `tcp:`. The old rules files load unchanged (`domain:` and `cidr:` kinds are the same code as `pod-warp`).
Docs: `docs/router.md`, `docs/pods.md`, `crates/podnet-netns/README.md`, the help of `-r`, `llms-full.txt`.
Tests: `rules_port_router_door_sends_a_loopback_port_to_its_way` (`src/router/tests.rs`: `tcp:127.0.0.1:5432=home`
goes to `home`, `127.0.0.1:5433` does not), `rules_port_tcp_rule_picks_the_way_of_a_loopback_port` (door of a
pod), `rules_port_rules_match_the_port_of_the_target`, `rules_port_pod_rule_matches_the_port_of_the_target`,
`rules_port_shadow_check_covers_port_and_tcp_rules`. With the port forced to `None` the door and the
`select_chain` tests fail. Not proven: a `seccomp` pod with `--loopback-rules` end to end with a program; the
`netns` backend with a `tcp:` rule.

# T-329: `podnet exit --stdio`: a SOCKS5 exit on stdin and stdout (N-3)

**Source:** PodUtils/podcrates#125 (podswarm), ask N-3.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

podswarm asks for a SOCKS5 server on stdin and stdout, with UDP ASSOCIATE, so a machine of a run can be the exit
over any road (ssh, `exec:`) with no listener. Acceptance: a test sends a UDP datagram through the exit on stdio and
reads the answer; a TCP connect through it works.

## Premise

- The SOCKS5 server of podnet is the front door (`crates/podnet-netns/src/frontdoor.rs`, `socks.rs`); UDP ASSOCIATE
  needs a UDP socket next to the TCP control connection, which a pipe does not have.
- T-291 (a SOCKS5 service at a peer) runs the front door on a stream of a link.

## Approach

1. One stdio stream carries one SOCKS5 session: CONNECT is the stream itself. For UDP ASSOCIATE, use the frames of
   `pod-proxy` UDP over a stream (a length before each datagram), as the relay roads do, and say so in the help.
2. Or reuse T-291: `podnet exit --stdio` is the `socks5` service of a link on the stdio carrier. Choose by what T-291
   builds; write the choice in a Correction.

## Decision

The lead (2026-11-13): an ask of a new product of PodUtils (podswarm) is P3, after podnet's own work. The ask has a
fallback in podswarm, and no milestone of podswarm waits for it. The owner can rule otherwise.

## Prove

```sh
cargo test --test exit_stdio
```

## Done

2026-11-13, commit 5df0bb2. `podnet exit --stdio` serves one SOCKS5 session on stdin and stdout with no listener
(`src/exit_stdio.rs`, `src/cli/cmd/exit.rs`). It reuses the door (`Door::with_udp_in_stream`,
`door::udp::in_stream`): CONNECT is the stream; UDP uses the command 0x83 of `pod-proxy` with a frame (2 bytes of
length, a SOCKS5 UDP datagram) on the same stream; UDP ASSOCIATE (3) gets 0x07. The frame is in
`docs/proxies.md`, "Exit on stdio". Choice of the Approach: step 1 (the frames of `pod-proxy`), because T-291 has no
UDP yet. UDP leaves from the host when the process has no proxy; with a proxy it gets 0x07. Tests:
`cargo test --test exit_stdio` (`exit_stdio_connects_tcp`, `exit_stdio_carries_udp_in_frames`,
`exit_stdio_refuses_udp_associate`, `exit_stdio_ends_with_stdin`), `exit_stdio_serves_connect_and_refuses_associate`,
`front_door_udp_in_stream_carries_frames`, `front_door_udp_in_stream_replies_for_a_door_that_refuses`. Without
`with_udp_in_stream` the UDP test fails (the reply is 0x07). `sh scripts/agent/check.sh`: exit 0. Not proven: UDP to
IPv6 (the socket is IPv4), a client of podswarm.

# T-338: `podnet send --words N`: the count of words of a code

**Source:** the Correction of T-105 (2026-11-13, item 3: no `--words N`, an ask for podcrates); podcrates v0.42.0
(PodUtils/podcrates#145): `Config::words` of `pod-wormhole`, 2 to 8 words.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The Approach of T-105 names `podnet send --words N`. The command has no such flag: `pod-wormhole` before v0.42.0
made each code with 3 words (`pod_wormhole::WORDS`). magic-wormhole gives `--code-length N`.

## Premise

- Read in podcrates v0.42.0: `pod_wormhole::Config::words` is the count of words of a new code;
  `phrase::check_words` takes `WORDS_LEAST` (2) to `WORDS_MOST` (8), else `Failed::Mine`. A taker reads the count from
  the code.
- `src/cli/cmd/transfer.rs` makes the settings with `pod_wormhole::Config::new` (3 words).

## Approach

1. Add `--words N` to `podnet send`: a clap range of `WORDS_LEAST` to `WORDS_MOST`, so that a count out of range is a
   usage error (64) before any mailbox. Default `pod_wormhole::WORDS`.
2. Set `Config::words` of the settings. `podnet receive` needs no flag.
3. Write the flag in `docs/transfer.md`.

## Prove

```sh
cargo test --test cli -- transfer::send_words_sets_the_length_of_the_code
```

A code of 2 words and one of 8 words go from a sender to a receiver at the stand-in mailbox; `--words 0`, `1` and
`9` exit 64 and make no nameplate. With the line that sets `Config::words` removed, the test fails.

## Done

2026-11-14, commit 6034277. `src/cli/cmd/transfer.rs` (`--words N`, default 3), `docs/transfer.md`, the llms files.
`cargo test --test cli -- transfer::send_words_sets_the_length_of_the_code`: passed (a code of 2 words and one of 8
words, each with its text at the receiver; `--words 0`, `1` and `9` exit 64 with no nameplate). Plant: with the line
that sets `Config::words` replaced by `let _ = args.words;`, the test failed (`tests/cli/transfer.rs:279`, a code of 3
words). `cargo test --test cli -- transfer::`: 6 passed. `sh scripts/agent/check.sh notest`: each step 0.

CI: ci 43560703081 (with the step "Interop with the Python magic-wormhole": 7 passed, none skipped), deny 43560707016, secrets 43560710399 and live 43560713372 on c72c604 passed (GitHub #551).

# T-633: route: add and remove a guest wire at run time over the control socket, one socket for each guest (GitHub #805)

**Source:** GitHub #805 (the owner, 2026-11-28), requirement 1 and acceptance criterion 1.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

`podinit box up` and `podinit box rm` make and remove `podvm` boxes on a running host. `podnet route` wires its guests
at the start only, so a new box needs a restart of the router, and the restart drops the connections of each other box.
The ask: "`POST /route/add-guest` and `POST /route/remove-guest` (plus `GET /route/guests`) on `podnet route`'s control
socket with per-guest policy (`guest_id`, `socket_path`, `allow_domains`, `allow_cidrs`, `host_gateway_pinhole`)", and
"multi-guest `unix:` SEQPACKET accept loops so each `podvm` box attaches to its own isolated per-box socket with zero
shared egress socket". Acceptance: "`add-guest` attaches a second box and `remove-guest` detaches it while an active TCP
stream on the first box stays open with zero packet loss."

## Premise

- Read: `src/router/control.rs` has the verbs `add-door`, `remove-door`, `add-network` and `remove-network`, and no
  verb for a guest. `src/router/guest.rs` reads the guests from the file of the router (`guests:` with `wire`, `net`,
  `via`, `rules`, `mtu`).
- Not read: how `src/router/guest/pump.rs` and `src/router/guest/wire.rs` start and stop a wire, and whether a
  `unix:` wire accepts more than one peer. The first step of the work is to read them.
- Not measured: anything. The policy keys of the ask are T-634.

## Approach

1. Add `add-guest`, `remove-guest` and `GET /route/guests` to the control socket, with the keys of a guest of the file
   (as `add-door` takes the keys of a door). `remove-guest` stops the pump of that wire only.
2. One `unix:` SEQPACKET socket for each guest; no socket is shared between two guests.
3. A test: two guests on one router; a TCP stream of the first stays open, with no lost byte, while the second is added
   and removed.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-03, commit ca1aa11. `src/router/guest/hot.rs` (the registry of the guests, `add-guest`, `remove-guest`,
`open_guests`), `src/router/control.rs` (`GET /route/guests`, `POST /route/add-guest`, `POST /route/remove-guest`;
a body of up to 64 KiB), `src/router/guest.rs` (the key `name`, the checks of a guest in one function),
`src/router/guest/pump.rs` (the writer task of a pump stops when the pump drops), `src/cli/cmd/route.rs`
(`--add-guest`, `--remove-guest`, a line for each guest in the state), `docs/router.md`, `llms-full.txt`. A guest
takes the keys of a guest of the file. Each guest has its own wire and its own pump; a `unix:` wire is its own
`SOCK_SEQPACKET` socket, and two guests cannot have the same wire or name (409). The ask names `guest_id` and
`socket_path`: they are the keys `name` and `wire`.

The Prove named `cargo test --bin podnet router::guest`; the tests of `src/router` are in the library target, so the
Prove is now `--lib`. `cargo test --lib router::guest`: 19 passed, among them
`guest_wires_add_and_remove_keep_the_stream_of_another_guest` (a stream of 2000000 bytes of the first guest runs
while a second guest is added, carries a flow and is removed; each byte comes back in order; the flow of the
second guest ends) and `guest_wires_add_and_remove_refuse_with_a_code` (11 refusals: 400, 404, 409; a GET only for
`/route/guests`). Plant: with `remove-guest` changed to stop the pump of each guest, the first test failed (the
writer of the first guest had no result in 60 s). `cargo test --test router_control`: 4 passed
(`route_control_flags_add_and_remove` adds and removes a guest with the flags; exit 64 for the same wire twice).
`cargo test --lib router::`: 80 passed. The guest of a removed wire gets no RST for its open flows: its link is
gone.

# T-634: route: the policy of a guest wire: fake-IP DNS with domain rules, the default blocks, and a host-gateway pinhole (GitHub #805)

**Source:** GitHub #805 (the owner, 2026-11-28), requirements 2 to 4 and acceptance criteria 2 and 3.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

The ask for the guest wires of `podnet route`:

- "a lightweight fake-IP DNS interceptor on Guest Wires so `domain:` allow/deny lists (e.g., `api.github.com:443`,
  `registry.npmjs.org:443`) work cleanly without trusting client IP literals, and refuse raw IP-literal connections
  when `egress = restricted`."
- Block by default: RFC 1918 (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), loopback (`127.0.0.0/8`, `::1/128`),
  link-local and cloud metadata (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), IPv6 ULA (`fc00::/7`),
  IPv4-mapped IPv6 (`::ffff:0:0/96`), NAT64 (`64:ff9b::/96`, `64:ff9b:1::/48`), and the traffic of one guest to
  another.
- An opt-in pinhole for each guest, only to a declared unix socket of the host as `gateway.pod.internal:PORT`, with no
  access to any other port of the host.

Acceptance: a guest with `allow_domains = ["api.github.com:443"]` reaches `api.github.com:443` through the fake-IP DNS
and is refused at once for `169.254.169.254`, `127.0.0.1`, `[::ffff:127.0.0.1]`, `[64:ff9b::a9fe:a9fe]` and the
fake IPs of a sibling guest. With `--host-gateway gateway.pod.internal:4000=unix:/run/pod-gateway/boxes/b1/gateway.sock`,
only `gateway.pod.internal:4000` goes to that socket.

## Premise

- Read: a guest wire carries IPv4 packets; its flows follow the `rules` and the `via` of the guest
  (`src/router/guest.rs`). A fake-IP DNS exists for the pods (`crates/podnet-netns/src/fakedns.rs`), not for the guest
  wires. The router has no option `--host-gateway`; `podnet pod` has one (T-112).
- Not read: which of the default blocks the rules of a guest already give. The first step of the work is to read
  `src/router/guest/tcp.rs` and `src/router/guest/udp.rs`.
- Not measured: anything.

## Approach

1. The fake-IP DNS of a guest wire, with `domain:` rules that match the name of a fake IP; a raw IP literal is refused
   when the egress of the guest is restricted.
2. The default blocks of the list above, before the rules of the guest; one table-driven test for the list.
3. The pinhole: one declared name and port to one unix socket of the host.
4. Each policy key is a key of a guest in the file and in `add-guest` (T-633).

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-03, commit d10bd80. `src/router/guest/policy.rs` (the policy: the fake-IP DNS, the default blocks, the
allow lists, the pinholes), `src/router/guest/policy_tests.rs`, `src/router/guest/{guest.rs,pump.rs,tcp.rs,udp.rs,
hot.rs}` (the keys `egress`, `dns`, `allow_domains`, `allow_cidrs`, `default_blocks`, `host_gateway`; the counter
`policy_refused`; a refused SYN gets a RST before a dial), `crates/podnet-netns/src/fakedns.rs` (`FakeDns` and
`in_pool` are public: the router takes the fake-IP DNS of the pods, with no copy), `Cargo.toml` (`pod-broker` at
v0.87.0: its `DenyList::fixed` is the list of the default blocks), `src/cli/cmd/route.rs` (`--host-gateway
NAME:PORT=unix:/PATH` with `--add-guest`), `docs/router.md` ("The policy of a guest"), `llms-full.txt`.

The keys of the ask: `allow_domains` and `allow_cidrs` as named; `host_gateway_pinhole` is `host_gateway`;
`egress = restricted` is `egress: restricted`. The default blocks are on by default; `default_blocks: false` keeps
only the loopback and the link-local nets (the screen dropped them before), so a guest that reaches a private net
over a network keeps that capability. `podnet wg serve` serves its guests with `Policy::none` (no change but a RST
in place of a drop for a SYN to the loopback). The `--host-gateway` of `podnet pod` (T-112) is a flag of the netns
backend (`127.0.0.1:PORT` of the host), not a pinhole to a unix socket: no code to share.

`cargo test --lib router::guest`: 24 passed. `guest_policy_default_blocks_hold_each_net_of_the_list` (one table of
29 addresses: each net of the ask, with its rule, and the addresses next to them that pass; the same table through
the policy with and without `default_blocks`), `guest_policy_keys_name_the_key_that_is_wrong` (12 keys),
`guest_policy_restricted_names_and_sibling_guests` (NXDOMAIN off the list; a port off the list; an IP literal
refused when restricted; a fake address of another guest refused; the net of another guest refused),
`guest_policy_on_the_wire_reaches_an_allowed_name_and_refuses_at_once` (acceptance criterion 2 on a wire: the DNS
of the router, then `api.github.com:443` dialed by its name; `169.254.169.254`, `127.0.0.1`, an IP literal, an
unknown fake address and a port off the list each refused in less than 900 ms, with no dial),
`guest_policy_host_gateway_reaches_only_its_socket` (acceptance criterion 3: the name and the router address at
port 4000 reach the socket; port 4001 of the name is refused; port 22 of the router gets no answer). The addresses
`[::ffff:127.0.0.1]` and `[64:ff9b::a9fe:a9fe]` are in the table: a guest wire carries IPv4 only, so an IPv6 packet
is dropped by the screen. Plant: with the default blocks off, the pinhole open to each port and an unknown fake
address given a name, three of the five tests failed. `cargo test --lib router::`: 85 passed (the namespace tests
of `router::kernel` ran: the host has nf_tables). `cargo test --test router_control`: 4 passed (the flag
`--host-gateway`, and the policy in the status).

Asks for podcrates (to file as COORD issues `(to podcrates)`): (1) move `pod_broker::deny` (`DenyList`, `Net`,
`NameRule`) to a crate with no broker (pod-core), with a mode that denies each IPv4-mapped and NAT64 address, so
that podnet does not link `pod-broker` for a list; (2) the check of each resolved address of a name before the
connect, as `pod-broker` does, as a dial option that each consumer takes (T-654).

# T-654: route: a name of a guest flow can resolve to a blocked address through a network that resolves on this host

**Source:** T-634 (a finding of the work, 2026-12-03).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

With `dns: fake`, a flow of a guest goes out as its name (T-634). A `direct` network resolves the name with the
resolver of this host and dials the address that it gets. The policy of the guest checks the name and the fake
address, not that address. A name whose A record is `127.0.0.1` or `169.254.169.254` (a name of the guest's choice
with `egress: open`, or a rebinding name) reaches that address of the host.

## Premise

- Read: `src/router/guest/policy.rs` (the checks come before the dial). `pod_core::Connected::peer` is the far end
  of the TCP connection, the proxy's for a dial through a proxy: a check after the dial cannot tell a proxy at
  `127.0.0.1` from a target at `127.0.0.1`. `pod-broker` resolves a name once, checks each address with its
  `DenyList`, and dials only a checked address (`PodUtils/podcrates:crates/pod-broker/README.md`).
- Read (2026-12-03): where each network of the router resolves a name. On this host: `direct`
  (`egress::dial_direct`), `relay` (`RelayDialer`, the resolver of the process), `turn://` (the TCP path, the plain
  resolver), `socks5://` (`pod-proxy` resolves, then sends the address), and `process` when the target goes direct or
  through a `socks5://` proxy. At the far end: `http://`, `socks5h://`, `https://` and the other roads, `warp`,
  `wg:FILE` (the `DNS` of the file), `tailscale:`, the hops of a pod; `netbird` and `devtunnel://` take no name. A
  chain resolves where its top layer does. `Dial::names_inside` is not a sure sign: its default is false, also for
  `wg:FILE`.
- Not measured: a run with a real rebinding name.

## Approach

1. Ask podcrates (a COORD issue `(to podcrates)`) for a check of each resolved address before the connect, as a dial
   option of `pod_proxy::Dialer` or a wrapper of `pod_core::Resolve`.
2. Give the default blocks of the guest to that check when the network of the flow resolves on this host.
3. A test: a stand-in resolver answers `127.0.0.1` for a name; the flow of the guest is refused.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-03, commit c01c1010. The second path of podnet; the shared form stays the ask COORD-148 (#816) to podcrates
(a check of each resolved address in the dial of `pod-proxy` or a wrapper of `pod_core::Resolve`).
`src/router/guest/guard.rs` (new: `Guard`, task-local for the dial of one guest flow; `resolves(spec)`, where a
network resolves; `wrap`, the guarded way), `src/router/guest/policy.rs` (`Policy::resolved`: the nets of the guests
and the default blocks for a resolved address), `src/router/guest/tcp.rs` (the dial of a guest flow runs under its
guard), `src/router.rs` and `src/router/change.rs` (each network of the file and of `--add-network` is wrapped by
its spec), `src/router/resolving.rs` (the answer of a far resolver of `resolvers` goes through the guard),
`src/router/guest.rs` (`RouterGuest::resolver`, the chain of the process; `set_resolver` for a test),
`src/router/guest/kit.rs` (`Names`, a resolver with a table), `docs/router.md` ("The policy of a guest").

`guest_guard_knows_where_each_network_resolves` (12 specs), `guest_guard_checks_each_resolved_address` (9 addresses
with and without the default blocks: `127.0.0.1`, `169.254.169.254`, `::1`, `fe80::1`, `10.1.2.3`, `fd00::1`,
`::ffff:10.1.2.3`, an address of another guest net, a public address; the text names the address and the rule; a name
with a blocked and an allowed address keeps the allowed one), `guest_guard_on_the_wire_dials_only_a_checked_address`
(a guest with `dns: fake`: names whose addresses are the loopback, the metadata address, `::1` and a private net
get a RST and no dial; a public name and a mixed name are dialed as `93.184.216.34:443` on `direct`; a `domain:` rule
to a `socks5h://` network sends the name). The loopback stays blocked with `default_blocks: false` (T-634), so no
row reaches a loopback stand-in. `guest_policy_on_the_wire_reaches_an_allowed_name_and_refuses_at_once` now expects
the checked address on `direct`. Plant: with no wrap of the networks, the two tests on the wire failed.
`cargo test --lib router::`: 91 passed; `cargo test --lib networks::`:
91 passed; `cargo test --bin podnet`: 106 passed, 1 ignored (`llms-full.txt` written again). fmt, clippy with
`-D warnings`, `cargo doc` with `-D warnings`, `scripts/check-size.py`, `scripts/check-layers.py` and
`scripts/doc-commands.py --check`: clean.

# T-636: route: egress chained behind an HTTP or SOCKS5 proxy keeps the names, takes a custom CA, and reuses `warp.json` (GitHub #812)

**Source:** GitHub #812 (split from GitHub #806, item 2; the owner, 2026-11-28).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The ask: "Ensure `podnet route` chained behind `HTTPS_PROXY`/`ALL_PROXY=socks5h://` preserves DNS names (avoiding
IP-literal `CONNECT` resets), honors custom host CA bundles, and reuses persistent `warp.json` state cleanly without
re-enrolling on every restart (preventing 429 rate limits; coordinates with `#149`, `#779`, `#802`)." Acceptance:
"Behind a test MITM HTTP `CONNECT` proxy that rejects IP-literal targets and requires a custom root CA, `podnet route`
forwards guest HTTPS traffic cleanly via hostname `CONNECT`."

## Premise

- Read: the text of the issue. A guest wire carries IP packets (`src/router/guest.rs`), so a name reaches the proxy
  only when the router knows the name of a flow (the fake-IP DNS of T-634, `dns: fake`).
- Read (2026-12-03): the TCP path of a guest (`src/router/guest/tcp.rs`, `policy.rs`): a flow to a fake address is
  `Target::Name`, and the way of the guest dials it as it is. A network `http://` or `socks5h://`
  (`crate::egress::egress` over the dial of `pod-proxy`) sends `CONNECT NAME:PORT` or a SOCKS5 domain address; a
  network `https://` (the road `via` of `pod-egress`, `src/networks/via.rs`) sends the name inside TLS, and checks
  the proxy with the roots of podnet (`podnet_core::trust`: `--ca-file`, else `SSL_CERT_FILE`, else the system
  bundle and the compiled-in roots). `Resolving` (`resolvers`) passes the name to a network that names inside. So
  item 1 and item 2 held in the code; no test proved them. `names_upstream` of `pod-broker` is for a broker, not for
  a guest wire: no code to take.
- Read (2026-12-03): `Router::up` (`src/router.rs`) brought each network of the file up with no `state_dir`, while a
  reconnect, a rotate and a renewal gave `state_dir/NAME`. A WARP network read the default file of `podnet warp` at
  the start: two WARP networks of one router shared one device, and the first renewal registered a new device in
  `state_dir/NAME/warp.json`. A restart read the same default file, so it registered no device each time.
- Not measured: a run behind a real proxy that refuses an IP literal (the test is a stand-in on the loopback).

## Approach

1. A flow whose name the router knows goes to the proxy as a hostname `CONNECT` (or a SOCKS5 domain address).
2. The CA bundle of the host (or a given file) for a TLS hop to the proxy.
3. A WARP network of the router reuses its identity file; a restart enrols no new device.
4. A test with a stand-in proxy that refuses an IP literal and needs its own root CA.

## Prove

```sh
cargo test --lib router::guest::proxy_tests
cargo test --lib router::control::tests::route_restart_reuses_the_warp_json_of_each_network
cargo test --lib router::
```

## Done

2026-12-03, commit 224451f9 (the code and the tests), and the next commit (the documents, `llms-full.txt`, the
record). `src/router.rs` (`Router::up_with`: each network of the file gets the context of a
renewal, with `state_dir/NAME`; the control keeps the connector), `src/router/control.rs` (`ctx_in`, `registry`),
`src/networks.rs` (`up_https_with`, a test hook: the road `https://` with a given trust),
`src/router/guest/proxy_tests.rs` (new), `src/router/control/tests.rs`, `docs/router.md` ("Behind a proxy", and
"WARP as a member": the start reads the same file), `docs/proxies.md`.

The acceptance of the owner holds on the loopback. `guest_behind_a_mitm_proxy_sends_the_name_and_reaches_the_origin`:
a stand-in proxy takes HTTP CONNECT on TCP, HTTP CONNECT inside TLS and SOCKS5 on one port; it refuses each
IP-literal target (403, or the SOCKS5 reply 0x02), knows `origin.test` (the host cannot resolve it), and ends the
TLS of the guest with a leaf of a root CA of the test (a MITM). One row for each network `http://`, `https://`
(TLS to the proxy, with the root CA of the test alone as `--ca-file` gives it) and `socks5h://`. In each row the guest
asks the fake-IP DNS of the router, sends HTTPS to the fake address with the root CA of the test, and reads the
answer of the origin; the proxy saw `origin.test:443`. A flow of the guest to `93.184.216.34:443` gets the 403 of the
proxy as a RST (`ConnectionRefused`). `route_restart_reuses_the_warp_json_of_each_network` (the WARP stand-in of
`pod-testkit`): two WARP networks with `state_dir`, two starts of the router: one device for each network from the
first start, `state_dir/a/warp.json` and `state_dir/b/warp.json` the same after the restart, and no new
registration. Plant: the fake address sent as an address (not its name) fails the first test ("the connection was
refused"); the start with no `state_dir` fails the second (one device for two networks).

`cargo test --lib router::`: 87 passed. `cargo test --bin podnet`: 104 passed, 1 ignored (`llms-full.txt` written
again for "Behind a proxy"). `cargo clippy --workspace --all-targets -- -D warnings`, `cargo doc` with
`-D warnings`, `scripts/check-size.py`, `scripts/check-layers.py` and `scripts/doc-commands.py --check`: clean.
Issue #812 closes when the record says so (`TODO/issues.md`, `TODO/github.txt`), and T-636 leaves the work order
of `TODO/PROGRESS.md`.

Findings: T-673 (the stand-in of a proxy that refuses an IP literal belongs to `pod-egress`), T-674 (a network of
the router for the proxy of the process: `direct` does not read `HTTPS_PROXY`).

# T-673: tests: take a proxy stand-in that refuses IP-literal targets and maps names from pod-egress

**Source:** T-636 (a finding of the work, 2026-12-03).
**Category:** chore
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The rule "Shared code first" (the owner, 2026-11-17) puts each stand-in of a test in a crate of podcrates. The
stand-in of `pod_egress::standin::via` (PodUtils/podcrates v0.87.0) carries each CONNECT to the address of its
target, and has no mode that refuses an IP-literal target, no map of names to addresses, no SOCKS5 face, and no
MITM face. The test of T-636 (`src/router/guest/proxy_tests.rs`) keeps its own stand-in with these four parts.

## Premise

- Read: `pod-egress/src/standin/via.rs` at v0.87.0 (`Plan`, `Mode::{Carry, Forbid, ResetHttp2}`, `decide`).
- Not read: a SOCKS5 stand-in of another crate of podcrates.

## Approach

1. Ask podcrates (a COORD issue `(to podcrates)`) for `Mode::RefuseLiteral`, a map of names in `Plan`, a plain-TCP
   and SOCKS5 face, and a face that ends the TLS of the client with a given leaf.
2. Take the crate at its tag; `src/router/guest/proxy_tests.rs` uses it and drops its own stand-in.

## Prove

```sh
cargo test --lib router::guest::proxy_tests
```

## Done

2026-12-08, commit 6a752e51. podnet takes `pod_egress::standin::via::serve(Face, Plan)` of podcrates `v0.90.0`
(PodUtils/podcrates@T-2046, the answer of COORD-152, GitHub #820). `src/router/guest/proxy_tests.rs` drops its own
proxy (the peek of the first byte, the CONNECT and SOCKS5 faces, the refusal of a literal, the MITM; about 120 lines).
Each row starts one stand-in: `Face::Plain` (`http://`), `Face::Tls` with a leaf of the test CA for `127.0.0.1`
(`https://`), or `Face::Socks5` (`socks5h://`); the plan has `Mode::NamesOnly`, `Plan::names` (the name of the
origin) and `Plan::mitm` (the `Ca` of the crate, and a client that trusts it). The origin is now HTTPS with a leaf of
the same CA, as the MITM of the crate opens its own TLS to the origin. The test asserts each CONNECT
(`Seen::connects`: the name carried, the literal refused with `Refusal::Literal`) and the one TLS that the proxy
ended (`Seen::intercepted`: the SNI, no error to the origin, the first bytes of the request).
`cargo test -p podnet --lib router::guest::proxy_tests`: 2 passed.


# T-674: route: a network of the router for the proxy of the process (`--proxy`, `HTTPS_PROXY`)

**Source:** T-636 (a finding of the work, 2026-12-03; GitHub #812 names `HTTPS_PROXY` and `ALL_PROXY`).
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The ask of GitHub #812: "Ensure `podnet route` chained behind `HTTPS_PROXY`/`ALL_PROXY=socks5h://` preserves DNS
names". The network `direct` of a router file dials with no proxy (`crate::dialers::Direct`), also when
`HTTPS_PROXY` is set. A guest flow goes through the proxy only when the file names the proxy URL as a network. The
networks that reach a server first (`warp`, `relay`, the roads) use the proxy of the process. An operator whose
proxy is in `HTTPS_PROXY` copies its URL (with its credentials) into the router file.

## Premise

- Read: `src/networks.rs` (`Kind::Direct`, `Kind::Proxy`), `src/dialers/mod.rs` (`process`: the way of the process),
  `docs/egress.md` (`direct`: "with no proxy").
- Not read: whether another command of podnet has a network spec for the way of the process.
- Read (2026-12-03): no spec `process` or `env` in `docs/egress.md`, `src/networks.rs` or `src/cli/way.rs`; the
  word `process` is free as a network spec. The proxy settings of the process are one `OnceLock` of
  `src/egress.rs` (`way()`), so a test cannot set them per test: it needs a dialer of its own.

## Approach

1. A spec (for example `egress` or `process`) for `crate::dialers::process()`: the proxy of `--proxy`, of the
   variables or of a tool file, with `NO_PROXY`; its label names the proxy with no credentials.
2. The row of the spec in the registry (`docs/egress.md`), and a line in `docs/router.md`, "Behind a proxy".
3. A test: a router whose network is that spec, with the proxy of the process at a stand-in, sends the name of a
   guest flow (`dns: fake`) to the stand-in.

## Prove

```sh
cargo test --lib router::guest::proxy_tests
```

## Done

2026-12-03, commit 7f9a410a. `src/networks.rs` (`Kind::Process`, the row `process` of the registry: TCP, and UDP
with no proxy; the status of the link has `proxy`, the label of the dialer), `src/egress.rs` (`Egress` takes a dialer
of its own; `process_with`, a test hook: the proxy variables from a table and a given trust, so that no test changes
the variables of the process), `src/cli/way.rs` (`--egress process` gives no flag: the default way),
`docs/egress.md` (the row), `docs/router.md` ("Behind a proxy"), `llms-full.txt`.

`guest_behind_the_proxy_of_the_process_sends_the_name` (one row each: `HTTPS_PROXY=http://`,
`ALL_PROXY=socks5h://`, `HTTPS_PROXY=https://` with the root CA of the test as `--ca-file` gives it): the label is
`URL of VARIABLE` with no credentials, and it is the `via` of the guest in the status; the guest (`dns: fake`)
reaches `origin.test` by its name through the MITM stand-in of T-636, and an IP literal gets the refusal of the
proxy as a RST. `network_spec_the_table_has_one_row_for_each_scheme` (the row and the caps of `process`),
`egress_alias_process_is_the_default_way`. `cargo test --lib router::`: 88 passed;
`cargo test --lib networks::`: 91 passed; `cargo test --bin podnet`: 105 passed, 1 ignored. fmt, clippy with
`-D warnings`, `cargo doc` with `-D warnings`, `scripts/check-size.py`, `scripts/check-layers.py` and
`scripts/doc-commands.py --check`: clean. Not measured: a run of the binary with a real `HTTPS_PROXY`.

# T-856: route: a unix-eth guest wire (Ethernet frames over SOCK_SEQPACKET) and published ports, for a User-Mode Linux guest

**Source:** the owner, 2026-12-18: podnet route as the network of a User-Mode Linux guest of an out-of-tree VM kit, in place of passt.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** partial

## Problem

The vector driver of User-Mode Linux (`vec0:transport=bess,dst=PATH`) connects to a `SOCK_SEQPACKET` socket and sends
one Ethernet frame in each message. The `unix:` wire of the router carries one IPv4 packet in each message. The veth wire
has the translation (T-174, T-248: ARP for the gateway, the MAC table, the strip of the header), but the `unix:` wire does
not. Also, the host cannot reach a port of a guest: `host_gateway` goes from the guest to the host only. passt gives
both (`--seqpacket`, `-t 127.0.0.1/2022:22`); that guest needs both.

## Premise

- Read: `src/router/guest/wire.rs` (the `unix:` listener), `src/router/guest/veth.rs` (`Frames`), `pod_hold::netns`
  (`take_frame`, `frame_for`, `arp_reply`), `pod_netstack::NetStack::connect`, the kit's setup script
  (passt and the UML command line; the guest is static 192.168.127.2/24, gateway and resolver 192.168.127.1, MTU 65520).
- Measured (a WSL host and a cloud container with an HTTP proxy only, 2026-12-18): a UML guest (podos Ubuntu image, uml-inproc kernel) boots on
  the wire with `setup.sh` unchanged (a kit whose `passt` starts `podnet route`). Kernel boot to SSH 3 to 4 s. github
  with no proxy settings in the guest: 200. 50 MB through the proxy: median 66 MB/s (passt with an SSH forward to the
  proxy on the same host: 80 MB/s); a release CDN: 14 MB/s for both. SSH through `publish` 127.0.0.1:2022: 0.25 to
  0.3 s. The default blocks refuse the private, link-local, CGNAT and metadata nets and the proxy by its address.
- Measured: at MTU 65520 the TCP buffer of 64 KiB holds one segment, the guest delays its ACK, and a download falls to
  2.6 to 5 MB/s. A buffer of 1 MiB gives 48 to 83 MB/s.
- Not measured: the engines `smp` and `one`, a fork, a soak of more than 15 minutes, `--add-guest` with the new keys.

## Approach

1. `unix-eth:/PATH`: the listener of `unix:`; each connection gets `Frames::point_to_point`. A read of 0 ends the session.
2. On a wire with one peer, a packet to a guest address with no MAC address becomes an ARP request, and the ARP reply
   teaches the MAC address. A Linux guest drops a TCP segment to the broadcast address, so a flood does not work.
3. `publish: HOST:PORT=A.B.C.D:PORT`: a TCP listener of the host; the router opens each connection into the guest from
   the gateway with `NetStack::connect`. The packets of the guest for that tuple pass the screen.
4. MTU to 65520 on `unix-eth:`; the guest key `tcp_buffer`. Next: a default of `tcp_buffer` that grows with the MTU.

## Prove

```sh
cargo test --lib router::guest
```


# T-857: route: the first SYN of a published port waits for the backoff of the stack while the guest has sent no frame

**Source:** the owner, 2026-12-18: a comment on the pull request of T-856 (an integration run in a cloud container).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

After each boot of the guest, the first SSH through `publish` (the loopback of the host to port 22 of the guest)
answered after 13 s, 31 s and 19 s; with passt, on the same image, after 4 to 8 s. On a `unix-eth:` wire the router
learns the MAC address of the guest from its frames. A SYN to a guest with no known MAC address became one ARP
request, and the SYN was lost; the next try came with the backoff of the stack (1, 3, 7, 15 s).

## Premise

- Read: `Frames::frame` (`src/router/guest/veth.rs`) and the writer of the pump (`src/router/guest/pump.rs`).
- Not measured before the change: the time on a local host.

## Approach

1. A packet to a guest address with no known MAC address waits in a bounded queue of the wire (32 packets, 30 s).
2. The wire asks ARP at once and each 200 ms while packets wait; the writer of the pump makes a pass each 20 ms.
3. When the wire knows the MAC address (the ARP reply, or any frame of the guest), the packets that wait go at once.

## Prove

```sh
cargo test --lib router::guest::unix_eth
```

## Done

2026-12-18, commit ebeaa510. `src/router/guest/veth.rs` (`Route`, the queue of held packets, `Frames::resolve`),
`src/router/guest/wire.rs` (`PacketFd::resolve`), `src/router/guest/pump.rs` (a pass each 20 ms in the writer),
`docs/router.md`. Tests: `point_to_point_frames_hold_a_packet_until_the_guest_answers` and
`unix_eth_holds_the_first_syn_until_the_guest_answers_arp` (the held SYN reaches the guest less than 300 ms after its
ARP reply, before the first retransmission). Measured on one host, the first SSH through `publish` after each boot, the
time after sshd started: 1.0 to 1.3 s before, 0.3 to 0.6 s after, passt 0.9 to 2.1 s (with a guest network that comes
up 8 s late: 1.26 to 1.30 s, 0.30 to 0.35 s, 0.98 to 2.12 s). In a cloud container (`setup.sh restart`): 4.0 to 4.6 s
before, 1.6 to 1.7 s after, passt 2.5 to 7.2 s; after a crash of the kernel: 3.6 to 4.5 s, 1.9 to 3.3 s, 3.7 to 6.8 s.

# T-858: route: the default TCP buffer of a guest grows with the MTU

**Source:** the owner, 2026-12-18: an issue that the pull request of T-856 opened (the TCP buffer of a guest wire).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The stack of a guest wire has TCP buffers of 64 KiB. At MTU 65520 that is one segment: a Linux guest delays the ACK
of a lone segment, and a download falls to 2.6 to 5 MB/s. With 1 MiB: 48 to 83 MB/s (T-856).

## Premise

- Read: `StackConfig::tcp_buffer` of `pod-netstack`; the guest key `tcp_buffer` (T-856).
- Measured: T-856 (MTU 1500, 9000 and 65520 with 64 KiB, 256 KiB and 1 MiB).

## Approach

The default is 16 times the MTU, from 64 KiB to 1 MiB: 64 KiB at MTU 1500 (no change), 144000 at 9000, 1048320 at
65520.
The key `tcp_buffer` stays.

## Prove

```sh
cargo test --lib router::guest::unix_eth
```

## Done

2026-12-18, commit 40c2067e. `src/router/guest.rs` (`default_tcp_buffer`), `src/router/guest/pump.rs`,
`docs/router.md`. Test: `the_default_tcp_buffer_grows_with_the_mtu`. Measured on one host (256 MiB of a local source):
MTU 65520 with the default (1048320) 920 to 1252 MB/s, with 64 KiB 1.9 to 48.5 MB/s; MTU 9000 with the default (144000)
164 to 420 MB/s, with 64 KiB 223 to 278 MB/s.

# T-859: route: the frames of a guest wire with one copy less in each direction

**Source:** the owner, 2026-12-18: the tuning of the `unix-eth:` wire after T-856.
**Category:** chore
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

A frame to the guest was a new buffer: the Ethernet header and a copy of the packet. A frame of the guest went through
`take_frame`, which copied the packet into a new buffer, and then into the buffer of the read.

## Premise

- Read: `PacketFd::send` and `PacketFd::read_now` (`src/router/guest/wire.rs`), `Frames::take`.
- Measured: the CPU of the router for each GiB, before and after, on one host.

## Approach

1. A frame to the guest goes with `sendmsg` and two parts: the header and the packet. No copy of the packet.
2. An IPv4 frame of the guest is copied once, into the buffer of the read, with the rules of `take_frame`.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-18, commits ebeaa510 and 5039a1c7. `src/router/guest/wire.rs` (`send_parts`: `sendmsg` with the header
and the packet apart), `src/router/guest/veth.rs` (one copy of an IPv4 frame of the guest), `src/router/guest/tcp.rs`
and `publish.rs` (`COPY_BUFFER`, 64 KiB). Measured on one host (4 GiB of a local source through the router): 513 to
557 MB/s and 3.5 to 3.8 CPU s/GiB before; 683 to 800 MB/s and 2.5 to 3.1 CPU s/GiB with one copy less; 1352 to
2602 MB/s and 0.70 to 0.79 CPU s/GiB with the buffers of 64 KiB. passt with an SSH forward to the same proxy: 527 to
606 MB/s.

# T-860: route: the speed of a guest through `unix-eth:` and `warp`, against beta.27 and the host (GitHub #1006)

**Source:** the owner, 2026-12-21 (ToolKit #153, #154: Layer 1 at 2.5 to 5.5 MB/s through WARP, 23 to 27 MB/s through
the proxy of the host); GitHub #1006.
**Category:** measurement
**Milestone:** M6
**Priority:** P1
**Effort:** L
**Status:** done

## Problem

ToolKit runs a User-Mode Linux guest whose network is `podnet route` over a `unix-eth:` wire. Through `warp`, a guest
download of 53 MB went at 4.18 MB/s and the TTFB of `https://pypi.org/simple/pip/` was 869 ms. Through the proxy of
the host, 27.39 MB/s and 69 ms. No run compared the same binary, origin and time on this path.

## Premise

- The hosts of the measurement are containers behind a TLS-intercepting proxy: direct MASQUE fails, and the relay
  carries each session (WebSocket, or Split-HTTP).
- The harness boots the pinned guest kit with ToolKit's `podnet.py` as its `passt`.

## Approach

1. Interleave blocks of the host control (`native`), the guest through `route` and `warp` with beta.27, the same
   with the candidate, and the guest through `route` and `process`, on two hosts.
2. Measure one and four flows in each direction, TTFB, CPU and RSS of the router, and the relay of each session.
3. Measure each change of the data path alone before it becomes a default.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`. The numbers are in `docs/releases/v0.4.0-beta.28.md` ("Speed"); the
runs are in `.rescue-podnet/harness/` (`GATES-R7.md`, `STALL.md`).

- Harness: the pinned guest kit of ToolKit (a UML guest on `unix-eth:`, `route` to `warp` through the relay), on
  lease-3 (DFW) and lease-4 (LAX). Each block runs the cells in turn, in alternate order.
- beta.27 at the start: the guest through `warp` at 0.20 to 0.25 of the host on a far relay host, through `process`
  at 0.94. The findings went to T-862 (names in the tunnel), T-869 (the relay host), T-861 (lanes, the check of an
  idle session) and T-868 (a second peer of a wire).
- Each change alone: the DNS cache (A/B r1: the connect phase 669 ms to 118 to 132 ms, throughput 0.95 to 1.06 of
  beta.27); two lanes against one (r4, lease-3: UL4 +26 %, DL4 +7 %, DL1 0 %: the default stays 1); the 30 s check of
  one lane (0 closes by the front door in 3 h on each lease; beta.27: 18); the relay order (lease gates G1 of r7a).
- The final A/B of r7pre, 10 blocks on each lease, 0 failed trials. Ratio to the host with no WARP, DL1, DL4, UL1,
  UL4: lease-3 0.52, 0.39, 1.04, 0.99 (beta.27: 0.49, 0.41, 0.87, 0.93; the host `warp proxy` with no guest: 0.46,
  0.30, 0.89, 0.94); lease-4 0.77, 0.40, 0.94, 0.64 (beta.27 on the far host: 0.23, 0.25, 0.24, 0.18). Time to the
  first byte, median: 119 ms against 201 ms (lease-3), 152 ms against 1367 ms (lease-4). Router CPU for each GiB on
  lease-3: 25.7 s (beta.27: 28.1 s); RSS 35 MiB, peak 51 MiB (beta.27: 26 MiB, peak 41 MiB).
- `route` to `process`: 0 stalls in 249 downloads; 0.95 and 1.00 of the host.
- Host parity (each cell at 1.00 or more) is not met: only UL1 on lease-3 reaches it. On lease-3 the `warp proxy` of
  the host with no guest has the same limit: the relayed WARP session. The owner releases with this gap
  (`docs/decisions.md`, 2026-12-22).
- `cargo test -p podnet --lib router::`: 167 passed (lease-2).
- Not measured on a lease: `near_first` of PodUtils/podcrates@T-4504 (a fix after the A/B; unit tests only).

# T-861: warp: a pool of parallel MASQUE sessions of one device for the TCP flows of `warp proxy` and of a `warp` network

**Source:** the owner, 2026-12-21 (multi-WAN aggregation as a default); T-860.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

One MASQUE session carries each flow of a `warp` network. When the relay limits one session, four flows go no faster
than one.

## Premise

- Measured with `warp proxy` on two hosts: four downloads at 12.92 MiB/s with one session and 32.35 MiB/s with four
  sessions on one host, 13.89 and 17.35 MiB/s on the other; one download did not get faster.
- All sessions of a pool use one device: one identity, one relay budget each.

## Approach

1. `src/warp/pool.rs`: N lanes, each a `Live` session; a new flow goes to the open lane with the fewest flows and
   the lowest dial time; a lane that fails a dial cools down for 5 s, and the dial goes again on one other lane.
2. Lane 0 opens before the pool returns; the other lanes open in the background.
3. `--lanes N`, `PODNET_WARP_LANES` and `warp:lanes=N` set N (1 to 16); a carrier (Tor, `--carry`) takes one lane.
4. The default N comes from T-860.

## Prove

```sh
cargo test --lib warp::pool
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`.

- `src/warp/pool.rs`, `src/warp/pool_life.rs`, `src/warp/pool_setup.rs`: N lanes of one device, 1 to 16, default 1.
  A new TCP flow goes to a `Ready` lane with the fewest flows. Each session takes flows only after its exit check
  passes (`PODNET_WARP_EXIT_CHECK=off` removes the check). Each lane, also a single one, gets a check of its data path
  every 30 s; two counted misses close a lane, and a new session takes its place. One extra handshake for each device
  runs at a time. A failed dial goes again once on another lane. A UDP association stays on its lane and generation.
- `--lanes N`, `PODNET_WARP_LANES` and `warp:lanes=N` set N (the spec first, then the flag, then the variable); a
  carrier takes one lane. A bad value of the variable exits 78.
- The default stays 1 (T-860): two lanes against one on lease-3 gave UL4 +26 %, DL4 +7 %, DL1 0 %, UL1 +8 %.
- Tests: `src/warp/pool_tests.rs` (`one_lane_gets_the_periodic_check`, `the_warm_up_keeps_the_cap_and_the_backoff`,
  `a_udp_flow_to_a_name_resolves_on_its_lane`), `src/warp/pool_admit_tests.rs`
  (`only_a_positive_trace_admits_a_session`, `a_hanging_udp_open_is_bounded`).
- Results on lease-2: `cargo test -p podnet --lib warp::pool`: 24 passed;
  `cargo test -p podnet --lib -- warp:: networks::`: 218 passed; `cargo test -p podnet --bin podnet -- warp`: 20
  passed.
- Leases: an idle router, 30 min (r4, lease-4): 2 closes by the front door with one lane (before the check of one
  lane), 0 with two and four lanes, 3 with beta.27. With the check of one lane (r6): 0 in 3 h on each lease.

# T-862: take podcrates v0.95.0: MASQUE sends on partial credit, DNS over UDP with a cache inside WARP

**Source:** T-860 (the time before the SYN of a guest flow; a stall of a batch larger than the window).
**Category:** chore
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

Each name of a guest flow through `warp` costs a DNS question over a new TCP connection inside the tunnel, A and
then AAAA. An HTTP/2 batch waits for credit for the whole batch.

## Premise

- podcrates v0.95.0 gives `pod_warp::dns::DnsCache`, `NetSettings::dns_cache` and the partial-credit send.

## Approach

1. Move each `pod-*` pin to `v0.95.0`, with `Cargo.lock` and `fuzz/Cargo.lock`.
2. Give each WARP client one DNS cache for its lanes (`src/warp/ip.rs`).

## Prove

```sh
cargo test --lib warp
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`. podcrates `v0.95.0` (PodUtils/podcrates@T-4503).

- Each `pod-*` pin of `Cargo.toml` is `v0.95.0`, with `Cargo.lock` and `fuzz/Cargo.lock`.
- `src/warp/ip.rs`: the settings of each WARP client give its lanes one `pod_warp::dns::DnsCache`
  (`NetSettings::dns_cache`). The process has no cache of its own.
- Results on lease-1 (the tree of podcrates by a `[patch]` of the lease): `cargo test -p podnet --lib warp::`: 118
  passed; `cargo test -p podnet --lib networks::warp`: 10 passed; `cargo test -p podnet --test warp_stand_in`: 16
  passed. the `ci` run of the commit of the tag `v0.4.0-beta.28` builds with the tag.
- Leases (T-860): the connect phase of a new HTTPS request of the guest through WARP takes 12 ms against 99 ms of
  beta.27 (lease-3), and 118 to 132 ms against 669 ms on a far relay host (A/B r1).

# T-863: route: published UDP ports of a guest (GitHub #1021)

**Source:** GitHub #1021 (ToolKit: tailscaled in the guest on UDP 41641).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`publish` carries TCP only. A guest service on UDP (tailscaled on 41641) gets no datagram from the host.

## Premise

- Read: `src/router/guest/publish.rs`, `src/router/guest/pump.rs`.

## Approach

1. `udp:HOST:PORT=A.B.C.D:PORT` in `publish`: a UDP socket on the host, one flow of the stack for each client and
   target, 120 s idle, at most 256 flows.
2. An answer of the guest goes back from the published port to its client.

## Prove

```sh
cargo test --lib router::guest::publish
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`.

- `src/router/guest/publish.rs`: `udp:HOST:PORT=A.B.C.D:PORT` in `publish` of a guest. The host side needs an
  address and a port (no `0.0.0.0`, no port 0). One flow of the stack for each client and target, 120 s idle, at
  most 256 flows. The answer of the guest goes back from the published port to its client. The screen refuses a UDP
  fragment of a published flow. A change of the peer drains the queue of the kernel; the end of a mapping never
  removes a newer mapping with the same key. The counter `publish_udp_no_peer` counts the datagrams to a published
  UDP port while no peer is on the wire.
- Tests: `published_udp_answers_come_back_from_the_listener_of_the_client` (`src/router/guest/publish_udp_tests.rs`),
  `publish_entries_are_checked` (its UDP rows).
- Results: `cargo test -p podnet --lib router::`: 167 passed (lease-2). The whole workspace on lease-1: 199 test
  binaries, 0 failed.
- For ToolKit: `udp:127.0.0.1:41641=192.168.127.2:41641` in place of the passt option `-u 41641`
  (`docs/releases/v0.4.0-beta.28.md`).

# T-864: route: `--check` exits 0 with `warp:tor=` when the build has no `tor` feature

**Source:** ToolKit PODNET1 (Layer 2: `route --check` exit 0, the start exit 78).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`podnet route --check` with a network `warp:tor=auto` exits 0 on a binary with no `tor` feature; the start of the
same file exits 78.

## Premise

- Read: `src/networks.rs` (`kind`), `src/networks/warp.rs`.

## Approach

1. The parse of a `warp:tor=` spec refuses it with `Class::Config` (exit 78) when `tor::ENABLED` is false.

## Prove

```sh
cargo test --lib networks
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`.

- `src/networks.rs`: in a build with no `tor` feature, the parse of a `warp:tor=` spec fails with `Class::Config`
  (exit 78). The line ends with `warp:tor= is not included in this build; rebuild podnet with --features tor`.
  `route --check` and the start refuse the file alike.
- Test: `warp_over_tor_needs_the_tor_feature_at_the_parse` (`src/networks/tests.rs`: `warp:tor=auto`,
  `warp:tor=webtunnel`, `warp:identity=/x.json,tor=meek`). The row `warp:tor=auto` of
  `each_start_failure_gives_one_line` (`tests/route_life.rs`): exit 78, `stage=config`.
- Results: `cargo test -p podnet --lib -- warp:: networks::`: 218 passed (lease-2). The whole workspace on lease-1:
  199 test binaries, 0 failed.
- Control: before the fix, the parse takes `warp:tor=auto` in a build with no `tor` feature: `route --check` exits 0
  (ToolKit PODNET1, Layer 2), so the test fails with `warp:tor=auto parsed with no tor feature`.

# T-865: route: the probes of the members of a group run at the same time

**Source:** T-860 (the time until a failed member stops getting flows).
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The router probes the members of a group one after the other: a member that does not answer delays the probes of
the others.

## Premise

- Read: `src/router/probe.rs`.

## Approach

1. Probe each member at the same time, and keep the results in the order of the members.

## Prove

`src/router/probe.rs` has no test module of its own: the tests of `router::health_tests` and `router::renew_tests`
run `probe_round`.

```sh
cargo test -p podnet --lib router::
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`.

- `src/router/probe.rs`: one round puts the checks of each group under one limit of the router, `PROBES_AT_ONCE` (8)
  at the same time. Each result stays with its member. Each check has one deadline for its connect and its egress
  check. The renewals run after each group has its results (review E14).
- Results: `cargo test -p podnet --lib router::`: 167 passed (lease-2). The whole workspace on lease-1: 199 test
  binaries, 0 failed.
- Not measured: the time of a round with a member that does not answer. One probe for a check that two groups share
  is T-891.

# T-866: route: balance and fail over between the eligible members of a group by default (GitHub #1005)

**Source:** the owner, 2026-12-21 (multi-WAN aggregation, load balancing and failover as the default); GitHub
#1005, pull requests #1009 to #1013.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

A group spreads flows by weight, and a member in cooldown still gets flows. The kernel mode of `route` has no
failover between WANs on `main`.

## Premise

- Read: `crates/podnet-core/src/network/balance.rs`, `crates/podnet-core/src/network/policy.rs`, `src/router/probe.rs`; the branches `ra-p2` to `ra-p5` and
  `ra-p1` (recon: #1009 to #1012 merge on `main` with no conflict; #1013 needs podcrates #343).
- A member of another policy (`process` beside `warp`) changes the exit address: it is not eligible by default.

## Approach

1. A new flow goes to a healthy eligible member only; a failed member gets no new flow until a probe passes.
2. One member can be pinned (`POST /route/select`).
3. Land #1009 to #1013 in the order of the stack.

## Prove

```sh
cargo test --lib router
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`.

- `src/router/auto.rs`: a group of two distinct destination members or more with no policy takes `protect`. With no
  `health` section, the router probes only such groups: a TCP connect to `cloudflare.com:443` each second (800 ms
  limit, down after 3 misses, up after 2 passes, cooldown 2 s). `probe: off` stops it.
  `crates/podnet-core/src/network/balance.rs`: under `protect`, a member that is not `up` gets no new flow and no
  split datagram while another member is `up`. `POST /route/select` pins one member.
- Tests: `a_group_of_two_members_balances_and_probes_by_default` (`src/router/auto_tests.rs`),
  `route_control_pin_holds_one_member_and_fails_closed`, `udp_group_exhaustion_stays_in_policy`.
- Results: `cargo test -p podnet --lib router::`: 167 passed (lease-2). The whole workspace on lease-1: 199 test
  binaries, 0 failed.
- Step 3 (the pull requests #1009 to #1013) is T-876. The gaps of review E14 are T-891.

# T-867: networks: a WireGuard datagram longer than 2048 bytes is cut

**Source:** found while reading `src/networks/wg.rs`, 2026-12-21.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The receive buffer of a `wg:` network is 2048 bytes. With an MTU above 2016, a datagram of the peer is longer than
the buffer, and the read cuts it.

## Premise

- Read: `src/networks/wg.rs` (`tasks`, `vec![0u8; 2048]`).

## Approach

1. Size the buffer from the MTU of the configuration, plus the WireGuard overhead.

## Prove

```sh
cargo test --lib networks::wg
```

## Done

2027-01-01, `84ed9710`. The receive buffer of a `wg:` network follows the MTU. Test: `wg_network_receives_a_large_packet`, which timed out without the repair. Not proved: a peer other than the stand-in.

# T-868: route: a second peer of a `unix-eth:` wire takes the wire of the guest with no line in the log

**Source:** the harness of T-860, 2026-12-21 (lease-3: a probe connected to `run/net.sock` and closed).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** partial

## Problem

A new connection to the socket of a `unix-eth:` wire replaces the connection of the guest (`docs/router.md`, "Guest
wires"). A probe that connects and closes cuts the guest off: User-Mode Linux gets EPIPE and does not connect again,
and the router writes no line.

## Premise

- Read: `src/router/guest/wire.rs`, `src/router/guest/pump.rs`.

## Approach

1. Write one line at the level `warn` when a new peer replaces the peer of a wire, with the label of the guest.
2. State: in this commit, the router writes one line at the level `info` with the wire (`src/router/guest/life.rs`,
   `replace`): `the guest left the wire: a new peer took it; the old peer is cut` (T-870 changed the level and the
   words). The status counts each change of the peer (`peer`, `peer_changes`, `last_peer_change`; test
   `the_peer_of_a_wire_is_in_the_status`). Open: a test that reads the line.

## Prove

```sh
cargo test --lib router::guest::unix_eth
```

# T-869: warp: a reopen of a WARP session stays on a far relay host

**Source:** the harness of T-860, 2026-12-21 (lease-3, DFW).
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

After the front door ends an idle WARP session of `route`, the reopen lands on the middleware `mw-lax-1` (opens of
382 to 698 ms against 301 to 317 ms of the near host, first packet 121 to 197 ms against 18 ms) and stays there: a guest
download goes at 0.21 to 0.25 of the host, against 0.74 on the near host. The pool puts its preferred middlewares first,
and the record of the opens keeps a proven host first. The log names the pool URL only, never the host.

## Premise

- Read: `pod-relay` `rank_list::placed_now`, `failures::order`, `open::open_on`; podnet `src/ws_relay.rs`.
- Measured with the same binary: 9.11 MB/s (near host) against 2.58 to 2.74 MB/s (far host) for one download.

## Approach

1. `pod-relay`: `Settings::adaptive_order` (off by default) puts a healthy host first after each other order. podnet
   turns it on, and logs the host and the transport of each session that opens.
2. By the data path: a session of the pool that passes its exit check records the time of its first in-tunnel answer
   for the host and the proxy egress (`paths` of `relay-rank.json`). The host goes first when that time is 3 times
   and 40 ms below the one of the first host (24 h). The sample counts after its session ends with no failure; a dead
   data path takes it back. No sample without a proxy, off Unix or off port 443 (PodUtils/podcrates@T-4504).
3. Else by the opens: 1.5 times and 100 ms faster than the first host in the last 2 h.
4. The pool also checks a single lane every 30 s (`warp::pool_life`), so an idle session does not close at the front
   door.
5. Open: the lease proof on lease-3 and lease-4 (a restart more than 2 h after the last open, then a guest transfer),
   the round trip with a v0.4.0-beta.27 binary on one state directory, and the commit.

## Prove

```sh
cargo test -p podnet --lib ws_relay
cargo test -p podnet --lib warp::
```

The tests of the order in `pod-relay` are the Prove of PodUtils/podcrates@T-4504.

On lease-3 and lease-4: a router with one lane stays on the near host for 3 h or more, and a router that starts again
opens on the near host first.

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`. podcrates `v0.95.0` (PodUtils/podcrates@T-4504).

- podnet turns on `Settings::adaptive_order` and `Context::with_fixed_proxy(Some(443))`, and logs the host and the
  transport of each relay session that opens. `src/ws_relay/observe.rs` keeps the note of the stream of each session.
  `src/ws_relay/sample.rs` and `src/ws_relay/writer.rs` (one writer thread for the process) credit a sample when the
  pool admits a lane, confirm it when a lane check passes 60 s or more after the first answer or at an orderly stop,
  and withdraw it when the pool condemns the lane or a probe finds its path dead. The 30 s check of one lane keeps an
  idle session open at the front door (`src/warp/pool_life.rs`). The guarantee of a sample: `docs/decisions.md`,
  2026-12-22.
- Tests: `a_long_lived_healthy_session_confirms_without_a_reconnect`,
  `an_orderly_stop_confirms_a_healthy_session_and_a_kill_does_not`, `interleaved_lanes_credit_the_winning_stream`,
  `the_stop_is_bounded` (`src/ws_relay/observe_tests.rs`); `one_lane_gets_the_periodic_check`,
  `a_failed_lane_check_makes_only_that_lane_suspect`, `a_dead_probe_withdraws_the_sample_of_its_lane`
  (`src/warp/pool_tests.rs`); in `pod-relay`, `restart_uses_local_path_over_worker_preference` and
  `restart_with_a_near_path_alone_dials_it_first`.
- Results on lease-1: `cargo test -p podnet --lib ws_relay`: 28 passed (three runs);
  `cargo test -p podnet --lib warp::`: 118 passed; `cargo test -p podnet --test warp_stand_in`: 16 passed.
- Leases: a restart 125 min (lease-3) and 134 min (lease-4) after the last open dialed the near host first and only,
  with the note "its data path is faster"; then a guest download: 9.15 MB/s (lease-3), 10.42 and 9.86 MB/s (lease-4).
  beta.27 and this build in turn on one state directory: each start passed; beta.27 drops `paths` only. With one lane
  and no reconnect, a sample confirmed 67 s (lease-3) and 108 s (lease-4) after the open. In the A/B of 10 blocks on
  lease-4, the router used the near host in each block: 3.5 (DL1), 1.6 (DL4), 3.6 (UL1) and 3.9 (UL4) times the speed
  of beta.27, which stayed on `mw-lax-1`. An idle router with one lane had 0 closes by the front door in 3 h on each
  lease (beta.27: 18).
- Control: after the same restart on lease-4, beta.27 dialed `mw-lax-1` first (first packet 185 ms; one download at
  1.26 MB/s). A copy of the cache with no `paths` dialed `mw-lax-1` first on both leases. Before `near_first`, a
  router with near samples only opened its four sessions on `mw-lax-1`.

# T-870: route: the life of a router for a program that starts it (ready file, exit codes)

**Source:** ToolKit PODNET1 report (rows 4, 7, 8, 12, 20; `.rescue-podnet/C-toolkit-report.md`), review E16.
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** L
**Status:** done

## Problem

A program that starts `podnet route` in place of passt (ToolKit) cannot see when the router is ready, which process
owns the wire and the published ports, or why a start failed. The published listeners bind after the ready point, a
second router on the same wire learns of the first one only after WARP is up, and a stop leaves the socket files.

## Premise

- Read: `src/cli/cmd/route.rs`, `src/router.rs`, `src/router/guest/pump.rs`, `src/router/guest/publish.rs`,
  `crates/podnet-core/src/net.rs`, `src/cli/signals.rs`; `.rescue-podnet/H-recon-lifecycle.md`.

## Approach

1. One start-failure line for each stage, with a documented exit code (64, 69, 75 or 78).
2. The published listeners bind before the ready point, all or none.
3. `--ready-file PATH`: an atomic private JSON record (identity of the process, guests, listeners, networks), written
   again at each change, removed at a clean stop while it is the own file.
4. `--start-timeout SECONDS` (from the end of the check of the file, exit 75), `--check-bind`, `READY=1` and
   `STOPPING=1` on `NOTIFY_SOCKET`.
5. Status keys for the peer of each wire, the published listeners and the networks.
6. The sockets behave as in v0.4.0-beta.27. The owner lock and the takeover of a stale socket are T-883.
7. Open: the merge of the change into the tree, the lease run of the merged tree, the run of ToolKit against it.

## Prove

```sh
cargo test -p podnet --lib router::
cargo test -p podnet --test route_life
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`. `docs/route-lifecycle.md`; the calls of 2026-12-22 on the lifecycle
with no owner locks and on the ready file and the watchdog (`docs/decisions.md`).

- A start that fails writes one line, `podnet: route start failed: stage=... resource=... reason=... exit=...: ...`,
  with no secret (`src/router/life/fail.rs`). Exit 0 (a clean stop, also a stop signal during the start), 64, 69, 75
  or 78. The published listeners bind before the ready point, all or none.
- `--ready-file PATH`: a private JSON record, written by rename at one commit point and again at each change, removed
  at a clean stop while it is the own file. A ready file is valid only while its `pid` lives with the same `boot_id`
  and `start_ticks`.
- `--start-timeout SECONDS` (exit 75), with a watchdog thread that ends the process at the deadline + 2 s (75) or 2 s
  after a stop signal (0). `--check-bind` reads `/proc/net/unix` and connects to no socket. `READY=1` and
  `STOPPING=1` on `NOTIFY_SOCKET`.
- Status keys `pid`, `podnet`, `networks`, and for each guest `peer`, `peer_changes`, `last_peer_change` and
  `publish_listeners`; the counter `publish_udp_no_peer`. The sockets behave as in beta.27.
- Tests: `each_start_failure_gives_one_line`, `the_toolkit_files_of_beta27_run`,
  `the_notify_socket_gets_ready_and_stopping` (`tests/route_life.rs`); `the_start_deadline_ends_a_stalled_start`,
  `the_checks_leave_a_running_router_alone`, `the_identity_names_the_process_that_runs`,
  `versions_hand_over_on_the_same_paths`, `the_watchdog_ends_a_stuck_start`, `a_stop_during_a_stuck_start_exits_0`
  (`tests/route_life_more.rs`); `a_busy_published_port_fails_before_the_wire`, `the_peer_of_a_wire_is_in_the_status`,
  `readers_see_only_whole_private_documents`, `a_name_with_two_spaces_keeps_its_bytes`, `the_check_never_connects`,
  `a_writer_that_does_not_start_keeps_the_first_cause`, `each_e46_row_leaves_no_secret` (`src/router/life/`).
- Results on lease-2 (the tree of review E46): `cargo test -p podnet --lib router::life`: 47 passed (two runs);
  `cargo test -p podnet --lib router::`: 167 passed; `cargo test -p podnet --test route_life_more` with a beta.27
  binary (`PODNET_STOCK_BIN`): 8 passed; `cargo test -p podnet --test exit_contract`: 11 passed;
  `cargo test -p podnet --test egress_policy`: 5 passed; `cargo test -p podnet-core --lib report`: 12 passed; fmt and
  clippy with `-D warnings`: clean. The whole workspace on lease-1 (main with the rounds to review E44): 194 test
  binaries pass; `error_words` fails on the proxy of that host; `pod_seccomp_dgram` and
  `the_stop_frees_each_resource_at_once` fail under load and pass alone (3 of 3);
  `network_spec_tailscale_is_a_hop_of_the_pod_and_refused_by_a_process_command` failed on the hidden socket path of
  the new label, and the test now names the hop.
- Lease gate R7-G2 (r7pre, lease-3 and lease-4, the `out` file of ToolKit, `.rescue-podnet/harness/GATES-R7.md`):
  PASS. The ready file is 0600 and `exe_sha256` matches; a second router fails with 69 in 271 ms; SIGTERM exits 0 and
  removes the ready file; `--start-timeout 1` on a network that does not come up exits 75; beta.27 and this build
  take over the leftovers of each other.
- The fixes of the last review (E48) of the watchdog, `--check-bind` and the redaction come with this commit; CI run
  the `ci` run of the commit of the tag `v0.4.0-beta.28` runs their tests. What that review leaves is T-888, T-889 and T-890. The owner locks are T-883.
- The final lease smoke (R7-G2 on the final binary) is in the notes of the commit of the `ci` run of the commit of the tag `v0.4.0-beta.28`.

# T-871: route: the guest wire answers as a host does (RST, ICMP, echo) and UDP goes to a member that carries it (GitHub #1004)

**Source:** ToolKit PODNET1 report (rows 10, 14, 18); GitHub #1004 (stage 1); review E16.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** partial

## Problem

A SYN to a closed port of the gateway gets no answer. UDP that no member can carry (a `process` proxy) is dropped for
5 s with no error, so QUIC waits. A group can give a UDP flow to a member that carries no UDP. An explicit `tcp_buffer`
below the MTU makes TCP slow. A ping to the gateway gets no answer.

## Premise

- Read: `src/router/guest/pump.rs`, `src/router/guest/udp.rs`, `src/router/guest/policy.rs`,
  `crates/podnet-core/src/network/balance.rs`, `src/router/guest.rs`; `.rescue-podnet/H-recon-router.md`.

## Approach

1. A SYN to a port of the router with no pinhole gets a RST.
2. A group gives UDP only to a member that carries UDP (`Dial::carries_udp`, PodUtils/podcrates@T-4506). A way with no
   UDP fails as unsupported (exit 80); a split needs UDP on both members.
3. A refused UDP flow gets an ICMP unreachable (code 3 or 13) at its first datagram, within a budget of each guest
   (`pod_hold::icmp`, PodUtils/podcrates@T-4507).
4. An explicit `tcp_buffer` below 4 times the MTU goes up to 4 times the MTU, with one warning.
5. ICMP echo to the gateway gets a reply.
6. A new peer of a wire gets a new UDP state. Output isolation from the old peer is T-881.
7. The receive storage of a UDP flow is T-882.
8. State: steps 1 to 6 are in this commit. Tests: `closed_gateway_syn_resets_locally`, `gateway_exception_is_narrow`,
   `gateway_echo_is_local`, `udp_refusal_reaches_guest`, `udp_refusal_reaches_a_linux_guest`,
   `icmp_budget_is_per_guest` (`src/router/guest/icmp_tests.rs`), `tcp_buffer_boundaries`, `only_warp_carries_udp`,
   `udp_group_exhaustion_stays_in_policy`; `cargo test -p podnet --lib router::`: 167 passed (lease-2). Lease gates G4
   of r7a and R7-G4 of r7pre: RST in 0 to 2 ms, ICMP 3/3 at once for UDP on `out`, 3 of 3 pings of the gateway. Open:
   the transfer of 256 MiB at MTU 65520 with `tcp_buffer: 65536` against `262080` on a lease (the bytes, the speed,
   the peak RSS), and the time of the TCP fallback of the ToolKit QUIC client behind a proxy.

## Prove

```sh
cargo test --lib router::
```

# T-872: route: IPv6, TTL and PMTU on guest wires, and IPv6 and ICMP in kernel mode (GitHub #1004)

**Source:** GitHub #1004.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** L
**Status:** open

## Problem

The guest wire is IPv4 only. The router sends no ICMP time exceeded and no "fragmentation needed". Kernel mode has no
IPv6 rules, kill switch or masquerade.

## Premise

- Read: GitHub #1004; `src/router/guest/pump.rs`, `src/router/guest/veth.rs`; `.rescue-podnet/H-recon-router.md` §4.

## Approach

1. TTL and PMTU errors that follow the selected way (review E16, C8).
2. IPv6 on the wire: a `net6` key, NDP and a policy for both families.
3. Kernel mode: drop forwarded IPv6 first (fail closed), then rules for both families.

## Prove

```sh
cargo test --lib router::
```

# T-873: route: a guest name that resolves to a blocked address at the far end (GitHub #1020)

**Source:** GitHub #1020; review E16 (C5).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** open

## Problem

A network that resolves names at its far end (`process`) gets the name from the guest. The policy checks the name
rules only; it does not check the address that the far end uses.

## Premise

- Read: `src/router/guest/guard.rs`, `src/router/guest/policy.rs`. A check that resolves the name on the host cannot close this:
  the host can get a public address while the far end connects to a blocked one (review E16).

## Approach

1. A mode that checks the address the far end actually uses (a numeric CONNECT after the check), with a test that
   stubs a public host answer and a loopback far answer.

## Prove

```sh
cargo test --lib router::
```

# T-874: route: answers of fake DNS for TXT, MX and SRV, with an explicit authority

**Source:** ToolKit PODNET1 report (row 9); review E16 (C6).
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

With `dns: fake`, the router answers A with a fake address and each other type with an empty answer. A guest program
that needs TXT, MX or SRV gets no data.

## Premise

- Read: `crates/podnet-netns/src/fakedns.rs`, `src/router/guest/udp.rs`. A forward of each question is a new egress channel
  (review E16).

## Approach

1. A forward only for an exact name, class, type, resolver and member that the configuration permits; no traffic to
   a resolver that the guest selects; SERVFAIL when the path is down.

## Prove

```sh
cargo test --lib router::
```

# T-875: route: a `unix-stream:` guest wire with a length before each frame (QEMU)

**Source:** ToolKit PODNET1 report (row 17); review E16 (C7).
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

QEMU `-netdev stream` and passt frame each Ethernet frame with a 4-byte big-endian length on a stream socket. The
router has only the `unix-eth:` (SOCK_SEQPACKET) wire, so a QEMU guest needs passt.

## Premise

- Read: `src/router/guest/wire.rs`. Do this after a run with a real QEMU (review E16).

## Approach

1. A bounded decoder for each peer and one ordered writer for data and ARP that keeps its offset across short writes.

## Prove

```sh
cargo test --lib router::guest
```

# T-876: route kernel mode: rules after Tailscale, rules kept, WAN devices followed, failover (GitHub #1005)

**Source:** GitHub #1005; pull requests #1009 to #1012.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

The kernel mode of `route` must keep tailscaled off the aggregate path, survive changes of other programs, follow a
WAN device that is made again, and fail over between WANs. The mark of the carriers of the WANs is T-908.

## Premise

- Read: pull requests #1009 to #1013 (one stack, in that order).
- The start of the kernel mode moved from `src/cli/cmd/route.rs` to `src/router/life/start.rs` after the pull
  requests, so #1009 and #1010 land there.

## Approach

1. Take #1009, #1010, #1011 and #1012 in order, one commit each, with the caveats of #1012 in the documents.

## Prove

```sh
cargo test -p podnet --lib router::kernel
```

## Done

2026-12-23, `25639252` (#1009), `415f80c4` (#1010), `7801a899` (#1011) and `82fc3b22` (#1012).

- #1009 (ask 2): with no `kernel.priority` and Tailscale on the host, the kernel rules start at the next thousand after
  the last rule of Tailscale (6000), else at 1000 (`src/router/kernel/coexist.rs`). A host with Tailscale and no
  `priority` gets its rules moved from 1000 to 6000: name this in the Breaking section of the notes of the next beta.
  `kernel.priority: 1000` keeps the old place. `route --check` prints the first priority, and a warning when a given
  priority comes before the rules of Tailscale.
- #1010 (finding 3): a keeper listens to the rule and route messages of rtnetlink. It writes the rules, the default
  routes of the tables and the kill switch again 150 ms after a deletion, and reads the kernel each 10 s
  (`src/router/kernel/keep.rs`). The probe of the WANs runs in the same loop.
- #1011 (finding 4): the keeper also listens to the link messages. A WAN device that is made again gets its routes for
  the new ifindex. An absent device leaves the WAN out, and the router keeps running.
- #1012 (ask 4): `kernel.mode` (`weighted` or `failover`), `gateway: auto`, and flows that keep their WAN by the
  conntrack mark (`src/router/kernel/failover.rs`, `src/router/kernel/guard/sticky.rs`). `docs/router.md`, Failover,
  gives the limits. Failover follows the health steps, not `protect`, and has no auto probe.
- Tests: `coexist_default_priority_goes_after_tailscale`,
  `coexist_gives_a_section_its_priority_and_the_line_of_the_start`, `route_kernel_goes_after_tailscale_in_a_namespace`,
  `keep_reads_the_deletions_that_touch_the_plan`, `route_kernel_keeper_restores_deleted_rules_in_a_namespace`,
  `failover_takes_the_first_wan_that_takes_flows`, `failover_follows_the_health_steps_not_protect`,
  `failover_with_no_health_section_gets_no_auto_probe` and `route_kernel_failover_in_a_namespace`.
- Results on lease-1 (the tree of podcrates `v0.95.0` by a `[patch]` of the lease), `cargo test -p podnet --lib
  router::kernel`: 18 passed after #1009, 20 after #1010, 20 after #1011 and 25 after #1012. The namespace tests ran,
  with no skip. The whole workspace after #1012: 196 of 197 test binaries pass, 2734 tests. The other binary is
  `tests/error_words.rs`: the proxy of the lease answers 503 for an address with no answer. It failed there before too.
- Not run here: a host with tailscaled and WARP. The author of #1012 ran it on a shared machine with the build of the
  pull requests (the comment of #1012).
- Open: the carrier mark (#1013) is T-908. A repair waits for a probe round that runs: T-909.

# T-877: native development setup: the static profile and a refusal of incomplete tools (GitHub #1007)

**Source:** GitHub #1007; pull request #1008.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The native setup does not check that the tools it was asked for are there, and does not show the static profile.

## Premise

- Read: pull request #1008.

## Approach

1. Take #1008 (the check of the requested tools). The static build smoke check of #1007 is T-910.

## Prove

```sh
python3 scripts/cloud-setup-test.py -v
```

## Done

2026-12-23, `fd246d72` (#1008).

- `scripts/cloud-setup.sh` stops with exit 1 and one line when the Rust release, `cargo fmt`, `cargo clippy`, or, with
  `--dev-tools`, the musl target, `musl-gcc`, `groff`, `mandoc` or `shellcheck` is missing after the setup.
  `scripts/session-start.sh` prints the command of the static profile.
- Results on lease-1: `python3 scripts/cloud-setup-test.py`: 7 tests, OK.
- Not run: a cold install and a fetch from a real offline cache (T-910).

# T-878: doctor: probe the Noise and relay protocols of Tailscale (GitHub #1016)

**Source:** GitHub #1016.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

`podnet doctor` checks TCP and TLS reachability of Tailscale only, not that the Noise and relay protocols work.

## Premise

- Read: GitHub #1016.

## Approach

1. A probe of the control Noise handshake and of a DERP relay greeting.

## Prove

```sh
cargo test --lib doctor
```

# T-879: Tailscale control transport: one managed relay CONNECT door with a scoped proxy environment (GitHub #1015)

**Source:** GitHub #1015.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

A stock tailscaled behind a restricted host needs a control path; ToolKit runs its own control relay for it.

## Premise

- Read: GitHub #1015. Under `via: warp` a stock tailscaled joins with no relay (ToolKit PODNET1).

## Approach

1. One CONNECT door of the relay for the control host, with a proxy environment only for tailscaled.

## Prove

```sh
cargo test --lib
```

# T-880: net ts-shims: helpers for a minimal rootless session with no compiler (GitHub #1014)

**Source:** GitHub #1014.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The ts-shims need a compiler on the host for the server-only user helpers.

## Premise

- Read: GitHub #1014.

## Approach

1. Ship the helpers prebuilt in the static binary.

## Prove

```sh
cargo test --lib
```

# T-881: route: UDP output of an old peer of a guest wire can reach the new peer

**Source:** the reviews of the work of `v0.4.0-beta.28` (2026-12-22).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** open

## Problem

The stack of a wire is shared. After a new peer takes the wire, a UDP reply of the old peer that is already in the
stack can reach the new peer. A gate of the writer drops it for 5 s, but not a later fragment, and not after the new
peer opens a flow of the same address pair. A second change of the peer replaces the set of the gate.

## Premise

- Read: `src/router/guest/pump.rs`, `src/router/guest/udp.rs`, `docs/router.md`.
- v0.4.0-beta.27 keeps each flow across a change of the peer.
- Not measured: how often a reply arrives after the change.

## Approach

1. Keep the identity of the peer through the output of the stack and through fragmentation, or discard all old UDP
   output before the writer of the new peer starts.
2. A test with a late UDP reply on a used address pair, and with a fragment.

## Prove

```sh
cargo test -p podnet --lib router::
```

# T-882: route: measure the receive storage of each UDP flow of a guest

**Source:** the reviews of the work of `v0.4.0-beta.28` (2026-12-22).
**Category:** measurement
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

Each UDP flow holds a receive buffer of 64 KiB. The cost in memory with many flows is not measured.

## Premise

- Read: `src/router/guest/udp.rs`.
- Not measured: the resident memory and the CPU for each 100 MiB.

## Approach

1. Measure the current build and a build with a shared or lazy buffer, in pairs: resident memory, CPU for each
   100 MiB, and delivery of each datagram up to 65507 bytes.
2. Change the buffer only when the measurement shows a gain with no loss of delivery.

## Prove

```sh
cargo test -p podnet --lib router::guest::udp
```

# T-883: route: owner locks of the paths and a safe takeover of a stale socket

**Source:** the reviews of the work of `v0.4.0-beta.28` (2026-12-22).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** open

## Problem

A start connects to a socket path to see if it is live. A second router of `v0.4.0-beta.27` can take a live wire:
a wire does not answer as a stream. Socket files stay after a stop. No lock names the owner of a wire, of a control
socket or of a state directory.

## Premise

- Read: `src/router/guest/wire.rs`, `crates/podnet-core/src/net.rs`.
- Measured on lease-2: a second `v0.4.0-beta.27` router removed and bound the wire of the first one.
- Two designs failed their reviews: a lock file with the identity of the socket, and removal by the inode.

## Approach

1. Design the ownership again: the lock, the proof that a socket is stale, and the removal, with no window between
   the check and the change.
2. Look in podcrates first; ask for the host helper there.
3. A second router fails at once and names the owner. A wire of a live router is never removed.

## Prove

```sh
cargo test -p podnet --lib router::
```

# T-884: route: a group source MAC passes the address binding of an Ethernet guest wire

**Source:** the reviews of the work of `v0.4.0-beta.28` (2026-12-22).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** open

## Problem

On a `veth:` or `unix-eth:` wire, a frame with a group source MAC passes the check that binds each address to one
MAC. A frame to the MAC of the gateway takes that result with no check of the IP address.

## Premise

- Read: `src/router/guest/veth.rs` (`learn_at`), `src/router/guest/pump.rs`.
- Found by review. No test reproduces it.

## Approach

1. Drop a frame with a group source MAC.
2. A table test of the source MAC and IP cases on a raw wire.

## Prove

```sh
cargo test -p podnet --lib router::guest::veth
```

# T-885: route: the echo reply checks its size late, and an all-zero reply has a wrong checksum

**Source:** the reviews of the work of `v0.4.0-beta.28` (2026-12-22).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

An echo request over the MTU is checked, copied and then dropped, and it keeps its budget token. A reply with an
identifier, a sequence and data of zero gets the checksum 0 where it needs `0xffff`.

## Premise

- Read: `src/router/guest/icmp.rs`; `PodUtils/podcrates:crates/pod-hold/src/icmp.rs`.
- Found by review. No test reproduces it.

## Approach

1. Compute the size of the reply from the header before the payload is read.
2. Fix the checksum of the all-zero reply in `pod-hold`, with a test.

## Prove

```sh
cargo test -p podnet --lib router::guest::icmp
```

# T-886: warp: the fixes of pull request #1025 (GitHub #1022, #1023, #1024)

**Source:** GitHub #1022, #1023, #1024; pull request #1025.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A TCP flow that was open at the byte cap of the WebSocket relay was cut (#1022). Behind a TLS-terminating middlebox,
each new WARP session tried the direct path again and read the device record again (#1023). `cargo test` stopped on a
terminal, and a test of `initcfg` failed under umask 0077 (#1024).

## Premise

- Read: pull request #1025.

## Approach

1. Take podcrates v0.94.0 (Split-HTTP, the renewal of a relay session at the byte cap).
2. Skip the direct leg after a middlebox refused it, for the life of the process.
3. Give the tests no terminal and a fixed umask.

## Prove

```sh
cargo test --lib warp::
```

## Done

2026-12-20, commit 71b92aaa (pull request #1025, merged as 2d4e73c3), in v0.4.0-beta.27. Tests:
`middlebox_leg_state_persists_direct_stopped_ttl` (#1023), `own_relay_with_unlimited_cap_lifts_sixty_mib_limit` (#1022).

# T-887: route: UDP to a name of fake DNS goes through a network that carries UDP

**Source:** the lease gate G4 of candidate r7a, 2026-12-22 (`.rescue-podnet/harness/GATES-R7A.md`).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

With `dns: fake`, a guest name resolves to a fake address. A TCP flow to that address goes to the member with the
name, and the member resolves it at its far end. A UDP datagram to a fake address goes nowhere, also on a `warp`
member that carries UDP: QUIC and STUN to a name do not work (beta.27: silent drop; now: ICMP unreachable code 13 at
once). UDP to an address literal works over WARP.

## Premise

- Read: `src/router/guest/udp.rs`, `src/router/guest/icmp.rs`, `crates/podnet-netns/src/fakedns.rs`, the UDP open of
  `crates/podnet-core/src/network/balance.rs`, the in-tunnel resolver of `pod-warp` (`lookup_cached`).

## Approach

1. A UDP flow to a fake address opens on the member that the name selects, with the name: the member resolves it
   (WARP: the in-tunnel resolver with its cache) and sends to the address.
2. A member that carries no UDP keeps the ICMP unreachable of T-871.
3. The policy checks the name and the address, as for TCP.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-22, this commit; the `ci` run of the commit of the tag `v0.4.0-beta.28`. podcrates `v0.95.0`: `Dial::datagrams_to` (PodUtils/podcrates@T-4506)
and `WarpNet::datagrams_to`.

- With `dns: fake`, a UDP flow of a guest to a fake address goes out as its name. `Policy::udp` gives the name after
  the checks of TCP, the rules choose the way by the name, and the way resolves it: `warp` with `lookup_cached` in the
  tunnel, a way that resolves on this host with the resolver chain of the router. The router checks each address,
  also the IPv4 address inside an IPv6 address (IPv4-mapped, IPv4-compatible, `64:ff9b::/96`, each layout of
  `64:ff9b:1::/48`, 6to4). The flow sends to the first address that passes. Each answer comes from the fake address.
- A way with no UDP gives ICMP code 3 before a lookup; a refused name or address gives code 13. `race` and
  `failover` give a name for UDP to one way only. A UDP send that waits 5 s ends its flow, and the open of a flow has
  the dial limit.
- Tests: `a_fake_address_goes_out_as_its_name`, `a_refused_name_gets_its_icmp_code`
  (`src/router/guest/fake_udp_tests.rs`); `guest_policy_checks_the_ipv4_inside_a_resolved_address`,
  `guest_wire_udp_a_stalled_way_frees_its_flow`, `guest_guard_asks_no_resolver_for_a_way_with_no_udp`;
  `a_udp_flow_to_a_name_resolves_on_its_lane` (`src/warp/pool_tests.rs`); `a_name_for_udp_goes_to_one_way_only`
  (`crates/podnet-core/src/network/race.rs`); in `pod-warp`, `a_session_carries_udp_to_a_name`.
- Results on lease-2: `cargo test -p podnet --lib router::`: 125 passed (two runs);
  `cargo test -p podnet-core --lib network::`: 69 passed; `cargo test -p podnet --lib egress::`: 11 passed;
  `cargo test -p podnet --lib warp::pool`: 24 passed; clippy with `-D warnings`: clean. After the merge into main,
  on lease-1: `cargo test -p podnet --lib router::`: 161 passed.
- Lease gate R7-G4 (r7pre, `.rescue-podnet/harness/GATES-R7.md`): a STUN request to a name over `warp` gets its answer
  in 29 ms (lease-3) and 39 ms (lease-4), as fast as to the address. beta.27 drops it, and r7a answers ICMP 3/13. On
  `out`, each UDP flow gets ICMP 3/3 at once.
- The flow does not try the next address when the first one gives no answer.

# T-888: route: `--check-bind` does not see a listener in another network namespace

**Source:** the last review of the life of `route` (T-870), 2026-12-22.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`--check-bind` looks for a live socket at each unix path of the file (a wire, a door, the control socket) in
`/proc/net/unix`. That list holds only the sockets of the network namespace of the check. A router in another network
namespace that listens at the same path is not in the list: the check says `free`, and the start then fails with 69
(`in-use`). `docs/route-lifecycle.md` says so.

## Premise

- Read: `src/router/life/check.rs`, `docs/route-lifecycle.md` (`--check-bind`). The call of 2026-12-22 on the ready
  file and the watchdog (`docs/decisions.md`): `--check-bind` reads `/proc/net/unix` and connects to no socket.
  A connect to a wire takes the wire of the guest (T-868).
- Not measured: how often a program runs `route` and its check in two network namespaces. Not read: whether the
  name of a socket in the list of another namespace is the same path for this process (a mount namespace can differ).

## Approach

1. Find the other network namespaces that this user can read (`/proc/PID/ns/net` of the processes of this user).
   Read `/proc/PID/net/unix` one time for each namespace, with the same rules for the name and for the staging
   directory.
2. A namespace that the check cannot read leaves a doubt: the line of the endpoint says so.
3. Connect to no socket.
4. A test with a listener in a network namespace of `unshare -rn`; it skips where the host refuses the namespace.

## Prove

```sh
cargo test -p podnet --lib router::life::check
```

## Done

2027-01-01, `d357c31e`, `71da348a`, `11442d24`, `e3fad120`. `--check-bind` and the start see unix sockets of other network namespaces, also beside `systemd --user` and a container. Test: `a_wire_in_another_namespace_is_busy`, which saw a free path without the repair. Not proved: a namespace with no visible process is not seen.

# T-889: route: the watchdog writes no line when stderr is a regular file

**Source:** the last review of the life of `route` (T-870), 2026-12-22.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

At the deadline of `--start-timeout` + 2 s, the watchdog ends a stuck start with exit 75 and the start-failure line.
It writes the line only when stderr is a pipe, a socket or a terminal. When stderr is a regular file (the log file of
the program that starts the router), the exit is 75 with no line: the log does not name the stage that was stuck.

## Premise

- Read: `src/router/life/watchdog.rs` (the arm checks stderr with `fstat` and `isatty`; the exit sets `O_NONBLOCK`,
  does one `write` and calls `_exit`), `docs/route-lifecycle.md`.
- The call of 2026-12-22 on the ready file and the watchdog (`docs/decisions.md`): the exit path writes one line
  that was made at the start and does no other work. `O_NONBLOCK` has no effect on a regular file: a write to a file
  on a remote or a stalled file system can wait.
- Not measured: how often a program gives a regular file as stderr of `route`.

## Approach

1. At the arm, when stderr is a regular file, start a second thread that waits on a pipe and then writes the line
   that the arm made.
2. At the exit, the watchdog wakes that thread, waits for it for at most 100 ms, then calls `_exit`: a write that
   waits does not hold the exit.
3. The exit path takes no lock and allocates nothing. Record the change of the call of 2026-12-22 ("does no other
   work") in `docs/decisions.md`.
4. A row of `the_watchdog_ends_a_stuck_start` with stderr as a regular file: the line is in the file, and the exit is
   75 within the bound.

## Prove

```sh
cargo test -p podnet --test route_life_more
```

## Done

2027-01-01, `941f899b`. The watchdog writes its line also to a regular file, and waits 100 ms for it at most. Test: `the_watchdog_ends_a_stuck_start`, which found no line without the repair. Not proved: a file system that stalls, where the line can be lost.

# T-890: route: the start-failure line hides secrets by rules for known kinds of text

**Source:** the last review of the life of `route` (T-870), 2026-12-22.
**Category:** chore
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The start-failure line of `route` (`src/router/life/fail.rs`, `clean`) and the mask of the report
(`crates/podnet-core/src/report.rs`, `crates/podnet-core/src/report/spans.rs`) find a secret by rules for kinds of
text, not by the type of a value. A secret of a kind that no rule covers goes into the line. The rules cover these
kinds:

- each value that the process gives to the mask, and the value of a proxy variable (`HTTPS_PROXY`, `HTTP_PROXY`,
  `ALL_PROXY`, also in lower case) that has a user part;
- the user part of a URL (`user:pass@`), and the query and the fragment of a URL (after `?` or `#`);
- the value of an `Authorization:` or a `Proxy-Authorization:` header after its scheme word;
- the word after `Bearer`, and the word after `Basic` when it is a base64 word of 4 characters or more;
- each word of 32 hexadecimal characters or more;
- the value of `KEY=VALUE` and of `KEY: VALUE` (also in quotes) when the key ends with `token`, `key`, `secret`,
  `password`, `passwd`, `pass`, `auth`, `sig`, `signature` or `credential`;
- each network spec of the file and its part after the scheme (not a pure scheme word such as `direct` or `warp`; a
  part of 1 to 3 bytes only as a whole token).

Then each control character becomes a space, and the text stops at 400 bytes.

## Premise

- Read: `src/router/life/fail.rs` (`clean`, `hide`, `secret_pair_spans`, `SECRET_KEYS`, `whole_token`),
  `crates/podnet-core/src/report.rs` (`mask`, `hidden_values`), `crates/podnet-core/src/report/spans.rs`
  (`mask_spans`).
- Tests: `each_e46_row_leaves_no_secret` (`src/router/life/fail.rs`), `each_place_of_the_mask_is_a_span`
  (`crates/podnet-core/src/report/spans.rs`).
- Not measured: the kinds of secret in the errors of each kind of network and of the crates of podcrates.

## Approach

1. Keep the list of the kinds in the module doc of `src/router/life/fail.rs`.
2. A new kind of secret (a new form of a spec, a new flag or variable that holds a secret, a new form of a header or
   of a query) gets its rule and a row of the table test of `src/router/life/fail.rs` in the same change.
3. Where a cause holds a value of a known secret type, give the line the class of the cause in place of its text.

## Prove

```sh
cargo test -p podnet --lib router::life::fail
cargo test -p podnet-core --lib report
```

# T-891: route: the shared probe, a confirmed Down, the end of published UDP mappings and the failover gate (review E14)

**Source:** review E14 of the defaults of the groups (T-866) and of the published UDP ports (T-863), 2026-12-21.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

Review E14 left these gaps after T-866 and T-863:

1. Two groups that check the same way, target and egress each run their own check: the router shares no check.
2. In the auto probe, silent misses (timeouts) of a member beside a member that passes do not take it `Down`: the
   health tracker needs a clean failure for that change, and a miss with no passing member can count toward a later
   change. `protect` stops new flows to the member at its first miss.
3. The end of a UDP mapping of `publish` (a stop, an idle end) does not wait for its listener and its worker. A start
   right after can find the old host socket still bound. A datagram that comes at the idle end can go with no drop
   count.
4. `route --check` does not show the probe that the router runs (the target, the interval, the source of the default).
5. The failover gate of a `unix-eth:` guest has not run: on two leases, a hard close and a silent drop of a member give
   a verified answer within 5 s in 10 of 10 trials, and the healthy TCP and UDP flows stay.

## Premise

- Read: `.rescue-podnet/astra/E14-review-pn-router.md` (rows 3 and 5, and the release tests), `src/router/probe.rs`,
  `src/router/auto.rs`, `crates/podnet-core/src/network/health.rs`, `src/router/guest/publish.rs`.
- The design of the auto probe is review E9: a silent `Down` only with a member that passes in the same rounds, and no
  renewal of each member when the shared target fails for all.
- Not measured: the time to `Down` of a silent member; how often a restart finds a bound host socket.

## Approach

1. Key each check by its way, target and egress; run one check for each key in a round, and give its result to each
   group.
2. In the auto mode, count toward `Down` only the timeouts in a row that a passing member confirms in the same round.
   Keep the guard of an outage that each member sees. Two assertions apart: the first miss moves new flows; the third
   confirmed miss gives `Down`.
3. Give the end of a UDP mapping a point that the router waits for (the listener and the worker end). At the idle end,
   each datagram goes out or counts as dropped.
4. `route --check` prints the probe that the router runs.
5. Run the failover gate on two leases.

## Prove

```sh
cargo test -p podnet --lib router::
cargo test -p podnet-core --lib network::
```

# T-892: route: a stop signal before the watchdog takes it, with a runtime that stalls and no start deadline

**Source:** the last review of the life of `route` (T-870), 2026-12-22.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`route` installs the signal action of the watchdog after tokio takes SIGTERM, SIGINT and SIGHUP. A stop signal that
tokio takes before that action exists reaches the watchdog only through a task of tokio. When the runtime then stalls
and the start has no `--start-timeout`, the watchdog has no bound: the start can wait with no end.

## Premise

- Read: `src/router/life/watchdog.rs` (`install`, `arm`, the task that records a stop), `src/cli/signals.rs`,
  `src/cli/cmd/route.rs`, `docs/route-lifecycle.md`.
- The window is the time between the stream of tokio and the install of the action, at the start of `route`. Two faults
  must come together: a signal in that window and a runtime that stalls. With `--start-timeout`, the bound holds.

## Approach

1. Install the action of the watchdog in the same call that makes the streams of tokio, so that no window stays; or
   read a pending signal from the stream of tokio on the watchdog thread with no task.
2. A test that sends SIGTERM between the two installs (a test hook), stalls the runtime and checks the exit 0 by the
   bound.

## Prove

```sh
cargo test -p podnet --test route_life_more
```

## Done

2027-01-01, `308a5336`. A stop signal in the first moments of `route` ends the start with no help of the runtime. Test: `route_stop_before_arm_needs_no_runtime`, which failed with the old order.

# T-893: route: a ready file that another file replaced logs "route start failed ... exit=78" while the router runs on and exits 0 (GitHub #1030)

**Source:** GitHub #1030 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

`r.yml`:

```yaml
networks:
  out: direct
control: unix:/workspace/qa28/w/r9/ctl.sock
doors:
  - listen: 127.0.0.1:31081
    via: out
    dns: 127.0.0.1:31053
    dns_upstream: 1.1.1.1:53
```

```sh
podnet route --config r.yml --ready-file /workspace/qa28/w/r9/ready.json > o2.txt 2> e2.txt & PID=$!; sleep 1.5
echo '{"other":1}' > other.json; mv other.json ready.json          # another file comes to the path
podnet route --control unix:/workspace/qa28/w/r9/ctl.sock --add-network lab=socks5h://127.0.0.1:1090 >/dev/null; echo "add rc=$?"
sleep 1; kill -TERM $PID; wait $PID; echo "router rc=$?"; cat ready.json; grep -v INFO e2.txt
```

Output:

```text
add rc=0
router rc=0
{"other":1}
podnet: route  add-network lab
podnet: route  route start failed: stage=ready resource=file:/workspace/qa28/w/r9/ready.json reason=invalid exit=78: another file came to the path; podnet does not replace it
```

**What the documents promise**

- `docs/route-lifecycle.md:94-95`: "When another file came to FILE, that file stays and the router writes no more." (this holds: the other file stays)
- `docs/exit-codes.md:74-75`: "A start of `podnet route --config FILE` that fails gives one line on stderr and one exit code. The line has this form: `podnet: route start failed: stage=STAGE ... exit=CODE: TEXT`".
- `docs/route-lifecycle.md:43`: "\"Ready\" means that the start passed the commit point."

**What happened instead**

The router was ready (it had written the ready file, seq 1, and it served `--control`). When the write after the
`--add-network` change found another file at the path, the router wrote the line of a failed start,
`route start failed: stage=ready ... exit=78`, and went on running. It then stopped with exit 0 at SIGTERM. The line
says that a start failed with exit 78, but no start failed and the process did not exit 78. A supervisor or a script
that reads stderr for `route start failed` takes a running router for a failed one.

**Each time**

Yes: 2 of 2 runs (two directories, two configs: a guest wire and a door).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/life/ready.rs` (the text of the fault), `src/router/life/start.rs`, `src/router/life/fail.rs`.

## Approach

1. A fault of the ready file after the commit point does not use the line of a failed start. Write its own warning
   line, with no `route start failed` and no `exit=`.
2. A test replaces the ready file of a ready router, changes a network, and checks stderr, the file that came and the
   exit code 0.

## Prove

```sh
cargo test -p podnet --test route_life
```

## Done

2027-01-01, `48f6a380`. A ready file that another file replaced gives a warning, and the router runs on and exits 0. Test: `route_ready_update_warns_once`, which got the line of a failed start without the repair.

# T-894: route: publish takes the network and the broadcast address of the guest net as a guest address (GitHub #1031)

**Source:** GitHub #1031 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

`r.yml`:

```yaml
networks:
  out: direct
guests:
  - wire: unix:/workspace/qa28/w/r8/g.sock
    net: 10.66.0.0/24
    via: out
    publish:
      - udp:127.0.0.1:29053=10.66.0.255:5353
      - udp:127.0.0.1:29054=10.66.0.0:5353
```

```text
$ podnet route --config r.yml --check
podnet: route  r.yml: 1 networks, 0 groups, 0 doors
podnet: route  guest 0: wire unix:/workspace/qa28/w/r8/g.sock net 10.66.0.0/24 via out
exit 0
```

The same for a TCP entry (`127.0.0.1:28013=10.66.0.255:22`, `127.0.0.1:28012=10.66.0.0:22`) and for the broadcast
address of a `/30` (`net: 10.66.0.0/30`, `udp:127.0.0.1:28014=10.66.0.3:53`): `--check` exits 0.

The gateway is refused, as expected:

```text
$ podnet route --config c.yml --check-bind      # publish: 127.0.0.1:28003=10.66.0.1:22
podnet: c.yml: guests[0].publish[0]: 10.66.0.1 is not a guest address of the net
exit 78
```

At run time, with a test guest on the wire (a SOCK_SEQPACKET client that prints each IPv4 packet that it gets), one
datagram to each listener:

```text
udp 10.66.0.1:61255 -> 10.66.0.255:5353 len 2
udp 10.66.0.1:60280 -> 10.66.0.0:5353 len 2
```

The router sends the datagrams of the host to the broadcast address and to the network address of the guest net.

**What the documents promise**

- `docs/router.md:369` (`publish`): "the router listens on the address `HOST:PORT` of the host ... and opens each
  connection or UDP flow into the guest, to `A.B.C.D:PORT`".
- `docs/router.md:265-266`: "The router drops a packet whose source is outside `net`, whose destination is in
  `net` (...), a multicast or broadcast address".
- `docs/router.md:539-540`: "The datagrams of the guest address to that port go back to the client ... A datagram
  from another address or port of the guest goes nowhere."
- The check of the file says of the gateway "is not a guest address of the net".

**What happened instead**

The check takes the network address (`10.66.0.0`) and the broadcast address (`10.66.0.255`, `10.66.0.3` of a `/30`)
as a guest address of `publish`, and the router sends the flows of the host to them. No guest has such an address: an
answer of a guest comes from its own address, which the mapping of a UDP entry does not take (`docs/router.md:539-540`), so the
entry can never work, and the router puts broadcast datagrams on the wire, which it drops in the other direction.
The check refuses the gateway with "is not a guest address of the net", but not these two.

**Each time**

Yes, each run (3 configs).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/guest/publish.rs` (the check of a guest address).

## Approach

1. The check of `publish` refuses the network address and the broadcast address of `net` with the line of the gateway
   ("is not a guest address of the net", exit 78). Keep the two addresses of a `/31` and the one address of a `/32`,
   if the check takes such a net.
2. A table-driven test: each of the two addresses for TCP and UDP, with `/24` and `/30`, at `--check` and at
   `--add-guest`.

## Prove

```sh
cargo test -p podnet --test router_config
cargo test -p podnet --bin podnet publish
```

## Done

2027-01-01, `ae012e41`, `10388a6c`. `publish` takes a host address of the guest net only, in the file, at `--add-guest` and on the control socket. Test: `route_publish_needs_a_host_address`, which passed the network address without the repair. Not proved: `/31` and `/32` nets have no row.

# T-895: man exit-status: the row 75 does not name route --start-timeout (no case of route in the page) (GitHub #1032)

**Source:** GitHub #1032 (the black-box QA pass of 0.4.0-beta.28).
**Category:** docs
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

A router whose network does not come up in time (a `tailscale:` socket that accepts and never answers):

```text
$ podnet route --config r.yml --start-timeout 1
podnet: route start failed: stage=network resource=step:network reason=deadline exit=75: the start was not done in 1 s (--start-timeout); it waited at this step
exit 75
```

The same with `--detach --name ts1 --no-restart` (the parent exits 75), and with `--ready-file` (exit 75).

```text
$ podnet man exit-status | grep -n -i -E "route|start-timeout|ready-file|check-bind"
(no line; exit 1)
$ podnet man exit-status | sed -n '/^  75/,/^  77/p'
  75 (tempfail)
      The quick-tunnel service refused a provision for now (HTTP 429): the
      error report (PODNET_ERROR_PROGRAM) has retry_after_s. Also: the edge
      refused the registration of a tunnel at two starts, and asks for a retry
      or does not know the new quick tunnel. Also: --detach lost the pipe to
      the command that started it. Try again later.
```

**What the documents promise**

- `podnet route --help`, `--start-timeout`: "a start not done then undoes each step and exits 75".
- `docs/exit-codes.md:83`: "| any | 75 | deadline | `--start-timeout` (from the end of the check of the file) ended
  before the commit |", and `docs/exit-codes.md:128-129`: "75 is the code of `--start-timeout`."
- `docs/exit-codes.md:35`: "`podnet man exit-status` gives the full list."
- The QA rule: each exit code is one that `podnet man exit-status` documents.

**What happened instead**

`podnet man exit-status` names no case of `podnet route`: its row 75 lists the quick tunnel, the edge and `--detach`,
not `route --start-timeout` (nor the 75 of the watchdog of the start). The other new codes of a route start
(`publish`/`door`/`wire` 69, `not-a-socket` 64, `ready` 78) are in `docs/exit-codes.md` only. A user who reads
`podnet man exit-status` for exit 75 of `podnet route` reads "Try again later" about the quick-tunnel service.

**Each time**

Yes (the text of the manual).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/manual/mod.rs` (the page `exit-status`), `docs/exit-codes.md`.

## Approach

1. Add the cases of `podnet route` to the page `exit-status`: 75 (`--start-timeout` and the watchdog of the start),
   69 (`publish`, door, wire), 64 (a path that is not a socket) and 78 (the ready file).
2. A test that the row 75 of the page names `--start-timeout`.

## Prove

```sh
cargo test -p podnet --bin podnet manual
```

## Done

2027-01-01, `57c71f2a`. The page `exit-status` of the manual names the codes of a route start. Test: `route_start_codes_in_the_manual`, which failed without the repair.

# T-896: route: --json with --detach, which "changes nothing", makes a second start of the same instance exit 69 (GitHub #1033)

**Source:** GitHub #1033 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

A router with a guest wire, two published ports and a door (`r.yml` in `/workspace/qa28/w/r5`):

```text
$ podnet route --config r.yml --ready-file /workspace/qa28/w/r5/ready.json --start-timeout 20 --detach --name rt5
podnet: route  door tcp://127.0.0.1:26080  via direct
...
{"doors":[...],"event":"detached","name":"rt5","command":"route",...}
exit 0
$ podnet route --config r.yml --ready-file /workspace/qa28/w/r5/ready.json --start-timeout 20 --detach --name rt5
{"doors":[...],"event":"detached","name":"rt5","command":"route",...}
exit 0
$ podnet route --config r.yml --ready-file /workspace/qa28/w/r5/ready.json --start-timeout 20 --detach --name rt5 --json
podnet: --detach: the instance rt5 runs with other arguments; use --replace, or another --name
exit 69
```

**What the help promises**

- `podnet route --help`, `--json`: "With --status or a control flag: print the JSON document. With --detach it changes
  nothing: the start prints the JSON document".
- `podnet route --help`, `--name`: "A second start with the same name and the same arguments gives the same instance."

**What happened instead**

`--json`, which the help says changes nothing with `--detach`, makes the instance a different one: the same start with
`--json` added is refused with exit 69 ("runs with other arguments"). The output of both starts is the same JSON
document, so the flag changes nothing but the identity of the instance.

**Each time**

Yes.

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `crates/podnet-core/src/detach.rs` (the comparison of the arguments), `src/cli/cmd/route.rs`.

## Approach

1. The identity of a detached instance does not count a flag that changes nothing with `--detach`: `--json` of
   `route`. Look for the same fault in the other commands that take `--detach`.
2. A test starts a route with `--detach`, starts it again with `--json`, and gets the same instance with exit 0.

## Prove

```sh
cargo test -p podnet --test detach
cargo test -p podnet-core detach
```

## Done

2027-01-01, `84a85e9e`. `--json` does not change the identity of a detached router. Test: `route_detach_json_prints_the_document`, which got another instance without the repair. Not proved: the other commands with `--detach`.

# T-897: route: a busy DNS door fails the start with resource= of the TCP door, not of the DNS door (GitHub #1034)

**Source:** GitHub #1034 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

`r.yml`:

```yaml
networks:
  out: direct
doors:
  - listen: 127.0.0.1:32081
    via: out
    dns: 127.0.0.1:32053
    dns_upstream: 1.1.1.1:53
```

Another process holds the UDP port of the DNS door (`python3`: a UDP socket bound to `127.0.0.1:32053`):

```text
$ podnet route --config r.yml
podnet: route start failed: stage=door resource=tcp://127.0.0.1:32081 reason=refused exit=69: --dns 127.0.0.1:32053: Address in use (os error 98); another process has this UDP port; give another port (port 0 gives a free one)
exit 69
```

Another process listens on TCP `127.0.0.1:32053` (the TCP part of the DNS door):

```text
$ podnet route --config r.yml
podnet: route start failed: stage=door resource=tcp://127.0.0.1:32081 reason=refused exit=69: --dns 127.0.0.1:32053: Address in use (os error 98); another process has this address; give another port (port 0 gives a free one), or a unix socket (unix:PATH) where the command takes one
exit 69
```

For the same case (a run of the same file with the ports 31081 and 31053, TCP 31053 busy), `--check-bind` names the
right endpoint, and the start names the TCP door again (`resource=tcp://127.0.0.1:31081`):

```text
podnet: route  check-bind door tcp:127.0.0.1:31081: free
podnet: route  check-bind door dns:127.0.0.1:31053: busy: Address in use (os error 98)
```

**What the documents promise**

- `docs/exit-codes.md:83-84`: "RESOURCE names the file, the path, the address or the network (one word, with no
  secret)."
- `docs/exit-codes.md:76`: "| door | 69, 64 | in-use, refused, not-a-socket | a door or its DNS door (UDP or TCP)
  that cannot bind (69) ...".

**What happened instead**

The busy endpoint is the DNS door `127.0.0.1:32053`, but `resource=` names the TCP door `tcp://127.0.0.1:32081`, which
was free. A script that reads `resource=` to find the busy address gets the wrong one. The text after the colon also
names a flag `--dns`, which `podnet route` does not have (the key is `dns` of a door of the file).

**Each time**

Yes: 2 of 2 (UDP busy, TCP busy), and once more with ports 31081/31053.

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/life/start.rs`, `src/router/life/fail.rs`.

## Approach

1. The failure of a DNS door gives the DNS address in `resource=`, not the address of the TCP door.
2. The text of the cause names the key `dns` of the door, not a flag `--dns` that `route` does not have.
3. A test holds the UDP port, then the TCP port, of a DNS door and pins the line.

## Prove

```sh
cargo test -p podnet --test route_life
```

## Done

2027-01-01, `e1edbd2c`. A busy DNS door names its own address in `resource=`. Test: `route_busy_endpoints_name_the_listener`, which named the TCP door without the repair.

# T-898: route: an address in use gives reason=refused at a door, reason=in-use at a published port (GitHub #1035)

**Source:** GitHub #1035 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

Another process listens on the address (a `python3` TCP listener). A door at that address:

```yaml
networks:
  out: direct
doors:
  - listen: 127.0.0.1:32081
    via: out
```

```text
$ podnet route --config r.yml
podnet: route start failed: stage=door resource=tcp://127.0.0.1:32081 reason=refused exit=69: door 127.0.0.1:32081: Address in use (os error 98); another process has this address; give another port (port 0 gives a free one), or a unix socket (unix:PATH) where the command takes one
exit 69
```

A published port at an address in use (TCP, and UDP):

```text
$ podnet route --config r.yml          # publish: 127.0.0.1:23022=10.66.0.2:22, the port held by another process
podnet: route start failed: stage=publish resource=tcp:127.0.0.1:23022 reason=in-use exit=69: publish 127.0.0.1:23022: Address in use (os error 98)
exit 69
$ podnet route --config r.yml          # publish: udp:127.0.0.1:23053=10.66.0.2:53, the port held
podnet: route start failed: stage=publish resource=udp:127.0.0.1:23053 reason=in-use exit=69: publish 127.0.0.1:23053: Address in use (os error 98)
exit 69
```

The same for the DNS door of a door (UDP or TCP in use): `reason=refused`.

**What the documents promise**

- `docs/exit-codes.md:83-84`: "REASON is a word of the table."
- `docs/exit-codes.md:76-77`: door: "in-use, refused, not-a-socket"; publish: "in-use, refused".
- `docs/route-lifecycle.md:27-28`: a socket that answers is "refused (69, reason `in-use`)": `in-use` is the word
  of an endpoint that another process holds.

**What happened instead**

The same cause (EADDRINUSE: another process has the address) gives `reason=in-use` at the stage `publish` and
`reason=refused` at the stage `door`. A script that tells "busy, try another port" (`in-use`) from "the host refuses"
(`refused`, as the EPERM of a UDP publish in the lab `proxy-only`: `reason=refused ... Operation not permitted`)
gets the wrong word for each busy door.

**Each time**

Yes (door TCP, DNS door UDP, DNS door TCP: 3 of 3).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/life/start.rs` (the reason of `AddrInUse`), `src/router/life/fail.rs`.

## Approach

1. Each address in use gives `reason=in-use`: a door, a DNS door (UDP and TCP) and a published port. `refused` stays
   for the other refusals of the host.
2. A test holds each kind of address and pins the reason.

## Prove

```sh
cargo test -p podnet --bin podnet router::life
cargo test -p podnet --test route_life
```

## Done

2027-01-01, `e1edbd2c`. The code of `main` already gave `reason=in-use` at each busy door and published port, so no code changed for this report. Test: `route_busy_endpoints_name_the_listener` pins it. Not proved: which commit after `v0.4.0-beta.28` changed the reason.

# T-899: relay connect: a connect token that the relay refuses (403) exits 78, the help table gives 77 for relay (GitHub #1036)

**Source:** GitHub #1036 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

A connect token that the relay does not know (no pair of that name exists):

```text
$ PODNET_RELAY_CONNECT_TOKEN=qa28-bogus-token podnet relay connect qa28-nosuch-pair < /dev/null
podnet: the relay refused the connect token for qa28-nosuch-pair (403)
exit 78
```

**What the help and the manual promise**

- `podnet --help`, "Exit codes": "77  no-perm  authentication failed or the peer is not in the allow list (link, send,
  receive, relay, service)" and "78  config  a schema, policy, protocol or suite mismatch (init, rules, status, harness,
  link)": `relay` is a command of 77, not of 78.
- `docs/exit-codes.md:14-15`: the same rows; `docs/exit-codes.md:47`: "77: the peer is not in the allow list, or its
  authentication failed."
- `podnet man exit-status`, 78: "a variable of the environment such as PODNET_EDGE, or a configuration file given with
  --config. Also a tunnel token or a credentials file".

**What happened instead**

The relay refused the token (HTTP 403: an authentication that failed), and the command exited 78 (config). The table
of `podnet --help` gives 77 for a failed authentication of `relay`, and names no 78 for `relay`. A script that retries
on 78 as "fix the configuration" and stops on 77 as "refused" makes the other choice from the table.

**Each time**

Yes (3 of 3).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/relay_reverse.rs` (the refusal of the connect token), `src/relay_reverse/resume.rs`.
- T-855 (open) holds the same finding. Close the two entries in one change.

## Approach

1. Do this with T-855: it is the same finding from the pass of `0.4.0-beta.26`.
2. A token that the relay refuses (403) exits 77. A token that does not parse stays 78.
3. A test with a relay stand-in that answers 403 pins the exit code, and `docs/exit-codes.md` agrees.

## Prove

```sh
cargo test -p podnet --test relay_listen
cargo test -p podnet --bin podnet relay
```


# T-900: relay connect: a missing pair file exits 69 (and a missing --token-file 64), not 66 (GitHub #1037)

**Source:** GitHub #1037 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

No `--token` and no local pair file of that name:

```text
$ podnet relay connect qa28-nosuch-pair < /dev/null
podnet: no --token, and the local pair cannot be used: no pair at /workspace/qa28/home/.local/state/podnet/relay/pair-qa28-nosuch-pair.json (podnet relay pair)
exit 69
```

The same exit 69 with `--relay wss://nothing.invalid`, `--relay wss://127.0.0.1:1` and `--proxy http://127.0.0.1:1`
(nothing is dialed).

A token file that is missing:

```text
$ podnet relay connect qa28-nosuch-pair --token-file /nonexistent/tok < /dev/null
podnet: reading /nonexistent/tok: No such file or directory (os error 2)
exit 64
```

**What the manual promises**

- `podnet man exit-status`, 66 (no-input): "A file that must exist is missing".
- `podnet man exit-status`, 69 (unavailable): "A service or a network path is not available".
- `docs/exit-codes.md:40-42`: "66: a file that must exist is absent. The line names the file. 69: the path is
  disabled by policy, or the service does not answer. The line names the policy or the service".

**What happened instead**

The cause is a missing file (the line names it: `no pair at .../pair-qa28-nosuch-pair.json`), and no service was
asked, but the exit is 69 (a service or a path not available), not 66 (a file that must exist is missing). A script
that waits and retries on 69 retries a command that can never work until `podnet relay pair` runs. The missing
`--token-file` exits 64 (a bad command line), also not 66.

**Each time**

Yes (4 of 4 for the pair file; 1 of 1 for the token file).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/cli/cmd/relay.rs` (the load of the pair and of `--token-file`).

## Approach

1. A pair file that does not exist, and a `--token-file` that does not exist, exit 66, and the line names the file and
   the step (`podnet relay pair`).
2. A test for each case pins the exit code and the line.

## Prove

```sh
cargo test -p podnet --bin podnet relay
cargo test -p podnet --test exit_contract
```


# T-901: forward / route: the error that lists the forms of a warp network spec leaves out warp:lanes=N (GitHub #1038)

**Source:** GitHub #1038 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

```text
$ podnet forward --network warp:bogus -L 127.0.0.1:39001=1.1.1.1:443 --run-for 1
podnet: --network: warp:bogus: the forms are warp, warp:identity=FILE, warp:tor=auto|webtunnel|meek and warp:cfaccess=HOST
exit 64
$ podnet forward --network warp:relay=off -L 127.0.0.1:39001=1.1.1.1:443 --run-for 1
podnet: --network: warp:relay=off: the forms are warp, warp:identity=FILE, warp:tor=auto|webtunnel|meek and warp:cfaccess=HOST
exit 64
```

The same list in a router file (`networks: {n: warp:relay=off}`):

```text
podnet: route start failed: stage=config resource=file:c.yml reason=invalid exit=78: c.yml: networks.n: warp:relay=off: the forms are warp, warp:identity=FILE, warp:tor=auto|webtunnel|meek and warp:cfaccess=HOST
exit 78
```

`warp:lanes=N` is a form that the parser takes (`route --check` of `n: warp:lanes=2` exits 0; `warp:lanes=0` gives
"lanes 0: give a number from 1 to 16"; `warp:lanes=2,lanes=3` gives "lanes= is given more than once").

**What the documents promise**

- `docs/egress.md:51-52`: "`warp:lanes=N` sets the number of parallel sessions of the device that carry new TCP
  flows (1 to 16, default 1; ...)".
- `docs/warp.md:625`: "`--lanes N` (`PODNET_WARP_LANES`; `warp:lanes=N` for a network of the registry)".

**What happened instead**

The line that lists "the forms" of a `warp` network spec leaves out `warp:lanes=N`, the form that this version adds.
A user who mistypes it (for example `warp:lane=2`) reads a list with no lanes, and does not learn how to set them.

**Each time**

Yes.

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/life/check.rs`, `src/router/life/ready.rs`.

## Approach

1. `--check-bind` applies the rule of the start to the ready file: when the process has no whole identity, the ready
   file is not free, and the line says why.
2. The start reads the identity before it opens a door or brings up a network.
3. A test with a stand-in of the identity that gives no answer.

## Prove

```sh
cargo test -p podnet --bin podnet router::life
cargo test -p podnet --test route_life
```

## Done

2027-01-01, `f61116cd`. Each syntax error of a `warp` network spec lists `warp:lanes=N`. Test: `route_warp_syntax_lists_lanes`, which failed without the repair.

# T-902: route: --check-bind says the ready file is free (exit 0) on a host with no /proc, where the start fails 69 for it (GitHub #1039)

**Source:** GitHub #1039 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: the lab `no-proc` of podlab (`podlab run no-proc -- ...`: an empty tmpfs on `/proc`), on a container host
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

`r.yml`:

```yaml
networks:
  out: direct
doors:
  - listen: unix:/workspace/qa28/w/lab3-no-proc/door.sock
    via: out
```

In the lab:

```text
$ podnet route --config r.yml --check-bind --ready-file /workspace/qa28/w/lab3-no-proc/ready.json
podnet: route  r.yml: 1 networks, 0 groups, 1 doors
podnet: route  check-bind door unix:/workspace/qa28/w/lab3-no-proc/door.sock: busy: unknown: /proc/net/unix: No such file or directory (os error 2)
podnet: route  check-bind ready file:/workspace/qa28/w/lab3-no-proc/ready.json: free
podnet: --check-bind: 1 of 2 endpoints are busy
exit 69

$ podnet route --config r.yml --ready-file /workspace/qa28/w/lab3-no-proc/ready.json --run-for 2
podnet: route  door unix:/workspace/qa28/w/lab3-no-proc/door.sock  via direct
podnet: route start failed: stage=ready resource=file:/workspace/qa28/w/lab3-no-proc/ready.json reason=unwritable exit=69: the identity of the process is not whole (pid, boot_id, start_ticks, exe_sha256): /proc gives no answer, or the program cannot be read
exit 69

$ podnet route --config r.yml --run-for 2          # the same start with no --ready-file
exit 0
```

**What the documents promise**

- `docs/route-lifecycle.md:178`: (`--check-bind`) "The ready file follows the rules of the start, and its
  directory must be writable."
- `docs/route-lifecycle.md:123`: "A host where `/proc` gives no part of it cannot have a ready file (69)."
- `podnet route --help`, `--check-bind`: "Exit 0 when each is free now, 69 with each busy endpoint."

**What happened instead**

`--check-bind` reports the ready file as `free` on a host where the start then fails for that ready file with 69 (the
process has no whole identity with no `/proc`). The check of the ready file does not follow the rule of the start
that `docs/route-lifecycle.md:123` states. (Above, the run exits 69 for the door socket, a doubt.) With a door on a TCP port,
`--check-bind` exits 0 and the start exits 69:

```text
$ cat r.yml
networks:
  out: direct
doors:
  - listen: 127.0.0.1:39180
    via: out
$ podnet route --config r.yml --check-bind --ready-file /workspace/qa28/w/lab4-no-proc/ready.json
podnet: route  r.yml: 1 networks, 0 groups, 1 doors
podnet: route  check-bind door tcp:127.0.0.1:39180: free
podnet: route  check-bind ready file:/workspace/qa28/w/lab4-no-proc/ready.json: free
exit 0
$ podnet route --config r.yml --ready-file /workspace/qa28/w/lab4-no-proc/ready.json --run-for 2
podnet: route  door tcp://127.0.0.1:39180  via direct
podnet: route start failed: stage=ready resource=file:/workspace/qa28/w/lab4-no-proc/ready.json reason=unwritable exit=69: the identity of the process is not whole (pid, boot_id, start_ticks, exe_sha256): /proc gives no answer, or the program cannot be read
exit 69
```

The start also binds the door and brings up the network before it finds this fault at the commit, though the
identity of the process does not depend on any step of the start.

**Each time**

Yes.

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `crates/podnet-netns/src/raw.rs` (the line of the refused unshare), `src/cli/cmd/warp/run.rs`.

## Approach

1. `warp run --backend netns-raw` with no user namespace exits 3 (no-backend). The line names the call and its error,
   and the step (`--backend seccomp`, `podnet pod doctor`).
2. Do not print the line about the proxy variables of the pod before this check.
3. A test with a stand-in of the probe pins the exit code and the line.

## Prove

```sh
cargo test -p podnet --test warp_routes
cargo test -p podnet-netns raw
```

## Done

2027-01-01, `d04b80ed`, `3dae38e6`. A process with no whole identity stops before the first bind, and `--check-bind` says that the ready file is busy. The start does not wait for the digest of the program there. Test: `a_ready_file_needs_a_whole_identity`; in a chroot with no `/proc`, the code before said `free`.

# T-903: warp run: --backend netns-raw on a host with no user namespace exits 69, not 3 (no-backend) (GitHub #1040)

**Source:** GitHub #1040 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: the lab `userns-off` of podlab (`podlab run userns-off -- ...`: unshare and clone with CLONE_NEWUSER fail),
  on a container host whose way out is an HTTP proxy (`HTTPS_PROXY`)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

```text
$ podnet warp run --backend netns-raw -- true
podnet pod: the program does not get HTTPS_PROXY, no_proxy, NO_PROXY, https_proxy, http_proxy, HTTP_PROXY (the pod is its egress; --keep-proxy-env keeps them)
podnet: the namespace could not be made (unshare refused)
exit 69

$ podnet warp run --lanes 2 --backend netns-raw -- true
(the same two lines)
exit 69
```

For comparison, in the same lab:

```text
$ podnet warp run --backend netns -- true
podnet pod: the netns backend cannot run here (unshare(NEWUSER|NEWNET): Operation not permitted (os error 1)); use --backend seccomp, or run the pod where an unprivileged user namespace works (podnet pod doctor shows each probe)
exit 3
```

(`podnet warp run --lanes 2 -- CMD` with `--backend auto` works in this lab: the trace says `warp=on`.)

**What the manual and the help promise**

- `podnet man exit-status`, 3 (no-backend): "podnet pod and podnet warp run: no backend can run on this host, the
  program is not in PATH (or cannot run), or the setup of the backend failed."
- `podnet man exit-status`, 69: "no edge leg worked for podnet tunnel, podnet warp or another command that starts a
  session. Or the quick-tunnel service, the WARP API or the MASQUE endpoint did not answer."
- `podnet warp run --help`, `--backend`: "netns-raw moves the raw packets of a namespace through WARP".

**What happened instead**

The backend `netns-raw` cannot run on this host (no user namespace), and `warp run` exits 69 (a service that did not
answer) in place of 3 (no backend can run), which `--backend netns` gives for the same cause. The error line says
neither what to do (`--backend seccomp`, `podnet pod doctor`) nor which call failed, and a line about the proxy
variables of the pod comes before it, though no pod runs.

**Each time**

Yes (2 of 2, with and without `--lanes`).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/warp/relay_dial_tests.rs` and the code that it tests (the text of the two addresses of the front door).

## Approach

1. When the two addresses of the front door fail for one cause (the proxy), the error line names the cause one time.
2. The WARN line of the first address is not a second copy of the cause.
3. A test with a dead proxy, with and without the relay, pins the one line and the exit 69.

## Prove

```sh
cargo test -p podnet --bin podnet warp
cargo test -p podnet --test warp_routes
```

## Done

2027-01-01, `0894d7ba`. `warp run --backend netns-raw` with no namespace exits 3 before it opens a session. Test: `warp_raw_needs_a_namespace_before_registration`, which reached the API without the repair. Not proved: a run in the lab `userns-off`.

# T-904: warp proxy: a dead proxy is named three times (a WARN line, then twice in the error line, once for each address of the front door) (GitHub #1041)

**Source:** GitHub #1041 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

A dead proxy (`127.0.0.1:1`), with and without the relay:

```text
$ podnet warp proxy --listen tcp://127.0.0.1:41002 --lanes 3 --proxy http://127.0.0.1:1 --no-relay --run-for 100
2026-12-22T21:25:31.853932Z  WARN podnet::warp: the front door 162.159.198.2:443 failed (TCP to the MASQUE front door 162.159.198.2:443 through http://127.0.0.1:1 of --proxy: 162.159.198.2:443 through the proxy http://127.0.0.1:1: could not reach the proxy 127.0.0.1:1: Connection refused (os error 111)); [2606:4700:103::2]:443 is tried kind="warp.door"
podnet: TCP to the MASQUE front door 162.159.198.2:443 through http://127.0.0.1:1 of --proxy: 162.159.198.2:443 through the proxy http://127.0.0.1:1: could not reach the proxy 127.0.0.1:1: Connection refused (os error 111); the other address of the front door failed too: TCP to the MASQUE front door [2606:4700:103::2]:443 through http://127.0.0.1:1 of --proxy: [2606:4700:103::2]:443: could not reach the proxy 127.0.0.1:1: Connection refused (os error 111)
podnet: the proxy hop failed; check the proxy URL, its user and password, and the allow-list of the proxy; --no-proxy goes around it
exit 69 (0.1 s)

$ podnet warp proxy --listen tcp://127.0.0.1:41002 --lanes 3 --proxy http://127.0.0.1:1 --run-for 100
2026-12-22T21:25:31.692247Z  WARN podnet::warp: the front door 162.159.198.2:443 failed (TCP to the MASQUE front door 162.159.198.2:443 through the relay https://tcp.ssh.relay.ajam.dev: tcp.ssh.relay.ajam.dev, mw-lax-1.ssh.relay.ajam.dev, tcp-azure-westus2.ssh.relay.ajam.dev, tcp-ca-central-1.ssh.relay.ajam.dev: could not reach the proxy 127.0.0.1:1: Connection refused (os error 111)); [2606:4700:103::2]:443 is tried kind="warp.door"
podnet: TCP to the MASQUE front door 162.159.198.2:443 through the relay https://tcp.ssh.relay.ajam.dev: tcp.ssh.relay.ajam.dev, mw-lax-1.ssh.relay.ajam.dev, tcp-azure-westus2.ssh.relay.ajam.dev, tcp-ca-central-1.ssh.relay.ajam.dev: could not reach the proxy 127.0.0.1:1: Connection refused (os error 111); the other address of the front door failed too: TCP to the MASQUE front door [2606:4700:103::2]:443 through the relay https://tcp.ssh.relay.ajam.dev: the relay has no IPv6 egress
podnet: the proxy hop failed; check the proxy URL, its user and password, and the allow-list of the proxy; --no-proxy goes around it
exit 69 (0.1 s)
```

The same with a proxy name that does not resolve (`--proxy http://proxy.invalid:3128 --no-relay`): the cause "the proxy
host proxy.invalid does not resolve ..." is in the WARN line and twice in the error line. The same error text is the
TEXT of `podnet route` with a `warp` network (`route start failed: stage=network ... networks.n: TCP to the MASQUE front
door ... could not reach the proxy 127.0.0.1:1 ...; the other address of the front door failed too: ...`).

**What the QA rule and the documents promise**

- The rule of the black-box pass for each command that dials (`warp proxy` among them): it ends "with one error line
  that names each cause once and says what to do."
- `docs/exit-codes.md:41-42`: "69: the path is disabled by policy, or the service does not answer. The line names
  the policy or the service".

**What happened instead**

The one cause (the proxy `127.0.0.1:1` refuses the connection) is written three times: in a WARN line, and twice in the
error line (once for each address of the MASQUE front door, IPv4 and IPv6), and the line repeats the proxy URL four
times. With the relay, the error line lists the four relay hosts, and its second part (`the relay has no IPv6 egress`)
hides that the cause of both is the dead proxy. The exit code (69) and the time (0.1 s) are right; the line does not
name each cause once.

**Each time**

Yes (3 of 3: refused, `.invalid` name, with and without the relay).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/networks/warp.rs` (the list of the forms, at more than one place).

## Approach

1. Put the list of the forms in one constant that holds `warp:lanes=N`, and use it at each place.
2. A test that each error of a warp spec with the list names `warp:lanes=N`.

## Prove

```sh
cargo test -p podnet --bin podnet networks::warp
```

## Done

2027-01-01, `082ebf59`. A proxy that is out of reach gives one error line with its cause. Test: `warp_dead_proxy_has_one_cause`, which got two warnings and a repeated error without the repair. Not proved: a proxy that fails in another way than a refused connect.

# T-905: route --control: a refused --add-guest / --add-door (answer 502) exits 69, the code of "no router answers" (GitHub #1042)

**Source:** GitHub #1042 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

A running router (`control: unix:/workspace/qa28/w/ag2/ctl.sock`, one door on `127.0.0.1:40680`); another process
holds TCP `127.0.0.1:40681` and UDP `127.0.0.1:40682`:

```text
$ podnet route --control unix:/workspace/qa28/w/ag2/ctl.sock --add-guest '{"wire":"unix:/workspace/qa28/w/ag2/c1.sock","name":"c1","net":"10.69.0.0/24","via":"out","publish":["127.0.0.1:40681=10.69.0.2:22"]}'
podnet: the control socket answered 502: publish tcp:127.0.0.1:40681: Address in use (os error 98)
exit 69
$ podnet route --control unix:/workspace/qa28/w/ag2/ctl.sock --add-guest '{... "publish":["udp:127.0.0.1:40682=10.69.0.2:22"]}'
podnet: the control socket answered 502: publish udp:127.0.0.1:40682: Address in use (os error 98)
exit 69
$ podnet route --control unix:/workspace/qa28/w/ag2/ctl.sock --add-door '{"listen":"tcp://127.0.0.1:40681","via":"out"}'
podnet: the control socket answered 502: door 127.0.0.1:40681: Address in use (os error 98); another process has this address; ...
exit 69
$ touch /workspace/qa28/w/ag2/file.sock
$ podnet route --control unix:/workspace/qa28/w/ag2/ctl.sock --add-guest '{"wire":"unix:/workspace/qa28/w/ag2/file.sock","name":"c2","net":"10.70.0.0/24","via":"out"}'
podnet: the control socket answered 502: unix:/workspace/qa28/w/ag2/file.sock exists and is not a socket
exit 69
```

For comparison, a 404 of the same router: `--add-guest '{... "via":"nonet"}'` → `answered 404: via: "nonet" is not a
network or a group`, exit 64.

**What the help and the document promise**

- `podnet route --help`, `--control`: "Exit 69 when no router answers, 64 when it refuses the request, 75 when a rotate
  came too soon".
- `podnet route --help`, `--add-door`: "Exit 64 when the router refuses it"; `--add-guest`: "Exit 64 when the router
  refuses it".
- `docs/router.md:901-903`: "502 (the network did not come up, the door could not bind, or the wire of the guest
  did not open; the router stays as it was) ... The exit codes of the flags: 64 for 4xx, 75 for 429, 69 when no router
  answers."

**What happened instead**

The router answered and refused the request (502, "the router stays as it was"), and the command exited 69, the code
that the help and the document give to "no router answers". A script cannot tell a router that is down from a router
that refused a door or a guest. The help says 64 for a refusal; the document gives no code for a 502.

**Each time**

Yes (4 of 4: TCP publish, UDP publish, door, a wire path that is not a socket).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/control.rs` (the line "the control socket answered").

## Approach

1. A 502 of a router that answers is a refusal: it does not exit 69. Recommended: exit 64, as the help of
   `--add-door` and `--add-guest` says for a refusal. When the cause is the host (an address in use), pin the chosen
   code in `docs/router.md` too.
2. A test: a busy address at `--add-guest` and `--add-door`, and no router at the socket, give different exit codes.

## Prove

```sh
cargo test -p podnet --test router_control
```

## Done

2027-01-01, `7d361c27`. A router that refuses `--add-door` or `--add-guest` gives 64, and no router gives 69. Test: `route_refused_add_differs_from_no_answer`, which got 69 for a busy port without the repair.

# T-906: warp run: SIGTERM or SIGINT ends podnet (143/130) but leaves the program running as an orphan, with each backend (GitHub #1043)

**Source:** GitHub #1043 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

```sh
chk() { ps -eo pid,ppid,stat,args | awk '$4=="sleep" && ($5=="37"||$5=="38")'; }
podnet warp run --lanes 2 -- sleep 37 > o.txt 2> e.txt & PID=$!; sleep 4; echo "during:"; chk
kill -TERM $PID; wait $PID; echo "rc=$?"; sleep 1; echo "after:"; chk
podnet warp run --lanes 2 -- sleep 38 > o.txt 2> e.txt & PID=$!; sleep 4; kill -INT $PID; wait $PID; echo "rc=$?"; sleep 1; echo "after:"; chk
```

Output:

```text
during:
 102327  102293 S    sleep 37
rc=143
after:
 102327       1 S    sleep 37
rc=130
after:
 102327       1 S    sleep 37
 102399       1 S    sleep 38
```

The same with no `--lanes` and with each backend (SIGTERM, then `ps` 1 s later):

```text
--- warp run  (no --lanes) -- sleep 40              rc=143    102887       1 S    sleep 40
--- warp run --backend netns-raw -- sleep 41        rc=143    102977       1 S    sleep 41
--- warp run --backend netns -- sleep 46            rc=143    103096  103095 S    sleep 46
--- warp run --backend seccomp -- sleep 48          rc=143    103174       1 S    sleep 48
```

For comparison, `podnet pod -- sleep 39` with SIGTERM: exit 143, and no `sleep 39` is left.

**What the documents promise**

- The rule of the black-box pass: "A command that waits: a stop signal (SIGTERM, SIGINT) ends it at once and cleanly."
- `podnet man exit-status`, 128+N: "a signal that ended a program of podnet pod or podnet warp run: 128 and the number
  of the signal, as a shell gives."
- `podnet warp run --help`: "Run a program with all its traffic sent through WARP".

**What happened instead**

A stop signal to `podnet warp run` ends podnet at once with 128+N, but the program that it runs does not get the
signal and does not end: it goes on as an orphan (parent 1; with `--backend netns`, under a parent that is left too),
with no WARP session under it. The exit code says that the signal ended the program; the program still runs.
`podnet pod`, which `warp run` uses, ends its program on the same signal.

**Each time**

Yes (6 of 6: SIGTERM and SIGINT, with and without `--lanes`, each backend: auto, netns-raw, netns, seccomp).

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/cli/cmd/warp/run.rs`.

## Approach

1. A stop signal (SIGTERM, SIGINT) to `warp run` goes to the program of the pod, as `podnet pod` does, and `warp run`
   waits for its end before it exits with 128 and the number of the signal.
2. A test for each backend that can run: send the signal, then check that the program is gone.

Two fixes of 2026-12-23 did not pass the review (E53, E54). The next fix must keep these rules:

- The forking path and `podnet pod` do not change. Only the path with no front process (a process with threads,
  and `netns-raw` of `warp run`) gets a guard.
- The guard acts on the direct child of the pod only, through a pidfd: no subreaper, no scan of descendants, no
  `waitpid(-1)`.
- No stop is lost and none is doubled: a stop before the guard exists, a second stop before the guard thread runs (the
  first signal goes first), and a terminal SIGINT that the program also got from its process group.
- A guard that cannot start must not make the stop wait: then podnet keeps the action of beta.27.
- The fallback with no pidfd must not signal a reused pid: also with `SIGCHLD` ignored, and with no `waitid`.
- A handler that runs late must not count a stop for a later guard.
- The exit code is the wait status of the child; the test checks and cleans only the host pid of the program.

## Prove

```sh
cargo test -p podnet --test warp_stand_in
cargo test -p podnet --test pod_signals
cargo test -p podnet --test warp_routes
cargo test -p podnet-netns --lib child_stop
```

## Done

2026-12-23, this commit.

- `crates/podnet-netns/src/child_stop.rs`: one relay for the life of the process. `warp run` starts it just before the
  first pod. It gives SIGTERM, SIGINT and SIGHUP to the direct child of the pod (the program, or the reaper of the
  namespace), through a pidfd. podnet waits for the child and exits with its wait status. A second stop after 1 s or
  more, or 10 s with no end, gives SIGKILL to the program. podnet then waits for the status with no limit: a program in
  uninterruptible I/O holds podnet until it ends. `podnet pod` starts no relay, and its path does not change.
- The relay does not kill a reaper: the end of the reaper is no proof that the program ended. It asks the reaper with
  SIGUSR2, each 2 s, and the reaper kills the program. The reaper takes signals in its wait only, so the pid of the
  program is not reaped then, also with no pidfd.
- The reaper ends after its report of the program, so a process that the program leaves does not hold podnet, also
  after an error of the router.
- A stop in the start waits for the child. When the start hangs, a second stop, or 10 s, ends podnet as beta.27 does.
  A stop that the handlers of tokio took before the relay goes to the relay (`pass_stop`); one lock keeps the default
  action and the start of the relay apart. The handler records which launch had a child at the time of the signal.
  Thus Ctrl-C goes to the program one time, also when `auto` takes the next backend. A hangup goes to the session
  leader only, so the relay gives it.
- `netns-raw`: the program starts after podnet has set up the TUN (`raw::spawn_with`). When the set-up fails, the
  program does not run, and `auto` starts it one time in the next backend.
- With no pidfd, `kill` runs under the lock of each reap. With SIGCHLD ignored (or not readable), no relay starts:
  podnet prints a warning and keeps the action of beta.27.
- Limits (`docs/warp.md`): a signal to the process group can reach the program more than one time. A program that
  leaves the process group does not always get Ctrl-C. podnet signals the program only, not the processes that it
  starts. With `seccomp`, a program can get a Ctrl-C of its first moment two times. When `auto` takes the next backend,
  a Ctrl-C can miss the program: a thread that the kernel stops between the signal and the first line of the handler
  reads the launch too late. The next Ctrl-C reaches the program.
- With `seccomp`, podnet knows the child only after `pod_hold::spawn::start` returns. A launch that podnet has not yet
  published when the second stop or the deadline (10 s) comes is lost: podnet ends, the program can stay, and its exit
  status is lost (T-912). podnet handles a launch that it publishes before that as each other.
- `raw::spawn_with`: a panic in the function of the caller leaves the child until podnet ends. The child then ends
  before its `execve`. The function of podnet does not panic.
- Test: `warp_stand_in_run_gives_a_stop_signal_to_the_program` (`tests/warp_stand_in/run_stop.rs`): one table for
  `netns`, `netns-raw`, `seccomp` and `auto`, also with a TUN set-up of `netns-raw` that fails, a process that the
  program leaves, and a start that waits (a file lease on the interpreter or the loader). The unit tests are in
  `crates/podnet-netns/src/child_stop/tests.rs`. `a_raw_pod_with_no_tun_set_up_does_not_run_its_program` is in
  `crates/podnet-netns/tests/raw.rs`.
- Control: on the code before the fix (`5e6e6155`) the test fails on each backend: podnet ends with the signal, and
  the program stays.
- Results on lease-2 (6.18, on `e6881870`; podcrates `v0.95.0` by the `[patch]` of the lease): `warp_stand_in` 17
  passed, `pod_signals` 3, `signals` 5, `raw` 2, `api_surface` 2, `cargo test -p podnet --bin podnet warp` 20,
  `cargo test -p podnet-netns --lib stop` 8. `warp_routes` has one ignored test only.
- Not a fault of this change: under load, `doctor` can lose the log line of the stop, or end with the default action
  when the stop comes in its first moment (77 of 300 runs before the fix, 81 of 300 after it). `pod --serve` ends with
  the default action when the stop comes at the moment that its socket appears (53 and 63 of 150 runs).


# T-907: route: a door and a published port at one address pass --check; the start says "another process has this address" (GitHub #1044)

**Source:** GitHub #1044 (the black-box QA pass of 0.4.0-beta.28).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**The host**

- Class: plain host (a container, no KVM, no CAP_NET_ADMIN, HTTP proxy egress)
- User: `agent` (uid 1000, not root)
- Kernel: `6.18.64`
- Binary: `podnet 0.4.0-beta.28 (unknown)`

**The command**

`r.yml`: a published port and a door at the same address, and a UDP published port at the address of the DNS door.
No other process holds any of these ports.

```yaml
networks:
  out: direct
guests:
  - wire: unix:/workspace/qa28/w/cb2/g.sock
    net: 10.66.0.0/24
    via: out
    publish:
      - 127.0.0.1:41700=10.66.0.2:22
      - udp:127.0.0.1:41753=10.66.0.2:53
doors:
  - listen: 127.0.0.1:41700
    via: out
    dns: 127.0.0.1:41753
    dns_upstream: 1.1.1.1:53
```

```text
$ podnet route --config r.yml --check
podnet: route  r.yml: 1 networks, 0 groups, 1 doors
podnet: route  guest 0: wire unix:/workspace/qa28/w/cb2/g.sock net 10.66.0.0/24 via out
exit 0
$ podnet route --config r.yml --check-bind
...
podnet: route  check-bind publish tcp:127.0.0.1:41700: free
podnet: route  check-bind publish udp:127.0.0.1:41753: free
podnet: route  check-bind door tcp:127.0.0.1:41700: busy: Address in use (os error 98)
podnet: route  check-bind door dns:127.0.0.1:41753: busy: Address in use (os error 98)
podnet: route  check-bind wire unix:/workspace/qa28/w/cb2/g.sock: free
podnet: --check-bind: 2 of 5 endpoints are busy
exit 69
$ podnet route --config r.yml --run-for 2
podnet: route start failed: stage=door resource=tcp://127.0.0.1:41700 reason=refused exit=69: door 127.0.0.1:41700: Address in use (os error 98); another process has this address; give another port (port 0 gives a free one), or a unix socket (unix:PATH) where the command takes one
exit 69
```

**What the documents promise**

- `docs/router.md:77-81`: "a bad value ... exit 78 (a configuration fault, with or without `--check`), and the
  error names the key or the line. The check comes before a network comes up and before a door opens."
- The check of the file refuses two `publish` entries at one address ("127.0.0.1:28004 is published twice", exit 78).
- `docs/route-lifecycle.md:169-170` (`--check-bind`): "two entries at one address fail here".
- `docs/exit-codes.md:85`: "TEXT is the cause".

**What happened instead**

The file holds two endpoints at one address. `--check` passes it (exit 0), though it refuses two `publish` entries at
one address. The start then fails with a line whose cause is "another process has this address": no other process
has it; the router's own published listener holds it. A user who looks for the other process (`ss`, `podnet ps`)
finds none. `--check-bind` reports the clash only as `busy: Address in use`, with no word that the other entry is in
the same file.

**Each time**

Yes.

## Premise

- Read: the issue, and a text search of the tree for the message or the subject of the issue (2026-12-23). The code
  was not read in full.
- Not measured: the finding was not reproduced in this repository (the PC of this session has no cargo).
- Real: yes by the report (the issue holds the command and the output, and the tester repeated it).
- Start at: `src/router/life/check.rs`, `src/router/life/targets.rs`.

## Approach

1. `--check` refuses two endpoints of the file at one address (door, DNS door, published port; TCP with TCP, UDP with
   UDP) with exit 78 and a line that names the two keys. Port 0 is not a clash.
2. A table-driven test of the pairs.

## Prove

```sh
cargo test -p podnet --test router_config
cargo test -p podnet --bin podnet router::life
```

## Done

2027-01-01, `0b79215f`, `02b55ef2`. The file check refuses two entries at one address and protocol, and names both keys. Test: `route_listener_conflicts_name_both_keys`, which passed the check without the repair. Not proved: a wildcard address beside one address (T-1069).

# T-908: route kernel mode: a mark for the carriers of the WANs (warp tun --mark, --bind-dev; kernel.carrier_mark) (GitHub #1005)

**Source:** GitHub #1005 (ask 1); pull request #1013; split from T-876 on 2026-12-23.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The packets of the carrier of a WAN (the QUIC or HTTP/2 connection of `warp tun`) have no mark, so the aggregate route
of the kernel mode can take them into the WAN that they carry.

## Premise

- Read: pull request #1013. It adds `warp tun --mark` and `--bind-dev`, and `kernel.carrier_mark` to `route`. It needs
  `SO_MARK` on each socket of the carrier, which PodUtils/podcrates#343 adds. It pins podcrates to a git revision.
- PodUtils/podcrates#343 is open, not merged (2026-12-23), and the tag `v0.95.0` does not hold it.

## Approach

1. Take the tag of podcrates that holds PodUtils/podcrates#343 (T-137), in its own commit.
2. Take the source files of #1013 only, not its pins. Close #1013 with a link to the commit.

## Prove

```sh
cargo test -p podnet --lib router::kernel
```

## Done

2026-12-23, this commit (pull request #1013), on podcrates `v0.96.0` (PodUtils/podcrates@T-4509).

- `warp tun --mark N` and `--bind-dev DEV`: each socket of the carrier gets the fwmark, or the device, before its
  connect or its first send, the registration included (`src/cli/cmd/warp/tun.rs`, `carrier`). `--mark 0` is a usage
  error.
- `kernel.carrier_mark: N`: the plan has the rule `fwmark N lookup main` just before the rule of the aggregate
  (`src/router/kernel.rs`). 0 and the mark of a WAN are refused. The keeper restores this rule also.
- The default priority counts the rule of the carrier (`coexist::selectors`).
- A name that the system resolver looks up takes no mark (`docs/warp.md`).
- Tests: `the_carrier_mark_and_device_of_warp_tun`, `carrier_mark_rule_comes_before_the_aggregate` and
  `coexist_default_priority_goes_after_tailscale`.
- Not run here: `warp tun --mark` with a real WARP session as the one WAN. The author of #1013 measured the fault on
  a shared machine.


# T-909: route kernel mode: repair a rule or a route while a probe round runs (GitHub #1005)

**Source:** GitHub #1005; the author's comment on pull request #1012, 2026-12-12.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The keeper of the kernel mode waits for a probe round before it reads the next netlink message. When another program
deletes a rule during a round, the repair can wait one `health.timeout`.

## Premise

- Read: `src/router/kernel/keep.rs` (`run`): the arm of the probe awaits the whole round in the `select!`.
- Not measured.

## Approach

1. Run the probe round as a future that the loop polls beside the netlink messages.
2. A namespace test deletes a rule during a slow round, and the rule is there again within 1 s.

## Prove

```sh
cargo test -p podnet --lib router::kernel::keep
```

## Done

2027-01-01, `494a99bf`. The kernel mode repairs a rule or a route while a probe round runs. Test: `route_kernel_repairs_during_probe`, which missed the 1 s without the repair.

# T-910: native development setup: an opt-in static build smoke check, and the cold and offline paths (GitHub #1007)

**Source:** GitHub #1007; split from T-877 on 2026-12-23.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

GitHub #1007 asks for a bounded opt-in static build with the locked dependencies and the selected target. It also asks
for tests of a cold host and of cached dependencies with no network. `scripts/cloud-setup.sh` checks only that the
tools are there.

## Premise

- Read: GitHub #1007, `scripts/cloud-setup.sh` and `scripts/cloud-setup-test.py`. The tests use stand-ins for the
  tools: no test installs a toolchain or compiles.

## Approach

1. Add a flag to `scripts/cloud-setup.sh` that builds one small crate of the workspace for the musl target with
   `--locked` and a time limit.
2. Run the setup one time on a cold host, and one time with cached dependencies and no network.

## Prove

```sh
python3 scripts/cloud-setup-test.py -v
```

# T-911: warp delete: a device that the service no longer has can never be deleted, and a record that is not enrolled registers a new device first (GitHub #1047)

**Source:** GitHub #1047, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The text of the issue:

Two cases of `podnet warp delete` when the WARP service no longer has the device. Found by reading `main` (`e688187`, podcrates v0.95.0). Not run: a test costs a registration.

**1. The device is gone and enrolled: the delete can never finish**

`WarpCommand::Delete` in `src/cli/cmd/warp/account.rs`:

```rust
client.delete().await?;
if let Some(path) = &path {
    let _ = std::fs::remove_file(path);
}
```

`register::delete_device()` of pod-warp takes each answer that is not a success for an error. When the service has removed the device already (deleted from another place, or expired), it answers 401 or 404. The command then fails, and the identity file stays. A second run gives the same. The state that the user asked for is there, but no command of podnet reaches it.

**2. The device is gone and not enrolled: the delete registers a new device**

`warp delete` makes its client with `warp_client()`, which resumes the saved record. For a record with the mark "created" (the enrolment did not finish), `store::register_or_load()` sends the enrolment. On 401 or 404 it removes the file and **registers a new device**, enrols it, and saves it. `warp delete` then deletes that one. So:

- a command that removes a device makes one first, and counts against the limit of registrations of the address (429);
- when the second half fails (the network, a 429 of the enrolment), a new device stays at the service, in the place of none.

Since #731 the command refuses an absent file, so that way to a new device is closed. This one is open.

**Workaround**

Our clean-up script for a throwaway machine calls `warp delete` only for a file that exists and is not empty, and keeps the machine when the command fails. In case 1 a person must remove the file by hand.

**Asks**

1. `delete` loads the record and never registers or enrols: `store::read` in place of `register_or_load`. The id and the token are enough for `DELETE /reg/{id}`.
2. 401 and 404 of the `DELETE` mean "the service has no such device": remove the file, say so in one line, exit 0. Other answers keep the file.
3. A failure of `remove_file` is an error with the path, not silence: the device is gone then and the file is of no use.
4. The same two rules for `warp export --delete` (`src/warp/export.rs`, `delete()`): it stops at an error of the service and keeps the file.
5. Tests with a stand-in of the API: 404 for an enrolled record, 404 for a created record (no `POST /reg` may arrive), 204, and no answer.

`status`, `license` and `rotate` go through the same `warp_client()`. For them, too, a new device is a surprise when the user asks about the old one.

## Premise

- Read, not run: `WarpCommand::Delete` in `src/cli/cmd/warp/account.rs` stops at an error of `client.delete()`, and
  drops the result of `remove_file`. Its client comes from `warp_client()`. `delete()` in `src/warp/export.rs` stops at
  an error of `register::delete_device()` and keeps the file.
- `register_or_load()` and `delete_device()` are in `pod-warp` of PodUtils/podcrates.

## Approach

1. Do the asks 1 to 4 of the issue in podnet. When `pod-warp` does not give the status of the answer or a read of the
   record with no registration, ask podcrates for it by a COORD issue.
2. Add the tests of ask 5 to the stand-in of the registration API.
3. Decide if `status`, `license` and `rotate` also refuse to register a new device.

## Prove

```sh
cargo test --test warp_stand_in delete
```

## Done

2026-12-23, this commit.

- `src/warp/saved.rs`: `podnet warp delete` reads the id and the token from the file and sends one `DELETE`. It makes no
  WARP client, so it registers and enrols nothing.
- 404 (the service has no such device) and 401 (it refuses the credentials) remove the file and exit 0, each with its own
  line. The line gives the id: after a 401 the device can still be there, and an admin of a team can find it. Each other
  answer, and no answer, keeps the file. A record with no id or no token is an error (78), as the service answers 401 to
  a request with no token.
- A file that podnet cannot remove is an error (71) with its path. `podnet warp export --delete` has the same rules.
- Races: a delete holds the lock of the registration from the read to the removal. A program that takes no lock can
  replace the file, so the file moves to a new private directory `PATH.<random>.del` first
  (`src/warp/saved/aside.rs`), and podnet removes it only when it holds the id that was deleted. Each step goes
  through the descriptors of the two directories, so a replaced directory changes no file. The removal of the empty
  directory is by name: after a replacement, it can remove an empty directory of the other program, and the one of
  podnet stays. Another file goes back with `linkat`, which never replaces a file, or stays in that directory; the
  line names its place (71). A file of another user gets no lock, so its device is not deleted (71).
- `warp export --delete` with no file exits 66 now, as `warp delete` (before: 78).
- The decision on step 3: `status`, `license` and `rotate` register no device. They open the file one time, under the
  lock (`saved::open`). For a record that is not enrolled they exit 78 and name `podnet warp register`. `rotate` keeps
  the lock to its end. `status` and `license` do not hold it while the service answers (it would hold a start of `warp
  run`); they write under it, and only to a file that did not change; `license` then says which device got the key.
  They write nothing to a file of another user, and `rotate` refuses one.
- With `--ephemeral`, the four commands registered a device only for the command. It is a usage error (64) now.
- `warp register` with a team token writes the record of the team under the lock too.
- `pod-warp` needs no change: `api::api_status` gives the status of the answer.
- Test: `tests/warp_stand_in/delete.rs`: a table of records against a service that has the device, that does not have it,
  that refuses the token, that does not answer and that fails; a second command while the `DELETE` has no answer; and the
  file that stays, `--ephemeral`, the three other commands and the export. Not tested: a file of another user (it needs
  root).

# T-912: warp run: a stop while the start of a seccomp pod hangs leaves the child of that start

**Source:** the review of T-906 (GitHub #1043), 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`pod_hold::spawn::start` gives the pid of the program only after its `execve`. The `execve` can wait with no limit, for
example for a loader on a file system that does not answer. A stop signal to `podnet warp run` in that time waits. A
second stop, or 10 s, ends podnet, and the child before its `execve` stays. When the `execve` ends later, the program
runs with no podnet. The rule is: a launch that podnet has not yet published when the second stop or the deadline comes.
That includes a launch whose `execve` ended just before. The program can stay, and its exit status is lost. beta.27
leaves the child at the first stop. podnet gives a stop to a launch that it publishes before then, as usual.

## Premise

- Measured: the row `Stalled(Loader)` of `tests/warp_stand_in/run_stop.rs` with the `seccomp` backend (a file lease on
  the loader). The child stays.
- A look at the children in `/proc` was tried and removed. It can find another child of podnet, a procfs of another PID
  namespace gives other numbers, and a masked `/proc` gives no answer.

## Approach

1. Ask podcrates for a function that `pod_hold::spawn::start` calls in the parent just after its fork, with the pid, and
   for a reap that the caller can keep apart from its signals.
2. Give that pid to `child_stop::forked`. Remove the exception of the row `Stalled(Loader)`.

## Prove

```sh
cargo test --test warp_stand_in run_gives
```

# T-913: tunnel, serve, share and demo --json: the event "verified" for a public URL that podnet did not prove

**Source:** the run of `live` on `d9636a21`, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

When this host cannot resolve the name of a new quick tunnel, the tunnel is registered and the URL is not proved.
`podnet tunnel`, `serve` and `share` with `--json` print `{"event":"verified", ...}` then. `podnet demo
--exit-on-verify --json` prints the text line `NOT PROVED` between the JSON lines, and a reader of JSON lines stops with
a parse error. `demo --exit-on-verify` of a named tunnel fetches nothing, as podnet does not know the hostname; it says
`verified` (`PROOF` in the text). The ready document of `--detach` is correct: `"verified": false` and `"unverified": "resolution"`.

## Premise

- Measured: two attempts of the job `live`. `jq` stops at line 2 of the output of `demo --exit-on-verify --json`.
- Read: `run_tunnel_then` and `run_share` in `src/cli/cmd/run.rs` print the event before they read
  `Verified::unverified`. v0.4.0-beta.28 has the same code.

## Approach

1. Print `{"event":"unverified","url":URL,"unverified":CAUSE}` in place of the event `verified` for each of the four
   commands. The causes are `resolution` and `no-url`. The exit codes stay.
2. Write it in the help of `--json`, in `docs/cli.md` and in `docs/protocol.md`.

## Prove

```sh
cargo test --bin podnet an_unproved_url_is_not_verified
cargo test --test quick_tunnel_standin a_demo_that_fetched_nothing_is_not_verified
```

## Done

2026-12-23, this commit. `fetched_line` in `src/cli/cmd/run.rs` gives the event for the four commands. The test
`an_unproved_url_is_not_verified` has one row for a proved URL and one for a URL that is not proved. The test
`a_demo_that_fetched_nothing_is_not_verified` runs the binary with a named tunnel against the stand-in of the edge.

# T-914: tunnel, serve and share: an error page of the Cloudflare edge counts as a proof of the public URL

**Source:** the review of T-913, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** partial

## Problem

podnet says `verified` for a public URL that gives only error pages of the Cloudflare edge, for example HTTP 502. The
visitor does not reach the origin. An error page of the edge is not a proof that the tunnel reaches the origin.

## Premise

- Read, not run: `verify_fetch` in
  `PodUtils/podcrates@v0.96.0:crates/pod-cloudflare/src/tunnel/verify.rs`. With no expected text, it tries the statuses 502 to 504 and 520 to 530 again until the end of its time. Then each status
  but 530 gives a warning and a `Verified` with no cause.
- 530 is an error (exit 69) already. The edge gives 530 for a tunnel with no connection (error 1033).
- `demo` gives an expected text, so an error page is not a proof there.
- v0.4.0-beta.28 has the same behaviour.

## Approach

1. `serve` and `share` own the origin: check that the answer comes from podnet, for example by a header or a text that
   only this start knows.
2. `tunnel` does not own the origin: separate a page of the edge from an answer of the origin by the parts that the edge
   writes (measure them first). An answer 502 of the origin itself is a proof.
3. Ask podcrates for the cause in `Verified` by a COORD issue. podnet prints the event `unverified` with that cause
   (T-913).
4. Done so far: with podcrates `v0.102.0` an error page of the edge gives the event `unverified` with `edge`, not `verified` (`an_edge_error_leaves_the_origin_unverified` of `pod-cloudflare`).
5. Not done: podnet does not print the cause, `serve` and `share` have no check of their own origin, an answer 502 of the origin counts as unverified too, and no test of podnet pins this.

## Prove

```sh
cargo test --test quick_tunnel_standin
```

# T-915: warp run: --backend netns-raw ignores each -r rule and gives no message; a bad --backend opens a session first (GitHub #1048)

**Source:** GitHub #1048 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

**Part 1: warp run: --backend netns-raw ignores each -r rule and gives no message**

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet warp run --backend netns-raw -r domain:cloudflare.com=reject -- curl -sS -m 20 -o /dev/null -w "code=%{http_code}\n" https://cloudflare.com/cdn-cgi/trace
podnet pod: the program does not get no_proxy, https_proxy, NO_PROXY, HTTPS_PROXY, HTTP_PROXY, http_proxy (the pod is its egress; --keep-proxy-env keeps them)
code=200
$ echo $?
0
```

(The INFO lines are left out. No line speaks of the rule.)

The same command with `-r domain:cloudflare.com=reject -r cidr:0.0.0.0/0=reject` gives `code=200` and exit 0 too.

With the default backend, the same rule works:

```
$ podnet warp run -r domain:cloudflare.com=reject -- curl -sS -m 20 -o /dev/null -w "code=%{http_code}\n" https://cloudflare.com/cdn-cgi/trace
podnet pod: connect cloudflare.com:443 refused by the rule domain:cloudflare.com=reject (1 refused) (once for each target; -v shows each connect)
curl: (7) Failed to connect to cloudflare.com port 443 after 11 ms: Could not connect to server
code=000
exit 7
```

**What the help and the document promise**

- `podnet warp run --help`: "`-r, --rule <SPEC>` A podnet-netns rule, repeatable". It names no backend that does not take it.
- `docs/warp.md:348-349`: "`--backend auto` takes it when this host can make the namespace (and no `-r` rule is given), else the pod". So `auto` avoids `netns-raw` when a rule exists. No text says what an explicit `--backend netns-raw` does with a rule.

**What happened instead**

podnet takes the `reject` rule, does not apply it, and says nothing. The program reaches the refused target. The exit code is 0.

**Each time**

Yes: 3 of 3 runs.

**Part 2: warp run: a bad --backend value opens a WARP session first, and the error does not list netns-raw**

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet warp run --backend foo -- true
... INFO podnet::ws_relay: the relay session opened relay=https://tcp.ssh.relay.ajam.dev ...
... INFO pod_warp::open: MASQUE goes through the relay ...
... INFO pod_warp::check: a packet crossed the MASQUE session ms=193
... INFO podnet::warp::proxy: WARP proxy is listening listen=unix:/tmp/podnet-warp-57ea13c8346fbbd3.sock
podnet pod: unknown backend "foo" (auto, netns, netns-kernel, seccomp)
$ echo $?
64
```

The command takes 3 to 6 s.

**What the help and the document promise**

- `podnet warp run --help`: "The backend: auto, netns-raw, netns or seccomp."
- `podnet man exit-status`: "64 (usage) A bad command line: ... a missing or bad value. Nothing was done."

**What happened instead**

- podnet opens a MASQUE session and a proxy socket before it reads the value. So something was done, and on a host with no network the user gets a network error in place of the usage error.
- The list of the error has no `netns-raw`, which the help names. It has `netns-kernel`, which the help does not name.

**Each time**

Yes: 3 of 3 runs.

## Premise

- Read: the issue and the code of the path. The tests of the entry fail with the fix taken out.

## Approach

Correct the cause, and pin the class with a test. The Done section names both.

## Prove

```sh
cargo test --bin podnet warp_run_refuses
cargo test --test warp_stand_in way_out
```

## Done

2026-12-23, this commit.

- `run::check` in `src/cli/cmd/warp/run.rs` reads the backend before the first use of the network. An unknown name exits
  64. `netns-raw` with `-r` exits 64: it applies no rule. `--inbound-dir` with a backend other than `auto` and
  `seccomp` exits 64, and so does a rule that does not parse. No device is registered before these checks.
- `auto` takes `netns-raw` only with no `-r` and no `--inbound-dir`.
- Tests: `warp_run_refuses_a_flag_that_the_backend_does_not_obey` in `src/cli/cmd/warp/cli_tests.rs` (a table of the
  backends and the flags), `warp_run_auto_takes_raw_only_with_no_rule_and_no_directory` (the choice of `auto`), and
  `tests/warp_stand_in/way_out.rs` (no session starts, and no file of a device is written).

# T-916: warp up: --no-proxy, --proxy and --egress have no effect (GitHub #1049)

**Source:** GitHub #1049 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

This host has no direct way out: only the proxy of `HTTPS_PROXY` works. `--no-proxy` must fail here, and a dead proxy must fail too.

```
$ podnet --no-proxy warp up --port 25401
{"listen":"tcp://127.0.0.1:25401", ... "data_path":"ok", ... "event":"detached","name":"warp", ...}
$ echo $?
0
$ podnet --proxy http://127.0.0.1:1 warp up --port 25401
{"listen":"tcp://127.0.0.1:25401", ... "data_path":"ok", ... "event":"detached","name":"warp", ...}
$ echo $?
0
$ podnet --egress direct warp up --port 25401
(the same document)
$ echo $?
0
```

`podnet ps --json` shows the arguments of the instance. The flag is not there:

```
"args":["warp","proxy","--listen","tcp://127.0.0.1:25401","--listen","unix:.../run/warp.sock","--detach","--name","warp","--ready-timeout","90"]
```

The same flag works with `warp proxy --detach`:

```
$ podnet --no-proxy warp proxy --listen tcp://127.0.0.1:25402 --detach --name qbnp
podnet: MASQUE connect to 162.159.198.2:443 timed out after 15 s; the other address of the front door failed too: ...
exit 69
```

The variable works too: `PODNET_PROXY=http://127.0.0.1:1 podnet warp up --port 25401` exits 69 with "could not reach the proxy 127.0.0.1:1".

In the lab `no-loopback`, `podnet --no-proxy warp up --port 25313` fails with "could not reach the proxy proxy:8080". So the instance dials the proxy that `--no-proxy` turned off.

**What the help and the document promise**

- `podnet warp up --help`: "`--no-proxy` Use no proxy, also when HTTPS_PROXY or ALL_PROXY is set", and "`--proxy <URL>` The proxy for each connection".
- `docs/cli.md:14`: "`--proxy URL`, `--no-proxy` | The proxy of each connection, or none".
- `docs/warp.md`, "Run a program": `warp up` "starts `warp proxy` in the background".

**What happened instead**

`warp up` starts and uses the proxy of `HTTPS_PROXY`. The traffic goes a way that the user turned off. No line says so.

**Each time**

Yes: `--no-proxy` 3 of 3 (two on the plain host, one in the lab), `--proxy` 1 of 1, `--egress direct` 1 of 1.

## Premise

- Read: the issue and the code of the path. The tests of the entry fail with the fix taken out.

## Approach

Correct the cause, and pin the class with a test. The Done section names both.

## Prove

```sh
cargo test --bin podnet warp_up_gives
cargo test --test warp_stand_in way_out
```

## Done

2026-12-23, this commit.

- `network_args` in `src/cli/opts.rs` gives the network options of the command to the instance of `warp up`:
  `--proxy`, `--no-proxy`, `--ca-file`, `--resolve`, `--ech` and `--ech-grease`. `up` and `up --tun` use it.
- Tests: `warp_up_gives_its_instance_the_network_options` in `src/cli/cmd/warp/cli_tests.rs` (a table of the options),
  and `tests/warp_stand_in/way_out.rs` (a dead proxy in the environment and `--no-proxy`).

# T-917: warp nc: a failed connect exits 1, not 69, when warp up runs (GitHub #1050)

**Source:** GitHub #1050 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

With `podnet warp up` in the background:

```
$ podnet warp nc nope.invalid 22
podnet: nope.invalid:22 through podnet warp up: SOCKS5 connect to nope.invalid:22 failed: code 4
$ echo $?
1
$ podnet warp nc 1.1.1.1 81
podnet: 1.1.1.1:81 through podnet warp up: SOCKS5 connect to 1.1.1.1:81 failed: code 4
$ echo $?
1
```

With no `warp up`:

```
$ podnet warp nc nope.invalid 22
podnet: no address for nope.invalid through WARP (nope.invalid through WARP: no such name (NXDOMAIN); nope.invalid through WARP: no such name (NXDOMAIN))
$ echo $?
69
$ podnet warp nc 1.1.1.1 81
podnet: 1.1.1.1:81 through WARP: no connection in time
$ echo $?
69
```

**What the document promises**

`docs/warp.md:448` (`warp nc`): "An error of the far end exits 69."

**What happened instead**

Through a running `warp up`, the exit code is 1. The line gives only "code 4": it does not say that the name does not exist, or that the port gave no answer.

**Each time**

Yes: 4 of 4 runs with `warp up` give 1. 3 of 3 runs with no `warp up` give 69.

## Premise

- Read: the issue and the code of the path. The tests of the entry fail with the fix taken out.

## Approach

Correct the cause, and pin the class with a test. The Done section names both.

## Prove

```sh
cargo test --test warp_stand_in way_out
```

## Done

2026-12-23, this commit.

- `src/warp/nc.rs`: a connect through a running `warp up` that fails has the class of an unavailable service (69), as
  with no `warp up`. A more exact class stays. A name of more than 255 bytes exits 64, before the connect.
- Test: `tests/warp_stand_in/way_out.rs`, a target that refuses the connect.

# T-918: podnet route: a second router takes the guest wire of a router that runs, and the first one stays up with no guest (GitHub #1051)

**Source:** GitHub #1051 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

`a.yml` (`b.yml` is the same, with the door 127.0.0.1:20701, the control socket `b.ctl` and the guest name `gb`):

```yaml
networks:
  home: direct
control: unix:/work/a.ctl
doors:
  - listen: 127.0.0.1:20700
    via: home
guests:
  - wire: unix:/work/w.sock
    name: ga
    net: 10.66.0.0/24
    via: home
    dns: fake
```

**Commands** (both routers are v0.4.0-beta.29)

```text
$ podnet route --config a.yml &
$ ls -i w.sock
2626763 w.sock
$ podnet route --config b.yml --check-bind
podnet: route  b.yml: 1 networks, 0 groups, 1 doors
podnet: route  guest 0: wire unix:/work/w.sock net 10.66.0.0/24 via home
podnet: route  check-bind door tcp:127.0.0.1:20701: free
podnet: route  check-bind wire unix:/work/w.sock: busy: a process serves the socket
podnet: route  check-bind control unix:/work/b.ctl: free
podnet: --check-bind: 1 of 3 endpoints are busy
exit=69
$ podnet route --config b.yml --run-for 3
podnet: route  door tcp://127.0.0.1:20701  via direct
podnet: route  guest unix:/work/w.sock  name gb  net 10.66.0.0/24  via direct
podnet: route  control unix:/work/b.ctl
2026-12-23T16:07:44.167723Z  INFO podnet::cli::signals: --run-for 3 s ended: the command stops
2026-12-23T16:07:44.169699Z  INFO podnet::router::life::stop: route: stopped, released 3 listeners kind="route.stop"
exit=0
$ ls -i w.sock
2626962 w.sock
$ # a guest connects to w.sock (SOCK_SEQPACKET), the first router still runs
ConnectionRefusedError: [Errno 111] Connection refused
$ podnet route --status unix:/work/a.ctl
door tcp://127.0.0.1:20700  via direct  flows 0  open 0  bytes 0
guest unix:/work/w.sock  name ga  net 10.66.0.0/24  via direct  tcp_open 0  udp_flows 0
```

**What the doc promises**

- docs/route-lifecycle.md:27-28: "a socket that answers a connect is refused (69, reason `in-use`)".
- docs/exit-codes.md:74: stage `wire`: "a socket at the path that answers a connect (69)".
- docs/route-lifecycle.md:30-32 names a limit only for "a wire of a router of v0.4.0-beta.27".

**What happened**

- The second router starts with no error and takes the path of the wire.
- The first router keeps running. Its status shows the guest as before, and it writes no line.
- No guest can reach the first router any more, also after the second router ended.
- `--check-bind` of the same file finds the fault ("busy"), but the start does not.

**Each time:** yes, 2 of 2 runs.

## Premise

- Read: the issue and the code of the path. The tests of the entry fail with the fix taken out.

## Approach

Correct the cause, and pin the class with a test. The Done section names both.

## Prove

```sh
cargo test -p podnet-core --lib net::claim
cargo test --lib a_second_router_fails
```

## Done

2026-12-23, this commit.

- Cause: `pod_core::files::socket_answers` connects as a stream. The guest wire is a `SOCK_SEQPACKET` socket, so the
  connect fails with `EPROTOTYPE`, and the probe took the live wire for a stale file.
- `crates/podnet-core/src/net/claim.rs`: a socket file is stale only when a connect gives `ECONNREFUSED` and
  `/proc/net/unix` has no stream socket that is bound there and does not listen. Each other answer (`EACCES` too) exits
  69 with the reason `in-use`, and the line names it. The probe takes no place of a guest. `podnet-netns` has the same
  rule of the connect in `claim_unix_path`.
- Two starts on one stale path: the claim moves the file aside and removes it only when it is the file that it probed.
  The wire moves to its path with `RENAME_NOREPLACE` (else `link`), so the second start exits 69.
- `route --check-bind` reads `/proc/net/unix` again before it says busy: a socket that went with its directory after the
  first read is no doubt.
- Tests: `a_socket_that_a_process_has_is_in_use` and `a_socket_that_came_after_the_probe_stays` in
  `crates/podnet-core/src/net/claim.rs`, `a_second_bind_of_a_wire_does_not_replace_the_first` in
  `src/router/life/check_tests.rs`, and `a_second_router_fails_on_a_live_endpoint` in `src/router/life/start_tests.rs`.

# T-919: podnet route: a WAN device that is down ends the router or blocks failover, the kill switch and the probe (GitHub #1052)

**Source:** GitHub #1052 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

**Part 1: podnet route: the kernel mode ends with exit 1 and removes its rules when the device of the first WAN goes down**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The commands ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace.

**Setup:** two veth pairs. `wa` has 10.0.1.2/24, its peer (another namespace, "a") has 10.0.1.1. `wb` has 10.0.2.2/24, its peer (namespace "b") has 10.0.2.1. Each peer namespace has 192.0.2.10 on `lo`, with a TCP server on the ports 443 and 8000. The server on port 8000 answers the name of its way and the source address. There is no default route in the main table.

`f.yml`:

```yaml
control: unix:/work/w.ctl
kernel:
  wans:
    - name: a
      dev: wa
      gateway: 10.0.1.1
      weight: 2
    - name: b
      dev: wb
      gateway: 10.0.2.1
  mode: failover
  carrier_mark: 51
health:
  target: 192.0.2.10:443
  interval: 1
  timeout: 1
  down_after: 3
  up_after: 2
  cooldown: 2
```

**Commands**

```text
$ podnet route --config f.yml &
$ ip link set wa down          # 2 s later; wb and its gateway stay healthy
podnet: route  control unix:/work/w.ctl
podnet: route  kernel  2 WANs, aggregate table 200
podnet: route  kernel  masquerade on, mss clamp on, kill switch on, rp_filter 0 on
podnet: route  kernel  probe 192.0.2.10:443 through each WAN, each 1 s
podnet: route  kernel  the WAN device wa changed: cannot write the plan again: route default table 100: Network unreachable (os error 101)
podnet: route  kernel  WANs: a down, b up; the aggregate route holds b
2026-12-23T16:33:02.907699Z  INFO podnet::router::life::stop: route: stopped, released 1 listeners kind="route.stop"
podnet: kernel probe: route default table 200: Network unreachable (os error 101)
exit=1
$ ip rule
0:	from all lookup local
32766:	from all lookup main
32767:	from all lookup default
```

The router ends about 3.5 s to 4 s after the device goes down.

**What the doc promises**

- docs/router.md:827-829: "While the device is absent or down, the WAN is out of the routes, and the kill switch holds the aggregate table; the router keeps running."
- docs/router.md:851: "A WAN whose device goes away leaves the aggregate route at once, on the link message."

**What happened**

- The router does not keep running. It exits 1.
- All its rules, its routes and the kill switch are gone after the exit.
- Before the exit, new flows fail with "No route to host" (EHOSTUNREACH), but the WAN b is healthy.
- After the exit, the traffic uses the main table. In a second test, the main table had a default route by `wb`. The new flows then left by that route, with no kill switch.
- The line before the exit says that the aggregate route holds b. The write of that route is the step that fails.

A device that is deleted (`ip link del wa`) does not have this fault: the new flows go to b at once.

**Each time:** yes, 6 of 6 runs.

**Part 2: podnet route: a deleted kill switch is not written again while the device of another WAN is down**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The commands ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace.

**Setup:** two veth pairs. `wa` has 10.0.1.2/24, its peer (another namespace, "a") has 10.0.1.1. `wb` has 10.0.2.2/24, its peer (namespace "b") has 10.0.2.1. Each peer namespace has 192.0.2.10 on `lo`, with a TCP server on the ports 443 and 8000. The server on port 8000 answers the name of its way and the source address. There is no default route in the main table.

`f.yml`:

```yaml
control: unix:/work/w.ctl
kernel:
  wans:
    - name: a
      dev: wa
      gateway: 10.0.1.1
      weight: 2
    - name: b
      dev: wb
      gateway: 10.0.2.1
  mode: failover
  carrier_mark: 51
health:
  target: 192.0.2.10:443
  interval: 1
  timeout: 1
  down_after: 3
  up_after: 2
  cooldown: 2
```

**Commands**

```text
$ podnet route --config f.yml &
$ ip link set wb down
$ ip route del unreachable default table 200; ip rule del pref 1001
$ sleep 13; ip route show table 200
default via 10.0.1.1 dev wa proto static
$ ip rule                      # the rule 1001 came back
1000:	from all lookup main suppress_prefixlength 0
1001:	from all fwmark 0x1 lookup 100
1002:	from all fwmark 0x2 lookup 101
1003:	from all fwmark 0x33 lookup main
1004:	from all lookup 200
$ ip link set wb up; sleep 1; ip route show table 200
default via 10.0.1.1 dev wa proto static
unreachable default proto static metric 4096
```

The log of the router:

```text
podnet: route  kernel  the WAN device wb changed: cannot write the plan again: route default table 101: Network unreachable (os error 101)
podnet: route  kernel  rules 1001 deleted, routes of tables 200 deleted: cannot write the plan again: route default table 101: Network unreachable (os error 101)
podnet: route  kernel  check: cannot write the plan again: route default table 101: Network unreachable (os error 101)
podnet: route  kernel  the WAN device wb changed: wrote again table 101, kill switch
```

**What the doc promises**

- docs/router.md:816-818: "When a rule of the plan or a route of its tables goes away, it reads the kernel 150 ms later and writes again what is missing: the rules, the default route of each table (the aggregate with the WANs that the probe routes now) and the kill switch."
- docs/router.md:827-829: "While the device is absent or down, the WAN is out of the routes, and the kill switch holds the aggregate table".

**What happened**

- The kill switch of table 200 stays away as long as `wb` is down. The check each 10 s does not write it either.
- In this time the host has no kill switch.

**Each time:** yes, 2 of 2 runs. A third run with `ip route flush table 200` gave the same result.

**Part 3: podnet route: failover with no health section does not leave the first WAN when its device goes down**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The commands ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace.

**Setup:** two veth pairs. `wa` has 10.0.1.2/24, its peer (another namespace, "a") has 10.0.1.1. `wb` has 10.0.2.2/24, its peer (namespace "b") has 10.0.2.1. Each peer namespace has 192.0.2.10 on `lo`, with a TCP server on the ports 443 and 8000. The server on port 8000 answers the name of its way and the source address. There is no default route in the main table.

`nh.yml`:

```yaml
control: unix:/work/w.ctl
kernel:
  wans:
    - name: a
      dev: wa
      gateway: 10.0.1.1
      weight: 2
    - name: b
      dev: wb
      gateway: 10.0.2.1
  mode: failover
  carrier_mark: 51
```

**Commands**

```text
$ podnet route --config nh.yml &
podnet: route  control unix:/work/w.ctl
podnet: route  kernel  2 WANs, aggregate table 200
podnet: route  kernel  masquerade on, mss clamp on, kill switch on, rp_filter 0 on
$ ip link set wa down
podnet: route  kernel  the WAN device wa changed: cannot write the plan again: route default table 100: Network unreachable (os error 101)
$ ip route get 192.0.2.10      # after 3 s, 6 s and 9 s: the same
RTNETLINK answers: No route to host
$ ip route show table 200
unreachable default proto static metric 4096
podnet: route  kernel  check: cannot write the plan again: route default table 100: Network unreachable (os error 101)
```

The router runs on. `wb` is up and its gateway answers.

**What the doc promises**

- docs/router.md:827-829: "While the device is absent or down, the WAN is out of the routes, and the kill switch holds the aggregate table; the router keeps running."
- docs/router.md:836-837: "`mode: failover` puts one WAN in the aggregate route: the first WAN of the file that takes flows, by the probe of the `health` section; when none does, the first WAN whose device exists."

The two sentences do not agree for a device that exists and is down. The first one says that this WAN is out of the routes. The second one can be read as "the WAN a stays the choice".

**What happened**

- All new flows fail while `wa` is down. The healthy WAN b is not used.
- When the device `wa` is deleted, the new flows go to b at once.
- With no `gateway` in the file, the result is the same, and the router writes no line at all.

**Each time:** yes, 3 of 3 runs with a gateway. The case with no gateway ran once.

**Part 4: podnet route: the probe of a WAN whose device is down passes through the other WAN, and the log says that the down WAN holds the route**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The commands ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace.

**Setup:** two veth pairs. `wa` has 10.0.1.2/24, its peer (another namespace, "a") has 10.0.1.1. `wb` has 10.0.2.2/24, its peer (namespace "b") has 10.0.2.1. Each peer namespace has 192.0.2.10 on `lo`, with a TCP server on the ports 443 and 8000. The server on port 8000 answers the name of its way and the source address. There is no default route in the main table.

`f.yml` (no `gateway` keys):

```yaml
control: unix:/work/w.ctl
kernel:
  wans:
    - name: a
      dev: wa
      weight: 2
    - name: b
      dev: wb
  mode: failover
  carrier_mark: 51
health:
  target: 192.0.2.10:443
  interval: 1
  timeout: 1
  down_after: 3
  up_after: 2
  cooldown: 2
```

**Commands**

```text
$ podnet route --config f.yml &
$ ip link set wa down          # it stays down until the end of the test
podnet: route  kernel  WANs: a down, b up; the aggregate route holds b
podnet: route  kernel  WANs: a probation, b up; the aggregate route holds a
$ ip route show table 200
default dev wb proto static scope link
unreachable default proto static metric 4096
```

**What the doc promises**

- docs/router.md:887-888: "one TCP connect to `health.target` with the fwmark of the WAN, so the probe uses the table of that WAN, not the aggregate route."

**What happened**

- The device of a is down, so no probe can pass through a. But a gets a passed probe and goes to `probation`. The target is reachable only through b at this time.
- The log then says "the aggregate route holds a". The kernel holds b.
- The new flows stay on b, so the traffic is correct. The state and the log are wrong.

With `gateway` keys and the second WAN down, the log also goes from "b down" to "b probation" while `wb` is down.

**Each time:** yes, 2 of 2 runs. The case with the second WAN ran once.

## Premise

- Read: the issue and the code of the path. The tests of the entry fail with the fix taken out.

## Approach

Correct the cause, and pin the class with a test. The Done section names both.

## Prove

```sh
cargo test --lib route_kernel_device_down
```

## Done

2026-12-23, this commit.

- `failover::wan_hop` gives no hop for a device that is admin down (`IFF_UP` is clear). Thus a down device counts as
  absent in the choice of the route, in the lines and in the repair. Failover leaves it at once, also with no `health`.
- `failover::present`: a WAN is in the aggregate route only when its own table has its route. Thus a WAN that is up and
  lost its address blocks no write, also in the weighted mode.
- A look at a device that fails (no free descriptor) is an error with a line. It does not take a WAN down.
- The probe of a WAN with no route is a miss with no connect. Before, the packet used the aggregate route, and
  the other WAN gave the answer.
- The repair writes the kill switch first. A read or a write that fails stops no other write: the first error gets one
  line. An error of a probe round gets one line, does not end the router, and the next round writes the route again.
- Tests in `src/router/kernel/down_tests.rs`: `route_kernel_device_down_in_a_namespace`,
  `route_kernel_first_wan_fails_in_a_namespace` (a table: the mode, the gateway, admin down or no address),
  `route_kernel_new_gateway_in_a_namespace`, `route_kernel_no_descriptor_in_a_namespace` and
  `route_kernel_write_fails_in_a_namespace`.

# T-920: podnet route: a start after a SIGKILL leaves the old kernel rules for ever when the first priority changed (GitHub #1053)

**Source:** GitHub #1053 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The commands ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace.

**Setup:** two veth pairs. `wa` has 10.0.1.2/24, its peer (another namespace, "a") has 10.0.1.1. `wb` has 10.0.2.2/24, its peer (namespace "b") has 10.0.2.1. Each peer namespace has 192.0.2.10 on `lo`, with a TCP server on the ports 443 and 8000. The server on port 8000 answers the name of its way and the source address. There is no default route in the main table.

`f.yml`:

```yaml
control: unix:/work/w.ctl
kernel:
  wans:
    - name: a
      dev: wa
      gateway: 10.0.1.1
      weight: 2
    - name: b
      dev: wb
      gateway: 10.0.2.1
  mode: failover
  carrier_mark: 51
health:
  target: 192.0.2.10:443
  interval: 1
  timeout: 1
  down_after: 3
  up_after: 2
  cooldown: 2
```

**Commands** (the two `ip rule add` lines put the rules of Tailscale on the host, as when Tailscale starts after the router)

```text
$ podnet route --config f.yml &
$ kill -9 PID
$ ip rule add pref 5210 fwmark 0x80000/0xff0000 lookup main
$ ip rule add pref 5270 lookup 52
$ podnet route --config f.yml &
podnet: route  control unix:/work/w.ctl
podnet: route  kernel  Tailscale is on this host (rules 5210-5270): the kernel rules start at 6000, after Tailscale's
podnet: route  kernel  2 WANs, aggregate table 200
podnet: route  kernel  masquerade on, mss clamp on, kill switch on, rp_filter 0 on
podnet: route  kernel  probe 192.0.2.10:443 through each WAN, each 1 s
$ ip rule
0:	from all lookup local
1000:	from all lookup main suppress_prefixlength 0
1001:	from all fwmark 0x1 lookup 100
1002:	from all fwmark 0x2 lookup 101
1003:	from all fwmark 0x33 lookup main
1004:	from all lookup 200
5210:	from all fwmark 0x80000/0xff0000 lookup main
5270:	from all lookup 52
6000:	from all lookup main suppress_prefixlength 0
6001:	from all fwmark 0x1 lookup 100
6002:	from all fwmark 0x2 lookup 101
6003:	from all fwmark 0x33 lookup main
6004:	from all lookup 200
32766:	from all lookup main
32767:	from all lookup default
$ kill -TERM PID          # exit=0
$ ip rule
0:	from all lookup local
1000:	from all lookup main suppress_prefixlength 0
1001:	from all fwmark 0x1 lookup 100
1002:	from all fwmark 0x2 lookup 101
1003:	from all fwmark 0x33 lookup main
1004:	from all lookup 200
5210:	from all fwmark 0x80000/0xff0000 lookup main
5270:	from all lookup 52
32766:	from all lookup main
32767:	from all lookup default
```

**What the doc promises**

- docs/router.md:768-769: "podnet writes the new routes with `NLM_F_REPLACE`, adds the new rules, and then deletes the old rules that the new plan does not hold."
- docs/router.md:738: "At the end of the run, the router removes what it wrote."

**What happened**

- The second start keeps the five rules 1000 to 1004 of the killed run. No line names them.
- The old rule 1004 (`lookup 200`) is before the rules of Tailscale. So the start at 6000 has no use: the traffic still takes table 200 before table 52.
- The clean stop leaves the rules too.

The same occurs when the key `priority` of the file changes after a SIGKILL (seen once, 1000 to 5270). With the same first priority, the second start takes the old rules over, and its stop removes them.

**Each time:** yes, 2 of 2 runs with the rules of Tailscale.

## Premise

- Read: the issue and the code of the path. The tests of the entry fail with the fix taken out.

## Approach

Correct the cause, and pin the class with a test. The Done section names both.

## Prove

```sh
cargo test --lib route_kernel_left_rules
```

## Done

2026-12-23, this commit.

- `coexist::remove_left_rules`: after the start wrote its plan, it looks for a full block of the same rules (the same
  marks, tables and order, with no gap) at another first priority, deletes it, and prints the priorities.
- A block counts only when each rule has the exact shape of podnet (`Found::own` in `src/router/kernel/read.rs`): no
  mask, no inversion, no other selector, the action "table" and no protocol. A part of a block stays.
- `coexist::hold`: a router holds an abstract unix socket for its block until it ends. Such a name belongs to the network
  namespace, and the kernel frees it after a SIGKILL. A start does not touch a block whose lock is held.
- The deletes start at the rule of the aggregate and go on after an error.
- A router at the same first priority holds the same lock: the second start prints the same line as for another
  priority, and goes on (T-943 has the refusal).
- Limit: a router of v0.4.0-beta.28 or before holds no lock. Stop it before the start of a newer one.
- Limit: when the marks, the tables or the number of the WANs changed too, the block does not agree, and it stays.
- Tests: `route_kernel_left_rules_in_a_namespace` in `src/router/kernel/down_tests.rs` (a live and a killed router, also
  with overlapping priorities, beside a rule of another program), `a_rule_of_another_shape_is_not_podnets` and
  `a_left_block_is_whole_and_exact` in `src/router/kernel/coexist_tests.rs`.

# T-921: podnet relay node --run-for: a node that never reached the relay exits 0, not 124 (GitHub #1054)

**Source:** GitHub #1054 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

**Commands** (a pair exists: `podnet relay pair` ran before)

```text
$ podnet --proxy http://127.0.0.1:1 relay node --to 127.0.0.1:22 --run-for 5
2026-12-23T16:34:19.723049Z  WARN podnet::relay_reverse: the node could not connect to the relay (could not reach the proxy 127.0.0.1:1: Connection refused); connecting again in 1.2 s name=p-...
2026-12-23T16:34:20.897509Z  WARN podnet::relay_reverse: the node could not connect to the relay (could not reach the proxy 127.0.0.1:1: Connection refused); connecting again in 1.8 s name=p-...
2026-12-23T16:34:22.713323Z  WARN podnet::relay_reverse: the node could not connect to the relay (could not reach the proxy 127.0.0.1:1: Connection refused); connecting again in 5.9 s name=p-...
2026-12-23T16:34:24.722994Z  INFO podnet::cli::signals: --run-for 5 s ended: the command stops
exit=0
```

**What the help and the doc promise**

- `podnet relay node --help`, `--run-for`: "Stop this many seconds after the start (a planned end); a start not done exits 124".
- docs/relay.md:51-54: "stops the node that time after the start of the command, with exit 0 (...). A start that is not done then exits 124".
- docs/cli.md:133-136: "When the time ends before the command is up (its ready line), the command exits 124 with one line that names what the start waits for".

**What happened**

- The node never connected, so its start was not done. It exits 0.
- No line says what the start waited for.
- A script cannot tell this run from a good one.

The same occurs with `--proxy http://nosuch.invalid:3128` and `--proxy http://192.0.2.1:3128` (`--run-for 15`, exit 0), and with a node that got 409 from the relay for the full time (`--run-for 3`, exit 0).

**Each time:** yes, 2 of 2 runs with this command, and each run of the other cases.

## Premise

- Read: the issue. The code was not read in full.

## Approach

1. Exit 124 when the time of `--run-for` ends and the node never reached the relay.
2. Keep 0 for a node that was on the relay.

## Prove

```sh
cargo test --test error_words relay
```

## Done

2026-12-30, the commit "relay node: a planned end ends the sessions first, a start that is not done gives 124".

- `a_node_that_was_at_no_way_gives_124` (`tests/relay_ways/binary.rs`) runs a node whose ways are down, with both ways and with each one alone.
# T-922: podnet route --check: an error of a wrong value type names no key and no line (GitHub #1055)

**Source:** GitHub #1055 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

Each file is this valid file with one change:

```yaml
networks:
  home: direct
control: unix:/work/r.ctl
doors:
  - listen: 127.0.0.1:20900
    via: home
```

**Commands**

```text
# the door has: allow_shadowed_rules: maybe
$ podnet route --config c1.yml --check
podnet: c1.yml: invalid type: string "maybe", expected a boolean
exit=78
# health has: interval: ten
$ podnet route --config c3.yml --check
podnet: c3.yml: invalid type: string "ten", expected u64
exit=78
# an empty file
$ podnet route --config c5.yml --check
podnet: c5.yml: invalid type: null, expected struct Config
exit=78
# a guest has: mtu: big
$ podnet route --config c6.yml --check
podnet: c6.yml: invalid type: string "big", expected usize
exit=78
# a WAN of kernel has: mark: -1
$ podnet route --config c8.yml --check
podnet: c8.yml: invalid value: integer `-1`, expected u32
exit=78
```

A start with no `--check` gives the same text.

**What the doc promises**

- docs/router.md:72-74: "an unknown key, a bad value and a network spec that the start refuses exit 78 (...), and the error names the key or the line."
- docs/router.md:601-602: "78 with the key that is wrong (`networks.a: bogus://x: ...`)".

**What happened**

- The lines name no key and no line. In a long file, the user must search for the value.
- An unknown or a missing key has a similar problem: the errors "unknown field" (`viaa`) and "missing field" (`dev`) do not say which door or which WAN has the fault.
- The words `u64`, `usize`, `null` and `struct Config` do not help a user.

Other bad values do name the key, for example `policies.home: not a group of the file`.

**Each time:** yes, 2 of 2 runs for each file.

## Premise

- Read: the issue. The code was not read in full.

## Approach

1. Give the path of the key and the line with each error of the type of a value, of an unknown key and of a missing key.
2. Write the types in words of the document, not in words of Rust.

## Prove

```sh
cargo test --lib router::config
```

## Done

2027-01-01, `579433f2`, `d7e4c10b`. A wrong type, an unknown key and a missing key name the key or its line. Test: `route_yaml_errors_name_the_location`, which failed without the repair. Not proved: the words of the types have no test.

# T-923: podnet route: health.target is read only at the start of the kernel mode: IPv6 passes --check, and a DNS fault exits 78 (GitHub #1056)

**Source:** GitHub #1056 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Part 1: podnet route --check: a health.target with an IPv6 address passes the check, but the start of the kernel mode exits 78**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The command ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace. The devices `wa` and `wb` are veth pairs that are up, with the gateways 10.0.1.1 and 10.0.2.1.

`v6.yml`:

```yaml
control: unix:/work/w.ctl
kernel:
  wans:
    - name: a
      dev: wa
      gateway: 10.0.1.1
      weight: 2
    - name: b
      dev: wb
      gateway: 10.0.2.1
  mode: failover
  carrier_mark: 51
health:
  target: "[2001:db8::1]:443"
  interval: 1
  timeout: 1
  down_after: 3
  up_after: 2
  cooldown: 2
```

**Commands**

```text
$ podnet route --config v6.yml --check
podnet: route  v6.yml: 0 networks, 0 groups, 0 doors
podnet: route  kernel: 2 WANs
podnet: route  kernel: the rules start at 1000
exit=0
$ podnet route --config v6.yml
podnet: route  control unix:/work/w.ctl
podnet: route  kernel  2 WANs, aggregate table 200
podnet: route  kernel  masquerade on, mss clamp on, kill switch on, rp_filter 0 on
podnet: route start failed: stage=kernel resource=kernel reason=invalid exit=78: health.target [2001:db8::1]:443: the kernel mode probes IPv4 only; give an IPv4 address
exit=78
```

**What the doc promises**

- docs/router.md:601-603: "It exits 0 when the file is valid, and 78 with the key that is wrong (...). The start of the same file exits 78 with the same text in its line of a start failure (stage `config`)."

**What happened**

- `--check` says that the file is good. The start refuses the same file with 78, and the stage is `kernel`, not `config`.
- The start finds the fault only after it wrote the rules and the routes to the kernel. It removes them again.

**Each time:** yes, 3 of 3 runs.

**Part 2: podnet route: a health.target name that does not resolve at the start of the kernel mode exits 78, as a wrong file**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The command ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace. The devices `wa` and `wb` are veth pairs that are up, with the gateways 10.0.1.1 and 10.0.2.1. The namespace has no DNS server that answers.

The file is a valid failover file with two WANs and `health.target: health.invalid:443`.

**Commands**

```text
$ podnet route --config name.yml --check
podnet: route  name.yml: 0 networks, 0 groups, 0 doors
podnet: route  kernel: 2 WANs
podnet: route  kernel: the rules start at 1000
exit=0
$ podnet route --config name.yml
podnet: route  control unix:/work/w.ctl
podnet: route  kernel  2 WANs, aggregate table 200
podnet: route  kernel  masquerade on, mss clamp on, kill switch on, rp_filter 0 on
podnet: route start failed: stage=kernel resource=kernel reason=invalid exit=78: health.target health.invalid:443: failed to lookup address information: Try again
exit=78     (5 s to 6 s)
```

**What the doc promises**

- `podnet man exit-status`: "78 (config): A configuration that cannot be used" and "68 (no-host): The address of a peer does not resolve."
- docs/exit-codes.md:79: stage `kernel`: "the kernel section (78); the host refused it (69)".
- docs/background.md:69-70: a supervisor starts the instance again, "but not after exit 64 or 78".

**What happened**

- The cause is the DNS of the host at this moment ("Try again"), not the file. The code 78 says that the file is wrong, but `--check` says that it is good.
- A service manager that does not restart after 78 leaves the router down, for example after a boot when the network is not up yet.
- The line does not say what to do (for example: give an IPv4 address).

**Each time:** yes, 3 of 3 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

1. Read `health.target` in `--check` and before the first write to the kernel. An IPv6 address exits 78 there.
2. A name that does not resolve now is not a fault of the file: exit 69, and say that an IPv4 address needs no DNS.

## Prove

```sh
cargo test --lib router::kernel
```

## Done

2027-01-01, `dc0264c9`. A `health.target` that cannot be probed ends the start before the first kernel write: IPv6 exits 78, a name with no IPv4 address exits 69. Test: `kernel_target_check`, which failed without the repair.

# T-924: podnet route: the lines of the kernel mode: no CAP_NET_ADMIN gives two errors that do not name it; the rp_filter line comes two times (GitHub #1057)

**Source:** GitHub #1057 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Part 1: podnet route: the kernel mode with no CAP_NET_ADMIN gives two error lines after 5 s, and no line says what is missing**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The process has no CAP_NET_ADMIN.

`k.yml`:

```yaml
kernel:
  wans:
    - name: a
      dev: lo
```

**Commands**

```text
$ time podnet route --config k.yml
podnet: route  kernel: rule 1000 SuppressDefault lookup 254: Operation not permitted (os error 1)
podnet: route start failed: stage=kernel resource=kernel reason=refused exit=69: route default table 100: Operation not permitted (os error 1)
exit=69     (5.2 s to 5.6 s)
```

**What the doc promises**

- docs/exit-codes.md:56-57: "A start of `podnet route --config FILE` that fails gives one line on stderr and one exit code."
- docs/router.md:737-738: the kernel mode "needs `CAP_NET_ADMIN`".

**What happened**

- There are two error lines, not one. They name two different steps with the same cause.
- No line names `CAP_NET_ADMIN` or says what to do. "SuppressDefault lookup 254" is not a term of the doc.
- The command needs more than 5 s for an error that the first call to the kernel gives.

The exit code 69 is correct.

**Each time:** yes, 2 of 2 runs on the plain host, and 1 of 1 in each of the lab profiles proxy-only, userns-off, no-loopback, no-proxy-no-dns and noexec-tmp.

**Part 2: podnet route: the line about rp_filter comes two times with the same text**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64. The command ran in `unshare -rnm`, so the process has CAP_NET_ADMIN in its own network namespace. The devices `wa` and `wb` are veth pairs that are up, with the gateways 10.0.1.1 and 10.0.2.1. `net.ipv4.conf.all.rp_filter` is 2.

The file has two WANs (`wa`, `wb`), `mode: failover` and a `health` section.

**Commands**

```text
$ podnet route --config f.yml --run-for 1
podnet: route  control unix:/work/w.ctl
podnet: route  kernel: rp_filter of all is 2; the kernel uses the larger value
podnet: route  kernel: rp_filter of all is 2; the kernel uses the larger value
podnet: route  kernel  2 WANs, aggregate table 200
podnet: route  kernel  masquerade on, mss clamp on, kill switch on, rp_filter 0 on
podnet: route  kernel  probe 192.0.2.10:443 through each WAN, each 1 s
2026-12-23T16:32:56.538041Z  INFO podnet::cli::signals: --run-for 1 s ended: the command stops
2026-12-23T16:32:56.555778Z  INFO podnet::router::life::stop: route: stopped, released 1 listeners kind="route.stop"
exit=0
```

**What is expected**

- One line for one fact, or a line that names the WAN device. The doc has no sentence about this line.

**What happened**

- The same line comes two times. It does not name a device, and it does not say if the user must do something.
- A later line says "rp_filter 0 on". The two texts do not agree for a reader.

**Each time:** yes, 3 of 3 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

1. Look for `CAP_NET_ADMIN` before the first write, and name it in one line with exit 69.
2. Print the line about `rp_filter` one time, with the device.

## Prove

```sh
cargo test --lib router::kernel
```

## Done

2027-01-01, `87d1c790`. With no `CAP_NET_ADMIN`, one line names it and the start exits 69. Test: `route_kernel_requires_net_admin`, which got two lines after 5 s without the repair. Not proved: the one line about `rp_filter` has no test.

# T-925: route, offline: errors show <hidden> in place of words and ids that are no secret (GitHub #1058)

**Source:** GitHub #1058 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Part 1: podnet route: the start line hides words that are no secret (<hidden>)**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

`m.yml` has the network `home: devtunnel://x`. `s.yml` has the network `home: https://127.0.0.1:1` (no user, no query). Both have one door that uses `home`.

**Commands**

```text
$ podnet route --config m.yml
podnet: route start failed: stage=network resource=network:home reason=down exit=69: networks.home: Dev Tunnels needs a management token: <hidden> PODNET_DEVTUNNEL_TOKEN_FILE (a file with one line) or PODNET_DEVTUNNEL_TOKEN; for a tunnel access token, PODNET_DEVTUNNEL_ACCESS_TOKEN_FILE or PODNET_DEVTUNNEL_ACCESS_TOKEN; for a tunnel with anonymous access, PODNET_DEVTUNNEL_ANONYMOUS=1
exit=69
$ podnet --no-proxy route --config s.yml
podnet: route start failed: stage=network resource=network:home reason=down exit=69: networks.home: <hidden>: the proxy: could not connect to 127.0.0.1:1: Connection refused (os error 111)
exit=69
```

`podnet forward` gives the first text with no mask:

```text
$ podnet forward -L 0=127.0.0.1:1 --network devtunnel://x
podnet: Dev Tunnels needs a management token: set PODNET_DEVTUNNEL_TOKEN_FILE (a file with one line) or PODNET_DEVTUNNEL_TOKEN; ...
exit=64
```

**What the doc promises**

- docs/exit-codes.md:65-67: "the mask of podnet hides each user part of a URL and the query of a URL, and the line names a network spec with a user part, a query or a tailnet socket as `<spec>`."

**What happened**

- In the first line, the word "set" is hidden. It is not a secret, and the line does not tell the user what to do any more.
- In the second line, the full spec is hidden. It has no user part and no query. The doc names `<spec>` as the replacement, not `<hidden>`.

**Each time:** yes, 2 of 2 runs for each file.

**Part 2: offline: errors show <hidden> in place of the job id, the bundle id and the sender**

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet offline job collect ./queue 9-b4de8db5cf856f43d5cb3b3b05dde97ad9dadeb4f9d6181142722caabe4df703
podnet: no such job: 9-<hidden>
$ echo $?
66
$ podnet offline job collect ./queue 0-b4de8db5cf856f43d5cb3b3b05dde97ad9dadeb4f9d6181142722caabe4df703
podnet: the job 0-<hidden> has no result: it is queued
...
$ podnet offline bundle apply --base ./bundle --delta ./delta
podnet: the delta expects the base <hidden>, and the bundle is <hidden>
$ echo $?
65
$ podnet offline spool add ./spool --file r.txt --sequence 0
podnet: the spool has sequence 0 of the sender <hidden> already
$ echo $?
65
```

**What the document promises**

`docs/offline.md:198`: "a second collect of the same id exits 66 with `no such job: ID`."

These values are not secrets. `job submit` prints the job id, `bundle verify` prints the id of the bundle and the key, and `spool list` prints the sender, all on stdout.

**What happened instead**

The errors hide the values. The error of `bundle apply` does not tell which base the delta needs, so the user cannot find the right base.

**Each time**

Yes: `job collect` 5 of 5, `spool add` 2 of 2, `bundle apply` 1 of 1.

## Premise

- Read: the issue. The code was not read in full.

## Approach

1. Find why the mask takes these words for a secret.
2. Hide only the user part and the query of a URL, and a real secret. Add a table of texts that have no secret.

## Prove

```sh
cargo test --lib mask
```

## Done

2027-01-01, `ba090e46`. The mask keeps public ids, plain proxy addresses and the token instructions. Test: `route_mask_keeps_public_words`, which failed without the repair.

# T-926: podnet forward: a unix listener in a directory that does not exist exits 1 with no next step (GitHub #1059)

**Source:** GitHub #1059 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

**Commands**

```text
$ podnet forward -L unix:nodir/x.sock=127.0.0.1:1
podnet: -L unix:nodir/x.sock: No such file or directory (os error 2)
exit=1
```

Two other commands with the same fault:

```text
$ podnet net proxy --listen unix:nodir/x.sock
podnet: binding unix:nodir/x.sock: No such file or directory (os error 2); the directory of the socket does not exist; create it, or give a path in a directory that exists
exit=69
$ podnet net switch --listen unix:nodir/x.sock
podnet: binding unix:nodir/x.sock: No such file or directory (os error 2); the directory of the socket does not exist; create it, or give a path in a directory that exists
exit=69
```

**What the doc promises**

- `podnet man exit-status`: "1 (failure): A failure that has no other code." and "69 (unavailable): A service or a network path is not available". The other commands use 69 for this fault.

**What happened**

- `podnet forward` exits 1, and the line does not say what to do. The error text alone can also mean that the target does not exist.

**Each time:** yes, 4 of 4 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Use the bind error of `net proxy` and `net switch` for the unix listener of `forward`: exit 69 and the next step.

## Prove

```sh
cargo test --test forward_udp
```

## Done

2027-01-01, `3cc01cd8`. A unix listener of `forward` in a directory that is not there exits 69 with the next step. Test: `forward_reports_a_missing_socket_directory`, which got exit 1 without the repair.

# T-927: podnet link status --control: a socket that does not exist exits 66 and names a token file, not 69 (GitHub #1060)

**Source:** GitHub #1060 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

**Commands**

```text
$ podnet link status --control /work/none.ctl
podnet: the token file /work/none.ctl.token: No such file or directory (os error 2)
exit=66
$ podnet link mesh --control unix:/work/none.ctl
podnet: the token file /work/none.ctl.token: No such file or directory (os error 2)
exit=66
```

**What the doc promises**

- docs/link.md:52-53: "`--control PATH [--token-file FILE]` asks one socket (the `control` of a ready document); a wrong token exits 77, and a socket that does not answer exits 69."

**What happened**

- No socket is at the path, so it does not answer. The exit code is 66, not 69.
- The line names a file that the user did not give. It does not say that no link runs with this socket, or what to do.

**Each time:** yes, 3 of 3 runs for `link status`, 2 of 2 for `link mesh`.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Look for the socket before the token file. With no socket: exit 69, and say that no link runs with it.

## Prove

```sh
cargo test --test link_ctl
```

## Done

2027-01-01, `70c4671e`, `d60f83a4`. `link status` and `link mesh` with no socket exit 69 and name the socket, also with a global option before the verb. Test: `link_reports_the_missing_control_socket`, which got 66 without the repair. Not proved: a token file that is a FIFO still holds `status`.

# T-928: podnet route: a TCP door on a host with no loopback starts and --check-bind says free, but no client can reach it (GitHub #1061)

**Source:** GitHub #1061 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host:** the lab profile `no-loopback` (`podlab run no-loopback`), user uid 1000 (not root), kernel 6.18.64.

`r.yml`:

```yaml
networks:
  home: direct
doors:
  - listen: 127.0.0.1:20960
    via: home
```

**Commands**

```text
$ podnet --no-proxy forward -L 127.0.0.1:20960=127.0.0.1:1 --run-for 1
podnet: -L 127.0.0.1:20960: a TCP connect to 127.0.0.1 fails on this host (Network unreachable (os error 101)), so no client can reach the listener; use a unix socket (unix:PATH) where the command takes one (podnet net doctor shows the probes)
exit=69
$ podnet route --config r.yml --check-bind
podnet: route  r.yml: 1 networks, 0 groups, 1 doors
podnet: route  check-bind door tcp:127.0.0.1:20960: free
exit=0
$ podnet route --config r.yml --run-for 2 &
podnet: route  door tcp://127.0.0.1:20960  via direct
$ curl -x http://127.0.0.1:20960 http://127.0.0.1:1/
curl: (7) Failed to connect to 127.0.0.1 port 20960 after 0 ms: Could not connect to server
2026-12-23T16:32:49.179729Z  INFO podnet::cli::signals: --run-for 2 s ended: the command stops
2026-12-23T16:32:49.181650Z  INFO podnet::router::life::stop: route: stopped, released 1 listeners kind="route.stop"
exit=0
```

**What the doc promises**

- docs/networks.md:59-62: a host can allow a bind on the loopback and refuse each connect to it; then "use unix sockets".
- I found no sentence about this for `route`. `forward` and `net proxy` refuse such a listener with 69 and tell the user to take a unix socket.

**What happened**

- `route` starts, prints its door and stays up. No client can connect to the door, and no line says so.
- `--check-bind` says "free".

**Each time:** yes, 2 of 2 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Use the loopback probe of `forward` for each TCP door and each published listener of `route`, and in `--check-bind`.

## Prove

```sh
cargo test --lib router::life
```

## Done

2027-01-01, `1bef88e1`, `08e6a1e3`. `route` refuses a TCP listener that no client of the host can reach, at the start, in `--check-bind` and at `--add-guest`. Test: `a_tcp_door_that_no_client_reaches_does_not_start`, which started a published listener without the repair. Not proved: a run in the lab `no-loopback`.

# T-929: podnet route --help: the texts of --interval and --check-bind do not agree with the program (GitHub #1062)

**Source:** GitHub #1062 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Part 1: podnet route --help: --interval says that the router needs a health section, but the auto probe is enough**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

**Commands**

```text
$ podnet route --help
      --interval <SECONDS>
          With --control: the seconds between two probes (1 to 86400). The router needs a health section
# r.yml has a group and no health section; the group has the auto probe
$ podnet route --control unix:/work/r.ctl --interval 7
probe every 7 s
exit=0
```

**What the doc promises**

- docs/router.md:692: "The router needs a probe: a `health` section, or the auto probe of a group."

**What happened**

- The help and the doc do not agree. The doc is correct.
- The error of a router with no probe repeats the wrong text: `podnet: the control socket answered 409: the file has no health section` (exit 64). It does not name the auto probe.

**Each time:** yes. The help and the 409 are the same in each run (3 runs of the 409). The change of the interval with the auto probe worked in its one run.

**Part 2: podnet route --help: --check-bind says that a unix path is free only when no file is there, but a stale socket is free**

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

**Commands** (`st.sock` is a socket file that no process serves; `s.yml` has the door `unix:/work/st.sock`)

```text
$ podnet route --help
      --check-bind
          ... Each doubt is busy: a unix path is free only when no file is there. ...
$ podnet route --config s.yml --check-bind
podnet: route  s.yml: 1 networks, 0 groups, 1 doors
podnet: route  check-bind door unix:/work/st.sock: free
exit=0
$ podnet route --config s.yml --run-for 1
podnet: route  door unix:/work/st.sock  via direct
2026-12-23T16:29:18.961287Z  INFO podnet::cli::signals: --run-for 1 s ended: the command stops
2026-12-23T16:29:18.961992Z  INFO podnet::router::life::stop: route: stopped, released 1 listeners kind="route.stop"
exit=0
```

**What the doc promises**

- docs/route-lifecycle.md:163-167: "No file at the path is free (...). A socket file is busy when `/proc/net/unix` lists a socket that listens (...) bound at that path (...); else it is stale and free (the start takes it)."

**What happened**

- The behaviour agrees with the doc. The help is wrong.

**Each time:** yes, 4 of 4 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Correct the two texts of the help and the text of the answer 409.

## Prove

```sh
cargo test --test docs
```

## Done

2027-01-01, `afabebe6`. The help of `--interval` and `--check-bind` and the answer 409 agree with the program. Test: `route_help_describes_probes_and_stale_sockets`, which failed without the repair.

# T-930: podnet route: --metrics with --config and no --status is ignored with no error (GitHub #1063)

**Source:** GitHub #1063 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host:** plain host (a Linux container), user uid 1000 (not root), kernel 6.18.64.

**Commands** (`r.yml` has one network, a control socket and one door)

```text
$ podnet route --config r.yml --metrics --run-for 1
podnet: route  door tcp://127.0.0.1:20900  via direct
podnet: route  control unix:/work/r.ctl
2026-12-23T16:20:58.147624Z  INFO podnet::cli::signals: --run-for 1 s ended: the command stops
2026-12-23T16:20:58.149976Z  INFO podnet::router::life::stop: route: stopped, released 2 listeners kind="route.stop"
exit=0
```

**What the help promises**

- `podnet route --help`, `--metrics`: "With --status: print the metrics rows of the router (...) in place of the state".
- `podnet man exit-status`: "64 (usage): A bad command line".

**What happened**

- The flag has no effect here, and no line says so. The router starts.
- `--json` in the same place is refused with 64.

**Each time:** yes, 3 of 3 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Refuse `--metrics` with no `--status` with 64, or print the metrics at the end. Choose the rule of the other flags of `--status`.

## Prove

```sh
cargo test --test error_words route
```

## Done

2027-01-01, `d38db13c`. `--metrics` with no `--status` exits 64. Test: `route_metrics_needs_status`, which saw a start without the repair.

# T-931: tunnel: a refusal of the quick-tunnel service gives the advice for an edge registration (GitHub #1064)

**Source:** GitHub #1064 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

A local HTTP server stands in for the quick-tunnel service. It answers each POST with 403 on port 25140, and with 404 on port 25144.

```
$ podnet tunnel --service-url http://127.0.0.1:25140 --url http://127.0.0.1:25130
podnet: provisioning quick tunnel: quick-tunnel service returned HTTP 403: blocked
podnet: the edge-register hop failed; the tunnel did not register with the edge; for a named tunnel, check the token or the credentials file; start podnet again after the wait that the edge gives
$ echo $?
69
$ podnet tunnel --service-url http://127.0.0.1:25144 --url http://127.0.0.1:25130
podnet: provisioning quick tunnel: quick-tunnel service returned HTTP 404: blocked
podnet: the edge-register hop failed; the tunnel did not register with the edge; for a named tunnel, check the token or the credentials file; start podnet again after the wait that the edge gives
$ echo $?
69
```

The default service gives the same second line on this host (the answer is a 403 of a middlebox): `podnet tunnel`, `podnet tunnel --forward` and `podnet demo` print it.

A 200 with a body that is not JSON gives a correct second line: "the quick-tunnel service did not answer with its API: a proxy or a gateway on the way can answer with its own page; ...".

**What the document promises**

`docs/tunnels.md:229`, "A refused registration" (a refusal of the edge): "The second line of the error tells what to check: the named tunnel, its token or its credentials file." The QA rule: the error says what to do.

**What happened instead**

podnet did not contact the edge. The refusal came from the quick-tunnel service, before each edge leg. The second line names the wrong hop (`edge-register`), speaks of a token that a quick tunnel does not have, and of a wait that no edge gave.

**Each time**

Yes: 3 of 3 for the 403, 2 of 2 for the 404, and each run with the default service. An HTTP 500 gives the same line after its 5 tries.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Give an advice of its own to a refusal of the quick-tunnel service.

## Prove

```sh
cargo test --test quick_tunnel_standin
```

## Done

2027-01-01, `4218f1d8`. A quick-tunnel service that refuses has its own line and hint, from T-984 on `main`. Test: `a_status_of_the_quick_tunnel_service_has_its_own_hint`; with the hint taken out, a test of `tests/error_words.rs` failed. Not proved: a refusal of the real service.

# T-932: warp status, warp h3: the default h3-shape "common" reports no control stream and no SETTINGS (GitHub #1065)

**Source:** GitHub #1065 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet warp status
...
h3          h3-shape=common congestion=cubic control-stream=no settings=no
...
$ podnet warp h3 --run-for 1
h3 listen 127.0.0.1:36999
h3-shape=common congestion=cubic control-stream=no settings=no
$ podnet warp --h3-shape bbr h3 --run-for 2
h3 listen 127.0.0.1:47012
h3-shape=bbr congestion=bbr control-stream=no settings=no
$ podnet warp --h3-shape common-no-control h3 --run-for 2
h3 listen 127.0.0.1:36066
h3-shape=no-control congestion=cubic control-stream=no settings=no
```

Each command exits 0. `podnet warp status --json` has `"control_stream": false`, `"settings": false` and `"setting_ids": []` for `common`. `podnet doctor --offline` prints the same `control-stream=no settings=no`.

**What the document and the help promise**

- `docs/warp.md:290-292`: "The default `common` is Cubic with the control stream and its SETTINGS, because a distinctive controller is a fingerprint (QUIC-6). `NAME-no-control` keeps the profile and sends no control stream."
- `podnet warp h3 --help`: "Serve the HTTP/3 shape: a QUIC listener with the `h3` ALPN, a control stream with SETTINGS that stays open".

**What happened instead**

The report says `control-stream=no settings=no` for each shape. `common` and `common-no-control` have the same report, so a user cannot see a difference. The shape `common-no-control` also gets another name in the report: `no-control`.

This test read the reports only. It did not read the packets of the listener.

**Each time**

Yes: each run of `warp status`, `warp status --json`, `warp h3` (4 runs) and `doctor --offline` (1 run).

## Premise

- Read: the issue. The code was not read in full.

## Approach

Measure which frames the shape `common` sends. Then correct the report or the shape.

## Prove

```sh
cargo test --test warp_stand_in
```

## Done

2027-01-01, `a7596cb5`. The HTTP/3 listener opens a control stream only for a shape that has one. Test: `the_no_control_shape_serves_a_request_without_a_control_stream`. Not proved: a real client of the edge.

# T-933: warp status, rotate, license: a refusal of the WARP API gives three exit codes, and comes three times with no next step (GitHub #1066)

**Source:** GitHub #1066 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Part 1: warp status: a refusal of the WARP API is in the output three times, with no next step**

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

`id/bt1.json` is the identity file of a device that the service no longer has.

```
$ podnet warp --identity id/bt1.json status
state       enrolment failed: the provider refused the enrolment (HTTP 404): GET /reg/{id}: WARP API answered HTTP 404: {"result":null,"success":false,"errors":[{"code":1006,"message":"Registration not found"}],"messages":[]}: WARP API answered HTTP 404: {"result":null,"success":false,"errors":[{"code":1006,"message":"Registration not found"}],"messages":[]}
podnet: GET /reg/{id}: WARP API answered HTTP 404: {"result":null,"success":false,"errors":[{"code":1006,"message":"Registration not found"}],"messages":[]}
$ echo $?
77
```

A file with a bad token (HTTP 401, "Not authorized") gives the same form. With `--json`, the key `detail` also has the cause two times.

**What the document promises**

- The QA rule for an error path: one error line that names each cause once and says what to do.
- `docs/warp.md:296-299` gives the form `state       enrolment failed: ...`.

**What happened instead**

The same answer of the API, with its raw JSON body, is in the output three times: two times in the line `state`, and one time in the line `podnet:`. No line says what to do. For a device that is gone, the step is `podnet warp delete` and `podnet warp register`.

**Each time**

Yes: 2 of 2 with HTTP 404, 4 of 4 with HTTP 401.

**Part 2: warp status, rotate, license: one refusal of the WARP API gives three different exit codes**

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

`id/bt1.json` is the identity file of a device that the service no longer has (HTTP 404).

```
$ podnet warp --identity id/bt1.json rotate
podnet: PATCH /reg/{id}: WARP API answered HTTP 404: {"result":null,"success":false,"errors":[{"code":1006,"message":"Registration not found"}],"messages":[]}
exit 66
$ podnet warp --identity id/bt1.json license ABCDEFGH-12345678-ABCDEFGH
podnet: the WARP license: PUT /reg/{id}/account: WARP API answered HTTP 404: {"result":null,"success":false,"errors":[{"code":1006,"message":"Registration not found"}],"messages":[]}
exit 64
$ podnet warp --identity id/bt1.json status
...
exit 77
```

A file with a bad token (HTTP 401) gives 69 for `rotate`, 69 for `license` and 77 for `status`.

| Answer of the API | rotate | license | status |
| --- | --- | --- | --- |
| 404 Registration not found | 66 | 64 | 77 |
| 401 Not authorized | 69 | 69 | 77 |

**What the document promises**

`podnet man exit-status`:

- 64: "A bad command line: an unknown command or flag, a missing or bad value. Nothing was done." The command line of `license` was good.
- 66: "A file that must exist is missing: ... warp status, license, rotate and delete: the WARP identity." The identity file exists.
- 77: the text names the link, a relay session, `wg:FILE`, `podnet send` and `podnet receive`. It does not name `podnet warp`. (`docs/warp.md:297` does: "exit 77 for a refusal".)

**What happened instead**

One cause has three codes. A script cannot use the code to see that the device is gone. The code 64 says that the command line is wrong.

**Each time**

Yes: 2 of 2 for each command with HTTP 404. With HTTP 401: `status` 4 of 4, `rotate` and `license` 1 of 1.

## Premise

- Read: the issue. The code was not read in full.

## Approach

1. One class for each answer of the API, the same for `status`, `rotate` and `license`.
2. One line for one cause, with the next step (`podnet warp register`).
3. Write the codes in `docs/warp.md` and in the page of the exit codes.

## Prove

```sh
cargo test --test warp_stand_in
```

## Done

2027-01-01, `076b9e76`. `warp status`, `rotate` and `license` give 77 when the API refuses the device, 75 for 429 and 69 for a server error, with the next step. Test: `warp_saved_device_refusals`, which saw three codes without the repair. Not proved: the answers of the real API.

# T-934: warp tun: a bad --interface name exits 69, not 64 (GitHub #1067)

**Source:** GitHub #1067 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet warp tun --interface averyveryverylongname0
podnet: the interface name "averyveryverylongname0" is too long or has a NUL byte
$ echo $?
69
```

The same name in the flag beside it exits 64:

```
$ podnet warp tun --bind-dev averyveryverylongname0
podnet: --bind-dev: "averyveryverylongname0" is not a device name
$ echo $?
64
```

**What the document promises**

`podnet man exit-status`: "64 (usage) A bad command line: an unknown command or flag, a missing or bad value." and "69 (unavailable) A service or a network path is not available".

**What happened instead**

A bad value of a flag gives the code of a service that does not answer. A script that starts again after 69 runs the same bad line again.

**Each time**

Yes: 4 of 4 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Check the name of the interface when podnet reads the command line. A bad name exits 64.

## Prove

```sh
cargo test --test error_words warp
```

## Done

2027-01-01, `2a16f6ac`. A bad `--interface` name exits 64 at the command line. Test: `warp_tun_checks_the_interface_before_registration`, which got 69 without the repair.

# T-935: warp tun: --bind-dev with a device that does not exist prints "bound to" the device (GitHub #1068)

**Source:** GitHub #1068 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

The command ran in a new user and network namespace (`unshare -Urn --map-root-user`), so it had CAP_NET_ADMIN. The host has no device `nodev0`.

Way out through a proxy on a unix socket:

```
# podnet --proxy http+unix:PATH/px.sock warp tun --bind-dev nodev0
podnet: carrier  bound to nodev0
podnet: tun      podnet0 172.16.0.2/32 mtu 1280
...
```

The tunnel runs until the stop signal. No line says that the device does not exist.

Way out through a proxy on TCP:

```
# podnet --proxy http://127.0.0.1:25200 warp tun --bind-dev nodev0
podnet: carrier  bound to nodev0
podnet: TCP to the MASQUE front door 162.159.198.2:443 through the relay https://tcp.ssh.relay.ajam.dev: ...: could not reach the proxy 127.0.0.1:25200: SO_BINDTODEVICE nodev0: No such device (os error 19); ...
podnet: the proxy hop failed; check the proxy URL, its user and password, and the allow-list of the proxy; --no-proxy goes around it
exit 69
```

As a user with no capability, `podnet warp tun --bind-dev nodev0` prints `podnet: carrier  bound to nodev0` too, before its error about CAP_NET_ADMIN.

**What the document promises**

`docs/warp.md:483`: "`--bind-dev DEV` binds each socket of the carrier to the device DEV (`SO_BINDTODEVICE`)."

**What happened instead**

podnet says that the carrier is bound before it binds a socket, for a device that does not exist. With a unix socket proxy, the flag has no effect and the user gets no warning. With a TCP proxy, the advice of the second line is about the proxy, and the fault is the name of the device.

**Each time**

Yes: 4 of 4 runs print "bound to nodev0". The unix socket form ran one time, the TCP form two times, the form with no capability one time.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Look for the device before the line `bound to`. An absent device is an error.

## Prove

```sh
cargo test --lib warp
```

## Done

2027-01-01, `7266a07b`. A `--bind-dev` device that is not there exits 64 with one line. Test: `warp_tun_needs_a_carrier_device`, which went on to the registration without the repair. Not proved: the bind of a device that is there.

# T-936: offline discover: a bad --to or --bind address exits 1, not 64 (GitHub #1069)

**Source:** GitHub #1069 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet offline discover announce --name f --address x --port 9 --to foo
podnet: foo: the destination is not IP:PORT: invalid socket address syntax
$ echo $?
1
$ podnet offline discover listen --bind foo --timeout 1
podnet: foo: the bind address is not IP:PORT: invalid socket address syntax
$ echo $?
1
```

**What the document promises**

`docs/offline.md:22`: "The exit codes are those of `podnet man exit-status`: 64 for a bad flag, a bad address or an `--out` file that exists".

**What happened instead**

The exit code is 1.

**Each time**

Yes: `announce --to` 3 of 3, `listen --bind` 1 of 1.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Read `--to` and `--bind` as addresses in the command line. A bad one exits 64.

## Prove

```sh
cargo test --test error_words offline
```

## Done

2027-01-01, `32a30299`. A bad `--to` or `--bind` of `offline discover` exits 64. Test: `offline_discovery_refuses_bad_addresses`, which got exit 1 without the repair.

# T-937: offline job collect: a queued job gives the advice for a service that refuses (GitHub #1070)

**Source:** GitHub #1070 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet offline job submit ./queue -- /usr/bin/true
0-b4de8db5cf856f43d5cb3b3b05dde97ad9dadeb4f9d6181142722caabe4df703
$ podnet offline job collect ./queue 0-b4de8db5cf856f43d5cb3b3b05dde97ad9dadeb4f9d6181142722caabe4df703
podnet: the job 0-<hidden> has no result: it is queued
podnet: the service refuses for now; try again after the time that it asks for (exit 75)
$ echo $?
75
```

**What the document promises**

- `docs/offline.md`, "The queue of jobs", code 75: "a job that has no result at this time (it waits in the queue, or it runs), or a queue that another runner holds; try again later".
- `docs/offline.md`, the first lines: "No command of this page opens a socket on the network".

**What happened instead**

The exit code is right. The second line is wrong: there is no service, nothing refused, and nothing asked for a time. The step for the user is to connect a runner (`podnet link ... --service NAME=jobs:DIR`) and to collect again.

**Each time**

Yes: 3 of 3 runs.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Give the state of the job in the line and in the advice: wait for the job.

## Prove

```sh
cargo test --test offline_bundle
```

## Done

2027-01-01, `a735d60f`. The line of a pending job says to wait and collect again. Test: `a_queued_job_runs_at_the_next_connection_and_is_collected_by_id`, which saw the hint of a refusal without the repair.

# T-938: tunnel: a missing --token-file exits 64; the manual gives 66 or 78 (GitHub #1071)

**Source:** GitHub #1071 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

```
$ podnet tunnel --token-file /no/such --url http://127.0.0.1:25130
podnet: reading /no/such: No such file or directory (os error 2)
$ echo $?
64
$ TUNNEL_TOKEN_FILE=/no/such podnet tunnel --url http://127.0.0.1:25130
podnet: reading /no/such: No such file or directory (os error 2)
$ echo $?
64
```

The other files of the same command exit 78:

```
$ podnet tunnel --credentials-file /no/such --url http://127.0.0.1:25130
podnet: reading credentials file /no/such: No such file or directory (os error 2)
exit 78
$ podnet tunnel --config /no/such
podnet: reading config /no/such: No such file or directory (os error 2)
exit 78
```

**What the document promises**

`podnet man exit-status`:

- "66 (no-input) A file that must exist is missing".
- "78 (config) A configuration that cannot be used: ... Also a tunnel token or a credentials file (as a flag or as a key of the file)."
- "64 (usage) A bad command line: an unknown command or flag, a missing or bad value."

**What happened instead**

The exit code is 64, also when the path comes from the variable and the command line is right. The error line does not name the flag or the variable.

**Each time**

Yes: the flag 2 of 2, the variable 1 of 1.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Exit 66 for a file that is absent and 78 for a file that podnet cannot use, as the manual says. Do T-900 with it: it has the same fault in `relay connect`.

## Prove

```sh
cargo test --test error_words token
```

## Done

2026-12-30, the commit "relay: one node of a pair has each way".

- A token file that is missing gives 66 for `tunnel` and `relay connect` (`tests/cli/net.rs`). A file that is empty or too large stays 64.
# T-939: warp export --check: with no UDP on the host it says that the device is dead and asks for a new one (GitHub #1072)

**Source:** GitHub #1072 (the black-box QA pass of 0.4.0-beta.29).
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

**Host**

Plain host: a container with an HTTP proxy as the only way out (`HTTPS_PROXY=http://proxy:8080`). User: uid 1000, not root. Kernel: 6.18.64. Binary: 0.4.0-beta.29, x86_64 musl.

**Command and output**

This host has no UDP way out. No WireGuard endpoint answers.

```
$ podnet warp export --check
with the reserved bytes: the WireGuard handshake: no WireGuard handshake answer from 162.159.192.8:2408 (UDP) in 15 s
with zeros (kernel WireGuard, wg-quick): the WireGuard handshake: no WireGuard handshake answer from 162.159.192.8:2408 (UDP) in 15 s
device data path dead, use --new
podnet: the device carries no TCP; podnet warp export --new registers a new one
$ echo $?
69
```

The block of UDP is a limit of the host. The verdict and the advice are the fault.

**What the document promises**

`docs/warp.md:274-282`: `--check` tells if the device needs the reserved bytes, or if its data path is dead: "`device data path dead, use --new` (exit 69)". The case is a device with "fresh handshakes and no data path".

`docs/warp.md`, "New devices": "the WARP service limits the registrations of each address."

**What happened instead**

No handshake had an answer, so the test says nothing about the device. podnet blames the device and tells the user to register a new one. A new device gives the same result on this host, and each one counts against the limit of the address. No line says that UDP port 2408 can be closed.

**Each time**

Yes: 2 of 2 runs, with two different new devices.

## Premise

- Read: the issue. The code was not read in full.

## Approach

Separate "no answer, because this host has no UDP" from "the service refuses the device". Ask for a new device only for the second.

## Prove

```sh
cargo test --test warp_stand_in export
```

## Done

2027-01-01, `e4e3af8a`. `warp export --check` calls a device dead only after a good handshake. Test: `warp_export_check_requires_a_handshake`, which gave the dead verdict for a silent socket without the repair. Not proved: a real endpoint with no UDP.

# T-940: a claim of a unix socket path waits with no limit when the backlog of the socket is full

**Source:** the review of T-918, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The probe of a socket path uses a blocking connect. When a process listens at the path, accepts nothing and its backlog
is full, the connect waits. A start of podnet on that path then hangs. `route` with `--start-timeout` ends with 75.

## Premise

- Read, not run: `state` in `crates/podnet-core/src/net/claim.rs`, `claim_unix_path` in
  `crates/podnet-netns/src/listen.rs`, and `socket_answers` of `pod-core` (PodUtils/podcrates).

## Approach

1. Connect with `SOCK_NONBLOCK`. `EAGAIN` means that a process listens there: the path is in use.
2. Ask podcrates for the same change of `socket_answers` in COORD-198 (#1073).

## Prove

```sh
cargo test -p podnet-core --lib net::claim
```

# T-941: warp nc: a refusal of the SOCKS5 server gives only its number ("failed: code 4")

**Source:** the review of T-917, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`podnet warp nc` through a running `podnet warp up` ends its line with `failed: code 4`. The user must know RFC 1928 to
read that the host did not answer.

## Premise

- Read, not run: `UpstreamRefused` in `crates/podnet-netns/src/upstream/early.rs` prints the number.

## Approach

Print the words of RFC 1928 for the codes 1 to 8, and the number after them.

## Prove

```sh
cargo test -p podnet-netns --lib upstream
```

## Done

2027-01-01, `5f581a10`. A SOCKS5 refusal gives the words of RFC 1928 and the code. Test: `socks5_refusal_names_the_reason_and_code`, and before the repair the line had numbers only.

# T-942: podnet route, kernel mode: a WAN device with no carrier keeps the aggregate route when there is no `health`

**Source:** the review of T-919, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`failover` with no `health` section moves when the device of a WAN is absent, admin down or has no address. A device
that is admin up with no carrier (`IFF_RUNNING` is clear) keeps the aggregate route, and each new flow fails.

## Premise

- Read, not run: `link_up` in `src/router/kernel/failover.rs` reads `IFF_UP` only.

## Approach

1. In `failover`, choose the first WAN with a carrier. When no WAN has a carrier, choose as now.
2. Keep the table of the WAN: its probe must go on. A TUN reports its carrier by its open descriptor.

## Prove

```sh
cargo test --lib route_kernel_first_wan_fails
```

## Done

2027-01-01, `11edd713`. Failover with no `health` takes the first WAN with a carrier. Test: `route_kernel_prefers_a_carrier`, which used the WAN with no carrier without the repair; it failed one time in the runs on a test host and passed 10 of 10 alone. Not proved: a TUN device as a WAN.

# T-943: podnet route, kernel mode: a second router in one network namespace replaces the table `podnet_router` of the first one

**Source:** the review of T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

Two routers with a `kernel` section run in one network namespace, with different tables and marks. Each one writes the
table `podnet_router` of nf_tables. The second start replaces the masquerade, the MSS clamp and the chains of the flows
of the first router. The stop of one router deletes them for both.

## Premise

- Read, not run: `TABLE`, `apply_host` and `remove_host` in `src/router/kernel/guard.rs`.

## Approach

1. Hold one lock for the kernel mode of a network namespace, as `coexist::hold` does for a block of rules.
2. A start that finds the lock held exits 69 with the reason `in-use`. `--detach --replace` waits for the end of the
   old router.

## Prove

```sh
cargo test --lib route_kernel_left_rules
```

## Done

2027-01-01, `5063511c`. A second router with a `kernel` section in one network namespace exits 69 (`in-use`). Test: `route_kernel_one_owner`, which saw two routers without the repair. Not proved: a router of an older version holds no lock.

# T-944: podnet route: with a umask of 0002, a new state_dir is writable by the group, and podnet then refuses it

**Source:** the trial of T-915 to T-920 with more than one umask, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A router with a `state_dir` that is not there makes it with the umask. With the umask 0002, the directory gets the mode
0775. The write of `router-usage.json` then fails: "other users can write the directory (mode 0775)". The usage of a
door with a quota is lost at each restart. The crash log and the cache of the Tor bridges make the state directory in
the same way.

## Premise

- Run: `route` with a new `state_dir` and a door with a quota. With 0002, no usage file and the warning. With 0077, the
  usage file is there.

## Approach

Make each directory of the state with one function that gives the mode 0700.

## Prove

```sh
cargo test --lib the_umask_does_not_change_what_podnet_makes
```

## Done

2026-12-23, this commit.

- `make_dirs` in `crates/podnet-core/src/state.rs` makes a directory and its missing parents with the mode 0700.
  `prepare`, `check_file_writable`, the `state_dir` of a router, the crash log and the Tor cache use it. A directory
  that is there keeps its mode, and the refusal stays.
- `private_dir` in `crates/podnet-netns/src/listen.rs` makes the missing parents of an inbound directory with 0700.
- Read: each file that podnet checks later has an explicit mode from its first byte (`state::replace_file`,
  `write_private` of `pod-warp`, the store of `pod-relay`, `OpenOptions::mode`).
- `pod_core::files::make_dirs` is not used: it refuses a missing parent in a directory of another user that is not
  root. In a user namespace, the root of the host has the uid 65534, and a `state_dir` that works now would fail.
- The fixtures of the integration tests use `test_host::private_dir` (0700) and `test_host::write_private` (0600), so they
  pass with 0002 and 077.
- Tests: `podnet_accepts_what_it_made_with_each_umask` in `tests/router_config.rs` runs the binary with 0002, 0022 and
  0077 (`link`, `route`, `--detach`, `ps`, `stop`) and reads the mode of each file and directory.
  `the_umask_does_not_change_what_podnet_makes` in `src/router/control/tests.rs` does the same for the guest wire, the
  crash log and the Tor cache. The umask is set in the children only.

# T-945: the claim of a unix socket: a socket name with a newline forges a line of /proc/net/unix, and a relative name counts in one check only

**Source:** the review of T-918 to T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`/proc/net/unix` prints the name of a socket with no escape. An abstract name needs no permission, so each program of
the network namespace can forge a line with a newline in its name. A stale wire or control file then reads as in use,
and the start exits 69. The program gets nothing more: this is a denial of service.

`crates/podnet-core/src/net/claim.rs` skips a relative name, and `src/router/life/check.rs` counts it as a doubt. So
`--check-bind` can say busy where the start works.

## Premise

- Read, not run: `parse_line` in `crates/podnet-core/src/net/unix_table.rs`, `bound_with_no_listen` and `served`.

## Approach

1. Read the sockets with `NETLINK_SOCK_DIAG` and `UDIAG_SHOW_VFS`, and compare the device and the inode of the file.
2. Use this one function in the start and in `--check-bind`. Keep `/proc/net/unix` for a host with no socket diag.

## Prove

```sh
cargo test -p podnet-core --lib net::
```

# T-946: the claim of a unix socket: three starts at one time on a stale path can leave a live socket at a .pnc- name

**Source:** the review of T-918 to T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`remove_probed` moves the file aside to a `.pnc-*` name, and puts it back when it is not the file that it probed. With
three starts at one time there are two windows: the path is empty for a moment, and a third start can bind there. The
socket of the second start then stays at its `.pnc-*` name, where no client finds it. `--check-bind` does not know the
name `.pnc-*` as a staging name of podnet.

## Premise

- Read, not run: `remove_probed` in `crates/podnet-core/src/net/claim.rs` and `served` in `src/router/life/check.rs`.

## Approach

1. Hold a lock of the directory (or of a file beside the path) from the probe to the bind, so that one start claims at
   one time.
2. Add the name `.pnc-*` to the staging names of `--check-bind`.

## Prove

```sh
cargo test -p podnet-core --lib net::claim
```

# T-947: one shared claim of a unix socket path: podnet-netns has a copy that reads no /proc/net/unix and removes by name

**Source:** the review of T-918 to T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`claim_unix_path` in `crates/podnet-netns/src/listen.rs` is a third copy of the rule, beside `net::claim` of
`podnet-core` and `pod_core::files::socket_answers`. It takes a socket that is bound and does not listen yet for a
stale file, and it removes the file by its name: of two starts, the second one can remove the socket of the first one.

## Premise

- Read, not run: `claim_unix_path` and `in_use` in `crates/podnet-netns/src/listen.rs`.

## Approach

1. Ask podcrates for one claim in `pod-core` with the rules of T-918 (COORD-198).
2. Take it in `podnet-core` and in `podnet-netns`, and delete the two copies.

## Prove

```sh
cargo test -p podnet-netns --lib listen::
```

# T-948: podnet route, kernel mode: each program of the network namespace can take the name of the lock of the rules

**Source:** the review of T-918 to T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The lock of a block of rules is an abstract unix socket with a known name. A program of the same network namespace, of
each user, can bind the name first. The rules of a killed router then stay, and the start says that another router
runs. The line is false.

## Premise

- Read, not run: `lock_name`, `lock` and `remove_left_rules` in `src/router/kernel/coexist.rs`.

## Approach

1. Use an abstract `SOCK_STREAM` socket that listens. The start connects to a held name and reads `SO_PEERCRED`.
2. Count the lock only when its user is root or the user of this router. Else delete the block and name the pid.

## Prove

```sh
cargo test --lib route_kernel_left_rules
```

## Correction

2027-01-01: not built. A peer credential does not name the writer of a rule. A design for the owner of the lock that also handles older routers is missing.

# T-949: podnet route, kernel mode: each check reads all the routes of the host one time for each WAN

**Source:** the review of T-918 to T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`failover::present` dumps the routes of the host for the table of each WAN, in each round of the probe and in each check
of the keeper. A host with a full BGP table and some WANs reads the same dump again and again.

## Premise

- Read, not run: `present` in `src/router/kernel/failover.rs` and `read_default` in `src/router/kernel/read.rs`.

## Approach

1. Make one dump for each round, and read the table of each WAN from it.
2. Or ask the kernel for one table (`RTA_TABLE` with `NETLINK_GET_STRICT_CHK`), with the full dump as the second path.

## Prove

```sh
cargo test --lib route_kernel_first_wan_fails
```

## Done

2027-01-01, `873acb43`. One route dump serves all WANs of one check. Test: `route_kernel_first_wan_fails_in_a_namespace`, which counted eight dumps without the repair. Not proved: the test fails at table 200 on a test host, also before the repair; the time with a large table was not measured.

# T-950: podnet route, kernel mode: a WAN that lost its address leaves the aggregate route after 10 s, not at once

**Source:** the review of T-918 to T-920, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The keeper hears the changes of the links, the routes and the rules. It does not hear a change of an address. When a WAN
loses its address with no `health` section, the router sees it at the next check, up to 10 s later.

## Premise

- Read, not run: the groups of the netlink socket in `src/router/kernel/keep.rs`.

## Approach

1. Subscribe to `RTMGRP_IPV4_IFADDR`.
2. Take `RTM_NEWADDR` and `RTM_DELADDR` on the ifindex of a WAN as a change of its link.

## Prove

```sh
cargo test --lib route_kernel_first_wan_fails
```

## Done

2027-01-01, `5b2bc4cb`. An address change of a WAN starts a route check at once. Test: `keeper_reads_wan_address_changes`, which saw no change without the repair. Not proved: the time to the new route on a host.

# T-951: podnet link dial --listen unix:PATH deletes the file at PATH, also a live socket or a file of the user

**Source:** the search of T-944, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The SOCKS5 door of a link removes the file at its unix path before the bind, with no look at the file. A regular file
or the socket of another process goes away with no line. The socket then has the mode of the umask: with 0002, each
user of the group can use the door.

## Premise

- Read, not run: `run` in `src/cli/cmd/link/door.rs`.

## Approach

1. Use `claim_socket_path` of `podnet-core`: a live socket exits 69, and a file of another kind 64.
2. Bind with `podnet_netns::listen::bind_private` (mode 0600).

## Prove

```sh
cargo test --test link_door
```

## Done

2026-12-23, this commit.

- `src/cli/cmd/link/door.rs` uses `claim_socket_path` and `bind_private`. Only a stale socket goes away, and the socket
  has the mode 0600.
- Test: `a_unix_door_removes_only_a_stale_socket` in `tests/link_door.rs`: a file, a live socket, a stale socket and a
  free path.

# T-952: The error line of a name that does not resolve has 304 bytes on a host with no route

**Source:** the test `error_words` in a network namespace with loopback only, 2026-12-23.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`podnet connect wss://nowhere.invalid/__podnet/ws` on a host with no route gives a first line of 304 bytes. The limit is
less than 300 (T-522). The line has the target two times and the text of the system resolver and of DNS over HTTPS.

## Premise

- Run in `unshare -rn` with `lo` up: `each_error_line_names_its_cause_once_and_says_what_to_do` fails on the row
  "connect, a name that does not resolve" only. With a network, the row passes.

## Approach

1. Give the line of `pod-dns` the bytes that are left after the words of podnet before it.
2. Run the test also in the CI job with no network.

## Prove

```sh
unshare -rn sh -c 'ip link set lo up; cargo test --offline --test error_words'
```

# T-953: warp register: the answer for a team device has a string in `account.managed`, and the registration fails after the service made the device (GitHub #1075)

**Source:** GitHub #1075, 2026-12-24.
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

`podnet warp register --team-token` against a real organization ends with 69, `the WARP API answer does not decode`. The
service has made the device, and podnet keeps no identity file, so each try leaves a device behind. The service sends a
string (`not_api_managed`) in `account.managed`; `Account.managed` of `pod-warp` is a bool.

## Premise

- Read: `device.rs` of `pod-warp` in podcrates `v0.96.0`.
- Reported: with that field changed to a bool on the way, the registration and `warp tun` work.

## Approach

1. podcrates reads the answer with tolerance and saves the identity first. podnet takes that tag (T-137).
2. Add a test in `tests/warp_register.rs` with the shape of a real team answer.
3. Correct `docs/warp.md`. The last section of the issue is T-958.

## Prove

```sh
cargo test --test warp_register
```

## Done

2026-12-25, this commit.

- podnet takes podcrates `v0.97.0` (T-137): `Account.managed` is a text, and a field of an unknown form costs that field
  and not the device.
- Tests: `tests/warp_team.rs` uses the names and the types of a real answer (`serve_team` of `pod-testkit`), and
  `a_field_of_an_unknown_form_never_costs_the_device` changes four fields. With the `pod-warp` of `v0.96.0`, three of
  the four tests fail with the line of the issue.
- Not tested: a registration with the token of a real organization.

# T-954: podnet route: a network of the file can be optional, with a stated fallback

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (N2).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

`podnet route` exits 69 when one network does not come up. A guest then has no network at all, also when its other
networks work. The caller must start the router again with another file.

## Premise

- Read: `Router::up_with` (`src/router.rs`) stops at the first network that fails, before a door or a wire serves.
- Each network sits behind a `Swap`, so a network can come later.

## Approach

1. `optional:` in the file: `NETWORK: FALLBACK`, with a network, a group or `reject` as the fallback.
2. The router is ready without the optional networks, tries them again in the background, and gives them the new flows.
3. After a loss, the new flows take the fallback until the network was up for 30 s without a break. The flows on it end.
4. The status and the ready file show the state, the reason and the fallback.

## Prove

```sh
cargo test --lib router::optional
```

## Done

2026-12-25, this commit.

- `src/router/optional.rs` and `src/router/optional/`: the key `optional`, the task that tries a network again, the check
  of its loss, and the way back after 30 s. `crates/podnet-core/src/network/cut.rs` ends the flows of a lost network.
- A miss counts only when no byte came and the same connect works over the fallback, so an outage of the host is not a
  loss of the network.
- Tests: `src/router/optional/tests.rs` on a paused clock and `wire_tests.rs` with a guest wire; each behaviour was taken
  out once, and a test failed (59 steps).
- Measured in a User-Mode Linux guest by the user of the router: ready after 0.07 s with WARP and 0.06 s while WARP
  hangs (`v0.4.0-beta.29`: 1.33 s and 16.6 s, medians, n=5 and more). In 8 outages of 1 to 3 minutes, 1903 of 1903
  connections by name went on.
- With real WARP: a closed link is `down` after 1.2 s, and no new flow waits longer than 0.5 s. A silent link is `down`
  after 15 s; only the first flow waits, 4.5 s.
- When the host has no network for more than 20 s, the session of WARP closes and its flows end.

# T-955: podnet route: one key of a guest sends stock Tailscale through a network

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (N3; Azathothas/ToolKit#153).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

Behind a proxy that ends TLS, tailscaled works only when its names and its addresses go through WARP. The user writes four
rules by hand: two names, the pool of the fake addresses, and each other address.

## Premise

- Measured in Azathothas/ToolKit#153 with `v0.4.0-beta.29`: the four rules with `dns: fake` work. The names alone do not,
  because tailscaled calls the DERP servers and the peers by address.

## Approach

1. `tailscale: NETWORK` of a guest adds the four rules after the rules files and before `via`.
2. Refuse the key without `dns: fake`.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-25, this commit.

- `src/router/rules_layers.rs`: the key `tailscale: NETWORK` of a guest gives the four rules after the rules files and
  before `via`. The file is refused without `dns: fake`.
- Tests: `src/router/rules_layers_tests.rs` checks each rule for TCP and UDP; `tests/router_config.rs` checks the refusals.
- Measured in a guest by the user of the router: names go to `out`, real addresses go through WARP, and `tailscale
  netcheck` has UDP. A sign-in of tailscaled with this key was not tested.

# T-956: podnet route: a rules file of the user beside the built-in rules, which never costs the network

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (N7).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A guest and a door have one rules file. A program that writes this file leaves no place for the rules of its user. A bad or
missing file ends the start of the router.

## Premise

- Read: `RulesFile::open_with` (`crates/podnet-vnet/src/routes.rs`) gives an error of the start. A bad file later keeps
  the rules before it.

## Approach

1. `user_rules: PATH`: its rules go before `rules`, the rules of `tailscale` and `via`.
2. A bad file is named with its line in the log and in the status. The last good content stays, also over a restart.
3. A change that keeps the time of the file is seen.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-25, this commit.

- `src/router/user_rules.rs`: the key `user_rules` of a guest and of a door. The last good content is in
  `state_dir/rules.d`. A look each 3 s finds a change, also with no flow, and does not run in the pump of the guest.
- A file of 0 bytes is a fault; a file with only a comment removes the rules. A copy that names a network that is gone
  keeps its other lines. A write that failed is tried again.
- The line of a fault goes to stderr as each line of `route`; `RUST_LOG` does not hide it.
- Tests: `src/router/user_rules_tests.rs`, `tests/router_config.rs`. In a guest: a broken line, an empty file and a
  missing file kept the last good rules, also after a restart.

# T-957: podnet route: the fake addresses of a guest are lost at a restart, and an address can then name another host

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (found for N3).
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

The table of the fake-IP DNS of a guest is in memory only. After a restart of the router, a program of the guest that
still holds an address of 198.18.0.0/15 is refused, or, after new queries, its flow goes to another name.

## Premise

- Read: `FakeDns` (`crates/podnet-netns/src/fakedns.rs`) counts from the first address at each start. The policy of the
  guest makes a new table.

## Approach

1. Keep the table of each guest below `state_dir`. A damaged table costs a warning, not the start.
2. An address never changes its name, also after a SIGKILL.

## Prove

```sh
cargo test --lib router::guest::policy
```

## Done

2026-12-25, this commit.

- `src/router/guest/names.rs`: the table of each guest is in `state_dir/names.d`. Blocks of 64 addresses are taken from
  the pool before they are given, so a SIGKILL gives no address a second name. A full pool gives SERVFAIL and one warning.
- Two cases can still give an address a second name: a lost line of the last 16384 addresses with two names of one hash,
  and a mark and a table that are both damaged. `docs/router.md` says so.
- Tests: `a_name_keeps_its_address_over_a_restart`, `a_damaged_table_moves_no_address` and
  `a_disk_that_stands_still_holds_no_query` in `src/router/guest/names_tests.rs`. In a guest: 40 of 40 names worked after a SIGKILL with no new query.

# T-958: warp tun: a new session is reachable at once, and new inbound flows are closed (GitHub #1075, last section)

**Source:** GitHub #1075, last section; the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (N5).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A device of a team is not reachable until it sends a packet: about 31 s after the start of a session. Each member of the
organization reaches each port of the host over IPv4 and IPv6, also a port that Docker publishes. A new session ends the
open TCP connections.

## Premise

- Read: the TUN loop of `pod-warp` in podcrates `v0.96.0` sends its first probe after one interval of 30 s.
- Reported in the issue: the times and the three effects.

## Approach

1. The first probe goes out at once (podcrates).
2. A filter in the loop of the TUN: closed for new inbound flows; `--allow-in` opens a port. The start line lists the
   open ports.
3. Find why a new session ends the open connections. Correct it, or write the limit into `docs/warp.md`.

## Prove

```sh
cargo test --test warp_tun
```

## Done

2026-12-25, this commit.

- The first probe goes out at the start of a session (`pod-warp` of podcrates `v0.97.0`): 5 to 160 ms after it with a
  stand-in.
- `src/warp/tun/firewall.rs` and `firewall/`: closed for new inbound flows; `--allow-in` opens a port of the addresses of
  the tunnel only. A packet costs 125 to 180 ns.
- `src/warp/tun/renew.rs`, `keep.rs` and `outside.rs`: a planned renewal waits for a moment with no open TCP connection.
  With default routes, each door of the record and each relay host stay outside the tunnel.
- Cloudflare resets the open TCP connections at a new session, also when the old one is still open (tested with one
  device). `docs/warp.md` says so.
- Tests: `src/warp/tun/firewall/tests.rs`, `tests/warp_tun.rs` (a network namespace, `#[ignore]`: it needs root). 29 parts were
  taken out once, and a test failed for each.
- Not tested: two devices of one organization, and `--default-route` on a live host.

# T-959: Two machines of one owner reach each other by name with only HTTPS out

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (N4; Azathothas/ToolKit#180).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** open

## Problem

Two hosts that can only dial out through an HTTPS proxy have no way to each other that needs no exchange by hand. The
pairs of `podnet relay` end after 72 h, and the carriers of `podnet link` need one side that listens.

## Premise

- Read: `docs/relay.md`, `docs/link.md`. The speed of each way is not measured yet.

## Approach

1. Compare the ways with measured speeds, and propose one building block to podcrates and podssh.
2. Build it: a group with names, end-to-end encryption, a member that can be put out, only listed ports open, and 1 GB
   at 10 MB/s or more.

## Prove

```sh
sh scripts/bench-group.sh
```

# T-960: podnet route: a new version takes over while the guests run

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (N6).
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** L
**Status:** open

## Problem

A new version of podnet needs a new process. The guest loses its wire, and a User-Mode Linux guest does not connect
again: it must restart.

## Premise

- Read: the listener of a `unix-eth:` wire takes a new connection of a guest (`src/router/guest/wire.rs`).
- The caller checks the pid, the start time and the digest of the process that owns the published port.

## Approach

1. The same process runs the new program (`execve`) and keeps the listeners and the descriptor of each guest.
2. The new program checks the file first. When it refuses the file, the old one goes on.
3. The guest is online within 5 s. Try to keep the open TCP flows.
4. The local branch `local-t960` has `route --takeover` with 15 tests of its own. A second reading repaired it. Before the join: read it as
   a whole, put it on `main`, and run the whole suite.

## Prove

```sh
cargo test --test route_takeover
```

# T-961: Measure podnet route against passt on one guest, and be ahead on each line

**Source:** the owner's order for ToolKit's `dot_bridge`, 2026-12-25 (the bar).
**Category:** measurement
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** open

## Problem

The time of one echo through `podnet route` is 1.7 ms (p50, measured by its user, with SSH in the path). One stream has
18 MB/s in and 34 MB/s out. There is no comparison with `passt` on one machine.

## Premise

- Reported by the user of the router with `v0.4.0-beta.29`. T-871 holds the open measures of the guest wire.

## Approach

1. A script that runs both programs in alternation: echo, connect, streams, CPU, memory, start.
2. Name the causes with file and line, and correct them.

## Prove

```sh
sh scripts/bench-route.sh
```

# T-962: relay: a new pair speaks the resumable layer by default, and a pair can travel as a file

**Source:** the comparison of the ways of T-959, 2026-12-25.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`relay node` and `relay connect` need `--resume` on both sides. A plain session ends at 64 MiB at the default relay. A node
with the layer breaks an operator without it. An operator with it waits 30 s at a node without it, when the target waits
for the client.

## Premise

- Measured: a plain session of a pair ends with 1009 after 67,076,096 bytes, in both directions.
- Read: the operator gets a name and a token only (`src/cli/cmd/relay.rs`), so it does not know the mode of the node.

## Approach

1. The pair states the layer (podcrates, the tag after `v0.97.0`). The node and the operator follow it.
2. `relay pair --operator-file` and `relay connect --pair-file`. The token has a marked text form. `--plain` keeps the plain
   mode.
3. The moves follow the limit that the relay publishes for a pair.

## Prove

```sh
cargo test --test relay_sign --test relay_renew --test relay_places
```

## Done

2026-12-29, the commits that name T-962.

- `relay pair` states the layer in the pair file, in the operator file and as the mark `layer1+` of the connect token
  (`src/relay_reverse/operator_part.rs`, `src/relay_reverse/mode.rs`). The node and the operator follow it; `--resume` and
  `--plain` win over it. `relay pair --operator-file` and `relay connect --pair-file` carry the pair as a file.
- A node renews its pair (`src/relay_reverse/life.rs`, `src/relay_reverse/node.rs`). The moves and the window follow what the relay
  publishes (`src/relay_reverse/limits.rs`).
- Each end of an operator ends its session at the node (`src/relay_reverse/hangup.rs`, `src/relay_reverse/legs.rs`), and a node has
  64 places.
- `tests/relay_sign.rs` 7 passed, `tests/relay_renew.rs` 4 passed, `tests/relay_places.rs` 9 passed.
- Control: `each_end_of_an_operator_frees_its_place` with the operator of `v0.4.0-beta.30`: after SIGHUP, SIGTERM and SIGINT, 8, 16
  and 24 places stay taken. With this code: 0.

# T-963: relay connect --resume --seal: ssh hangs when the target closes at once

**Source:** the comparison of the ways of T-959, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

With `--resume --seal`, `ssh` through `relay connect` did not end for more than 220 s when the target closed the
connection at once. Seen one time.

## Premise

- Measured one time between two hosts with `v0.4.0-beta.29`. Not reproduced yet.

## Approach

1. Reproduce it with a target that accepts and closes, and with one that refuses. Try the end of the input before, at and
   after the end of the target.
2. The end of the target must reach the operator, and the command must end.

## Prove

```sh
cargo test --test relay_reverse ends
```

## Done

2026-12-25, this commit.

- `src/relay_reverse/stdout.rs`: the output of `relay connect` closes when the target ends, also when standard output and
  standard input are one socket, as `ssh` gives them. `derp connect` and `podnet e2e` use the same code.
- Tests: `each_end_of_the_target_ends_the_command` in `tests/relay_reverse/ends.rs` runs four ends of the target and
  each end of the input, with `--resume`, with and without `--seal`. `a_socket_that_is_the_input_too_ends_its_output_only` in `src/relay_reverse/stdout.rs`.

# T-964: relay connect: a node that is offline for a moment ends the command at once

**Source:** the comparison of the ways of T-959, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

When the socket of the node is lost, the relay answers `503 node offline` until the node is back. `relay connect` ends
with 69 and does not try again. One of five SSH logins in a row failed so.

## Premise

- Measured with `v0.4.0-beta.29` at the default relay. The relay closes the node when a frame of a closed session comes.

## Approach

1. Try again for some seconds after `503 node offline`, before the first byte of the session only. Say so in one line.
2. Keep one limit for all tries, and an option to turn it off.

## Prove

```sh
cargo test --test relay_connect
```

## Done

2026-12-29, the commits that name T-964.

- `relay connect` tries again before the first byte of a session, for 5 s or the time of `--wait`, and says so in one line
  (`src/relay_reverse/reach.rs`). `--wait 0` turns it off. A node that is offline exits 75, and a relay that is away 69.
- `tests/relay_connect.rs` 4 passed, and `an_offline_node_is_awaited_and_a_silent_relay_is_named` on a paused clock.
- Control: `a_node_that_comes_back_soon_gets_the_session` fails with the operator of `v0.4.0-beta.30`: the command ends with no
  byte.

# T-965: forward --network relay: a name goes to the relay as an address that only this host knows

**Source:** the comparison of the ways of T-959, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`podnet forward --network relay` resolves the name of the target on the host and sends the address to the relay. In a
guest with the fake-IP DNS the address is one of 198.18.0.0/15, and the relay refuses it. `--resolve` avoids it.

## Premise

- Measured in a guest of `podnet route` with `dns: fake`, `v0.4.0-beta.29`.

## Approach

1. Give the relay the name when its road takes a name. Resolve on the host only when the user asks for it.
2. Check each other network that takes names (`proxy`, `hop`, `peer`) in one table.

## Prove

```sh
cargo test --lib dialers
```

## Done

2026-12-25, this commit.

- `src/dialers/relay.rs`, `src/ws_relay.rs`: the relay gets the name of the target. An address goes to it only when the
  user gives one (`--resolve`) or when a relay does not know the name. `src/forwards/udp.rs` does the same for UDP.
- `docs/forward.md` lists the networks that take names.
- Tests: `dialer_relay_sends_a_name_and_an_address_only_when_it_must` and
  `dialer_relay_keeps_the_deadline_and_blames_a_relay_that_is_gone` in `src/dialers/tests.rs`;
  `forward_udp_takes_the_answer_of_a_network_that_resolves_names` in `src/forwards/udp_tests.rs`.

# T-966: relay --seal: the node uses 1.1 cores at 5.2 MB/s

**Source:** the comparison of the ways of T-959, 2026-12-25.
**Category:** measurement
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** open

## Problem

The node of a sealed pair used 1.1 cores at 5.2 MB/s, and 0.55 cores with `--resume` only. 10 MB/s would need two
cores.

## Premise

- Measured one time on a guest with 4 CPUs, 200 MB.

- Measured 2026-12-25, one source with two allocators, 140 ms round trip, 40 MB, five runs in alternation. CPU of the
  sealed node in ms for each MB, musl then mimalloc: a guest 120 and 24 (the node sends), 77 and 18 (it receives); a
  plain host 32 and 14, 28 and 16. The cause is the allocator: 154 `mmap` and 1900 page faults for each MB. The cipher
  takes 1.4 ms, TLS 0.5 ms and the copies 3.2 ms. The memory of the process was not measured.
- The release binary of `v0.4.0-beta.29` (musl's own allocator) against mimalloc on a guest, in the same way: 102 and 21
  with `--seal` (the node sends), 75 and 23 (it receives); 68 and 16, 74 and 23 with `--resume`.

## Approach

1. The allocator of the release builds is `pod-alloc` of podcrates since `v0.4.0-beta.32`: mimalloc in its secure mode (podcrates,
   C2435). Measure the CPU of the node, the memory and the start time with it.
2. Then measure again. Fewer large buffers for each message are the work of podcrates.

## Prove

```sh
sh scripts/bench-group.sh
```

# T-967: relay node --seal: the refusal of a session past the limit has the exit code of a refused key

**Source:** a test of the relay between two hosts, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

With 16 sealed sessions at one time, the node refuses one, and `relay connect` exits 77. 77 is the code of a refused
key, so a script does not try again. The line is `this node keeps as many sessions as its budget allows`.

## Premise

- Measured: one of 16 sessions in 6 of 6 runs with `v0.4.0-beta.29`.

## Approach

1. Exit 75 (try again) for this refusal, and name the limit in `docs/relay.md`.

## Prove

```sh
cargo test --test relay_places
cargo test --lib relay_reverse::seal
```

## Done

2026-12-29, the commits that name T-967.

- The refusal of a node with no place exits 75 with the words of the node, with and without `--seal` (`e2e_fault` in
  `src/relay_reverse/seal.rs`, `no_place` in `src/relay_reverse.rs`). `docs/relay.md` names the limit.
- Tests: `a_full_node_is_a_later_try_and_a_refused_key_is_not`, `a_node_with_no_place_is_a_later_try`,
  `a_node_has_64_places_and_lost_operators_keep_them`.
- Control: the last one with the operator of `v0.4.0-beta.30` ends with exit 0 in place of 75, with no line.

# T-968: warp tun --default-route: a front door that no record named at the start goes into the tunnel

**Source:** the review of T-958, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

When the record is read again after a key mismatch, or when the name in `--masque-endpoint` gets a new address, the new
door has no route outside the TUN. The default routes capture it when they come back.

## Premise

- Read: `Routes::setup` takes the addresses at the start only.

## Approach

1. podcrates adds `Routes::exempt` (asked on 2026-12-25). podnet calls it between the connect and `up()`.

## Prove

```sh
cargo test --test warp_tun -- --ignored
```

# T-969: podnet route: the memory grows with each connection, because the stack keeps events that nobody reads

**Source:** a measurement for T-961, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

Each connection through a guest wire leaves about 175 bytes for the life of the router. A stack of `pod-netstack` sends
two events for a connection and one for each UDP datagram to a channel with no limit, and nobody reads it.

## Premise

- Measured: 40,000 short connections and 75 s of rest, three times: 10.4, 17.1 and 23.8 MiB of private memory after each
  rest (start: 3.3 MiB). A UDP datagram into the guest leaves 86 bytes, one from the guest through WARP 79 (with a
  stand-in of WARP): 100,000 datagrams for each step, two steps and more.
- Read: `NetStack::new` keeps the receiver until `take_events`, which no code of podnet calls.

## Approach

1. podnet drops the receiver of each stack that it makes (guests, `wg:`, `net proxy`).
2. The stack of a WARP network is inside `pod-warp`: the repair comes with the next tag of podcrates (T-137).

## Prove

```sh
cargo test --lib the_stack_of_a_guest_keeps_no_event
```

## Done

2026-12-29, with the take of podcrates `v0.98.1`.

- The stacks of podnet: `the_stack_of_a_guest_keeps_no_event` (control: it fails when the pump keeps the receiver). The
  stack of a WARP network: podcrates keeps no event that nobody reads (PodUtils/podcrates@T-4551).
- Measured with a real WARP session, 240,000 datagrams of a guest in four steps, the private memory after each step:
  `v0.4.0-beta.30` 7,348, 11,160, 14,936 and 18,820 KiB (65 bytes for each datagram that the guest sent). With `v0.98.1`: 12,932, 12,936, 12,968
  and 12,972 KiB (0.2 bytes).

# T-970: podnet route: the control socket stops a reconnect or a rotate that takes longer than 5 s

**Source:** the author of T-954, by reading, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The control socket gives each request 5 s and then drops it. A `--reconnect` or a `--rotate` of WARP that needs longer is
stopped in the middle: the caller gets no answer, and the new link is lost.

## Premise

- Read: `src/router/control.rs`. Not reproduced.

## Approach

1. Run the verb in a task of its own that lives past the request. Answer at once that it runs, or wait with a limit that
   the caller gives.
2. Test it with a network that comes up after 8 s.

## Prove

```sh
cargo test --test router_control
```

## Done

2026-12-26, this commit.

- `src/router/control.rs`: the request and the answer have 5 s each, and a verb has 120 s (`VERB_LIMIT`). It goes on when its
  caller leaves. It ends 2.5 s after the router began to stop (503). `--reconnect` and the other writes wait for the answer.
- Tests: `a_slow_reconnect_gives_its_link` and `a_stop_ends_a_slow_verb`. Control: with the limit of before, the network of
  the first one never changes.

# T-971: podnet route: a router stops to take new flows after some hours, because dead flows keep their places

**Source:** an audit of memory that only grows, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

Three kinds of flows never end: a TCP flow of a guest that vanished, or that the guest closed while the far side stays
silent; a connection to a published port whose guest does not answer; a client of a door that left while the far side
stays silent. Each one keeps its place. At 2048 flows of a guest, or 1024 clients of a door, each new one is refused.

## Premise

- Measured with loops of 700 flows, three passes: `tcp_open` 700, 1400, 2048, with no fall after 75 s. `v0.4.0-beta.29`
  has the same code.
- Read: `src/router/guest/tcp.rs`, `src/router/guest/publish.rs`, `crates/podnet-netns/src/door.rs`.

## Approach

1. Ask the other end with a keepalive, in place of a hard limit for a silent flow. A guest can stand still for 10 minutes.
2. End the wait for a guest that does not answer a published connection, and when the client leaves.
3. When the places are full, the flow that is silent for the longest time goes first. One log line and a counter say so.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-26, this commit.

- `crates/podnet-netns/src/flows.rs`: each door and each guest marks the last byte of a flow and the end of a side. When each
  place is taken, the flow that is silent for the longest time ends for a new one (60 s for a half-closed one, 15 min for
  another). A source does not push out the flows of a source that holds fewer.
- `src/router/guest/alive.rs`: the stack of a guest sends a TCP keepalive after 45 s. A guest that sends no packet for 15 min
  is gone. A new peer of the wire gets no question of its own, so the flows of containers behind a NAT in the guest stay.
  A guest that closed for good loses its place after the far side has each byte (`src/router/guest/tcp.rs`).
- `src/router/guest/publish_tcp.rs`: a published connection waits 120 s for the guest, and ends when its client left. A
  client that is gone ends an open flow after the guest acknowledged each byte. A guest that goes on to send to it gets a
  reset after 1 MiB. A guest that closed, and then answers a late segment of the router with a reset, forgot the flow: the
  flow ends after the client has each byte (`Entry::forget`). A first form of this change ended it at once, and a slow client
  lost up to 382 KB; no release has that form.
- `crates/podnet-netns/src/door/tail.rs`: the far side of a client that is gone stays open for its last bytes, 15 min at most.
- `--status` and the metrics have `tcp_ended_for_new`, `publish_waiting`, `publish_open` and `publish_refused` for a guest,
  and `ended_for_new` and `turned_away` for a door.
- Tests: `src/router/guest/alive_tests.rs`, `src/router/guest/publish_tcp_tests.rs`,
  `crates/podnet-netns/src/door/flow_tests.rs`; `a_slow_guest_gets_each_byte_of_a_client_that_is_gone`,
  `a_slow_far_side_gets_each_byte_of_a_guest_that_closed`, `a_slow_client_gets_each_byte_of_a_guest_that_closed`,
  `a_download_that_the_client_left_ends_at_once`, `a_reset_after_the_end_of_the_guest_loses_no_byte`,
  `a_forgotten_flow_ends_after_its_last_byte`,
  `the_silent_flow_goes_for_a_new_one`, `a_new_wire_keeps_the_flows_of_the_same_guest_only`.
- Control: before the change, `tcp_open` stayed at 700, 1400 and 2048 after each pass of 700 dead flows.
- The speed of a door is the same (a release build against the one before, 1 GiB, 5 rounds in turn).

# T-972: net: the TURN network opens its TCP relays one after the other, from a queue with no limit

**Source:** an audit of memory that only grows, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

One worker opens the relays, and a job whose caller gave up still runs. With a server that accepts and stays silent, 4000
abandoned dials stayed in the queue (about 1.4 KiB each), and a new dial failed after 30 s.

## Premise

- Measured with a stand-in server. Read: `src/networks/turn.rs`.

## Approach

1. Skip a job whose caller left. Give the queue a limit, and open some relays side by side.

## Prove

```sh
cargo test --test turn_network
```

## Done

2026-12-26, this commit.

- `src/networks/turn.rs`: 32 TCP relays open side by side. One more waits in its own dial, not in a queue. An open ends when
  its caller leaves, and its place is free then.
- Test: `turn_a_silent_relay_holds_no_later_dial`, with a server that accepts and stays silent: 128 dials with a limit of
  500 ms, then one dial that works at once.

# T-973: podnet route: a guest that asked for 131072 different names gets SERVFAIL for each new name

**Source:** a measurement of memory, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

With `dns: fake`, a name keeps its fake address for ever. A guest that runs for weeks and asks for many random names
uses the whole pool. Then each new name gets SERVFAIL. With `state_dir`, a restart of the router does not help: the mark
on the disk says that the addresses are given. Today the user must stop the guest and give it another `name`.

## Premise

- Measured: 100000 different names cost 14.8 MiB, about 155 bytes each. No address came back. The end of the pool was
  read, not run.
- Read: `src/router/guest/names.rs` (`Table::allot`), `crates/podnet-netns/src/fakedns.rs` (`address_for`).
  `docs/router.md` ("The fake addresses over a restart") gives the limit. A reused address can send a flow of an
  older name to the newer name (T-145): that is the reason for the rule of today.

## Approach

1. Near the end of the pool, give the address again that was idle for the longest time: no query and no flow for some
   days, and no open flow. Choose the time with a reason; the answers of the DNS have a short TTL.
2. The files keep the rule over a restart: the old line goes before the new name gets the address.
3. `--status` and the metrics say how much of the pool is used. A warning comes before the end, not at the end.

## Prove

```sh
cargo test --lib router::guest::names
```

## Done

2026-12-26, this commit.

- `crates/podnet-netns/src/fakedns/reuse.rs`: when no new address is left, the address that was idle for the longest time
  goes to the new name. It had no query, no new flow and no open flow for 24 hours. The time is one day because the answers of
  the DNS have a TTL of seconds, and a guest that sleeps for a night must keep its addresses. A start counts as a use.
- `src/router/guest/names.rs`: with `state_dir`, the file loses the old names first, and only then an address goes to a new
  name. The last 16384 addresses, which a hash gives, are not used again.
- `src/router/guest/pump.rs` marks the addresses of the open flows each hour. `fake_names` is in `--status` and the metrics,
  and a warning comes at 80 % of the pool.
- Tests: `a_long_lived_table_gives_an_idle_address_again`, `an_idle_address_goes_to_a_new_name` (with a disk that refuses, and
  with a kill at some moments).
- A program of the guest that holds an address for more than 24 hours with no use can reach the newer name. `docs/router.md`
  says it.
- Reported by a user on 2026-12-31, not measured here: two guests with a small Docker build, `apt-get update` and one `npm` or `pip`
  download each 10 minutes asked for 26 different names in 24 hours, 21 of them in the first half hour, with about 1100 queries an
  hour. It is a lower bound: a guest that browses or installs much asks for more. The pool has 122880 names.

# T-974: warp tun: in a network namespace it changes the DNS of the host

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`warp up --tun` and `warp tun --default-route` in a network namespace change the resolver of the host: through the
D-Bus of systemd-resolved, or, with no `resolvectl`, through `/etc/resolv.conf`. The namespace gets no DNS, and no
line says so. After a kill the host keeps the wrong resolver.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`, in 3 of 3 runs. A clean stop put the host back.

## Approach

1. Change a resolver only when podnet can prove that it serves this network namespace. Else change nothing, and say
   what to do. Give each changed file its own record, so that a later start can put it back.

## Prove

```sh
cargo test --lib warp::route
```

## Done

2026-12-26, this commit.

- `src/warp/route/place.rs` finds the resolver of the own network namespace: systemd-resolved when it listens there, else
  the file, when PID 1 has the same network namespace or another file. A file of the host stays, also one that is bound
  into another root. The start line and the ready document say what changed (`dns`).
- Tests: `src/warp/route/place/tests.rs`, and `the_resolver_of_another_namespace_stays` (`tests/warp_tun/names.rs`) on
  real mounts. Control: with each repair undone, one library test fails.
- Run on a guest: `cargo test --lib warp::route`, and `tests/warp_tun.rs` and `tests/warp_routes.rs` in
  `unshare --net --mount`. With Docker (a default container, PID 1 of another user, `--pid=host --privileged`), a kill
  and then `warp down` gave the file back.
- Not run: `--default-route` against a systemd-resolved that is no stand-in; Kubernetes and gVisor.

# T-975: podnet route: an optional proxy that is dead from the start counts as up

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`optional: proxy: home` with a proxy that refuses each connection from the start, and no `health:`: `--status` says
`up`, and each flow fails. The fallback is not used. A proxy that answers 503 from the start is the same case. With
`health: target:`, a proxy that answers 403 for the target counts as lost.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`: 7 of 7 flows failed in 78 s, with an HTTP and with a SOCKS5
  proxy. WARP as the optional network worked in each case.

## Approach

1. A proxy network is up when the proxy answered. An answer 4xx to the CONNECT (not 407, 408 or 429) says that the
   proxy lives.

## Prove

```sh
cargo test --lib router::optional
```

## Done

2026-12-26, this commit.

- `src/router/optional/task.rs`: a proxy network is up after its first answer to a connect (`answers`). A refusal of the
  target says that the proxy lives; no connection, silence, a close with no answer, 3xx, 405, 407, 501 and 503 say that it is
  down, also when no check passed before. A dial that the proxy fails at once asks for a check, each 10 s at most.
- `crates/podnet-core/src/network/cut.rs`: the bytes that a check reads do not say that the network carries data.
- `route --check --to` applies the policy of the guest (`src/router/guest/policy.rs`, `Policy::verdict`), and its look at the
  datagrams takes no turn of a group.
- Tests: `a_proxy_that_never_answered_is_not_up`, `a_proxy_that_refuses_the_target_of_the_check_lives`,
  `the_first_connect_resolves_through_the_network`, `a_dead_proxy_with_an_egress_check_is_not_up`,
  `a_stop_of_the_process_gives_a_proxy_in_doubt_no_flow`, `the_bytes_of_a_check_do_not_count`,
  `the_dry_run_of_a_guest_has_its_policy` and `the_note_about_udp_takes_no_turn_of_a_group`.
- Control: with each repair undone, one of these tests or a test beside it fails.
- `HOST:PORT` with no scheme, `unix:/PATH` and a chain have no first check: `docs/router.md` says it. T-1004 has the rest.

# T-976: podnet route: a door on a busy address gives reason=refused, not in-use

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The start error of a door on an address of another process has `reason=refused`. A script that waits for `in-use` does
not see it. A published port gives the right word.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`, 2 of 2. `docs/exit-codes.md` lists `in-use` for the stage `door`.

## Approach

1. Give `in-use` for `EADDRINUSE` at each stage that binds.

## Prove

```sh
cargo test --lib router
```

## Done

2026-12-26, this commit.

- The error of a refused bind keeps its kind (`crates/podnet-core/src/net.rs`, `bind_fault_of`), and the start reads it
  below the class of the exit code. A door on TCP or a unix socket and its DNS door over UDP and TCP give `in-use`.
- Test: `a_door_at_a_busy_address_is_in_use`. Control: with the old look at the chain, the reason is `refused`.

# T-977: podnet route: a guest that connects again gets no DNS answer for 5 s from the same source port

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The router drops an old reply for 5 s after a change of the peer. It also drops the answer to a new query of the new
peer from the same port. A guest that connects again each few seconds gets no answer from that port.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`, 2 of 2. `docs/router.md` says that the new peer is served at
  once.

## Approach

1. Keep the drop for replies of the old peer only: the first datagram of the new peer on a pair ends it.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-29, this commit.

- Each peer of a wire has a number. The first DNS query of the new peer on a pair of the old one takes the pair back
  (`src/router/guest/udp/gate.rs`). A task of the old peer that still runs takes nothing back.
- Tests: `a_new_peer_gets_a_dns_answer_on_the_port_of_the_old_one` on a wire, and
  `only_the_new_peer_takes_a_pair_of_the_old_one_back`. Control: without the repair, both fail.

# T-978: podnet route: a value of a wrong type gives an error with no key and no line

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`optional:` with a list, `interval: ten`, or a door with no `via` give `invalid type: ...` with no name of the key and
no line.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`. `docs/router.md` says that the error names the key or the line.

## Approach

1. Name the path of the key (`doors[2].via`) in each error of the file.

## Prove

```sh
cargo test --lib router::file
```

## Done

2026-12-26, this commit.

- Each error of a type, a missing key and an unknown key starts with the path: `doors[2].via: the key is missing`. The
  door of `--add-door` and the guest of `--add-guest` have it too.
- Test: `an_error_of_a_type_names_the_path_of_the_key`. Control: with the plain reader, it fails: no path.

# T-979: podnet route: a WARP member of a group on the relay path stays down with the default probe

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The default probe has 800 ms. WARP over a relay needs about 500 ms and more for the first one. The member stays
`down`, and no line gives the cause. The flows never take WARP.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`: 3 of 3 starts, 5 looks in 30 s each. A door of the same network
  worked. With a timeout of 5 s the member was up.

## Approach

1. Choose the default limit by the kind of the network, with a measurement. Say the cause of a member that is down in
   `--status`.

## Prove

```sh
cargo test --lib router
```

## Done

2026-12-26, this commit.

- With no `health` section, a WARP member and a chain have 5 s for a probe (a connect and an exit trace), and after a probe
  that passed four times the shortest time of late, 800 ms to 5 s. Each other member keeps 800 ms.
- `--status` has the cause of the last probe that did not pass (`reason`).
- Measured with a direct WARP session and a debug build: the exit trace alone took 530 ms to 640 ms of the 800 ms, and the
  first probe had no answer in time.
- Test: `the_auto_probe_gives_a_warp_member_more_time`. Control: with 800 ms for each member, it fails: no answer in time.
- Not tested over a real relay.

# T-980: warp nc: a second run at once after the first one gets no answer on one relay host

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** partial

## Problem

`warp probe` or `warp nc` with no pause after a run with the same device: the session opens, and no packet comes back.
`ProxyCommand='podnet warp nc %h %p'` for git fails in this way.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`: 7 of 7 with no pause on one host, 0 of 10 on another; 3 of 3
  worked after a pause of 10 s.
- Seen in `live` 52689439148 (2026-12-30), in both tries, on `6797cba5`: the session that came right after another one of
  the same device opened and carried no packet for 5 s, in the step of the uploads and in `warp run`. podnet exited 69.
- Read in `pod-warp` v0.99.0: `Warp::connect` opens one session, marks a silent door as bad and gives up.

## Approach

1. Find out who keeps the old session: the relay host, the edge or the device. Then try a second session before the
   command fails. The second session belongs in `pod-warp`, so it comes with a take of podcrates (T-137).
2. The change of `pod-warp` is written and waits for podcrates: up to three sessions after a silent check, and a clean end of the session.
3. After the take: wait for `WarpNet::shutdown` before a command exits. `src/warp/nc.rs` and `src/cli/cmd/warp/up.rs` call
   `process::exit` and skip it.
4. Done: `34724289` ends the session of `warp nc` before the exit, and podcrates `v0.102.0` (taken, `ea8c2550`) opens up to three sessions after a silent check. Both are in `v0.4.0-beta.34`.
5. Not proved: no run against real WARP shows that a second run gets an answer, and no test of podnet pins the end of the session.

## Prove

```sh
cargo test --test warp_stand_in
```

# T-981: podnet route: a TCP door on a host with no loopback is ready, but no client reaches it

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`--check-bind` says `free`, and the start is ready with no warning. `forward` and `warp proxy` refuse this with a
clear line.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`, in the lab `no-loopback`.

## Approach

1. Use the check of `forward` for each TCP door on a loopback address.

## Prove

```sh
cargo test --lib router
```

## Done

2026-12-26, this commit.

- The start and `--add-door` use the check of `forward` (exit 69, `reason=refused`), and `--check-bind` says `busy`.
- Test: `a_tcp_door_that_no_client_reaches_does_not_start` (a network namespace whose loopback is down; a unix door starts
  there). Control: with no check, the start exits 0.

# T-982: warp status: control-stream=no for each --h3-shape

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`warp status` and `doctor` print `control-stream=no settings=no` for each shape, and `no-control` for
`bbr-no-control`. `docs/warp.md` says that the default sends a control stream.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`.

## Approach

1. Print the selection, not an observation. Print the name that the user gave.

## Prove

```sh
cargo test --lib warp
```

## Done

2026-12-26, this commit.

- `warp status`, `doctor` and `warp h3` print the name that the user gave and what a server of that shape sends:
  `control-stream=yes settings=yes`, and `no` for `NAME-no-control`. The JSON keys stay.
- Tests: `the_report_is_the_selection`, `warp_status_prints_the_h3_shape_and_the_rotation_schedule`. Control: with the
  observation, the two fail.

# T-983: bug-report hides the commit of podnet

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`podnet bug-report` prints `<hidden>` for the commit. A report from a test build cannot be told from a release. The
error of a refused team token has a hidden key name.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`.

## Approach

1. Do not hide the commit of podnet. Hide a value, not the name of a key.

## Prove

```sh
cargo test --lib report
```

## Done

2026-12-26, this commit.

- The mask leaves the commit of the version line (`X.Y.Z (COMMIT)`) and the commit of this build. It hides each other run
  of 32 hexadecimal characters or more.
- A given secret that is the name of a key (`token`) hides no word of a line: the hidden word told the value.
- Tests: `the_commit_of_podnet_is_shown`, `a_token_that_is_a_word_of_the_line_hides_no_name`. Control: with the old mask,
  the two fail with `<hidden>`.

# T-984: Two error lines name the wrong thing: a shadowed rule and a refused quick tunnel

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The error of a shadowed rule of `route` names `--allow-shadowed-rules`, a flag that `route` does not have; its key is
`allow_shadowed_rules`. A period is missing. A quick tunnel that the service refuses (403) gets the advice of a failed
registration with the edge.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`.

## Approach

1. Name the key for the router. Give a refused quick tunnel its own line: a named tunnel, or `podnet expose --via
   relay`.

## Prove

```sh
cargo test --test error_words
```

## Done

2026-12-26, this commit.

- The router names `allow_shadowed_rules: true`; `pod` and `warp` name their flag. Each sentence has its period.
- A status of the quick-tunnel service has its own line: a named tunnel or `podnet expose --via relay`. The exit codes stay.
- Tests: `route_door_shadowed_reject_needs_the_key`, `a_status_of_the_quick_tunnel_service_has_its_own_hint`,
  `each_error_line_names_its_cause_once_and_says_what_to_do` (a service that answers 403). Control: with the old words, the
  three fail.

# T-985: podnet route: an optional process network whose proxy is dead from the start counts as up

**Source:** the repair of T-975, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`optional: out: home` with `out: process` and a proxy in `HTTPS_PROXY` that refuses each connection: `--status` says
`up`, and the flows fail. It is the fault of T-975 on another kind of network.

## Premise

- The candidate `ebcd4424`. Read in the source and reported with the repair of T-975; the QA pass did not test this
  kind.

## Approach

1. Use the rule of T-975 for the proxy of the environment.

## Prove

```sh
cargo test --lib router::optional
```

## Done

2026-12-26, this commit.

- `process` takes the first connect and the checks of a proxy network when the process has a proxy for the target of the
  check (`--proxy`, `HTTPS_PROXY`, `ALL_PROXY`, a tool file, `NO_PROXY`).
- Test: `an_optional_process_network_needs_a_proxy_that_answers` in `tests/route_life_more.rs` (a dead proxy, one that
  refuses the target, `NO_PROXY`, none): the environment of a process needs the binary. Control: with no proxy of the
  process, the state of the dead one is `up`.

# T-986: podnet route: after the update from a version with no table, a fake address goes to another name

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`v0.4.0-beta.29` keeps no table of the fake addresses. After the update, a program of a guest still holds an address
of before. The new table began at the same address, so the flow went to another host. No line said so.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`: `a.example` had 198.18.0.0 before the update, and `other.example`
  had it after.

## Approach

1. Begin a new table after the addresses that a router with no table gives first. A flow to an old address is then
   refused, and the guest asks its DNS again.

## Prove

```sh
cargo test --lib router::guest::names
```

## Done

2026-12-25, this commit.

- `src/router/guest/names.rs`: a new table begins 8192 addresses after the start of the pool. The router refuses a flow to
  an address of before (`guest:fake-ip`). A guest with more than 8192 names before the update can still meet the fault.
- Test: `a_new_table_leaves_the_addresses_of_a_router_with_none`. It fails with the start at 0.
- `docs/router.md`, "The fake addresses over a restart", and the release notes say what a guest sees at the update.

# T-987: --detach --replace keeps the old program after an update of the binary

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

With the same arguments, `--detach --replace` leaves the running instance, also when the file of the program is
another version now. The command exits 0, and nothing names the version.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`, 1 of 1. `docs/background.md` says that the arguments decide.

## Approach

1. Compare the version and the build too. With `--replace`, start the new one. With no `--replace`, say in one line
   that an older version runs.

## Prove

```sh
cargo test --test detach
```

## Done

2026-12-26, this commit.

- A start compares the version in the ready document, and the bytes of the two programs (`/proc/PID/exe`). With
  `--replace`, another program starts. With no `--replace`, the instance stays, and one line on stderr names the version
  that runs. What cannot be read is no difference.
- Tests: `replace_after_an_update_starts_the_new_program`, `two_files_differ_by_their_bytes`,
  `a_record_of_this_program_is_no_other_one`. Control: with no comparison, the first one fails: no line.

# T-988: warp nc: the line names the same cause two times, and the exit code is 69 for a name with no address

**Source:** the black-box QA pass of `v0.4.0-beta.30`, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`podnet warp nc nope.invalid 80` prints `no such name (NXDOMAIN)` two times and exits 69. The other commands exit 68.

## Premise

- Seen by the QA pass with the candidate `ebcd4424`, 1 of 1.

## Approach

1. Name each cause one time, and exit 68. Add the command to the table of `tests/error_words.rs`.

## Prove

```sh
cargo test --test error_words
```

## Done

2026-12-26, this commit.

- A failed lookup in the tunnel has the hop `dns`, also below two classes of an exit code: exit 68, and the hint of that
  hop. A list of two equal causes (the A and the AAAA question) says the cause one time.
- `warp nc` through a running `warp up` stays at 69: the SOCKS5 answer does not say why the host has no address.
- Tests: `warp_stand_in_nc_to_a_name_with_no_address_exits_68` (TCP and UDP), `a_list_names_the_same_cause_once`. The
  command needs a WARP session, so it is a test of the stand-in and not a row of `tests/error_words.rs`. Control: with the
  old class and the old text, the two fail (69, and two times the cause).

# T-989: podnet route: small growths of a router that runs for months

**Source:** an audit of memory that only grows, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

Three things grow with no limit. A guest that `remove-guest` ended leaves 3 files in `state_dir/names.d`. Each parse
of a network with a password adds its secrets to the list of hidden words again. The switch of the virtual networks
keeps one entry for each source address of a peer.

## Premise

- Audit with a debug build of the release branch: 900 files after 300 guests, memory level. The other two were read,
  not run: `hide` in `crates/podnet-core/src/report.rs`, called by `src/networks.rs`, about 170 bytes for each try of
  a network that is down; `owners` in `crates/podnet-vnet/src/switch.rs`.

## Approach

1. Remove the files of a guest that did not return for a time, and say the time. Add no hidden word two times. Give
   `owners` a limit.

## Prove

```sh
cargo test --lib router
```

## Done

2026-12-26, this commit.

- `src/router/guest/names/sweep.rs`: the files of a guest that did not start for 30 days go at the start of another guest.
  The lock keeps the table of a router that runs.
- `crates/podnet-core/src/report.rs`: a hidden word is in the list one time.
- `crates/podnet-vnet/src/switch.rs`: a peer has 4096 source addresses at most. A packet from one more is dropped, and
  `spoofed` counts it.
- Tests: `the_table_of_a_guest_that_is_gone_goes`, `mask_hides_url_credentials_and_hidden_values`,
  `a_peer_has_a_limited_number_of_addresses`.

# T-990: wg: and other networks inside podnet: a flow whose far side vanished does not end

**Source:** an audit of memory that only grows, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The TCP flows of a `wg:` network have no keepalive and no time limit (`src/networks/wg.rs`). When the peer dies, they
stay. The sockets of podnet to a far side have no keepalive either. It is the fault of T-971 on the other end.

## Premise

- Audit with a debug build of the release branch. Read, not run. The stack of WARP has a limit of 60 s and a keepalive
  of 20 s.

## Approach

1. Use the values of T-971 for the stacks and for the sockets that podnet opens.

## Prove

```sh
cargo test --lib dialers
```

## Done

2026-12-26, this commit.

- `src/networks/wg.rs`: the stack of a `wg:` network asks a silent far side each 45 s, and ends the flow after 15 min with no
  answer, as the stack of a guest does (T-971).
- `src/dialers/direct.rs`: the TCP socket of the network `direct` has the keepalive of a door, with the same times.
- Test: `dialer_direct_has_a_keepalive`. The end of a flow of the stack is a test of `pod-netstack`.
- Not covered: a socket that `pod-proxy` opens (a proxy, and the way `process`). It gives no descriptor to podnet, so the
  keepalive belongs there.

# T-991: podnet pod: datagrams to a slow proxy wait in a queue with no limit

**Source:** an audit of memory that only grows, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

With the seccomp backend, a program that sends UDP faster than the proxy takes it fills the memory
(`crates/podnet-netns/src/udp.rs`). The file of `--flow-log` is never cut: about 170 to 350 MB a day at 10 connections
a second.

## Premise

- Audit with a debug build of the release branch. Read, not run.

## Approach

1. Give the queue a limit and drop as a network does. Document the size of the flow log, or cut it as the log of a
   detached instance.

## Prove

```sh
cargo test -p podnet-netns --lib udp
```

## Done

2026-12-26, this commit.

- `crates/podnet-netns/src/udp.rs`: the queue to a proxy that takes the datagrams in the stream (`warp proxy`, the door of a
  pod) has 256 places. One more datagram is lost, as in a network that is slower than the program.
- `docs/pods.md` gives the size of the flow log. podnet does not cut it: the file belongs to the user.
- Test: `a_slow_proxy_holds_a_limited_number_of_datagrams`.

# T-992: The egress policy of the process does not see the target of a flow that goes through the relay

**Source:** the work on T-963 and T-965, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

With `PODNET_POLICY`, `forward --network relay` asks the policy for the relay, not for the target behind it. A rule
that refuses a host does not refuse it on this way. A user of a policy does not expect that.

## Premise

- Release branch. Read in `src/dialers/relay.rs`, before and after T-965; not run. Flows of a guest have their own
  checks and are not concerned.

## Approach

1. Make one table: each network (`relay`, `proxy`, `hop`, `peer`, `warp`, `wg`, `turn`) and what the policy sees, the
   way and the target. Run each row. Then ask the policy for the target too, or say in `docs/host-runtime.md` which
   ways it does not cover.

## Prove

```sh
cargo test --test policy_networks
```

## Done

2026-12-26, this commit.

- `src/networks/asked.rs`: with a policy, the dialer of each network asks it for the target of a TCP flow, of a plain HTTP
  request and of a UDP flow, and then dials. The connection of the network to its own far end asks as before.
- Before the change, a plain dial of `direct`, `process` and a proxy of the process asked for the target. `relay`, a chain and
  `wg:` did not (read), and `direct` did not when the caller gave the addresses.
- Test: `each_network_asks_the_policy_for_its_target`, one row for each kind of network that comes up with no server.
- `docs/host-runtime.md` says what the policy does not see: the commands of `podnet warp`, `peer:`, and an address that the
  far end of the way resolves.

# T-993: Four tests of the life of route fail at times on a loaded host

**Source:** the work on T-963 and T-965, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`each_doubt_is_busy`, two tests of `route_life` and one of `route_life_more` failed one time each on a guest with much
load.

## Premise

- Release branch. Each one passed alone, and all passed in the full run of the release branch.

## Approach

1. Find the time limit in each one. Wait for the state, not for a time.

## Prove

```sh
cargo test --test route_life
```

# T-994: podnet route: a full table of UDP flows refuses each new flow for up to two minutes, and no number shows the open ones

**Source:** the test of the candidate by ToolKit, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A guest has 512 UDP flows at most. After a burst, each new flow was refused until the old ones ended, and a flow ended
60 to 120 s after its last datagram. `--status` shows `udp_flows`, a count since the start, beside `tcp_open`: a
tester read it as a leak.

## Premise

- Measured with the candidate `ebcd4424`: 612 flows in all, 512 open, 10 of 10 new ones refused; all places free after
  127 s. One `tailscale netcheck` opens 52 flows.

## Approach

1. Give the place of the flow that is silent for the longest time (5 s or more) to a new one. End a flow 60 s after
   its last datagram. Add `udp_open`.

## Prove

```sh
cargo test --lib router::guest::udp
```

## Done

2026-12-25, this commit.

- `src/router/guest/udp.rs`: `FlowTable::make_room` ends the most silent flow when each place is taken; the place is free at
  once. The wait of a flow counts from its last datagram, up or down.
- `udp_open` is in `--status`, in the metrics (`podnet_route_guest_udp_open`) and in the line of a guest.
- Test: `a_full_table_takes_the_place_of_a_silent_flow`.

# T-995: podnet route: the flow that meets the loss of an optional network is refused, though no byte was sent

**Source:** the test of the candidate by ToolKit, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

When WARP is lost, the flow that is dialed at that time gets a RST after 1.0 s (closed) or 4.9 s (silent). The next
one takes the fallback. A program sees one refused connection.

## Premise

- Measured with the candidate `ebcd4424`: one refused flow for each program, three rounds each.

## Approach

1. The SYN of the guest waits until the dial ends. When the dial fails because the optional network was lost, dial one
   time over the fallback, before the RST. Keep the policy check for the fallback, and do not do it for `reject`.

## Prove

```sh
cargo test --lib router::optional
```

## Done

2026-12-26, this commit.

- When the dial of a flow fails and the network takes no new flow then, the router dials one time over the fallback, with
  the guard and the resolver of the fallback, in the time that is left. Not with `reject`, and not after a refusal by a
  policy.
- Tests: `the_dial_that_meets_the_loss_takes_the_fallback`, `a_silent_network_does_not_hold_new_flows`,
  `a_closed_session_that_does_not_open_again_is_a_loss_at_once`. Control: with no second dial, the three fail with the
  error of the lost network.

# T-996: warp tun: the count of the refused packets grew on a host that nobody reached

**Source:** the test of the candidate by ToolKit, 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`warp status` showed `refused 6` on a device that no other device could reach. What the packets were is not known.

## Premise

- Measured with the candidate `ebcd4424`, with two free devices.

## Approach

1. Count by kind (TCP, UDP, ICMP, other), and show the kinds in `warp status --json`. Check that an ICMP error for a
   flow of this host gets in.

## Prove

```sh
cargo test --lib warp::tun
```

## Done

2026-12-26, this commit.

- `src/warp/tun/firewall.rs`: `refused_by` in the ready document and in `warp status --json` counts the refused packets by
  kind. What the six packets of the source were is not known: they were not kept.
- An ICMP error for a flow of this host gets in: `a_new_inbound_flow_is_closed_and_an_answer_passes` has it for IPv4 and IPv6.
- Test: `a_refused_packet_has_a_kind`.

# T-997: podnet route: the router ends with an abort when the host limits its address space

**Source:** the comparison of the allocators, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

Each TCP flow of a guest reserves about 2 MiB of buffers. With `ulimit -v` or `RLIMIT_DATA` of 1 GiB, the router ends
at about 450 connections, and each guest loses its network.

## Premise

- Measured with the release branch of `v0.4.0-beta.30`: `memory allocation of 1048576 bytes failed` at 446 and 468
  connections with 1 GiB, at 90 with 256 MiB. With no limit, 1000 connections use 65 MiB of real memory.

## Approach

1. Let a buffer grow with the flow, from a small start. Refuse a new flow before the limit of the process is reached,
   and say so in one line. Measure a cgroup with little memory too.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-26, this commit.

- `src/router/guest/room.rs`: with a limit of the address space or of the data, a guest plans its buffers at its start: a
  smaller `tcp_buffer` first (4 segments at least), then fewer `flows` (16 at least). One line says it. A flow over the limit
  waits or takes the place of a silent one, as at each limit of flows (T-971), and the router goes on.
- A cgroup with little memory gets no plan (not measured): it counts the pages in use. 1000 connections use 65 MiB.
- A buffer that grows with the flow is a change of `pod-netstack`. It is not done.
- Tests: `a_plan_takes_smaller_buffers_and_then_fewer_flows`, `the_guests_of_a_router_share_the_room`.

# T-998: A hostile TCP peer can stop a stack of pod-netstack with one segment

**Source:** the review of netstack-2, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

The first window of a TCP connection is not scaled, but smoltcp 0.14 checks an incoming segment against the scaled
window. With a buffer that is not 65535 shifted left, the scaled window is larger than the buffer, so data past the
buffer is accepted and an assert ends the reactor. Each connection of that stack ends. It is in v0.4.0-beta.29 and
each version that uses pod-netstack.

## Premise

- Found by the review of netstack-2 (podcrates); read in smoltcp 0.14. podnet default buffers
  (144000 at MTU 9000, 1048320 at 65520) are such sizes.

## Approach

1. Give each StackConfig of podnet a buffer of 65535 shifted left (`window_buffer`): guests, WARP, wg:, the pods, net
   proxy. pod-hold and pod-warp take the size from podnet. podcrates v0.98.1 repairs the crate for a caller of
   `StackConfig::default()`.

## Prove

```sh
cargo test -p podnet-vnet --lib stack
```

## Done

2026-12-26, this commit.

- `crates/podnet-vnet/src/stack.rs`: `window_buffer(bytes)` gives the next size of 65535 shifted left, or `bytes` up to
  65535. Each `StackConfig` of podnet uses it: guests (`src/router/guest.rs`), WARP (`src/warp/ip.rs`), `wg:`
  (`src/networks/wg.rs`), the pods (`crates/podnet-netns/src/netns/mod.rs`), `net proxy` (`src/cli/cmd/net/proxy.rs`).
- Test: `a_window_is_never_larger_than_its_buffer`. Proven on a guest with a hand-made segment against the candidate:
  the router went on (new flows worked) at each tried size, MTU 1500 and 9000.
- podcrates `v0.98.1` repairs pod-netstack itself for a caller of `StackConfig::default()`.

# T-999: podnet route: a request to a guest in two small writes waits 40 ms for an ACK

**Source:** a measurement of the guest path against passt (T-961), 2026-12-25.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A client of a published port that sends a request in two small writes (a head, then a body) waits about 47 ms for the
answer. The stack of the guest wire holds the second write until the ACK of the first (the algorithm of Nagle), and a
Linux guest delays that ACK by 40 ms.

## Premise

- Measured on a guest: 47 ms for one request in two writes, 1.6 ms with `nodelay`.
- Not measured: `wg:` (`src/networks/wg.rs`) and the pods (`crates/podnet-netns`). They keep the wait.

## Approach

1. Set `nodelay` in the `StackConfig` of the guest wire (`src/router/guest/pump.rs`).

## Prove

```sh
cargo test --lib router::guest::small_writes_tests
```

## Done

2026-12-26, this commit.

- `src/router/guest/pump.rs`: the stack of a guest wire has `nodelay`.
- Test: `a_second_small_write_does_not_wait_for_the_ack_of_the_first` (`src/router/guest/small_writes_tests.rs`): three
  small writes reach a guest that sends no ACK. Control: with `nodelay` off, the second write does not come and the
  test fails.
- `cargo test --lib router::guest`: 76 passed.
- `wg:` and the pods keep the wait: nobody measured them.

# T-1000: The tests of the kept fake addresses fail when the disk needs more than 20 ms for the first mark

**Source:** the full tests of `v0.4.0-beta.30`, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`a_name_keeps_its_address_over_a_restart` failed one time with 9176 in place of 9192. `a_kill_takes_at_most_one_block`
has the same assumption: the first new name of a run gets an address before the mark.

## Premise

- Run: the test alone on a quiet guest failed in 2 of 40 runs, with 9176 and with 115972.
- Read: the first new name waits `FIRST_MARK` (20 ms) for its mark on the disk. When the disk needs longer, the names
  get addresses of the last part of the pool, as the module says. Each name keeps its address, and no address has two
  names. The code is right; the tests expect exact numbers.

## Approach

1. The tests take the place of the first name that gets an address before the mark.

## Prove

```sh
cargo test --lib router::guest::names
```

## Done

2026-12-26, this commit.

- `src/router/guest/names_tests.rs`: `next_kept` gives names until one gets an address before the mark. Both tests use
  it, `a_name_keeps_its_address_over_a_restart` and `a_kill_takes_at_most_one_block`.
- Control: the test before the change failed in 2 of 40 runs. After it, 60 of 60 runs of each test pass, and 60 of 60
  with `FIRST_MARK` at zero, where the disk is late in each run.

# T-1001: The tests of an enrolment depend on their order

**Source:** the full tests of `v0.4.0-beta.30`, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`an_https_enrolment_registers_with_a_local_registrar` failed one time with `UnknownIssuer`. The roots of a process are
read one time. When the other test of the file enrols first, they are not the CA of this test.

## Premise

- Run on a guest: 200 of 200 runs with one test thread fail, 0 of 200 with two. The code is right.

## Approach

1. Each test of the file sets the roots before its first enrolment.

## Prove

```sh
cargo test --test init_enrol -- --test-threads=1
```

## Done

2026-12-26, this commit.

- `tests/init_enrol.rs`: `trust_the_registrar` sets the CA of the registrar one time for the process.
- Test: `an_https_enrolment_registers_with_a_local_registrar`. Control: 200 of 200 runs with one thread failed before the
  change; after it, 0 of 200 with one thread and 0 of 200 with two.

# T-1002: link: a hop that does not answer in time is named as a hop with no stream to give

**Source:** the try of podcrates `v0.98.1`, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`ForwardError::ResourceLimit` ("a hop has no stream to give") also stands for a next hop that did not answer in
`OPEN_LIMIT` (30 s), and for each failed write and read of the request. On a slow host the user looks for a limit that
nobody reached. Each hop of a chain waits with the same limit, so the first one gives up first.

## Premise

- Run: `the_default_hop_limit_refuses_a_nine_link_path` on a host that was 3 to 5 times slower gave `ResourceLimit` in
  place of `HopsExceeded`, with podcrates `v0.97.0` and with `v0.98.1`. On another host both pass in 1 to 2 s.
- Read: `src/link_forward.rs` (`open_one`, `forward_open`).

## Approach

1. Give the time limit and the lost link a word of their own, in the error and in the answer to the hop before. A node of
   an older version must read the new answer as a refusal that it can try again.
2. Give a later hop less time than the hop before it.

## Prove

```sh
cargo test --test mesh_three_hops
```

## Done

2026-12-26, this commit.

- `ForwardError::Late` ("a hop did not answer in time") and `ForwardError::Lost` ("the link to a hop ended before the
  answer"). The answer to the hop before is 4 and one more byte. A node of an older version reads the 4 only and tries the
  next route.
- The first node waits 30 s, and each later one about 1 s less.
- Tests: `a_late_hop_and_a_lost_link_have_their_own_words`, `a_later_hop_waits_for_less_time`. Control: with the old error
  and one limit for each hop, the two fail.

# T-1003: serve: a test of the first start needs a resolver that answers within one second

**Source:** the try of podcrates `v0.98.1`, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`a_first_start_that_fails_ends_with_the_exit_code` asks the resolver of the host for `nothing.invalid`. When the answer
needs more than 1 s, the exit code is 69 (a time limit) and not 68, and the test fails.

## Premise

- Run: failed one time with three test programs side by side on a slow host; passed 3 of 3 times alone.

## Approach

1. The test uses a resolver of its own that answers at once.

## Prove

```sh
cargo test -p podnet-serve relay::supervise
```

## Done

2026-12-26, this commit.

- `a_first_start_that_fails_ends_with_the_exit_code` has a way whose resolver answers at once, and, for the direct
  connect, a name with a label of 64 characters, which goes to no server.
- Control: with a name server that does not answer, the old test fails with 69, and the new one passes.

# T-1004: podnet route: small faults of the checks of an optional proxy, and of the dry run

**Source:** the second review of T-975, by reading, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

1. With no `health` section, the first connect of a proxy that passed does not count as a check that passed. A proxy that
   answers 200 one time and then only 502 stays `up`.
2. A proxy that needs more than 4 s to refuse the target loses the new flows for the last part of each check.
3. With `resolvers`, a refusal of the DNS server counts as a refusal of the target when both have the same port.
4. `--check --to` with an IPv6 address prints a way for a guest, whose wire carries IPv4 only.
5. `HOST:PORT`, `unix:/PATH` and a chain have no first check.

## Premise

- Read: `src/router/optional/task.rs` (`answers`, `watch`, `is_target`), `src/router/guest/policy.rs` (`verdict`). Not
  reproduced.

## Approach

1. Give the result of the first connect to `watch`. Read the status of a refusal before its text.
2. Name the lookup in the error of `src/router/resolving.rs`, so that its refusal is no refusal of the target.
3. Refuse an IPv6 literal in the dry run of a guest, with a rule of its own.

## Prove

```sh
cargo test --lib router::optional
```

## Done

2026-12-26, this commit.

- The first connect counts as a check that passed, for a connection and for a refusal of the target.
- A proxy that needed more than 3 s for its last good answer has that time and 1 s more before new flows take the
  fallback, 5 s at most (the limit of a check). `pod-proxy` still reads the text of a refusal first.
- A refused lookup names itself, so the refusal of a DNS server is no refusal of the target.
- `--check --to` with an IPv6 address gives `reject` for a guest, with the rule `guest:ipv4-only`.
- `HOST:PORT`, `unix:/PATH` and a chain have no first check: `docs/router.md` says it and gives the form that has one.
- Tests: `the_first_answer_of_a_proxy_is_a_check`, `a_slow_refusal_costs_a_proxy_no_flow`,
  `a_refusal_of_the_target_says_that_the_proxy_lives`, `the_dry_run_of_a_guest_has_its_policy`. Control: with each repair
  undone, its test fails.

# T-1005: podnet pod: a pod that starts while another one ends can fail on the shared inbound directory

**Source:** a run of the tests side by side, 2026-12-26.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The pods of the seccomp backend share the directory `podnet-netns-inbound`. The end of a pod removes it when it is empty.
A pod that starts at that time prints `reading the directory ...: No such file or directory` and exits 3.

## Premise

- Seen one time: `a_program_that_cannot_run_exits_3_with_one_line` beside other tests of pods.
- Read: `crates/podnet-netns/src/listen.rs` (`private_dir`) makes the directory, then reads its owner and its mode.

## Approach

1. Make the directory again when it went between the two steps.

## Prove

```sh
cargo test -p podnet-netns --lib listen
```

## Done

2026-12-26, this commit.

- `private_dir` makes the directory again, 100 times at most.
- Test: `a_directory_that_another_pod_removes_is_made_again`. Control: with one try only, it fails.

# T-1006: podnet route: a guest that closed its side first and stops to read for a minute loses the end of a download

**Source:** the second review of T-971, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The guest closes its write side, the far side sends its bytes and closes. When the guest reads nothing for 60 s, the stack
resets the flow, and the bytes that wait in the router are lost (`nc HOST PORT </dev/null | less`).
Also: the router takes each reset of the guest as the word that it forgot the flow, with no look at its numbers. A packet
of a neighbour in the net of the guest with a false source address can thus end a half-closed flow.

## Premise

- Measured with a Linux guest, two times each: a read after 40 s gave all of 1,000,000 bytes, a read after 90 s 20,440 bytes
  and a reset. `v0.4.0-beta.29` does the same.
- Read: `StackConfig::linger` of pod-netstack. `src/router/guest/publish_tcp.rs` (`arrived`) has the repair for the
  published ports.

## Approach

1. Hold the stream until the guest acknowledged the FIN, as for a published port. The flow keeps its place until then.
2. Look at the numbers of a reset before the flow ends for it.

## Prove

```sh
cargo test --lib router::guest::alive
```

## Done

2026-12-26, this commit.

- After the copy, the router holds the stream until the guest acknowledged its FIN, as for a published port. The flow keeps
  its place until then, and it goes first when the places are full. A guest that is gone ends it.
- The number of a reset of the guest is the rule of T-1012.
- Test: `a_guest_that_closed_first_and_reads_late_gets_each_byte` (with resets of a neighbour). Control: with no wait, the
  guest gets 294,912 of 5,292,032 bytes and a reset.
- Not measured again with a Linux guest and a wait of 90 s.

# T-1007: pods: a test of the early reply compares two times of the clock

**Source:** the second review of T-971, 2026-12-26.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`early_reply_cuts_the_round_trips` compares the time of two dials. On a busy host the difference is less than its margin.

## Premise

- Run with 40 busy programs beside it: 6 of 20 and 1 of 20 runs failed. Alone: 0 of 40.

## Approach

1. Count the round trips at the stand-in, or stop the clock of the test.

## Prove

```sh
cargo test -p podnet-netns --lib frontdoor
```

## Done

2026-12-26, this commit.

- `early_reply_cuts_the_round_trips` has an upstream that reads the parts of one round trip before it answers them. A slow
  host does not change the count.
- Control: with the option off in the second row, the test fails. With 40 busy programs beside it, 20 of 20 runs passed.

# T-1008: podnet route: a slow download from a published port loses its last bytes when the client closed its side first

**Source:** the second review of T-971, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The client of a published port closes its write side first. The guest sends its answer and closes. When the client does not
take the last bytes in the 10 s after that, it can lose them, with a clean end: it cannot see the loss.

## Premise

- Measured with a Linux guest, an MTU of 1500 and podcrates `v0.97.0`. A stall of 150 s: 22 of 144 downloads of all sizes, and
  40 of 72 within 100 KB of what the buffers hold; the most lost by one was 63,602 bytes. A stall of 13 s and of 20 s: 0 of
  96. A client that reads slowly for 110 s with no stall: 0 of 9. `v0.4.0-beta.29` loses bytes (3 of 24).
- An MTU of 65520 has a buffer of 1 MiB. A stall of 15 s: 65 of 72 downloads of 4.3 to 4.9 MB lost 380,476 to 1,023,296 bytes;
  `v0.4.0-beta.29` 65 of 72. Near 300 KB with small kernel buffers: 54 of 400, and 61 of 400 with `v0.4.0-beta.29`.
- podcrates with its repair (`next-99`, before its tag): 0 of 144, 0 of 72, 0 of 96 and 0 of 9; at 65520, 0 of 192.
- Measured: a log of the packets of the guest shows that the router acknowledged each byte and the FIN, with no reset.
- Read: smoltcp ends TIME-WAIT after 10 s with a reset of the socket, which clears the receive buffer
  (`vendor/smoltcp/src/socket/tcp.rs` of PodUtils/podcrates). The application then reads a clean end. Each stream of the stack
  whose application closed its write side first can meet it, also through WARP and `wg:` (not measured).
- 2026-12-26: taken with podcrates `v0.98.1` (T-137). To be measured with the Linux guest.

## Approach

1. podcrates repairs it in `pod-netstack`: a socket in TIME-WAIT keeps its bytes until the application read them. Take it with
   that tag (T-137), and repeat the measurement.

## Prove

```sh
cargo test --lib router::guest::publish_tcp
```

## Done

2026-12-29, with the take of podcrates `v0.98.1`.

- The stack keeps the bytes of a socket in TIME-WAIT until the application read them (PodUtils/podcrates@T-4582).
- Measured with a Linux guest that has its own kernel, an MTU of 65520 and a client that closed its write side first and then
  read nothing for 15 s: `v0.4.0-beta.30` lost bytes in 73 of 96 downloads of 3.7 to 4.9 MB (296,272 to 987,472 bytes, with a
  clean end). With `v0.98.1`: 0 of 96.
- The test that reproduces it is in podcrates: `PodUtils/podcrates:crates/pod-netstack/tests/tail.rs`. Here,
  `a_slow_client_gets_each_byte_of_a_guest_that_closed` has the same road with a client that keeps its side open.

# T-1009: relay connect: in the plain mode, a copy that writes at once is refused before the node is ready

**Source:** the measurement of the relay between two machines, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The operator reads its input before the node says `ready`. With more than 1 MiB it ends the session: exit 69, `more than
1048576 bytes of input came before the node was ready`.

## Premise

- Measured with the release build: 36 of 63 uploads that write at once, at 4 and at 16 streams. With `--resume`, 126 of 126
  transfers were complete.
- Read: `PodUtils/podcrates:crates/pod-relay/src/reverse/operator.rs`.

## Approach

1. podcrates repairs it for `v0.99.0`: the operator stops to read, and the rest waits at the caller. Take it with
   that tag (T-137).

## Prove

```sh
cargo test --test relay_reverse
```

## Done

2026-12-29, the take of podcrates `v0.99.0` (T-137).

- The operator of `pod-relay` stops to read its input at 1 MiB until the node is ready, and refuses nothing. The rest waits at the
  caller. Test: `more_input_than_the_queue_waits_for_ready` in `PodUtils/podcrates:crates/pod-relay/tests/reverse_operator.rs`.
# T-1010: podnet route: an upload or a download loses its last bytes when the guest resets a flow that it ended before

**Source:** the test of `v0.4.0-beta.30` by the team of #1075, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

A program of the guest sends everything and closes. Its kernel forgets the flow later, and answers the next segment of the
router with a reset. When the other side reads slowly, the router still holds bytes: it drops them, and the other side gets a
clean end.

## Premise

- The team saw one upload of 5 MB that lost 510 KB, and then none in 50.
- Measured with a Linux guest at an MTU of 65520, and a reset of the form that the kernel sends, 0.1 to 1 s after the router
  acknowledged the FIN. 3 MB, and a far side that reads 200 KB a second: 15 of 90 uploads were cut, by 817 KB at most.
  `v0.4.0-beta.29`: 23 of 90, by 940 KB at most. With no reset: 0 of 60.
- Read: the stack ends a connection at the reset, also with bytes in its receive buffer (`close_and_check` of
  `PodUtils/podcrates:crates/pod-netstack/src/stack/service.rs`), and the copy drops its buffer at the error.

## Approach

1. A reset with the number after the FIN of the guest says only that the guest forgot the flow. The stack does not get it. The
   flow ends when the other side has each byte.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-26, this commit.

- `crates/podnet-netns/src/flows.rs` (`Entry::is_late`), `src/router/guest/alive.rs`, `publish_tcp.rs`, `tcp.rs` and `pump.rs`:
  the rule of the approach, for the flows of the guest and for the published ports.
- Measured with the forced reset, both builds side by side on one more machine: 87 of 90 uploads were cut with the code before,
  0 of 90 with this one.
- Tests: `a_reset_after_the_end_of_an_upload_loses_no_byte`, `a_reset_after_the_end_of_the_guest_loses_no_byte` (also for a
  client that keeps its side open), `a_reset_after_both_ends_frees_the_place`. They show that no byte is lost with the rule. They
  do not fail without it (T-1015): the proof is the measurement with the Linux guest.
- The limit of a guest that is gone stays: an other side that needs more than 15 min for the rest loses it.
- A guest that aborts a flow before its end still gives the other side a clean end, not a reset (T-1011).

# T-1011: podnet route: a flow that the guest aborts has a clean end at the other side

**Source:** the work on T-1010, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A program of the guest aborts a flow (it crashes with unread input, or it closes with `SO_LINGER` 0). The other side gets a
FIN, not a reset, so it takes the part that it has for the whole.

## Premise

- Read: `flow` in `src/router/guest/tcp.rs` drops the upstream after a failed read of the guest, and the kernel then sends a
  FIN. Not run.

## Approach

1. Reset the other side when the guest reset the flow before its FIN: `SO_LINGER` 0 for a socket, `abort` for a stream of a
   stack. A door and a published port need the same rule. Look at each way that carries no reset (a proxy, the relay).

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-29, this commit.

- A guest that resets a flow, or that is gone, gives the other side each byte that came, and then a reset. The far side of a
  published port is a socket of this host. For a flow that the guest opens, the networks `direct` and `process` (with no
  proxy) give their socket to the flow (`podnet_netns::flows::hold`). It waits until the target acknowledged each byte.
- A proxy, the relay, WARP and `wg:` carry no reset. The target gets each byte, and then a clean end (T-1041).
- Tests: `a_target_gets_each_byte_of_a_guest_that_aborts_and_then_a_reset`, `the_target_of_a_lost_guest_gets_a_reset`,
  `a_guest_that_closes_gives_a_clean_end` and `a_reset_comes_after_the_last_byte`. Control: with the old rule, the first two
  fail.
- An independent review found more ways to a clean end, and each has its test: the wire of the guest closed
  (`a_client_of_a_guest_that_left_gets_a_reset`), and a plain HTTP request or a resolver of its own on `direct`
  (`each_dial_of_direct_takes_the_reset`).
- Measured with a Linux guest, uploads of 5 MB at an MTU of 65520 whose program aborts: `v0.4.0-beta.30` 6 of 120 short with
  a clean end. This commit: 0 of 120, and each one ended with a reset.
- A third review ran a random model of the ends of a flow (`each_order_of_events_*`, 15,000 seeds for a guest and 15,000 for
  a door with no fault). It found a cut answer when the target closes early (`a_guest_gets_the_whole_answer_of_a_target_that_closes`),
  and an early reset of a guest that left the connection to the target open. No fixed test fails without the second repair:
  the model showed it in about 23 of 6,000 random seeds. The same is true for the hold of the flow after that (seed 204).
- The limit that stays: a guest that sends more than 1 MiB to a client that is gone gets a reset, and can lose the last bytes
  of that client. `v0.4.0-beta.30` does the same (`docs/router.md`).

# T-1012: podnet route: a host of the guest net that uses the address of another one can end its flows

**Source:** the review of T-1010 beside T-1006, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The router takes each FIN and each reset on the wire of a guest as the word of the flow, with no check of the number against
what its own stack acknowledged. A neighbour with a false source address can end a flow. Its false FIN can also hide the real
one, and then T-1010 is back for this flow.

## Premise

- Read: `hears` in `src/router/guest/alive.rs` and `publish_tcp.rs`. Not run. It needs a hostile host on the same guest net.

## Approach

1. Count the number of a FIN only after the stack acknowledged it (`sends` sees that packet). Take a reset only with a number
   that the stack takes.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2026-12-26, this commit.

- `crates/podnet-netns/src/flows.rs` (`Entry::reset`, `Entry::acknowledges`), `src/router/guest/alive.rs`, `publish_tcp.rs` and
  `pump.rs`: the number after a FIN counts when the router acknowledged it. A later FIN with another number changes nothing. A
  reset counts only with that number. One that comes before the acknowledgement waits for it, and the stack does not get it.
  The stack looks at each other reset.
- Tests: `a_number_counts_after_the_stack_acknowledged_it` (six orders of the packets of the guest and of a neighbour),
  `a_reset_needs_its_number_and_waits_for_the_last_byte` (the published ports), `a_reset_ends_a_half_closed_flow`.
- Control: a number that counts with no acknowledgement ends the flow at the reset of a neighbour (the first test fails). A
  later FIN that replaces the number lets the stack drop the bytes (the first and the second test fail). When the stack gets
  the reset, the three fail.
- What stays: a false FIN between the real one and its acknowledgement hides the real one. The router sends that
  acknowledgement itself, some milliseconds later. Not run with a hostile host.

# T-1013: podnet route: two limits of a flow that the guest forgot and that a slow reader still drains

**Source:** the work on T-1010, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

After T-1010, the stack does not see that the guest forgot the flow. A reader that needs more than 15 min for the rest loses it,
because the stack takes the guest as gone. A new connection of the guest from the same port to the same target waits until the
old flow has ended.

## Premise

- Read: `tcp_timeout` and `linger` in `src/router/guest/pump.rs`. Not run.

## Approach

1. Give the stack a word for a peer that ended well, so that it keeps the bytes and asks no more. This is a change of
   `pod-netstack`.

## Prove

```sh
cargo test --lib router::guest
```

## Done

2027-01-01, `41fbd4f3`. The stack gets the late reset, a slow reader keeps its time, and the port of the guest is free. Tests: `a_forgotten_flow_has_time_for_its_bytes_and_frees_its_port` (both halves failed without the repair) and `a_forgotten_flow_ends_after_the_last_progress`; 0 of 60 runs failed.

# T-1014: Some tests fail at times on a busy host

**Source:** the checks of `v0.4.0-beta.30`, 2026-12-26.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

These tests depend on the time of the host. Each one passes alone:

- `door::flow_tests::a_far_side_with_no_client_ends_at_its_limit` and
  `door::flow_tests::a_closed_client_frees_its_place_and_a_half_closed_one_stays`: a child of another test holds a copy of the
  socket until its `exec`, and the paused clock does not wait for it.
- `router::guest::publish_tcp_tests::a_lost_guest_frees_the_flow_of_a_client_that_is_gone`: 200 ms for an upload of 1 MB.
- `dialer::tests::router_rules_pick_the_network`: the time of a file, with a margin of 0.1 s.
- `net::claim::tests::a_socket_that_a_process_has_is_in_use`,
  `net::tests::a_socket_that_a_forked_child_holds_until_its_exec_is_stale`, and the program `e2e` (its limit of 900 s).
- `the_script_reproduces_the_cover_that_was_measured` in `tests/cover.rs`: gaps of 300 microseconds.

## Premise

- Measured: the first two failed in 6 of 28 runs of the tests of `podnet-netns` on a busy machine with 4 CPUs. The first test
  fails in the same way at the commit before T-1010.

## Approach

1. Wait for the state, not for a time.

## Prove

```sh
cargo test --workspace
```

## Correction

2026-12-29. `router::life::e21_tests::ready_waits_for_each_bind_and_each_pump` failed too (`the published port is free`, address in use).
Its cause is not another test that takes the port, but the program (below).

## Done

2026-12-29, this commit. "Before" and "after" are runs with the same load, on a machine with 5 CPUs.

- A failed start and a stop of `podnet route` could return before a published listener was closed: the task gave its token back
  before it closed the listener. `Held` in `src/router/guest/life.rs` closes the listener (TCP and UDP) first. Before: 1 of 400 runs
  of the test failed, and 20 of 20 with a listener that closes 20 ms late. After: 0 of 400 and 0 of 20. Test:
  `a_listener_closes_before_its_token_goes`.
- `tests/test_host/mod.rs`: `own_port` gives a port that no other test gets. The tests that gave the port of a bind to port 0 to a
  router or to a child take it from there. Test: `a_port_of_a_test_has_one_owner`.
- `router_rules_pick_the_network`: a flow waits 20 ms for the look at the rules file, and then takes the rules in force. This is the
  rule of the program (`docs/router.md`), so the test was wrong. Control: with a look of 30 ms, 20 of 20 runs failed; with the same look
  and a wait of 2 s, 0 of 20. With 60 busy programs: before 15 of 200, with a wait of 2 s 0 of 200, after 0 of 200. A new test,
  `a_flow_starts_a_look`, holds that a flow starts the look.
- `a_rules_file_with_the_same_time_is_read_again` had the same fault (1 of 200 with 60 busy programs). It waits for the state now.
- `a_far_side_with_no_client_ends_at_its_limit` and `a_closed_client_frees_its_place_and_a_half_closed_one_stays` shut the socket down
  before they close it, which counts for each copy. `a_socket_that_a_process_has_is_in_use` tries the claim again. In
  `a_socket_that_a_forked_child_holds_until_its_exec_is_stale`, the child says when it holds the copy. With children that need
  300 ms for their `exec`: before 2 of 20 (`podnet-netns`) and 12 of 20 (`podnet-core`), after 0 of 20 each. Control of the last test: it
  fails when the claim probes one time only.
- `a_lost_guest_frees_the_flow_of_a_client_that_is_gone` waits until the router read the upload. With 200 busy programs: before 10 of
  60, after 0 of 60.
- `the_script_reproduces_the_cover_that_was_measured`: the records of the handshake could come after the 20 ms that the test gave
  them. It reads one response first, and a busy host gets more rounds for the time between the records. With 20 busy programs: before
  5 of 100, after 0 of 100.
- `e2e` has no limit of 900 s in this repository. It carries 1 GiB in a debug build: 493 s with two
  other test programs beside it, and the limit of the test is 1,800 s.

# T-1015: podnet route: the wire tests of a late reset pass also without the repair of T-1010

**Source:** the work on T-1010, 2026-12-26.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The tests of T-1010 send the reset of a kernel to the router while its stack holds 45 KB. With the repair undone, they still get
each byte. So they do not find a return of the fault.

## Premise

- Measured: 3 of 3 runs pass with the old rule, also with a correct checksum of the reset. With a Linux guest at an MTU of
  65520, the old rule cut 87 of 90 uploads.
- Measured: with the old rule and a far side that reads 4 KB at a time, 6 of 6 runs pass too. The pump gives the reset to the
  stack, with the number after the FIN. The stream then shows a clean end and no error, so the stack did not end the connection.
  The checksums are not the cause: the stack of a guest wire does not check them (`Pump::new`).
- `a_reset_needs_its_number_and_waits_for_the_last_byte`, `a_reset_ends_a_half_closed_flow` and
  `a_number_counts_after_the_stack_acknowledged_it` find a return of the old rule: they look at what the stack gets.

## Approach

1. Find why the stack of the test does not end the connection at this reset, then make the tests fail with the old rule.

## Prove

```sh
cargo test --lib a_reset_after
```

## Done

2026-12-29, this commit.

- Cause: the stack ends the connection at that reset, but it keeps what it holds. It gives the reader each byte and a clean end when the
  FIN came before the reset. This is in the `pod-netstack` of `v0.98.1` (PodUtils/podcrates@T-4585). So a test that only reads finds no
  loss.
- The rule of T-1010 is still necessary, for two things. The tests now hold both:

  | The router held bytes, the guest forgot the flow | The stack gets the reset | No word to the flow |
  | --- | --- | --- |
  | an upload; the far side waits, sends or closes, then reads | each byte | each byte, and the place stays taken |
  | a published port; the client waits or closes, then reads | each byte | the place stays taken |
  | a published port; the client sends, then reads; the socket of the stack is empty | loses the bytes of the copy, with a clean end | the same |

  In the last row, the stack forgot the connection, so the write to the guest fails, and the copy drops what it did not write yet
  (up to 300 KB).
- `a_reset_after_the_end_of_the_guest_loses_no_byte` and `a_reset_after_the_end_of_an_upload_loses_no_byte` have a row for each case.
- Control 1, `hears` tells the flow and gives the stack the reset: the first test fails (3,611,376 of 3,860,339 bytes, a clean end). The
  second one passes: for an upload the stack alone keeps the bytes, also with 1 to 200 KB less in the router.
- Control 2, `hears` always returns true and tells nothing: both fail (the place is not free after 20 s).

# T-1016: A quick tunnel whose name has one more level is refused

**Source:** the run of `live.yml` for `v0.4.0-beta.30`, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The quick-tunnel service gave a name of the form `A.B.trycloudflare.com`. podnet takes one label before `trycloudflare.com`, so the
command ends: `quick tunnel hostname label is invalid`. A new start gets a new name.

## Premise

- Seen three times, in runs 51953500962, 52541634108 and 52689439148 (2026-12-30). Eight requests from one host on the same day gave
  one label each. The log of CI hides `B.trycloudflare.com`. Three requests after it, and the runs before
  it, gave one label.
- Read: `validate_quick_hostname` in `PodUtils/podcrates:crates/pod-cloudflare/src/quicktunnel.rs`.

## Approach

1. `pod-cloudflare` asks the service for another name, at most three times in all. A host outside the zone ends the command at once,
   as today. The change comes with a take of podcrates (T-137).

## Prove

```sh
cargo test --test quick_tunnel_standin
```

## Done

2027-01-01, `ea8c2550`. podcrates `v0.102.0` asks the quick-tunnel service for another name, three times at most, when the name has one more level. Test: `provision_replaces_only_nested_names_within_three_issues` of `pod-cloudflare`, with a stand-in of the service. Not proved: no test of podnet has such a name, and the real service was not seen to give one since.

# T-1017: podnet route: a client of a published port that stands still loses bytes when the program of the guest aborts

**Source:** the test of `v0.4.0-beta.30` by the team of #1075, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A server in a guest sends its answer, and then aborts the connection (`SO_LINGER` 0, or a close with unread input). The client
of the published port stops to read for 60 s and then reads on. It can lose bytes that the guest had sent, with a clean end.
`v0.4.0-beta.29` does not lose them.

## Premise

- Measured by the team, both versions side by side with the same load, at an MTU of 65520: 24 of 112 downloads of 5 MB lost
  3 to 732 KB (53 KB in the middle). `v0.4.0-beta.29`: 0 of 163. With a client that is slow and does not stop: 22 of 150, and
  7 of 150. The commit `a16fbab8` lost bytes too (9 of 40), so T-1010 did not bring it in.
- The cause is not known. The keepalive and the end of a flow after a reset came with T-971.
- To repeat: the server sends 5 MB, waits until the send queue of its kernel is empty, and aborts. The client has a receive
  buffer of 16384, reads 20 to 50 % at 200 KB a second, stops for 60 s, and reads on.

## Approach

1. Find which part drops the bytes: the stack at the reset, or the copy. Give the client each byte that the guest had sent, and
   then a reset (T-1011).

## Prove

```sh
cargo test --lib router::guest::publish_tcp
```

## Done

2026-12-29, this commit.

- Two causes. The copy dropped the bytes that it held, up to 64 KB, when the read of the guest failed with a reset. And the
  stack of podcrates `v0.97.0` could end the connection while its socket still held bytes, up to `tcp_buffer`; `v0.98.1`
  waits until the application read them.
- A reset of the guest is the end of its bytes now (`Far::finishes`). The client gets each byte, however late it reads (15 min
  at most), and then a reset (`Cutoff`, T-1011). A client that sends in the meantime loses none.
- Test: `a_client_gets_each_byte_of_a_guest_that_aborts_and_then_a_reset`. Control: with the old rule, 3,611,376 of 3,780,339
  bytes.
- Measured as in the Premise, with a Linux guest and 5 MB at an MTU of 65520, published port. A guest with its own kernel, a
  stop of 60 s: `v0.4.0-beta.29` 0 of 40, `v0.4.0-beta.30` 17 of 70, this commit 0 of 30. A slow client: 2 of 30, and 0 of 30.
  A kernel in a network namespace, both rows: `v0.4.0-beta.29` 1 of 60, `v0.4.0-beta.30` 3 of 60, this commit 0 of 60. Each of
  the 120 downloads of this commit ended with a reset, each other one with a clean end.
- Measured again, three builds at the same time, a guest with its own kernel and a stop of 60 s: `v0.4.0-beta.29` 5 of 168,
  `v0.4.0-beta.30` 22 of 168, this commit 0 of 168. So the fault is older than `v0.4.0-beta.30`, other than the Problem says:
  that version made it more frequent. 0 of 163 was chance.
- The release build of `v0.4.0-beta.31`, the same row: `v0.4.0-beta.29` 16 of 168, `v0.4.0-beta.30` 24 of 168, `v0.4.0-beta.31` 0 of 168.

# T-1018: podnet route: a start with `via: warp` ends after some seconds when WARP shows another key (GitHub #1078)

**Source:** GitHub #1078, 2026-12-26.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A start of `podnet route` whose guest goes `via: warp` can end with exit 69 after 3.5 s, because WARP's side shows a key that is
not the pinned one. The message calls that a passing state, and the next start worked each time. `--start-timeout 60` was
given. The issue asks for new tries within `--start-timeout`, and exit 69 only at its end. A key that stays wrong must still be
refused.

## Premise

- Measured by the reporter, behind an HTTP proxy that intercepts TLS: `v0.4.0-beta.29` 1 of 25 starts, `v0.4.0-beta.30` 0 of 25,
  and 1 of 2 in a real guest. Both versions have the fault.
- Not measured: whether a second try in the same start works.

## Approach

1. At the start, try a needed WARP network again after a key that does not match, with a pause, until `--start-timeout`. With
   no such option, use the limit that the start has. End with 69 and the last cause.
2. Never connect with the wrong key.

## Prove

```sh
cargo test --lib router::life::key_tests
cargo test --lib router::up
```

## Done

2026-12-29, this commit.

- `src/router/up.rs` (`KeyWait`) and `src/router/life/start.rs`: a needed network whose WARP side shows another key than the pinned
  one comes up again after a pause (the waits of an optional network), until `--start-timeout`. With no such option, the start has
  no limit, so the tries end after 60 s. Then the start ends with 69 and the last cause, not with 75.
- Each try is a whole start of the network with the device of the identity file: it registers no second device, and `pod-warp` checks
  the key as before. A certificate of a middlebox, a failure of another network and a stop signal end the start at once.
- Tests: `a_start_waits_for_the_right_key_of_warp` (7 wrong keys, then the right one, with a limit and with none: one session, one
  device), `a_key_that_stays_wrong_ends_the_start_at_its_limit` (69 near the limit of 6 s, the cause, no session; a stop signal;
  another network that fails), `a_later_try_passes_only_after_another_key_of_warp`, `the_pauses_after_another_key_end_at_the_limit`.
- Control: with no new tries, the first two fail: 69 after 1.1 s.
- Not run with the WARP service.
- Read, not run: a router and a `podnet warp` command that run try again with no end after such a failure (`Live` of `pod-warp`, the
  pool, `src/warp/tun/keep.rs`). The start of a `podnet warp` command makes one try (3 rounds of the doors) and exits 69.

# T-1019: relay connect: a full node gives exit 0 with no byte, and a session ended by SIGHUP or SIGKILL keeps its place (GitHub #1079)

**Source:** GitHub #1079, 2026-12-27.
**Category:** defect
**Milestone:** M5
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

1. A session with `--resume` whose `podnet relay connect` ends by SIGHUP or SIGKILL keeps its place in the node: it waits for a
   resume. `ssh` ends its `ProxyCommand` with SIGHUP, so each `ssh`, `scp` or `rsync` that ends early leaves one.
2. After 16 of them the node is full. Each further `relay connect` ends in 0.4 s with exit 0, no byte and no message. A script
   takes a refused session for an empty answer.

The issue expects: an exit code that is not 0 with the cause; SIGHUP handled as SIGTERM; an option for the time that the node
waits, and one for the number of sessions.

## Premise

- Measured by the reporter with `v0.4.0-beta.30`, 18 sessions ended while the target waits: SIGTERM leaves 0 places taken, SIGHUP
  and SIGKILL 16.
- Not measured: the time that a place stays taken.

## Approach

1. A refused session ends `relay connect` with a code that is not 0, and says that the node is full.
2. SIGHUP ends the session at the node, as SIGTERM does (T-962, T-964 and T-967 change the same code).
3. Add the two options to `relay node`.

## Prove

```sh
cargo test --test relay_places
```

## Done

2026-12-29, the commits that name T-1019.

- A refused session ends `relay connect` with exit 75 and the reason of the node (T-967), also at a node of `v0.4.0-beta.30`.
- An operator that a signal ends says its end first, SIGHUP as SIGTERM (T-962). A node has 64 places, not 16.
- `relay node --sessions COUNT` and `--keep SECONDS` (`src/relay_reverse/places.rs`). The log of the node says that it has no
  place, one time in a minute at most.
- `tests/relay_places.rs`: `the_places_of_a_node_and_their_time_are_options` (18 sessions for each of SIGHUP and SIGTERM at a node
  with 2 places, then SIGKILL), `the_places_of_a_plain_node_are_a_usage_error`,
  `a_burst_is_answered_or_refused_and_leaves_no_place_taken` (64 at once, at 64 and at 8 places).
- Control: `a_node_has_64_places_and_lost_operators_keep_them` with the operator of `v0.4.0-beta.30` ends with exit 0 in place
  of 75, and `each_end_of_an_operator_frees_its_place` leaves each place taken.
- The steps of the issue, a static build against a local `podrelay` `v0.98.1`: 18 sessions, then one more:

  | Node | Operator | SIGTERM | SIGHUP | SIGKILL |
  | --- | --- | --- | --- | --- |
  | beta.30 | beta.30 | exit 0, no byte | exit 0, no byte | exit 0, no byte |
  | this code | this code | answered | answered | answered (18 of 64 places taken) |
  | beta.30 | this code | answered | answered | exit 75, the node keeps 16 sessions |
  | this code, `--sessions 16 --keep 30` | this code | answered | answered | exit 75, then a place after 40 s |

- With `v0.4.0-beta.30`, SIGTERM leaves the places taken too, other than in the issue. A place was free after 610 s.
- In a burst, the last place can go while a session opens. The layer then says it as a failure of the target, and the operator
  gave exit 69. It gives 75 now (`a_node_with_no_place_is_known_by_its_words`).
- The layer counts a session after the dial of its target (`serve_admitted_by` in
  `PodUtils/podcrates:crates/pod-session/src/far.rs`), so a burst can pass `--sessions`: 10 sessions at 8 places. No place stays
  taken from it.

# T-1020: relay node: after many sessions at one time, the node closes each new session and says that it is ready

**Source:** a letter of the team that runs the leased hosts, 2026-12-29.
**Category:** defect
**Milestone:** M5
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A `relay node --resume --detach` can get stuck after many sessions start at the same moment. Then each `relay connect`
opens a resumable session and the node closes it at once. The node makes no connection to its local target. The process
runs on, `podnet ps` says ready, and the log at the normal level says nothing. `relay node --replace` repairs it.

Needed: a session that ends frees its place. A refused session gives a reason and an exit code, not a silent close. The
node says ready only when it can open a session.

## Premise

- Measured with `v0.4.0-beta.30`: 16 sessions at one time gave a stuck node. 8 at one time: 3 of 8 failed. 10 at one time:
  8 of 10 failed. Up to 6: no failure. In use, 2 of 32 nodes got stuck.
- The other nodes of the same host went on. The local target answered.
- Not known: whether the number of open sessions or of starts in a short time is the cause, and whether the node frees
  itself after some hours.
- Not read in the code. T-1019 is about places that stay taken: a relation is assumed only.

## Approach

1. Reproduce it with many sessions that start at one time against a stand-in of the relay.
2. Find what stays taken. Free it at each end of a session, also an end during the start.
3. Say a refusal in the log, and give the caller the cause and an exit code.

## Prove

```sh
cargo test --test relay_places
```

## Done

2026-12-29, with T-1019.

- The cause is the one of T-1019, not a deadlock: `ssh` ends its `ProxyCommand` with SIGHUP, the operator of `v0.4.0-beta.30`
  goes with no word to the node, and its place stays taken for 600 s. At 16 places taken, the node refuses each new session.
- Measured with `v0.4.0-beta.30`, a local `podrelay` `v0.98.1` and a real `sshd`: bursts of 4, 8 and 10 logins gave 4, 8 and 7
  sessions, and each later one failed. The node took sessions again 610 s after the last burst. 32 sessions at once that
  ended well left no place taken.
- With this code: bursts of 16, 32 and 64 logins were answered, and the next one too. With `--sessions 8` and 64 at once, 10
  were answered and 54 ended with exit 75 and the reason.
- Test: `a_burst_is_answered_or_refused_and_leaves_no_place_taken` in `tests/relay_places.rs`. The control of the taken places
  is `a_node_has_64_places_and_lost_operators_keep_them` (T-1019).
- 2026-12-29, the test `a_stop_while_a_leg_moves_or_is_lost_frees_the_place` failed two times in `ci`. Measured: an old leg stays at the
  node for 2.2 s after a move (the 2 s of `HALF_CLOSE_IDLE` in `pod-relay`), and up to 35 s when a stop meets it in its move. The node
  counts each leg in its 64. The test moves some 20 times in a second, so its old legs took all places. With a move each 8 MiB a
  session has one to three old legs, and at a relay with no byte limit it does not move. The test waits for the old legs now.


# T-1021: podnet pod: a door gives a clean end after a reset, and drops the bytes that its copy holds

**Source:** a reading of the code after T-1011, for the list of the team of #1075, 2026-12-29, point 2.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A client or a target of a door that resets its connection gives the other side a clean end. The other side can take a part
for the whole. The copy also drops the bytes that it holds, up to 64 KiB.

Needed: pass the reset on. Deliver each byte that arrived before the reset.

## Premise

- Read: `splice` in `crates/podnet-netns/src/door.rs` gives the client `OnError::Finish`, and the copy stops at the first
  error. Its buffer is `RELAY_BUFFER`.
- Read: the paths of a guest have the repair of T-1011 (`Cutoff`, `OnError::Reset`, `Far::finishes`, in
  `crates/podnet-netns/src/flows.rs`). The doors do not.
- Not measured: no test of a reset at a door ran.

## Approach

1. Write a test: each side of a door resets, with bytes in the copy. Count the bytes and read the kind of the end.
2. Give the doors the same end rule as the guest paths.

## Prove

```sh
cargo test -p podnet-netns --lib door
```

## Done

2026-12-29, this commit.

- The doors have the rule of T-1011. The target gets its reset through `direct`, or through `process` with no proxy. A client
  on TCP gets its reset after its last byte, and has 60 s for it.
- Test: `a_reset_of_one_side_of_a_door_reaches_the_other_after_the_last_byte`, both directions, with and with no
  `--client-eof-limit`. Control: with the old rule, the end is a clean one.
- The review found more cases. A kernel gives a reset one time, and a write of the door can take it: the read then gave a
  clean end (`a_reset_that_a_write_took_comes_at_the_end_of_the_bytes`, and with sockets
  `a_reset_that_a_write_took_is_not_a_clean_end`). A target that ended its side first, or the flow limit, gave a
  clean end (`a_broken_flow_gives_its_target_no_clean_end`). An answer was cut when the client sent more after it, also
  before this work (`an_answer_is_whole_when_the_client_sends_more`: 4,096 of 40,000 bytes). A peer that was gone kept a
  place for 15 min (`the_reset_of_a_lost_peer_keeps_no_place`).
- A second review of these repairs found four more: an error of TLS hid the reset, and a failed flush or shutdown dropped the
  bytes of the copy (`a_carrier_that_fails_gives_each_byte_first`). A close of the door lost what its kernel held for a
  client that sent more (`an_answer_in_the_kernel_is_whole_when_the_client_sends_more`: 24,537 of 1,000,000 bytes). A flow
  that went for a new client lost the end of its upload (`a_cut_flow_keeps_its_last_bytes`: 24,576 of 1,000,000 bytes).
- The random model of the third review found three more: the end of a TLS session ended the whole flow (the fixed seeds fail
  without the repair), the wait for the last byte ended when both sides ended
  (`the_last_byte_is_not_the_end_of_both_sides`), and a client on a unix socket got a reset after a clean end. No fixed test
  fails without the last repair: the model showed it in 3 or 4 of 12,000 random seeds.

# T-1022: podnet route: an explicit rule opens a private net, and a rule that can never count is named

**Source:** the list of the team of #1075, 2026-12-29, point 12.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

An explicit `cidr:NET=out` rule for a private net is accepted and has no effect. The only way to open one net is
`default_blocks: false`, which opens each private net, also that of the host, and lifts the check of names.

Needed: a key (`open_nets` or `rule_opens`) that opens exactly this net through a named way, with all other nets closed.
One line at the load and in `--status` for each rule that can never count.

## Premise

- Measured by the team on the candidate of `v0.4.0-beta.30`: the status shows the rule and no error, and the router refuses
  the net.
- Read by the team: in `v0.4.0-beta.30`, `--check --to` prints `reject` with the layer `policy`.
- Assumed by the team: the load of the file and `--status` say nothing.

## Approach

1. Add the key. It opens its net only. The loopback, link-local and metadata nets stay closed.
2. At the load, find each rule that a fixed deny hides, and name its line and the deny.
3. The key `rule_opens` is built with its tests on the local branch `local-b31-opens`. A safety review of 2026-12-29 found no
   direct way out for a guest, and these faults. Repair them, and let the review look again, before it lands:
   - `--check`, `--status` and the log say "opens nothing" for an open net, when a rule of a port or of one address stands
     before the opening. The words must never say less than what is open.
   - UDP to a name reaches the open net over the fallback of an optional network that resolves in its tunnel.
   - With `all`, a rule of `user_rules` opens an address that a `reject` of `rules` names.
   - Over `direct` and `process`, an open net can hold an address of the host: its services, the doors of the router and the
     published ports of other guests (T-1028).
   - A restricted guest reaches the open net by name with no `allow_cidrs`.
   - An open flow outlives its rule, and a rule that is too wide gets no line. Say both.
4. The local branch `local-b31-opens-probes` has one probe for each fault (six tests with the name `sec_*`) and a first repair of the
   first two. Each probe shows what the code does, so turn it into a test of the right behaviour with its repair.

## Prove

```sh
cargo test --lib router::guest::policy
```

## Done

2027-01-01, `974be060`, `4acf7e4d`, `aba667cf`, `62416371`, `bb367679`, `cb4af4aa`, `d8a2ca39`, `942432df`, `0b2adde4`, `378b7df0`. `rule_opens` lets a rule open one private net for a guest, and the start, `--check` and `--status` name each rule that opens, never counts or is too wide. The faults of the safety review are repaired, and the faults of addresses that came with it are T-1071 (GHSA-r5cg-77x9-rx25). Test: `a_rule_opens_its_net_and_nothing_else` and `no_rule_opens_what_always_stays_closed` (`src/router/opens/tests.rs`). Not proved: a real WireGuard far end with a resolver and a real Tailscale in a guest.

# T-1023: podnet route: a `dial_timeout` key for a guest and a network

**Source:** the list of the team of #1075, 2026-12-29, point 15.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A proxy that takes the connection and stays silent costs 30 s for each dial. No key changes the limit. A program that asks
10 dead hosts one after the other waits 5 minutes.

Needed: `dial_timeout: 8s` for a guest and for a network. 30 s stays the default.

## Premise

- Measured by the team: 30.0 s. A proxy that refuses is said after 1 ms.
- Read: `DIAL_TIMEOUT` in `src/router/guest.rs` is a constant.
- The team has a promise of this for `v0.4.0-beta.31`, of 2026-12-25.

## Approach

1. Add the key to the file and to `--add-guest`. The dial of a flow takes it.
2. Measure with a silent stand-in of a proxy.

## Prove

```sh
cargo test --test router_config
```

## Done

2026-12-29, this commit.

- `dial_timeout: 8s` is a key of a guest and of a door, and the map `dial_timeout: {NETWORK: 8s}` is for the networks
  (`src/router/dial_limit.rs`). 1 s to 30 s; another value exits 78 with the key, or 64 with `--add-guest`. The default stays
  30 s.
- The smaller key ends the dial. The key of a network is for its part of the dial, so the fallback of an optional network
  has the rest of the time of the guest. It gets the flow only when the network gives no answer to its check: a silent target
  of a network that is up gets no dial over another way.
- A flow of a group takes one member, also when its dial fails. This stays as it was.
- Measured with ways that never answer: the guest gets its RST at 1 s with `dial_timeout: 1s` of the guest or of the network,
  and no RST in 4 s with no key.
- Tests: `router::dial_limit`, `a_dial_at_its_dial_timeout_takes_the_fallback_of_a_silent_network`, and the rows of
  `route_check_exits_78_for_a_wrong_key`. Control: with keys that do nothing, and with no wait for the check, they fail.

# T-1024: podnet route: a half-closed connection of a guest can wait for ever

**Source:** the list of the team of #1075, 2026-12-29, point 4.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A package manager in a guest stood for 11 minutes on connections in CLOSE-WAIT to fake addresses. The far end had closed,
and the program saw no end. A program with no time limit of its own can wait for ever.

Needed: a test for this state (the far end closed, the program of the guest still waits), and the half-closed flows with
their age in `--status`.

## Premise

- Measured one time by another team, 2026-12-27. The version of that guest was not written down (assumed
  `v0.4.0-beta.29`).
- Assumed: that podnet is the cause. Not reproduced.

## Approach

1. Write the test: the far side sends and closes, the guest reads late or not at all, and the FIN must reach the guest.
2. Add the count of the half-closed flows and the oldest age to `--status`.
3. A fault that the test finds gets its repair here.

## Prove

```sh
cargo test --lib router::guest::half_tests
```

## Done

2026-12-30, in the commit that names T-1024.

- `guest_wire_half_close` is a table with the TCP of Linux in the guest: a direct way and a proxy, a FIN and a reset, 0 bytes to 12 MiB, and a
  guest that reads at once, late, only at the end, or goes on to send. The guest gets each byte and the end in each case. No case needed a
  repair, so the cause of the report is not found. What stays: a version before `v0.4.0-beta.31`, a program that does not read, or a far end that did not close.
- `route --status` gives the count of the half-closed flows of each guest and the seconds since the oldest end, as JSON and as text. So the next
  report can name its flow. `the_status_names_half_closed_flows` and `the_halves_have_a_count_and_an_age` hold them.

# T-1025: podnet route: change the settings of a connected guest

**Source:** the list of the team of #1075, 2026-12-29, point 8.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** L
**Status:** done

## Problem

No call changes `tailscale`, `via`, `optional` or `publish` of a guest that runs. A guest that joins or leaves a tailnet
needs a new router: 2 to 4 s with no network, and each connection ends.

Needed: `--set-guest NAME KEY=VALUE`, or a `--reload` that changes only what differs. Exit 0 when the change is in force,
64 with the key when it cannot be done live. Open flows stay.

## Premise

- Read by the team in `docs/router.md`: the control socket adds and removes guests and networks, and rotates. A reload reads
  the rules file only.
- The time with no network is from the team (about 2 to 4 s).

## Approach

1. List the keys that can change live. Apply them to new flows.
2. Refuse each other key by its name.

## Prove

```sh
cargo test --test router_control
```

## Done

2027-01-02, `14b938c1`, `b4cf4d99`, `a12a32d6`, `84cce12e`. `--set-guest` and `--reload` change a guest, the rules and the networks of a router that runs: all of a change, or nothing, also when a change meets its time limit. Each flow has the rules of before or the new ones, never both. Tests: `src/router/reload_tests.rs`, `a_reload_past_its_time_changes_nothing`, `a_reconnect_cannot_restore_a_removed_link`, each seen to fail without its repair. `tests/route_churn.rs` changed a router for 35 minutes, 12,944 rounds with four seeds, with no fault; it makes no reconnect and no on-demand network. The black-box pass found that `--reload` with no file read the file of the last reload: `a_reload_with_no_file_reads_the_file_of_the_start`.

# T-1026: relay: when one end of a session is killed, the other end learns nothing

**Source:** the list of the team of #1075, 2026-12-29, point 9.
**Category:** defect
**Milestone:** M5
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

After `kill -9` of one end of a relay session, the other end hears nothing.

Needed: the other end learns "the other end is gone" within 2 s, with an exit code of its own. An option
`--resume-wait SECONDS` sets how long a lost session is kept.

## Premise

- Measured by the team with `v0.4.0-beta.30`: more than 8 s with no word, in both directions.
- T-1019 and #1079 cover the place that a killed session keeps, not the silence at the other end.

## Approach

1. Find what the relay sends when a socket of one end closes, and what the session layer does with it.
2. Say the loss to the other end. Keep the resume for a lost link.

## Prove

```sh
cargo test --test relay_reverse
```

## Done

2027-01-01, `d6367f74`, `a3c31b4a`, `c0e33d09`, `d744f0c2`. An operator learns of a killed node in less than 2 s, a lost operator gives its place after 2 s when no place is free, and each failure has a word; after the first byte the code is 74. `--resume-wait` and `--events` are new, and no input is taken before the node says yes. Test: `an_operator_learns_that_its_node_was_killed` and `a_killed_operator_gives_its_place_and_a_cut_line_keeps_it` (`tests/relay_ways/killed.rs`). Not proved: these times over the public relay.

# T-1027: podnet route: a check that the router still passes traffic (`--alive`)

**Source:** the list of the team of #1075, 2026-12-29, point 10.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

A router that lives but passes nothing has no test. `--status` answers from the control socket and says nothing about the
guest wire or a published port.

Needed: `route --control PATH --alive [--guest NAME]`. It answers within 2 s with 0, or with 69 and the part that hangs
(wire, DNS, published port, network).

## Premise

- Read by the team: a supervisor sees only a router whose process ended.
- Assumed: that such a hang occurs. Never seen.

## Approach

1. Probe each part from inside the router, each with a limit.
2. Print each part that does not answer.

## Prove

```sh
cargo test -p podnet -j 2 --test router_alive --test router_control -- --test-threads=1
cargo test -p podnet-netns -j 2 --lib door:: -- --test-threads=1
```

## Done

2026-12-30, the commit "T-1027: Check a running router from a supervisor".

- All five supervisor tests, four control tests and 48 door tests passed on loopback. The supervisor answered
  all 20 checks with 40 open flows and one slow reader.
- Treating a timeout as success failed all eight rows of the stall table and the required-network test.
  Dropping the pump reply failed the load test. Extending the control deadline failed the slow-control test.
  Removing the old-router message failed the compatibility test. Requiring a free door slot failed the
  full-door test. All six tests passed after restoration.
- Four stalled-pump checks took 1.12 to 1.28 s. Two silent-control checks took 1.75 to 1.77 s.
  All six commands gave exit 69. The old-router test used a local HTTP server.
- The check asks the egress policy before each local connection. A policy that refuses the own ports is no fault of a
  part: `a_strict_policy_is_no_fault` fails when the refusal counts as a dead part.

# T-1028: podnet route: a guest does not reach the addresses of its own host (`block_host`)

**Source:** the list of the team of #1075, 2026-12-29, point 11.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The default blocks are fixed ranges. A service of the host at a public address of the host is open to the guest.

Needed: `block_host: true` as the default of a guest. It closes each address of the host, also an address that comes after
the start. `--status` names them.

## Premise

- Read by the team: the default blocks are fixed ranges.
- The team writes one `reject` rule for each address at the start. A later address stays open.
- T-1022 is the opposite case: one net to open.

## Approach

1. Read the addresses of the network namespace of the router, and follow each change (netlink).
2. Deny them in the policy of each guest, unless the key is `false`.

## Prove

```sh
cargo test --lib router::guest::policy
```

## Done

2026-12-30, the commits "T-1028: Block new guest flows to host addresses by default" and "T-1028: Only a full name opens the
host".

- `block_host` is `true` by default. A new TCP or UDP flow of a guest to an interface address of the router host is refused
  with the rule `host:address`. The list follows netlink events and a read each 5 s. `--status` has `host_addresses` and the
  key of each guest.
- An entry of `allow_domains` with one full name opens the host for its name and port. An entry for a whole domain does not.
- `host_addresses_apply_to_new_flows` and `guest_listener_on_host_address` fail without the check. The second one ran with a
  public address in a namespace of its own; it says so and ends when a host has no such address.
- With polling alone, a new address was in the list after 4.17 s.
# T-1029: podnet route: with `dns: fake`, a name that does not exist answers NXDOMAIN

**Source:** the list of the team of #1075, 2026-12-29, point 12.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

With `dns: fake`, each name gets an address. A name that does not exist looks like a refused connection.

Needed: after a dial that fails with "no such name", answer NXDOMAIN for that name for a short time (the team asks for
60 s).

## Premise

- Measured by the team on a build of 2026-12-25, and read in `v0.4.0-beta.30`.

## Approach

1. Keep the name with its end time when the way out says that it does not exist.
2. Answer NXDOMAIN until then.

## Prove

```sh
cargo test --lib router::guest::names
```

## Done

2026-12-30, the commits "T-1029: Return NXDOMAIN after a confirmed name failure" and "T-1029: Keep a name open when its ports
use different networks".

- After a dial that failed because the resolver said "no such name", the DNS of this guest answers NXDOMAIN for 60 s.
  `docs/router.md` lists which networks can say it.
- A timeout, a silent resolver and a refusal of a proxy add no record. A change of the way clears the records. A guest keeps
  4096 names at most.
- The five tests of `src/router/guest/absent.rs` fail without the check that they cover.
# T-1030: relay: one command that copies files and folders between two hosts, with several streams and a resume

**Source:** the list of the team of #1075, 2026-12-29, point 13.
**Category:** feature
**Milestone:** M5
**Priority:** P3
**Effort:** L
**Status:** open

## Problem

Two teams built the same copy tool beside each other (one of them: about 1,700 lines). `podnet send` packs a zip, refuses
an entry of 4 GiB or more, and has no option for streams.

Needed: `podnet relay copy A B`, or `podnet send --streams 16 --resume`. Files and folders of any size. Not interactive:
the pair and the token on stdin. Progress as JSON. Exit 75 means "try again, the part is kept".

To beat: 3 GB in 73 to 75 s (about 41 MB/s) with start and end, and 40 of 40 copies right after 5 hard kills.

## Premise

- Measured by the teams: the numbers above, and 23 to 42.7 MB/s with their own tools.
- Read by the team: `docs/transfer.md` gives no option for several streams.
- A copy also needs an end mark, because a full node gives an empty answer (T-1019).

## Approach

1. Decide the form of the command. Record it in `docs/decisions.md`.
2. Cut into parts with a checksum, over several sessions and pairs. Keep the parts for a resume.

## Prove

```sh
cargo test --test transfer_relay
```

# T-1031: relay: one stream with `--resume` reaches 15 MB/s

**Source:** the list of the team of #1075, 2026-12-29, point 14.
**Category:** measurement
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

One stream over `relay --resume` is slow, and a plain `scp` uses one stream.

Needed: 15 MB/s with one stream over the public relay, or more.

## Premise

- Measured by the team: 2.7 to 10.1 MB/s with one stream. The same pairs of hosts give 35 to 52 MB/s with 16 streams.
- Named to the team: a window of 768 KiB. podcrates measured 37 to 38 MB/s with its window (PodUtils/podcrates@T-4526) in a lab.

## Approach

1. Take the window of PodUtils/podcrates@T-4526.
2. Measure one stream over two hosts, before and after.

## Prove

```sh
cargo test --test transfer_relay
```

# T-1032: relay: an asset below 8 MB with the four relay commands

**Source:** the list of the team of #1075, 2026-12-29, point 16.
**Category:** feature
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

A host that only joins a group downloads the whole program of 55 MB. It costs 6 to 15 s of the first copy.

Needed: an asset with `relay pair`, `node`, `connect` and `stop` below 8 MB, for x86_64 and aarch64.

## Premise

- Measured by the team: 55.4 MB, and 6 to 9 s to join with the download against 2 to 5 s without.
- A sibling program of the team has 2.6 MB.
- Measured (`docs/research/podnet/relay-asset.md`): a static program for x86_64 with the relay, DERP and the shared start has
  8,164,168 bytes with fat LTO. The limit is 8 MiB (8,388,608 bytes). It uses the files of T-1047, so it comes after T-1047.

## Approach

1. Find which features give the size. Build a relay-only set.
2. Add the asset to the release set with a size limit.

## Prove

```sh
cargo test --test ci
```

# T-1033: relay: a login between two hosts below 1 s, and a pair near the node

**Source:** the list of the team of #1075, 2026-12-29, points 17 and 18.
**Category:** measurement
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

A login between two hosts takes 1.40 s. A pair that the far host makes is three to four times slower than a pair that
the source host makes, and podnet does not say so.

Needed: a login below 1 s, and a table of its parts (relay, node, layer, SSH). `relay pair --location HINT`, and a
warning when the pair is far from the node.

## Premise

- Measured by the team: 1.40 s (n=10). A pair from the far host: 4.76 s and 1.5 MB/s, against 1.40 s and 6.6 MB/s.
- The team has a promise of the parts of the time, of 2026-12-25.
- Read by the team in the relay manual: podnet has no such option. The relay offers a location hint. Not tried.

## Approach

1. Measure the parts of one login and give the table.
2. Pass the hint of the relay through `relay pair`. Warn from the node when the pair is far.

## Prove

```sh
cargo test --test relay_reverse
```

# T-1034: relay: the state of a pair for programs (`relay status NAME --json`)

**Source:** the list of the team of #1075, 2026-12-29, point 19.
**Category:** feature
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

A program asks the HTTP address of the relay by hand to learn who holds the places of a pair.

Needed: `podnet relay status NAME --json` with the places, the limit, and the age and the last byte of each session. For
the node and for the holder of the connect token.

## Premise

- The team reads one status address of the relay. The fields that the relay gives are not checked here.

## Approach

1. Print what the relay gives, and add the numbers of the node.

## Prove

```sh
cargo test --test relay_reverse
```

## Done

2027-01-01, `6d818d2a`, `d0a1503e`, `46124805`, `4e0aa79e`. `relay status --json` gives the state of the pair and of each way, with the sessions and the limit of the relay, and `components --json` says what this version can do. It does not give the age and the last byte of each session. Test: `tests/relay_ways/status.rs`. Not proved: a stopped pair with two ways says `absent` (T-1073).

# T-1035: relay: seal a session with one secret from a file (`--seal-secret-file`)

**Source:** the list of the team of #1075, 2026-12-29, point 20.
**Category:** feature
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

`--seal` needs key files on both sides before the start. For one short copy the team makes certificates with `openssl`.

Needed: `--seal-secret-file FILE` on both sides, also from a file descriptor: one secret for one pair.

## Premise

- Read by the team: `--seal` needs `--allow` at the node and `--peer` or `--allow` at the caller.

## Approach

1. Derive the keys of the seal layer from the secret. Do not put the secret in an argument or in a log.

## Prove

```sh
cargo test --test relay_reverse
```

# T-1036: relay node: options for a program that owns the node (end with the parent, ready file, log limit)

**Source:** the list of the team of #1075, 2026-12-29, point 21.
**Category:** feature
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

A program that starts a node writes about 90 lines for four things.

Needed for `relay node`: `--exit-with-parent`, `--exit-on-eof FD`, `--ready-file PATH` (as `route` has it, removed at the
end, written again when the pair or the relay changes), and `--log-max SIZE` (also for `route`).

## Premise

- Read by the team: `relay node` prints one JSON line on stdout and has none of the four. The log only grows.

## Approach

1. Take the ready file of `route`. Add the two exit options and the log limit.

## Prove

```sh
cargo test --test relay_node_json
```

## Done

2027-01-01, `a66f4baf`. `relay node` and `relay connect --listen` have `--ready-file`, `--exit-with-parent` and `--exit-on-eof`, and `--log-max` sets the log size of each instance, also of `route`. Test: `tests/relay_ways/owner.rs`. Not proved: a program of a real owner.

# T-1037: podnet route: an optional WARP network that opens at the first flow (`start: on-demand`)

**Source:** the list of the team of #1075, 2026-12-29, point 22.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

An `optional:` network is tried at the start, and each try can register a device, also when nobody uses it.

Needed: `start: on-demand`. No session and no registration before the first flow. It ends after a time with no flow. The
first flow takes the fallback, or waits 1 s at most.

## Premise

- Read by the team.
- Measured by the team: WARP is ready 0.63 to 1.01 s after a start.

## Approach

1. Keep the network closed until the policy sends a flow to it.

## Prove

```sh
cargo test --lib router::optional
```

## Done

2027-01-02, `12495a29`, `afc14361`. `start: on-demand` opens a network at its first flow, `idle` closes it again; a network that does not come up is not tried after the same time. Tests: `src/router/optional/demand_tests.rs`, `hung_starts_stop_after_the_idle_time`. Not run: real WARP with this key.

# T-1038: podnet route: `--config` takes JSON

**Source:** the list of the team of #1075, 2026-12-29, point 24.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The config file is YAML in block form, with no flow collections. A program must carry a YAML writer.

Needed: `--config` reads JSON when the first character is `{`.

## Premise

- Read by the team in `docs/router.md`. `--add-guest` takes a JSON object.

## Approach

1. Parse JSON into the same structure, with the same checks and key names.

## Prove

```sh
cargo test --test router_config
```

## Done

2027-01-01, `3f9a727b`, `0935495a`. `--config` takes a JSON object with the keys and checks of YAML. Test: `route_config_accepts_json_objects`, which failed without the repair. Not proved: the cost of the three reads of the file.

# T-1039: podnet route: the private net of a platform as an optional network, with several connections for one flow

**Source:** the list of the team of #1075, 2026-12-29, point 25.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** L
**Status:** open

## Problem

A platform gives a CONNECT proxy that reaches only the addresses of its private net. The team reaches it with a dial
program of its own, so in a guest only names work.

Needed: this proxy as an `optional:` network for that net, and several connections for one flow.

## Premise

- Measured by the team: 2.0 to 3.5 MB/s with one stream at 256 ms. To beat: 3.5 MB/s.
- The first half needs T-1022. The part with several connections had no answer.

## Approach

1. After T-1022, write the config for it and test it with a stand-in of a proxy.
2. Judge the several connections: both ends of the flow must join them. Record the answer in `docs/decisions.md`.

## Prove

```sh
cargo test --test policy_networks
```

# T-1040: docs: `docs/relay.md` gives a limit of 64 MiB that the relay does not have

**Source:** the list of the team of #1075, 2026-12-29, point 27.
**Category:** docs
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`docs/relay.md` says 64 MiB and 12 h for each session of the public relay. Two teams cut their copies into small parts
for this limit.

## Premise

- Read by the team: the relay publishes no byte cap since 2026-12-25. Not checked here.
- Read: `docs/relay.md` has the sentence in the part of `relay connect`.

## Approach

1. Read the limits that the relay publishes now. Write them with their date, also where T-087 and the cap of a budget
   depend on the number.

## Prove

```sh
cargo test --test docs
```

## Done

2026-12-29, the commit that names T-1040.

- `docs/relay.md` says that the default relay publishes no byte limit for a session. A document, with no test of its own.

# T-1041: podnet route: a reset of a guest does not cross a proxy, the relay, WARP or `wg:`

**Source:** the work on T-1011, and the list of the team of #1075, 2026-12-29, point 2.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

A program of a guest aborts its flow. Through `direct` the target gets each byte and then a reset (T-1011). Through a proxy, the
relay, WARP or `wg:` it gets each byte and then a clean end, so it can take the part for the whole. Nothing shows it.

## Premise

- Read: `TcpStream` of `pod-netstack` has `abort`, which drops the bytes that wait, and a drop, which sends a FIN. It has no
  reset after the last byte, and no count of the bytes that the peer did not acknowledge.
- Read: a proxy can drop the bytes that it still has when it gets a reset.

## Approach

1. Ask podcrates for a reset after the last byte in `pod-netstack`. Use it for WARP and `wg:`.
2. Count the flows that ended in this way with no reset for the target, and show the count in `--status`.

## Prove

```sh
cargo test --lib abort_tests
```

## Start condition

The call of `pod-netstack` is at a tag of podcrates (PodUtils/podcrates@T-4594; the version after `v0.99.0`). The count needs no condition.
What the take must do:

- `TcpStream::reset_when_sent` gives the peer each byte written before the call, and then a RST with no FIN. A dial of WARP
  gives it as `reset` of `Connected`. It is `None` for a socket of the kernel, which keeps the way of T-1011 (`Cutoff`).
- Call it in place of a shutdown: after one, the FIN can be out. The copy must write what it holds first.
- The acknowledgement is the one of the TCP of the peer, not of its program. A peer that is gone ends by the time limits.
- podcrates did not test it with a Linux peer or a real guest: measure both here.

## Done

2027-01-01, `0ff3c87f`. WARP, `wg:` and the doors pass the reset on after the last byte; each other way counts in `tcp_reset_unavailable`. Test: `a_reset_of_the_guest_crosses_a_tunnel_and_else_it_counts`, which failed without the change. WARP itself was not run.

# T-1042: podnet route: a guest loses the last bytes of a side that resets its connection

**Source:** the review of T-1011, 2026-12-29.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

A target sends its answer and then resets the connection, and the guest reads late. The guest gets a reset, but it can lose
bytes that the target had sent. The same holds for a client of a published port that resets its upload. The guest sees the
reset, so it does not take the part for the whole.

## Premise

- Measured by the review: of 10 bytes the guest got none, of 1,000,000 it got 131,070, each with a reset.
- Read: the copy ends at the failed read of the target (`flow` in `src/router/guest/tcp.rs`) or of the client (`carry` in
  `src/router/guest/publish_tcp.rs`), and the stream of the stack is aborted, which drops what waits for the guest.

## Approach

1. End the bytes at the reset (`Far::finishes`, `OnError::Reset`), and reset the guest after its last byte with the call of
   `pod-netstack` that T-1041 waits for. The flow must know which side broke.

## Prove

```sh
cargo test --lib abort_tests
```

## Start condition

The reset after the last byte of `pod-netstack` is at a tag of podcrates (`reset_when_sent`; T-1041 has what the take must do).

## Done

2027-01-01, `3cf3fd23`. A guest gets each byte of a target or a client that resets, and then the reset. Test: `a_guest_gets_each_byte_of_a_side_that_aborts_and_then_a_reset`; the control gave 0 of 300,000 bytes. A target behind WARP or `wg:` that takes no byte for 60 s still loses the rest (`docs/router.md`).

# T-1043: relay node: a lost link costs about a minute while the relay holds the old socket, and two hosts with one pair take the name from each other

**Source:** a report of a team that leases machines, 2026-12-29, with `v0.4.0-beta.30`.
**Category:** defect
**Milestone:** M5
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

1. A node lost its relay socket with no Close and connected again at once. The relay answered 409 for 19 to 60 s, because it
   still held the lost socket. No operator reached the host in that time.
2. Two hosts have a copy of one pair file. The node that starts last takes the name. The other one exits 69 after 30 s, its
   supervisor starts it again, and it takes the name back, without end.

## Premise

- Read: `pod-relay` of podcrates `v0.98.1` asks the relay with `?replace=1` for its own lost socket (`reverse/older.rs`);
  `v0.97.0`, which `v0.4.0-beta.30` has, does not. Each node of podnet goes through one call of `reverse::run` (`node` in
  `src/relay_reverse/node.rs`): `relay node` in the plain mode, with `--resume` and with `--seal`, `serve` and `git serve` with
  `--ingress relay`, `expose --via relay`, and `send --relay-pair`. podnet has no reconnect and no setting around it that keeps
  the old way.
- Read: the default relay documents `?replace=1` in its `llms.txt` (2026-12-29). Not run there.
- Measured: point 2 with two nodes with `--detach` at a local `podrelay` `v0.98.1`, 170 s: 4 and 3 times online.

## Approach

1. A test for each mode of a node, with a relay that holds the lost socket.
2. A node whose name another node took ends with 78, which has no new start.

## Prove

```sh
cargo test --test relay_held
```

## Done

2026-12-29, the commit that names T-1043.

- `src/relay_reverse/node.rs`: the class of the end after `node replaced`. `docs/relay.md` has the rule of two hosts.
- From the cut of the link to an answer of the target through a new `relay connect`, 5 cuts each. A hop between the node and a
  local `podrelay` `v0.98.1` resets the side of the node and keeps the side of the relay open. Static builds:

  | Build | Plain | Resumable layer |
  | --- | --- | --- |
  | `v0.4.0-beta.30` | 46 to 61 s | 47 to 61 s |
  | this code | 0.05 to 0.09 s | 0.10 to 0.18 s |

- Two hosts with `--detach`, 170 s: the older node was online one time and ended with 78, the newer one stayed.
- `a_node_takes_the_place_of_its_lost_socket_at_once` (plain, `--resume`, `--seal`) and
  `a_node_that_another_node_replaced_does_not_take_the_name_back`, 2 passed.
- Control: the first test fails with `v0.4.0-beta.30` (no second socket in 20 s, the 409). The second one fails without the
  repair: exit 69 in place of 78.

# T-1044: podnet route: a rules file that a writer has emptied gives no rule until the next look

**Source:** the work on T-1014, 2026-12-29.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A program writes a `rules` file in place: it empties the file, then writes it. The router can read it between the two. Each
rule is then gone, also each `reject`, until the next look at the file. A flow that a rule refuses can go out in that time.

## Premise

- Read: `RulesFile` in `crates/podnet-vnet/src/routes.rs`. The key `user_rules` waits 0.5 s for this case; `rules` does not.
- Not run.

## Approach

1. Keep the last good rules when the file is empty or shorter than before, until two looks agree, as for `user_rules`. Use
   one reader for both keys.

## Prove

```sh
cargo test -p podnet-vnet --lib routes
cargo test --lib router::rules_layers
```

## Done

2026-12-29, this commit.

- Run at the commit before: a `rules` file with two `reject` rules is emptied, and the same rules are written again. Between the two,
  the flows that the rules refuse go out: TCP and UDP of a guest, and TCP of a client of a door, to a name and to an address.
  Nothing else refuses them. The policy of a guest is another check, and it does not change.
- `crates/podnet-vnet/src/routes.rs`: a changed file counts when it stood still for 0.5 s, as for `user_rules`. The two keys have
  the same time (`SETTLE`) and the same count of the looks (`Pending`). A file that changes during the read does not count. An empty
  file counts only when an earlier look saw it too, 0.5 s or more before. A file that is deleted keeps the rules, as before. No flow
  waits longer than before.
- A start that finds the file empty has no rules to keep: it takes the first look that finds some.
- Tests: `a_rules_file_that_a_writer_empties_refuses_still` (a guest and a door), `a_file_that_a_writer_changes_keeps_its_rules`,
  `a_file_that_stands_still_counts`, `a_start_beside_a_writer_gets_the_rules`.
- Control: when a change counts at once, each of them fails. With 40 busy programs beside it, 0 of 120 runs of the first one failed.
- What stays: a program that needs more than 0.5 s between two parts of the file can still bring an empty or a short file into
  force. `docs/router.md` says to write a new file and to rename it.

# T-1045: The test of an optional process network fails at times on a busy host

**Source:** the work on T-1014, 2026-12-29.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`an_optional_process_network_needs_a_proxy_that_answers` in `tests/route_life_more.rs` fails at times beside busy programs.
`tests/commands.rs` and `tests/docs_examples.rs` still take a port that another test can get.

## Premise

- Measured: 3 of 12 runs beside busy programs, at the commit before T-1014 and after it.
- `--dns 127.0.0.1:0` (`bind_dns`) takes a free UDP port, and the TCP port of the same number can be in use: exit 69. Seen in
  2 of 9 runs of `dns_door_answers_servfail_when_the_upstream_cannot_be_reached`. Take another port then.

## Approach

1. Find the time that the test depends on, and wait for the state. Take the ports of `test_host::own_port`.

## Prove

```sh
cargo test --test route_life_more
```

## Done

2027-01-01, `637a0e74`. The test of the process network removes the proxy variables of the host. Test: `an_optional_process_network_needs_a_proxy_that_answers`. Not proved: a host that names its proxy in `/etc/environment`, where the test failed without this change and was not run with it; the other ports are T-1070.

# T-1046: A rules file that a slow program writes opens the blocked targets for that time, and the one of `podnet warp` too

**Source:** the work on T-1044, 2026-12-29.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

1. `PROGRAM > rules` empties the file at once. When the program needs more than 0.5 s, the empty file counts, and each `reject`
   of the `rules` file is gone until the program has written it.
2. `--rules-file` of `podnet warp proxy` and `podnet warp up` has the fault of T-1044: a look takes the file as it is.
3. At a start or at `--add-*`, an empty `rules` file gives no rules until the first look that finds some.

## Premise

- Read: `user_rules` refuses a file of 0 bytes for good, and a file with only a comment removes the rules. `watch` in
  `src/warp/rules.rs` looks each 2 s. Not run.

## Approach

1. Let `rules` refuse a file of 0 bytes, as `user_rules` does. This is a change for a user who clears the rules with an empty
   file: name it in the notes.
2. Use the wait of `podnet_vnet::routes` in `src/warp/rules.rs`.

## Prove

```sh
cargo test -p podnet-vnet --lib routes
```

## Done

2027-01-01, `0b55a083`. A rules file of 0 bytes is an error and the rules before it stay; a file with a comment only removes them. Test: `warp_rules_require_a_nonempty_file`, which accepted an empty file without the repair. Not proved: a writer that leaves a part of the file for more than 0.5 s.

# T-1047: relay: one name with several relays, and a change by itself when a relay is away

**Source:** a user of the team of #1075, 2026-12-29: "it will be catastrophic to lose machines or connections to the void".
**Category:** feature
**Milestone:** M5
**Priority:** P1
**Effort:** L
**Status:** done

## Problem

A pair belongs to one relay. When this relay is away, a node tries it again and again, and no new session can come in. The host
is then out of reach although it has internet. A second node with its own pair at another relay helps, but the operator must know
both names and choose between them.

Needed: one name for a host. Its node stands at two or more relays at the same time. The operator takes the first one that
answers. A running session goes on over another relay when its own one is away.

## Premise

- Read: the pair file holds one relay URL (`src/relay_reverse/pairfile.rs`), and `relay connect` takes one `--relay`. A node with
  no pair name takes the next stored pair only at the end of its pair (`next`), not when the relay does not answer.
- Read: the resumable layer keeps a session with no link for `--keep` seconds (600 when not given). A new leg goes to the same
  relay and the same name (`src/relay_reverse/legs.rs`).
- Measured with a `podrelay` that was killed and started again: after 30 s and after 150 s the node came back by itself, and the
  session went on with each line in order.
- Measured the same way with 600 s: the session ended after 600 s with exit 69, the node came back, and a new login worked.

## Approach

1. Decide the form: an operator file with several ways (a relay, a name and a token for each), and a node that holds one socket for
   each way. The pair of the relay and DERP stand side by side with no flag, and each has a switch to turn it off. The owner's
   ruling: public servers of other parties are in use by default. Record both in `docs/decisions.md` with the first commit.
2. The node: one budget of places over all ways. A way that is away does not stop the others.
3. The operator: try the ways side by side with a short head start for the first. Name each way and its cause when all fail.
4. The session: a leg on another way takes the session with the same secret. Look at what `pod-session` and `pod-relay` need, and ask
   podcrates for it.
5. `podnet doctor` or a status verb says which ways of a host answer now.

## Prove

The test of that team, by hand: a command that prints a line each second for 10 minutes and a copy of 1 GB. Drop the packets of
road 1, 2 minutes later of road 2, later leave road 3 alone, then drop all for 5 minutes, then give road 2 back. All 600 lines come
in order, exit 0, the copy is whole, and nobody typed anything.

Two local relays: kill the first one in the middle of a copy. The copy ends whole over the second one, and a new session needs
no other command. Do the same at the start, and with both relays away for a time.

```sh
cargo test --test relay_ways
```

## Done

2026-12-30, the commit "T-1047: One name with several ways: the relay and DERP side by side" and the commits after it, with podcrates
`v0.101.0`.

- `relay pair` makes a pair with the relay and a DERP server. `relay node` stands at both with one set of places, and a session of
  `relay connect` goes on over the other way. `--no-derp` and `--no-relay` turn a way off (`src/ways.rs`, `docs/relay.md`).
- By hand, on two guests, over the public relay and a public DERP server, with the `ssh` of OpenSSH: 600 lines in order and a copy of 1 GB
  with the same SHA-256, both with exit 0, while the relay was cut at 60 s, DERP at 180 s and the relay at 300 s, for 60 s each. The longest
  silence was 5.9 s. A road 3 and a time with no road were tested with stand-ins.
- With v0.4.0-beta.31 at one end: a pair of `--no-derp` and a pair of that version work in both directions. That version refuses a pair with
  two ways before it sends a byte (78).
- `cargo test --test relay_ways`: 31 tests. Two whole-file readings by others and one black-box pass gave their findings; T-1059 has the
  small ones that stay.
- Not made: a verb that says which ways of a host answer now (T-1058). podnet compares words for a stop in a 403 and for a 429 until
  podcrates has a cause for each.
# T-1048: derp: a session that ssh ends keeps its place, and the node refuses each new one after 16 of them

**Source:** a test of `podnet derp` as a second way beside the relay, 2026-12-29.
**Category:** defect
**Milestone:** M5
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

`ssh` ends its `ProxyCommand` with SIGHUP. `podnet derp connect` ends with no word to the node, and the node keeps the session for
10 minutes. A DERP node has 16 places. So the 17th login in 10 minutes fails, and each one after it. This is the fault of T-1020
in the other command. The operator says `the channel was cut before its end` and exits 69: it does not say that the node is full.

## Premise

- Measured between two machines, both directions, one login each 6 s: the first 16 sessions were good, then 31 of 31 logins failed
  until the end of the test. The log of the node: `this node keeps 16 resumable sessions: 0 with a link, 16 waiting for their client`.
- Measured: with SIGHUP ignored (`sh -c 'trap "" HUP; exec podnet derp connect TICKET'`), 40 of 40 logins are good, and
  63 of 63 in five minutes in both directions.
- Read: `src/cli/cmd/derp.rs` takes no signal. In `src/derp.rs`, `connect` drops the layer when the channel ends with an error, so an
  end of the input alone does not send the `CLOSE` of the layer.

## Approach

1. Use `Hangup` of `src/relay_reverse/hangup.rs` for `derp connect`, and let the layer send its `CLOSE` after the channel ended.
2. Give the node the 64 places, `--sessions` and `--keep` of `relay node`.
3. Name a full node, with exit 75.

## Prove

20 sessions in a row that end by SIGHUP, and the 21st is good. The test fails without the repair.

```sh
cargo test --test derp_places
```

## Done

2026-12-29, this commit.

- `derp connect` takes SIGHUP, SIGINT and SIGTERM as `relay connect` does: it says the end of its session, then ends with the
  signal. `connect` of `src/derp.rs` lets the layer end the session after the channel failed (3 s at most).
- `carry` closed the connection to the server at once, and the end of the session went with it in about a third of the ends. Now a
  link that goes still delivers its last bytes (2 s at most).
- A full node gives exit 75 with its reason, not 69 with a cut channel.
- Test: `a_client_that_a_signal_ends_frees_its_place`, the binary against the stand-in server behind TLS: 20 sessions that a signal
  ends, 16 held ones, a 17th with exit 75, and a place that comes free. Controls: with no signal handling, and with no wait
  for the layer, round 16 fails; with the close at once, 4 of 4 runs fail later.
- Measured over the public servers with `ssh` and `scp` and no wrapper: 50 of 50 sessions good, and the node kept no place.
- What stays, from the review: 16 places with no flag (T-1047). A client leaves its place taken for 10 minutes when it ends by SIGKILL,
  when the signal comes before the channel is open, and when its bytes on their way need more than 3 s. `relay connect` has a leg of
  its own for the last two (`Legs::leave`), DERP has none.

# T-1049: `vless://` with a wrong ID says `broken pipe` at times, not that the server refused the ID

**Source:** the tests before `v0.4.0-beta.31`, 2026-12-29.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The server closes the connection of a wrong ID. When the first bytes of the flow meet the closed connection, the error is
`broken pipe`. The user does not learn that the ID is wrong.

## Premise

- Measured: `vless_dialer_through_a_stand_in_server` fails in 2 of 300 runs, and in 1 full run of the library tests. The code is
  older than `v0.4.0-beta.30`.

## Approach

1. After a failed write, read what the server said (its Close) before the error goes on. Look at the crate that has the dialer
   (`pod-egress`) first.

## Prove

```sh
cargo test --lib networks::servers
```

# T-1050: The gate and `live` cannot tell a quick-tunnel service that is down from a fault of podnet

**Source:** GitHub #1080 (`live` failed two times in a row), and the dry run of `v0.4.0-beta.31`, 2026-12-29.
**Category:** release
**Milestone:** M7
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

The service of Cloudflare gave quick tunnels whose names no resolver knew. The row `way-tunnel` of the gate and `live` were red, as for a fault of podnet, so no release could go out.

## Premise

- Measured on 2026-12-29: `live` of `v0.4.0-beta.30` had ten good steps with a quick tunnel from 11:59 to 12:09 UTC. From 13:26 UTC the
  tunnels of `v0.4.0-beta.31` registered, and no resolver knew their names. At 14:38 UTC `v0.4.0-beta.30` failed in the same way in
  run 52541634108, so the fault is not of `v0.4.0-beta.31`. Six names that `curl` got from another network had no record either.
- The test machines of podnet are no place for this test: a box on their way out answers each request with HTTP 403.
- The status page of Cloudflare named no incident of it.
- The run `live` 52512738818 of the same day failed for another cause: a WARP session with no answer to a DNS query.

## Approach

1. A control: `cloudflared` asks for a quick tunnel in the same minutes. Only when its name
   does not answer either, the row or the step is NOT JUDGED.

## Prove

```sh
cargo test --test live_scripts
```

## Done

2026-12-29, this commit.

- `scripts/quick-tunnel-control.sh`, for `scripts/lab-lane.sh`, `scripts/live-step.sh` and `scripts/doc-commands.py`. The summary of the
  gate and the notes of the release name a row that is not judged. The steps of the test box have no control.
- Tests: `a_failed_quick_tunnel_is_not_judged_only_when_the_client_of_cloudflare_fails_too` (eleven cases: one is not
  judged, ten stay a failure) and `the_gate_does_not_judge_a_quick_tunnel_when_the_service_is_down`.

# T-1051: derp connect: a node that is stopped gives exit 124, and the line does not say what to do

**Source:** the QA pass of `v0.4.0-beta.31`, finding 3, 2026-12-29.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`podnet derp connect TICKET` to a stopped node ends after some 30 s with exit 124: `the node's answer to the channel's handshake did not
come within 30 s`. A script reads 124 as its own time limit. The line does not say that the node can be offline.

## Premise

- Measured: `v0.4.0-beta.30` does the same (30 s, exit 124), and `v0.4.0-beta.31` takes 33 s. No data is lost.
- `docs/relay.md` names the exit code now.

## Approach

1. Give exit 75 with the words of `relay connect` for a node that does not answer. End when each server was asked one time.

## Prove

```sh
cargo test --test derp_road
```

## Done

2027-01-01, `fa91250a`. `derp connect` to a node that does not answer exits 75 after it asked each server one time, and says how to start the node. Test: `tests/derp_road.rs`. Not proved: the time over the public DERP servers.

# T-1052: Six small faults of lines and help texts from the QA pass of `v0.4.0-beta.31`

**Source:** the QA pass of `v0.4.0-beta.31`, findings 1, 2 and 4 to 7, 2026-12-29.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

1. `relay connect --pair-file` with a path that does not exist exits 69. The table of exit codes gives 66 for a file that is missing, and
   `docs/relay.md` gives 69. `relay stop` with an unknown name also gives 69.
2. The line for a pair file of mode 0644 gives the advice `chmod 600` two times.
3. `derp connect` with a proxy that is dead prints 29 KB: the same cause for each of 97 servers. `derp node` names it once.
4. The line of an optional network that is down names its cause two times.
5. The help of `route --add-door` does not name the keys `dial_timeout`, `rate`, `quota`, `period` and `on_exhaust`.
6. The line of a full DERP node names a resume deadline and a replay buffer. `derp node` has no flag for them.

## Premise

- Each one was run two times by the QA pass.

## Approach

1. Repair each line, with one row in a table test for each. For 1, choose one exit code and change the other document.

## Prove

```sh
cargo test --test cli
```

## Done

2026-12-30, commits `e797345` to `476d795`. One commit for each fault, and each has a case that fails without it.

- A `--pair-file` that is missing gives 66. An unknown name of a pair keeps 69, for `relay connect` and `relay stop`.
- `chmod 600` stands once in a line. `derp connect` lists each cause once, and `-v` each server.
- The router gives the cause of a network that is down once, at the start and at each try.
- The help of `--add-door` has each key. `derp node` names no flag for its 16 places, because it has none.

The cases: `tests/cli/lines.rs`, `tests/derp_places.rs`, `src/relay_reverse/operator_part.rs`.

# T-1053: derp node: after some minutes with no network, no client of the old ticket finds the node

**Source:** a team that leases machines, for `podssh node`, and the same test with podnet, 2026-12-29.
**Category:** defect
**Milestone:** M5
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A DERP node whose host has no network moves down its list of servers. When the network comes back, it stays where it is then. A client
of the old ticket tries the list from its start, and gives up after 30 s. The node says that it is online, and nobody finds it.

## Premise

- Measured with the default list, the traffic of the node dropped, a login each 7 s after it:
  - 80 s: the node came back at its first server after 9 s, and 14 of 14 logins were good (two failed connections; it moves after three).
  - 240 s: the node came back at the tenth server, and 9 of 9 logins failed with exit 124 in 330 s.
  - 240 s with `--server` and the same three servers at both ends: the node came back at its first server 6 s after the network, and 21 of
    21 logins were good.
- A new start of the node takes the first server again.

## Approach

1. The node tries its first server again and again, and goes back to it. It moves only when another server answers and the first one
   does not.
2. The client asks several servers at the same time, not one after the other.
3. The status of the node says what a look from outside proved. Look at the design of one name with several ways (T-1047) first.

## Prove

```sh
cargo test --test derp_road
```

## Done

2026-12-30, the take of podcrates `v0.101.0`, whose `pod-derp` has the repair.

- The node comes back at the server of its ticket. The black-box pass of `v0.4.0-beta.32` blocked a node for 190 s: it came back at its
  first server, and `ssh` with the old ticket worked with no `--server`.
- The tests of the repair are in `PodUtils/podcrates:crates/pod-derp/tests/derp_return.rs`: `stranded_node_tries_home_before_due` and
  `a_stranded_node_tries_home_between_servers_that_hang`.
# T-1054: podnet update --rollback: a binary that its group can write is refused

**Source:** the check of the published `v0.4.0-beta.31`, 2026-12-29.
**Category:** defect
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`podnet update --rollback` exits 69 on a host with the umask 0002: `podnet.prev does not run here: podnet.prev changed after its trial run;
nothing was changed`. The kept file did run, and nobody changed it. The words send the user to a wrong cause, and the way back fails when
it is needed.

## Premise

- Measured on two hosts: mode 775 gives exit 69. Modes 755 and 700 give exit 0. After `chmod go-w podnet.prev` the rollback works.
- Measured: `v0.4.0-beta.29`, updated to `v0.4.0-beta.30`, does the same.
- Read: `Written::still` of `pod-release` (podcrates `v0.99.0`) refuses a file that its group or others can write, with the
  words for a file that changed. `keep` holds the old file with its mode, and `rollback` does not look at the mode before the trial run.

## Approach

1. The repair is in `pod-release`. Ask podcrates for it, and take it with the tag. The rollback puts a file of this user back with the
   mode masked by 0755, as an update does with the new file. A file of another user stays refused.
2. The words name the true cause: the mode, the owner or the change.

## Prove

An update with the umask 0002 and a rollback after it: exit 0, and the old version runs. Without the repair the test gives exit 69.

```sh
cargo test --test update_umask
```

## Done

2026-12-30, the take of podcrates `v0.101.0`, in `v0.4.0-beta.32`.

- An update keeps the old program in a form that a rollback takes, also with the umask 0002. The test is
  `a_binary_of_the_umask_0002_goes_back_and_forward` in `PodUtils/podcrates:crates/pod-release/src/keep/tests.rs`.
- A file that an older version kept with the mode 775 is still refused (69). The line names the command: `chmod go-w`. The black-box pass
  of `v0.4.0-beta.32` saw it.
# T-1055: demo --exit-on-verify exits 0 with an address that did not answer, and two checks call it a proof

**Source:** the release proofs and the run of `live` for `v0.4.0-beta.31`, 2026-12-29.
**Category:** defect
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`podnet demo --exit-on-verify` prints `NOT PROVED` and exits 0 when the tunnel is registered and its name has no DNS record. Checks that read
only the exit code take this for an answer of the public URL:

1. `scripts/release-short.sh --net` prints `quick tunnel: ok`. The release proofs and the build jobs run it.
2. The step `warp` of `scripts/test_in_box.sh` prints `the URL answered`. `live` runs it.
3. The steps of `live` with `demo --exit-on-verify`, and the documented commands with a quick tunnel, pass.

## Premise

- Read: `docs/cli.md` gives exit 0 for this case, because the host can be the one that does not resolve the name. The program is right.
- Measured in the release proofs of `v0.4.0-beta.31`: `NOT PROVED` and, on the next line, `quick tunnel: ok`.
- Read: the row `way-tunnel` of the gate looks for the line `verified`, and is right.

## Approach

1. One script reads the output: the URL answered, it is not judged (the client of Cloudflare fails too), or it is not proved.
2. `live-run.sh`, `release-short.sh` and the box use it. `doc-commands.py` gives no pass to a block whose URL did not answer.
3. The two documented blocks that wait for the name get its time.

## Prove

```sh
cargo test --test live_scripts
```

## Done

2026-12-29, in the commit that names T-1055.

- `scripts/quick-tunnel-proof.sh` decides. `a_check_takes_only_an_answer_of_the_public_url_for_a_proof` fails with the old `live-run.sh` and with
  the old `release-short.sh`.
- With a stand-in whose URL does not answer, the old `doc-commands.py` says pass. The new one says n.a. or FAIL.
- `podnet agent up` keeps the word `unverified` of each exposed port, so its documented block does not pass either.
- The control takes no variable: not its time, not its client, not the file of its answer. The tests have a clock of their own.
- `live-run.sh` starts no control, because a step can still hold the way of the host closed. `live-step.sh` starts it after the step.
- `get-cloudflared.sh` has a pinned file for ARM64 too: a release job runs there.
- The two negative controls of the box fail when a tunnel came up, also when its name has no record.
- Not run: the new branches of the box. They need the runner of `live`.
# T-1056: relay pair: a relay that limits new pairs gives exit 69, not 75

**Source:** the check of `docs/relay.md` against the limits that the relay publishes, 2026-12-29.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`podnet relay pair` exits 69 when the relay answers 429. `docs/exit-codes.md` gives 75 for a relay that limits requests: the same command
soon can work. A program that reads 69 takes another way for no reason.

## Premise

- Read: the command gave each failure of `relay_reverse::pair` the class of 69.

## Approach

1. `relay_reverse::pair` gives the class: 75 for a 429, 69 for each other failure, 68 for a name that does not resolve.
2. `docs/relay.md` names the limit of 120 requests a minute and the requests that count.

## Prove

```sh
cargo test -p podnet --lib relay_reverse::tests
```

## Done

2026-12-29, in the commit that names T-1056. The table of `a_pair_that_did_not_reach_the_relay_does_not_say_refused` holds the case. With the
class of before, it fails: 69, not 75.

# T-1057: relay: 16 uploads at one time into one node are slower in all than 4

**Source:** a measurement for a team that copies 100 GB into its machines, 2026-12-29.
**Category:** measurement
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

More copies at one time into one node of `podnet relay node` give less in all. A user who starts more of them waits longer.

## Premise

- Measured with `v0.4.0-beta.31` at both ends over the default relay, `--resume`, uploads of 48 MiB from one host into one node: 4 at one time give 26.9
  and 17.3 MiB/s in all, 8 give 19.4, and 16 give 12.2 and 8.5. One upload of 64 MiB gives 14.5.
- Measured: 65 of 65 copies are whole, and no session lost its leg.
- Read: each `relay connect` has a window of its own (6 MiB at most) and follows its own way. Separate commands share nothing.

## Approach

1. Find what holds it: the queue of the relay for one node, the pace of each sender, or the processors of the two hosts. Measure with 16 hosts too.
2. Then decide: a pace that knows of the other sessions of the node (the node can say it), or a line in `docs/relay.md`.

## Prove

By hand, this command 16 times at one time against a node whose target counts the bytes, then 4 times. The 16 give at least as much in all.

```sh
podnet relay connect --pair-file operator.json --resume < copy.bin
```

# T-1058: relay: a verb that says which ways of a host answer now

**Source:** the approach of T-1047, step 5.
**Category:** feature
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

A host has two ways. A user learns that one of them is away only from the log of the node, or when the other one is away too.

## Premise

- Read: the ready document of `relay node --json` has `ways` with `up`, as it was at the start. `podnet status` does not ask a way.

## Approach

1. `podnet relay status NAME` (or `--pair-file PATH`) asks each way for the node, and prints one line for each. Join it with T-1034.

## Prove

```sh
cargo test --test relay_ways
```

## Done

2027-01-01, `6d818d2a`. `podnet relay status` asks each way for the node and gives one state for each. Test: `tests/relay_ways/status.rs`. Not proved: a stopped pair with two ways (T-1073).

# T-1059: relay: the small findings of the readings of the several ways

**Source:** the second reading and the black-box pass of `v0.4.0-beta.32`, 2026-12-30.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

1. When the next pair takes over, a running operator reads that the node "was likely restarted". The node did not restart.
2. While the relay is away, the node writes a line for each try, some 120 in an hour.
3. `relay node --plain` for a pair with two ways says "each operator needs --plain". Such an operator exits 64: it needs a pair of
   `relay pair --plain`.
4. A cut token text gives "invalid base64url" with no next step.
5. `relay connect --token-file` reads a file that others can read, with no word. `--pair-file` refuses it.
6. A refused proxy is named four times, and a 429 gives two pieces of advice.
7. An operator whose target ended, and whose input is still open, does not hear the stop of the pair. It waits for the time of `--keep`.
8. The new release refuses nothing here, but v0.4.0-beta.31 reads an operator file with two ways as "no operator's part of a pair".

## Premise

- Each one was seen with the binary by the reader that reported it. 1 and 3 each time, 2 in one run of 210 s.

## Approach

1. One line for each cause, with the next step.
2. The first failure of a way and its return, and one line each hour between them.

## Prove

```sh
cargo test --test relay_ways
```

## Done

2027-01-01, `6225d17f`, `26bbde6a`. Each finding 1 to 7 has one line with the next step, and the line about an open token file is a line of the log. Test: `each_cause_has_one_line_and_its_step`, which failed without the repair. Not proved: finding 8, which only the older program can change.

# T-1060: relay: a login to a pair with two ways takes 0.1 s more than in `v0.4.0-beta.31`

**Source:** the measurement before `v0.4.0-beta.32`, 2026-12-30. The owner's order is no loss of speed.
**Category:** defect
**Milestone:** M5
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A pair with two ways is the default, and its sessions are sealed. The handshake of the channel starts after the opening of the layer, so a
session needs one round trip more before its first byte.

## Premise

- Measured with the release code, 25 logins by `ssh` for each, in turn, two guests, the public relay. Medians: `v0.4.0-beta.31` 0.79 s, a
  pair with two ways 0.89 s, a pair of `--no-derp` 0.76 s.
- Download and upload are equal to `v0.4.0-beta.31`.

## Approach

1. podcrates: the first message of the channel goes with the opening of the layer. It is the first point of `v0.102.0`. It needs a look at
   replay, and at what a peer without a proof can cause.
2. podnet alone, before that: find what the start of a session waits for (the race of the ways, the greeting, the target), and do two steps
   at the same time where one does not need the other.

## Prove

By hand, 25 logins for each version in turn. The median of a pair with two ways is at or below 0.79 s, on the path where `v0.4.0-beta.31`
has 0.79 s.

```sh
cargo test --test relay_ways
```

## Done

2027-01-01, `b28e9b72`, `6de16852`, `ec06af14`, `5c3be5c4`, `81540498`, `0d777912`, `57cf6471`, `a79dc446`, `16d6c17a`, `4fa0f5b9`, `b9bf8753`. A login to a pair with two ways takes 1.33 s, as a login with one way of `v0.4.0-beta.31` does; `v0.4.0-beta.32` took 1.49 s (medians of 25 logins in turn). Test: `a_login_takes_three_round_trips_after_the_dial`. Not proved: other paths than the one of the measurement.

# T-1061: release: two files of a release have no line in `SHA256SUMS`

**Source:** the files of `v0.4.0-beta.32`, 2026-12-31. podssh has the same gap and its own entry for it.
**Category:** release
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

`THIRD-PARTY-LICENSES.md` and `provenance.sigstore.json` are files of the release, but `SHA256SUMS` does not name them. A user who checks
all files with `sha256sum -c` gets no word about these two. The signature of `SHA256SUMS` does not cover them.

## Premise

- Compared: the release has 18 files, `SHA256SUMS` has 14 lines. The other two files with no line are `SHA256SUMS` and its own signature
  bundle, which cannot be in it.
- Read: `.github/workflows/release.yml` writes `SHA256SUMS` before it makes the provenance. `release-index.json` names each file of
  `SHA256SUMS` but itself, and `release-proofs.yml` counts the lines.

## Approach

1. Agree on one form with podssh: the same files, the same order of the steps.
2. Make the provenance of the binaries before `SHA256SUMS`. Then write the lines of both files, and name both in `release-index.json`.
3. `release-proofs.yml` accepts the older releases without the two lines, and asks for them from `v0.4.0-beta.33` on.
4. Check that `podnet update` and the installer of `v0.4.0-beta.32` read the longer `SHA256SUMS`.

## Prove

By hand: a dry run of `release.yml`, then `release-proofs.yml` on the published release. Each file but `SHA256SUMS` and
`SHA256SUMS.sigstore.json` has its line.

```sh
python3 -I scripts/check-install.py
```

## Done

2027-01-01, `aeead674`, in `v0.4.0-beta.34`. `SHA256SUMS` has 16 lines for 18 files: each file but itself and its signature bundle. The release run checked it
before the publish, and the proofs run 53143026515 is green. `podnet update` of `v0.4.0-beta.32` and the installer of `v0.4.0-beta.34` read the longer list: both
installed the published binary. The installer of `v0.4.0-beta.32` was not run.

# T-1062: docs: one machine and many clients over one pair

**Source:** the questions of a team that puts one machine behind the relay for many clients, 2026-12-30.
**Category:** docs
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`docs/relay.md` has no part for one machine that many clients reach with stock `ssh`. A user must find four things alone: the lines of
`~/.ssh/config`, the client for Windows, how to take one client back, and how a pair moves to a new machine.

## Premise

- Measured with `v0.4.0-beta.31` on three hosts: `ssh`, `scp`, `sftp` and `rsync` through one pair, and the move of a pair to a new
  machine with 47 logins and no failure.
- podnet has no Windows program. `podssh operator NAME --no-e2e --pair-file FILE` of podssh is the client there. Measured on Linux, not
  on Windows.

## Approach

1. Add one part to `docs/relay.md`: the host, a Linux client, a Windows client, the end of one client, the move of a pair.
2. Say that a client that lost its SSH key still has the connect token, and that a new pair takes that right back.

## Prove

By hand: each command of the part, on two hosts.

```sh
python3 scripts/doc-commands.py --check
```

# T-1063: warp down: after a killed `warp tun`, the resolver file of a network namespace keeps the address of the tunnel

**Source:** a run of the ignored tests of `tests/warp_tun.rs`, 2026-12-30.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

After a kill of `podnet warp tun`, `podnet warp down` left `1.1.1.1` in the resolver file of the namespace. It must put the old address back
(T-974).

## Premise

- Seen one time, on a guest, with the code of the local branch `local-set-warp`. The same tests passed for T-974. Not run again on `main`,
  so the cause can be the branch, the guest or the program.

## Approach

1. Run the test on `main` as root, 10 times. When it fails there, find who writes the file last.

## Prove

```sh
cargo test --test warp_tun -- --ignored
```

# T-1064: podnet route: the status names the way in use, an event comes at each change, and `fallback: reject` (TOOL-120)

**Source:** the ask TOOL-120 of the team of ToolKit's `dot_bridge`.
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

A program cannot learn which way a guest or a network uses now, or when it changes. An optional network that is away takes its fallback, and no key refuses the flows.

## Premise

- The ask of the team.

## Approach

1. The way in the status, the ready file and `ps --json`.
2. `--events` for each change.
3. `fallback: reject` refuses each flow while the network is away.

## Prove

```sh
cargo test -p podnet --test route_way
```

## Done

2027-01-01, `dcc736ce`, `9c519461`, `689cfdc9`, `369bb7b5`, `e342e702`. The status, the ready file and `ps --json` give `way` for each guest and network, `--events` gives each change, and `fallback: reject` refuses each flow while the network is away. Test: `tests/route_way.rs`. Not proved: a real far end over WireGuard or TURN.

# T-1065: relay: a pair file `NAME.json` that a user wrote is not found

**Source:** a user's finding of 31 December 2026.
**Category:** defect
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

No command finds a pair file with the name `NAME.json` by the name of the pair.

## Premise

- Read in the code: `v0.4.0-beta.31` did not read this name either.

## Approach

1. Read `NAME.json` after `pair-NAME.json`.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

## Done

2027-01-01, `f3e3cbb8`. Each command reads `NAME.json` after `pair-NAME.json`. Test: `each_command_finds_a_pair_file_with_no_prefix`, which failed without the repair. Not proved: an autostart entry on a real host.

# T-1066: live: a public server that refuses the address of WARP fails the step and hides the steps after it

**Source:** run 52957295236 of `live.yml`.
**Category:** defect
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A public server of a measurement refuses the address of WARP (HTTP 403 with a challenge page). The step fails and hides the steps after it.

## Premise

- Read: the run above.

## Approach

1. Take another server. When each one refuses, do not judge the rate.
2. Done: `07c78a83`. It stays not done until a run of `live.yml` is green.

## Prove

```sh
cargo test -p podnet --test live_scripts
```

## Done

2027-01-01, `07c78a83`. A server that refuses the address of WARP gives another server or "not judged", and the other steps run. Test: `a_page_for_a_browser_is_no_result_of_podnet`, which failed without the repair; the live runs 53116720883 and 53122206146 were green. Not proved: a run in which each server refuses.

# T-1067: warp: one download through the tunnel has 10 MB/s where the direct way has 42 to 60

**Source:** the measurements of the team of ToolKit's `dot_bridge`, 2026-12-31.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** partial

## Problem

One flow through WARP is 4 to 5 times slower than the direct way. Needed: one flow of about 50 MB/s, and 16 flows not slower than the direct way.

## Premise

Measured by the team with `v0.4.0-beta.32`, one guest, `warp:lanes=4`.

| Measure | direct | WARP |
| --- | --- | --- |
| 25 MB, one flow | 41.6 MB/s | 9.7 MB/s |
| 1 GB, one flow | 53 and 63 MB/s | 10.7 MB/s |
| 1 GB, 4 ranges | 55 to 60 MB/s | 31 MB/s |
| 1 GB, 16 ranges | 46 to 58 MB/s | 37.5 MB/s |

The cause is not known.

## Approach

1. Find the limit of one flow: the window, the lane and the session.
2. Repair it in the crate that holds it or in podnet.
3. Done so far: the TCP buffer of a flow is 1 MiB (`475ad591`, in `v0.4.0-beta.35`): 15.5 MB/s in place of 12.4 over the relay. Measured 2027-01-01 from two places: one flow through WARP
   has 17 to 23 MB/s at most, with the official client and the TCP of the Linux kernel too: the edge carries about 16,000 packets a second for one flow, and it offers a
   segment of 1,107 bytes in more than half of the sessions. Open: an MTU of 1500 over HTTP/2, a session with a large segment, a buffer that grows with the path.

## Prove

```sh
# By hand: one flow of 25 MB and of 1 GB through WARP and direct.
cargo test -p podnet --test warp_routes
```

# T-1068: relay: the exit codes of the commands that carry stdin and stdout

**Source:** the work on the relay commands for programs, 2026-12-31.
**Category:** feature
**Milestone:** M5
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

A program cannot tell from the exit code of such a command why it ended, and whether a retry is safe.

## Premise

- The rule is a call of the session.

## Approach

1. A code by cause only before the first byte moved, then 74.
2. One machine word for each cause.
3. The work is on the local branch `local-33-programs`.

## Prove

```sh
cargo test -p podnet --test exit_contract
```

## Done

2027-01-01, `d6367f74`, `a3c31b4a`, `d744f0c2`. A command that carries a session on stdin and stdout gives the code of its cause only while no byte moved, then 74, and one word names the cause. Test: `each_failure_of_a_session_has_its_word` and `connect_stdio_has_74_after_a_byte`. Not proved: each cause against the public relay.

# T-1069: podnet route: two TCP doors at `0.0.0.0:PORT` and `127.0.0.1:PORT` pass the file check and fail at the bind

**Source:** the second reading of the repairs of `route`, 2026-12-31.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The two doors pass `--check`. The start exits 69.

## Premise

- Measured on Linux in the second reading.

## Approach

1. Refuse a wildcard address that covers another address of the same family, protocol and port (78).

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1070: tests: some tests take a port that another test or program can get

**Source:** the Premise of T-1045.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`tests/commands.rs` and `tests/docs_examples.rs` close a free port before podnet takes it. `--dns 127.0.0.1:0` can get a UDP port whose TCP port is in use.

## Premise

- Measured before T-1045: 2 of 9 runs of one DNS test failed by this.

## Approach

1. Take the ports of `test_host::own_port`.
2. With port 0, take another port when the TCP port is in use.

## Prove

```sh
cargo test -p podnet --test commands
```

# T-1071: route, pod: the rules of addresses do not hold for an address that comes as a name (GHSA-r5cg-77x9-rx25)

**Source:** the safety review of T-1022, and the advisory GHSA-r5cg-77x9-rx25.
**Category:** defect
**Milestone:** M6
**Priority:** P0
**Effort:** M
**Status:** done

## Problem

A guest, a client of a door or a client of `podnet pod --serve` gives an address as a name, in one of its spellings, or a name whose record is such an address. The rules of addresses do not match, and the flow goes to the address.

## Premise

- The advisory has each case and the versions: `v0.4.0-beta.4` to `v0.4.0-beta.32`, by case.

## Approach

1. Read such a name as its address, and refuse another spelling, also in a rule.
2. Check the address of each name that podnet looks up before the dial.
3. Name each way that resolves at its far end.

## Prove

```sh
cargo test -p podnet --lib router::
```

## Done

2027-01-01, `4acf7e4d`, `aba667cf`, `62416371`, `bb367679`, `cb4af4aa`, `d8a2ca39`, `0b2adde4`, `378b7df0`. An address that comes as a name meets the rules of addresses, another spelling is refused, and so is the address of a looked-up name that a `reject` matches; released in `v0.4.0-beta.34`. Test: `a_rule_of_a_net_holds_for_each_spelling` and `a_reject_of_a_net_holds_for_a_name_of_a_guest`. Not proved: this record has no run of the tests on the code before the repairs, and no rule of addresses holds for a name that a far end resolves.

# T-1072: route: a door asks the resolver of the host for the name in a UDP datagram (GHSA-5ww8-gp2q-fm7p)

**Source:** the advisory GHSA-5ww8-gp2q-fm7p.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

A door of a network with the fallback `reject` asks the resolver of the host for the name in a UDP datagram. That resolver learns the names that the client uses.

## Premise

- Run on `v0.4.0-beta.31` and `v0.4.0-beta.32`; `v0.4.0-beta.30` has the same code, read and not run.

## Approach

1. The way of the door resolves the name.

## Prove

```sh
cargo test -p podnet --lib router::
```

## Done

2027-01-01, `cf875cff`, `1bb3147a`, `1f6fcd06`. Each door resolves the name of a datagram on its way, and the resolver of the host stays only for a way with none; released in `v0.4.0-beta.34`. Test: `a_door_that_can_refuse_asks_this_host_for_no_name` and `a_name_in_a_datagram_resolves_on_the_way`. Not proved: a real WireGuard far end with a resolver.

# T-1073: relay status: a stopped pair with two ways says `absent`

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

For a stopped pair with two ways, `relay status` says `absent` (75) and not `over` (78). A program that waits for the node does not stop.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1074: relay: log lines of level INFO come before the JSON failure line

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

With `--json`, lines of level INFO stand before the line of the failure.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1075: relay: a second node that waits for the lock of the pair says nothing

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

A second node for one pair waits for the lock with no line.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1076: route: `CONNECT a b:18080` closes with no 403

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

A door closes a CONNECT line with a space in the host, and gives no 403.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --lib router::
```

# T-1077: relay: a hint about `--resume` comes before the refusal of a wrong token

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

With a wrong token, a hint about `--resume` stands before the refusal.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1078: route: some errors of a config value name no line

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

Some errors of a value of the config file give no line.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1079: route --check-bind: three cases of a unix path are judged wrong

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

Three cases: an absolute link inside a container (`openat2` with `RESOLVE_IN_ROOT`), a container with the network of the host, and a deleted directory while tests run in parallel.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --lib router::life
```

# T-1080: warp nc: a dial that fails ends with no word

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`warp nc` whose dial fails ends with no line.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test warp_stand_in
```

# T-1081: relay: the choice of the nearest DERP server asks twice

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The choice of the nearest server (`src/derp/near.rs`) asks twice.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1082: build: the short table of relocations is not tried on an old kernel

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** measurement
**Milestone:** M9
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The x86_64 program has the short table of relocations (RELR). It was not run on a real old kernel.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
# By hand: run the release program on an old kernel.
cargo test -p podnet --test signals
```

# T-1083: pod: `-r` direct refuses a name at `0.0.0.0`, and the cause is not known

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

A run of `podnet pod -r` with a `direct` rule refused a name whose address is `0.0.0.0`. This is the safe result. The code that refuses it was not found, so no test holds it.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Find the check that refuses it, and hold it with a test.

## Prove

```sh
cargo test -p podnet --test pod_seccomp
```

# T-1084: route: a `domain:` rule that no reader takes as an address loads and never matches

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`domain:10.1.2.+3` loads and never matches.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1085: relay: `--exit-on-eof` on a descriptor that is at its end from the start gives 143

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

The command ends with 143 in this case.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1086: tests: the lab row `bench-no-name` needs more time than the DNS of the lab

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** chore
**Milestone:** M7
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

The row needs more than the 5 s that the DNS of the lab takes.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
sh scripts/lab-lane.sh
```

## Done

2027-01-02, `2dd8c60c`. The row `bench-no-name` of `scripts/lab-errors.sh` waits 25 s for the DNS of the lab, not 5 s. Before, it failed in two labs of the run 53231150211, and one time for `v0.4.0-beta.34`.

# T-1087: ci: the job `test` needs about 45 of its 75 minutes

**Source:** the readings and the black-box pass of `v0.4.0-beta.33` and `v0.4.0-beta.34`, 2027-01-01.
**Category:** chore
**Milestone:** M7
**Priority:** P2
**Effort:** S
**Status:** open

## Problem

`relay_ways` runs for 11 minutes, one test after the other.

## Premise

- Seen or read on 2027-01-01. Not looked at further.

## Approach

1. Reproduce it, then repair it with a test.

## Prove

```sh
cargo test -p podnet --test relay_ways
```

# T-1088: warp over a relay: a relay session that ends costs no gap that a user feels

**Source:** the word of the owner of 2027-01-01 (WARP over a relay for everyone; ToolKit may make WARP its default).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** open

## Problem

The relay session of a guest ends: the limit of 12 h, a restart, a close 1012 or 1013, a 429. The flows must stay, or dial again with no gap that a user feels.

## Premise

- Not proved on 2027-01-01.

## Approach

1. Prove it against an own relay. Use a public relay for one small check only.

## Prove

```sh
cargo test -p podnet --test warp_routes
```

# T-1089: warp over a relay: a relay that is full or away gives a word and the next relay

**Source:** the word of the owner of 2027-01-01 (WARP over a relay for everyone; ToolKit may make WARP its default).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** open

## Problem

A relay is full or away. The user must read one word, podnet must take the next relay of the list, and guests must be spread over the relays.

## Premise

- Not proved on 2027-01-01.

## Approach

1. Prove it with stand-ins.
2. A relay that is not yet in the list comes with the pool of podcrates.

## Prove

```sh
cargo test -p podnet --test warp_routes
```

# T-1090: warp over a relay: few connections for each guest

**Source:** the word of the owner of 2027-01-01 (WARP over a relay for everyone; ToolKit may make WARP its default).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** open

## Problem

The relay takes 1024 connections for one address. Each guest must use few of them.

## Premise

- Not proved on 2027-01-01.

## Approach

1. Prove it against an own relay. Use a public relay for one small check only.

## Prove

```sh
cargo test -p podnet --test warp_routes
```

# T-1091: warp over a relay: `way` names the relay

**Source:** the word of the owner of 2027-01-01 (WARP over a relay for everyone; ToolKit may make WARP its default).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** open

## Problem

The key `way` of the status does not name the relay that carries the flows.

## Premise

- Not proved on 2027-01-01.

## Approach

1. Prove it against an own relay. Use a public relay for one small check only.

## Prove

```sh
cargo test -p podnet --test warp_routes
```

# T-1092: warp over a relay: one flow of 30 MB/s or more

**Source:** the word of the owner of 2027-01-01 (WARP over a relay for everyone; ToolKit may make WARP its default).
**Category:** feature
**Milestone:** M6
**Priority:** P1
**Effort:** M
**Status:** open

## Problem

One flow through a relay must reach 30 MB/s or more.

## Premise

- Not proved on 2027-01-01.

## Approach

1. Take the speed work of podcrates `v0.103.0`.
2. Measure on an own relay.

## Prove

```sh
cargo test -p podnet --test warp_routes
```

# T-1093: route: a strict form for the names that a far end resolves

**Source:** the plan of `v0.4.0-beta.35`, 2027-01-01.
**Category:** feature
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** open

## Problem

A proxy that takes names resolves them, so no rule of addresses holds for them. Needed: look the name up by DoH through the proxy, check the address, and send the address. Some proxies refuse a bare address, so one key for each network says `refuse` or `check`.

## Premise

- The cost of the lookup is not measured.

## Approach

1. Add the key.
2. Measure the cost.

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1094: release: a compressed file of the program

**Source:** the plan of `v0.4.0-beta.35`, 2027-01-01.
**Category:** release
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

A release has no compressed file of the program.

## Premise

- Not looked at.

## Approach

1. Add the file, with its line in `SHA256SUMS`.

## Prove

```sh
python3 -I scripts/check-install.py
```

# T-1095: route: a home PC as the way out, with WARP as the second way

**Source:** the wishes of a team of users, 2027-01-01.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

A user wants a home PC as the way out of a guest, and WARP when the PC is away.

## Premise

- The words of the team. Not looked at.

## Approach

1. Write what the present keys can do, then build what is missing.

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1096: route: ways by name

**Source:** the wishes of a team of users, 2027-01-01.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

A user wants to choose a way by a name.

## Premise

- The words of the team. Not looked at.

## Approach

1. Write what the present keys can do, then build what is missing.

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1097: route: live rules by name, with a log

**Source:** the wishes of a team of users, 2027-01-01.
**Category:** feature
**Milestone:** M6
**Priority:** P3
**Effort:** M
**Status:** open

## Problem

A user wants to change rules by name while the router runs, and to read a log of it.

## Premise

- The words of the team. Not looked at.

## Approach

1. Write what the present keys can do, then build what is missing.

## Prove

```sh
cargo test -p podnet --test router_config
```

# T-1098: live: the check of the download fails while a tag has no release

**Source:** GitHub #1081 (`live` failed two times in a row), 2027-01-01.
**Category:** defect
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

`live` runs the command of `docs/install.md` that checks the downloaded files. Its set-up takes the first tag of the feed of the releases. The feed also
lists a tag that has no release. Then the download gives 404, and the run is red with no fault of podnet.

## Premise

- Seen: `live` 53137175152 failed in this block only, with exit 22 of `curl`, before the release of the tag was out.

## Approach

1. Take the newest tag of the feed that has `SHA256SUMS`.

## Prove

```sh
cargo test -p podnet --test live_scripts
```

## Done

2027-01-01, the commit of this entry. The set-up takes the newest tag whose `SHA256SUMS` exists. Test:
`the_check_of_the_download_takes_the_newest_tag_that_has_files`, which failed with exit 22 on the set-up before. `live` 53161809874 passed on `main` after the release.

# T-1099: route: `wg:FILE` sends each handshake of a start from one UDP port

**Source:** the measurements for `v0.4.0-beta.35`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`src/networks/wg.rs` (`handshake`) makes three tries from one port. A way that drops the datagrams of that port gives no start in 15 s.

## Premise

- Measured 2027-01-01 with WARP over WireGuard: 6 of 60 starts from one port failed, 0 of 60 with a new port for each try (`connect_over` of `pod-warp`).

## Approach

1. Take a new port for each later try, as `pod-warp` does.

## Prove

```sh
cargo test -p podnet --lib networks::wg
```

# T-1100: warp: an idle session wakes the processor 27 times a second

**Source:** the measurements for `v0.4.0-beta.35`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** open

## Problem

An idle WARP session with one lane takes 14 s of processor time for each hour. Timers of 1 to 98 ms end with no work.

## Premise

- Measured 2027-01-01 on two machines: 26.6 context switches a second with one lane, 38 with two; 637 of 760 system calls are waits that end by their time.

## Approach

1. Find the owner of each timer, and wait for an event in place of a time.

## Prove

```sh
cargo test -p podnet --lib warp::
```

# T-1101: warp: a way that loses packets is much slower than with the TCP of the Linux kernel

**Source:** the measurements for `v0.4.0-beta.35`, 2027-01-01.
**Category:** defect
**Milestone:** M6
**Priority:** P2
**Effort:** M
**Status:** open

## Problem

On a host whose UDP is held to about 2.3 MB/s, WARP over WireGuard and over HTTP/3 gives 0.1 MB/s in podnet and 2.3 MB/s in the kernel.

## Premise

- Measured 2027-01-01, four rounds. By reading: the stack sends one SACK range in an ACK.

## Approach

1. Repair the stack in PodUtils/podcrates (`pod-netstack`), and measure against the kernel at 0.1, 1 and 3 per cent loss.

## Prove

```sh
cargo test -p podnet --lib warp::
```

# T-1102: tests: one test of the router asks for a host that is silent

**Source:** the measurements for `v0.4.0-beta.35`, 2027-01-01.
**Category:** chore
**Milestone:** M5
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

`an_optional_process_network_needs_a_proxy_that_answers` fails on a host that refuses a connection to `192.0.2.1` at once.

## Premise

- Seen 2027-01-01 on two machines, also on `main`.

## Approach

1. Use a target of the test itself.

## Prove

```sh
cargo test -p podnet --test route_life_more
```

# T-1103: warp: `warp run` can leave a file of the names in the directory for temporary files

**Source:** the black-box pass of `v0.4.0-beta.35`, 2027-01-02.
**Category:** defect
**Milestone:** M6
**Priority:** P3
**Effort:** S
**Status:** open

## Problem

After `podnet warp run` a file `podnet-netns-raw-resolv-*.conf` stays in `/tmp`.

## Premise

- Seen on 2027-01-02 on one host: one new file, and older ones beside it. Which end of the command leaves it is not known.

## Approach

1. Find the end that leaves the file, and remove it there. Remove old files that no process of podnet has.

## Prove

```sh
cargo test -p podnet-netns
```
