# Progress

`TODO/INDEX.md` holds 636 entries: 5 open, 6 partial, 23 blocked, 602 done.

## State

- Repository: `PodUtils/podnet` (GitHub redirects `Azathothas/cfrs`; T-021). Linux only, 0BSD. Betas are
  allowed, and nothing goes to crates.io (`docs/decisions.md`, 2026-11-09).
- Newest release: `v0.4.0-beta.21` (tag at `3d04883`; notes in `docs/releases/`; hand-off in COORD-143 #801). `main`
  holds more since then: MASQUE `QUIC-1` to `QUIC-5` (T-367), the third-party roads and the `status` dependency count
  (T-368, part), `warp proxy --l4` with the Stream 0 `cf-connect-ip` bootstrap (T-002), TLS ECH (T-004,
  `--ech`, `--ech-grease`), the closed `WarpAccount` paid types (T-210), NetBird on a proxy-only host (T-247), the
  live bench against `cloudflared` (T-221) and the hermetic client capture rig (`docs/capture-rig.md`).
- Shared crates: podnet takes the `pod-*` crates of `PodUtils/podcrates` by the tag `v0.86.0` (T-612): `pod-todo`,
  `pod-core`, `pod-tls`, `pod-proxy`, `pod-dns`, `pod-services`, `pod-ws`, `pod-quic`, `pod-hold`, `pod-wg`,
  `pod-netstack`, `pod-relay`, `pod-identity`, `pod-session`, `pod-e2e`, `pod-link`, `pod-turn`, `pod-devtunnel`,
  `pod-warp`, `pod-wormhole` (the transfer), `pod-extract`, `pod-manual`, `pod-cloudflare`, `pod-cover`, `pod-harness`,
  `pod-offline`, `pod-shape`, `pod-egress`, `pod-derp`, `pod-acme`, `pod-natprobe`, `pod-release` (T-494,
  `podnet update`), `pod-testkit`, and `pod-sidecar` (optional, feature `sidecar`). `pod-ts` does not exist in
  podcrates (T-123, T-124).
- Frozen code: a file that a block `repo PodUtils/podnet` of `crates/*/SOURCES` in podcrates names with no `taken` line
  takes fixes only, each as a COORD issue `(to podcrates)`. Two blocks are open: `crates/podnet-netns/src/socks.rs`
  (`pod-proxy`) and `crates/podnet-core/src/autostart.rs` (`pod-unit`). Run `sh scripts/agent/podcrates.sh` for the
  state at the time of the session. The freezes of `pod-relay`, `pod-warp` and `pod-cloudflare` ended with their takes.
- Hand-offs of a take or a fix go to podcrates as COORD issues (`docs/maintenance.md`, Shared crates). Open COORD
  issues are listed by `TODO/issues.md` (rows with the entries `none`).
- New asks of the owner (2026-11-28), triaged 2026-12-01: GitHub #805 (T-633, T-634), #811 (T-635), #812 (T-636) and
  #813 (T-637). #806 was split into #811 to #813; what stays in it is T-123 and T-124.
- The goal (the owner, 2026-11-13): close each issue except the deferred ones, then cut a final complete beta. The
  takes follow the plan of podcrates (PodUtils/podcrates#133; `docs/decisions.md`, 2026-11-13).
- Keep this section short. Write the current state only; git keeps the history.

## Work order

Do the entries below one after the other, with no stop for a confirmation of the owner (`CLAUDE.md`, "Work without a
stop"). End a turn only when each remaining entry is blocked, and write each blocker in the entry.

00. **Before all: podrunner first** (`docs/decisions.md`, 2026-11-18, podrunner first and Coordinator): a red run of
    podnet's CI, then each ask of podrunner (a COORD issue `(to podnet)`; the coordinator is the session of
    podcrates), then each ask of githome and cfb, then the take of each tag of podcrates. Other work waits. No ask of
    podrunner is open for podnet now (PodUtils/podrunner#369 is fixed in `v0.4.0-beta.21`; podrunner closes it).
1. **At each release of podcrates:** T-137, the take of each crate whose hand-off
   `adoption/podnet/CRATE.patch` is at the tag (`docs/maintenance.md`, Shared crates). It goes before other work. The
   next tag after `v0.86.0` is the next take.
2. **podnet's own work:** the order below. Skip an entry whose Correction says that its work is the take of a crate of
   podcrates: it waits for the release of that crate. An entry that changes frozen code waits for the take, except a
   fix. Add no new hardcoded host or service of another party (`docs/decisions.md`, Services crate).
3. **Releases:** each beta (`v0.4.0-beta.22` is next) runs the black-box QA pass (`scripts/agent/qa-pass.md`) and the
   full lane in `gate.yml` first (`docs/maintenance.md`, Release, step 0). Cut it unattended when a batch is green.

### The order of podnet's own work

Finish each entry, close it in place, change this page in the same commit, then take the next one. In a milestone: P1,
then P2, then P3. At one priority, an S entry goes first when it does not wait for a larger one.

1. **M0 to M4:** done (the record, the rename, the splits, the crates, the adapters). Each source file has at most 800
   lines, and the allowlists of `scripts/check-size.py` and `scripts/check-layers.py` are empty.
2. **M5, the fixes:** every entry of the triage of the QA passes (GitHub #713 to #798) is done. What stays, P1 first:
   - T-316 (partial): the stand-in of the quick tunnel runs in `ci`; its QUIC leg is not built. It needs one server
     module with the ALPN `argotunnel` in `tests/standin/`; `pod-cloudflare` is taken, so no file of it is frozen.
   - T-244 (partial): `tunnel --inspect` is built and measured; the gaps of the capture hook wait for COORD-136 #781.
   - T-635 (GitHub #811, `doctor --offline` and `--private-only`).
   - T-478 and T-406 (blocked on the relay server, COORD-098 #604), T-488 and T-414 (blocked on COORD-144 #802), and
     T-415 (partial: it waits for a recurrence in `live`).
3. **M6, the services:** the open asks of the owner for `podnet route`: T-633 and T-634 (GitHub #805, guest wires
   added at run time and their policy), then T-636 (GitHub #812, egress behind a proxy). T-219 and T-220 are blocked
   (item 7); T-478 is in item 2.
4. **M7, the pods:** T-637 (GitHub #813, a CI matrix of `podnet pod` beside `podvm`).
5. **M8, the overlays:** T-114 and T-115 (blocked: a shared headscale harness, COORD-130 #760) and T-586 (blocked:
   `pod-link` p2p).
6. **M9, later:**
   - T-123 and T-124 (blocked: podcrates has no `pod-ts`; GitHub #806). The proxy of the process `https://` is T-614 (blocked on
     COORD-134 #779).
   - T-161 and T-200 (blocked on `pod-relay`: a relay that serves the renewal and the alternates; COORD-006 #413).
   - T-368 (partial: `pod-services` `irc` and the multi-vantage watch, COORD-145 #803).
   - The link workstream (GitHub #466 to #476): T-283 and T-284 (each is a take of `pod-link`), and T-295 (a parser of
     a Trojan request in `pod-egress`, COORD-140 #785). `docs/link.md` describes the built part. `docs/decisions.md`,
     2026-11-12, The link workstream, has the calls and the asks for podcrates.
   - Deferred by the owner, each with its issue: T-001 (#89, the test guide of the owner, refreshed for
     `v0.4.0-beta.21`; it stays open), T-003 (#149, Zero Trust enrolment: needs a captured exchange of the official
     client), T-005 and T-007 (#161) and T-006 (#222): crates.io, decided again at the first stable release; T-374
     (#497) and T-375 (#498).
7. **The asks of cfb, after podnet's own work** (the owner, 2026-11-09, Priority: podvm, podnet and podssh first; cfb
   and githome wait): T-219 and T-220 (blocked on `pod-unit`, `pod-relay`).
8. **The asks of podswarm (PodUtils/podcrates#125), after podnet's own work (each has a fallback in podswarm):** N-4
   (one flow over several uplinks) is answered in `docs/router.md`: per flow only; the optional packet sidecar (feature
   `sidecar`, off by default) adds per-flow link bonding.

## Calls made without a ruling

Each call is in its entry, and the work goes on with it until the owner rules otherwise:

- 2026-11-09, the triage of #347 to #412: the `## Decision` of T-144, T-151, T-152, T-153, T-159, T-160, T-161, T-165,
  T-166, T-169, T-173, T-174, T-179, T-182, T-183, T-187, T-196, T-200, T-204, T-206 and T-055 (the gsr transport: no
  entry; `pod-gsr` is deferred).
- 2026-11-10: the start conditions of T-055, T-056 (T-053) and T-092 (T-084) do not stop their work
  (`docs/decisions.md`, Start conditions).
- 2026-11-23, the triage of the QA pass of 0.4.0-beta.18: the `## Premise` of T-518 (a missing policy file exits 78),
  T-525 (an explicit `--out` on a `noexec` directory exits 78), T-527 (the SOCKS5 replies of RFC 1928) and T-528 (`doctor`
  and `bench` keep exit 1; the manual changes) name the call. The owner can rule otherwise.
- T-016: the shim names `podnet-vnet` (`PODNET_VNET_*`) and `podnet-socks` (`PODNET_SOCKS_*`).
- T-046: the test helpers go into `podnet-core` behind a feature; `pod-testkit` of `PodUtils/podcrates` is read first.
- T-065: the handoff of an upstream descriptor for Unix-socket upstreams only.
- T-068: podnet renews a WARP session by itself after three failed TCP probes to 1.1.1.1:443.
- T-070: a pointer file of `warp up` in the runtime directory of the user, outside the state directory.
- T-087: the resumable layer alone first; the end-to-end channel as an option.
- T-100: the config file of the router in YAML, read by the reader of the tree.
- T-103: an inflate decoder for the zip of a directory (own code or a pure Rust crate), in the shared crate that reads
  the zip.
- T-112: `--host-gateway` off by default.
- T-126 to T-129: the extra egress roads, ACME and the DERP carrier start on the released crates (`docs/decisions.md`,
  2026-11-26, The work of wave 4 starts). T-130 (iroh, a relay of podnet's own) still asks the owner first.

## Owner actions

None now.

## Questions for the owner

None now.

Write each question as `- **Qn.** QUESTION`, with the entries
that it blocks and a recommendation. Number the questions in sequence
from Q1.
