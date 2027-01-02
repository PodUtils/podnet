# Progress

`TODO/INDEX.md` holds 1059 entries: 75 open, 10 partial, 13 blocked, 961 done.

## State

- Repository: `PodUtils/podnet` (GitHub redirects `Azathothas/cfrs`; T-021). Linux only, 0BSD. Betas are
  allowed, and nothing goes to crates.io (`docs/decisions.md`, 2026-11-09).
- Newest release: `v0.4.0-beta.35` (tag at `bf448d16`; notes in `docs/releases/`). The tag `v0.4.0-beta.33` has no release.
- `v0.4.0-beta.25` holds the take of podcrates `v0.90.0` (T-137, hand-off COORD-188 #976), the calls of the asks that
  it answers, the fixes of the QA pass of `0.4.0-beta.25` (T-821 to T-835, #979 to #993) and the fixes of the release
  runs (T-820, T-823, T-837). This session dispatches each run directly (`docs/maintenance.md`, "Run GitHub Actions").
- `v0.4.0-beta.28` holds the take of podcrates `v0.95.0` (T-862). The owner allows the release with the gap to host
  parity (`docs/decisions.md`, 2026-12-22). Partial from this work: T-868 and T-871. Open: T-849, T-852 to T-855,
  T-867, T-872 to T-875, T-878 to T-885 and T-888 to T-892.
- `v0.4.0-beta.29` holds the take of podcrates `v0.96.0`: the kernel mode of `route` beside Tailscale (T-876), the
  checks of the native setup (T-877), the updates of #1026 and #1046, the carrier mark (T-908), the stop of `warp run`
  (T-906), `warp delete` (T-911) and the event `unverified` (T-913). Split from them: T-909, T-910, T-912 and T-914.
  The QA pass gave T-915 to T-920 (done) and the P3 entries T-922 to T-943 and T-945 to T-950 and T-952 (open). T-944
  (the mode of a new state directory) and T-951 (the unix path of a link door) are done.
- `v0.4.0-beta.30` holds the take of podcrates `v0.97.0` and the network of the guests of ToolKit's `dot_bridge` (GitHub
  #1075). Done: T-953 to T-958, T-963, T-965, T-970 to T-976, T-978, T-979, T-981 to T-992, T-994 to T-1007, T-1010 and
  T-1012.
- `v0.4.0-beta.31` holds the take of podcrates `v0.99.0`, the ends of an aborted flow (T-1008, T-1011, T-1017, T-1021), the
  relay pair and its places (T-962, T-964, T-967, T-1019, T-1020, T-1040, T-1043), the places of a DERP client (T-1048), and T-406,
  T-969, T-977, T-1009, T-1014, T-1015, T-1018, T-1023 and T-1044. Open from this work: T-1022, T-1024 to T-1039, T-1041, T-1042,
  T-1045 to T-1047, T-1049 and T-1051 to T-1053.
- `v0.4.0-beta.32` holds the take of podcrates `v0.101.0`, one name with several ways (T-1047), the DERP node that is found again (T-1053),
  `route --alive` (T-1027), `block_host` (T-1028), NXDOMAIN of a guest (T-1029), the half-closed flows in the status (T-1024), and T-921, T-938,
  T-1052, T-1055 and T-1056. Open from this work: T-1057, T-1062 and T-1063.
- `v0.4.0-beta.34` holds the take of podcrates `v0.102.0`, the repairs of the QA passes, the way in use (T-1064),
  `rule_opens` (T-1022), the words and options of the relay commands for programs (T-1026, T-1034, T-1036, T-1068) and
  the repairs of GHSA-r5cg-77x9-rx25 and GHSA-5ww8-gp2q-fm7p (T-1071, T-1072). Open from this work: T-1073 to T-1087.
- `v0.4.0-beta.35` holds the take of podcrates `v0.103.0`, the changes of a router while it runs (T-1025), a network that opens on
  demand (T-1037), the ends of a flow at a reset (T-1041, T-1042), the readers of the events (T-1064), and T-1013, T-1061, T-1086 and T-1098. Open from this work: T-1103.
- Shared crates: podnet takes the `pod-*` crates of `PodUtils/podcrates` by the tag `v0.103.0` (T-137):
  `pod-todo`, `pod-core`, `pod-tls`, `pod-proxy`, `pod-dns`, `pod-services`, `pod-ws`, `pod-ways`, `pod-alloc`,
  `pod-quic`, `pod-hold`, `pod-wg`, `pod-netstack`, `pod-relay`, `pod-identity`, `pod-session`, `pod-e2e`, `pod-link`,
  `pod-turn`, `pod-devtunnel`, `pod-warp`, `pod-wormhole` (the transfer), `pod-extract`, `pod-manual`,
  `pod-cloudflare`, `pod-cover`, `pod-harness`, `pod-offline`, `pod-shape`, `pod-egress`, `pod-derp`, `pod-acme`,
  `pod-natprobe`, `pod-release` (T-494, `podnet update`), `pod-testkit`, and `pod-sidecar` (optional, feature
  `sidecar`). `pod-ts` does not exist in podcrates (T-123, T-124).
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

00. **Asks of other repositories:** no global order holds between the repositories of PodUtils (`docs/decisions.md`,
    2026-12-01, No global order between projects). A COORD issue `(to podnet)` gets an entry and its place in the order
    below by its priority, like any other entry. No ask of podrunner is open for podnet now (PodUtils/podrunner#369 is
    fixed in `v0.4.0-beta.21`; podrunner closes it).
1. **At each release of podcrates:** T-137, the take of each crate whose hand-off
   `adoption/podnet/CRATE.patch` is at the tag (`docs/maintenance.md`, Shared crates). It goes before other work. The
   tag `v0.102.0` is taken; the next tag after it is the next take.
2. **podnet's own work:** the order below. Skip an entry whose Correction says that its work is the take of a crate of
   podcrates: it waits for the release of that crate. An entry that changes frozen code waits for the take, except a
   fix. Add no new hardcoded host or service of another party (`docs/decisions.md`, Services crate).
3. **Releases:** each beta (`v0.4.0-beta.36` is next) runs the black-box QA pass (`scripts/agent/qa-pass.md`) and the
   full lane in `gate.yml` first (`docs/maintenance.md`, Release, step 0). Cut it unattended when a batch is green.

### The order of podnet's own work

Finish each entry, close it in place, change this page in the same commit, then take the next one. In a milestone: P1,
then P2, then P3. At one priority, an S entry goes first when it does not wait for a larger one.

1. **M0 to M4:** done (the record, the rename, the splits, the crates, the adapters). Each source file has at most 800
   lines, and the allowlists of `scripts/check-size.py` and `scripts/check-layers.py` are empty.
2. **`v0.4.0-beta.36`, in this order:** WARP over a relay (T-1088 to T-1092); then T-1067, T-1100, T-1101, T-1093,
   T-1094, T-1032, T-960, T-1030, T-875, T-1099 and T-1102; then the small ones T-1073 to T-1087; then the
   wishes T-1095 to T-1097.
   Then the other open entries. The small defects: T-849, T-854, T-940, T-948, T-952 and T-1057. Then T-961 and T-1031.
   Then T-1033, T-1035, T-1039, T-1049, T-1062, T-1063, T-1069 and T-1070, then the P3 entries of the QA passes that are
   still open (T-855, T-899, T-900, T-945 to T-947). Then each other open entry, P2 before P3: T-873, T-881, T-883,
   T-884, T-959, T-966, then T-872, T-874, T-878 to T-880, T-882, T-885, T-890, T-891, T-910, T-912, T-968 and T-993.
   T-856, T-868, T-871, T-914 and T-980 are partial. What stays from before: T-478 (it waits for the logs of a next hang)
   and T-415 (partial: it waits for a recurrence in `live`).
3. **M6, the services:** each ask of the owner for `podnet route` is done (GitHub #805, #811, #812), and the proxy stand-in of
   the test is the one of `pod-egress`. T-220 is blocked (item 7); T-478 is in item 2.
4. **M7, the pods:** done. The CI matrix of `podnet pod` beside `podvm` (GitHub #813) passed its first run.
5. **M8, the overlays:** the headscale harness of CI is done (`ts-headscale.yml`, COORD-130 #760), with the
   tailnet as a network of the router. T-586 (blocked: `pod-link` p2p).
6. **M9, later:**
   - T-123 and T-124 (blocked: podcrates has no `pod-ts`; GitHub #806).
   - T-161 and T-200 (blocked on `pod-relay`: a relay that serves the renewal and the alternates; COORD-006 #413).
   - T-368 (partial: `pod-services` `irc` and the multi-vantage watch, COORD-145 #803). The IRC and Syncthing
     roads are the carriers of `pod-link` (COORD-151 #819).
   - The link workstream (GitHub #466 to #476): T-283 and T-284 (each is a take of `pod-link`). The Trojan service
     is done. `docs/link.md` describes the built part. `docs/decisions.md`,
     2026-11-12, The link workstream, has the calls and the asks for podcrates.
   - Deferred by the owner, each with its issue: T-001 (#89, the test guide of the owner, refreshed for
     `v0.4.0-beta.21`; it stays open), T-003 (#149, Zero Trust enrolment: partial; the parts of the account wait for
     the next tag of podcrates), T-005 and T-007 (#161) and T-006 (#222): crates.io, decided again at the first stable release.
   - GitHub #497 and #498 (the deferral lifted on 2026-12-03): #498 is done (its last two entries take podcrates
     `v0.90.0`); #497 waits for podcrates or the relay operator: T-684.
7. **The asks of cfb:** T-220 (blocked on `pod-relay`). The service unit is done (`podnet service`, through `pod-unit`).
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
