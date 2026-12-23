# Handoff

The current state for the next session, at 2026-12-23. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- The release of `v0.4.0-beta.28` (the owner allowed it, `docs/decisions.md`, 2026-12-22). podcrates `v0.95.0` is
  out (tag at `2528c040`, COORD-186 of podcrates). podnet takes it in the commit of the beta.
  - The release steps (`docs/maintenance.md`, Release): the green `ci`, `live` and `deny` of the commit, `gate.yml`,
    the black-box QA pass, the dry run of `release.yml`, then `publish=v0.4.0-beta.28` and `release-proofs.yml`.
  - The lease gates of the candidate (UML guest, `unix-eth:`, `route`, WARP through the relay, ToolKit files) pass:
    the order of the relay host by the data path, the lifecycle of `route`, UDP to fake-DNS names over WARP, the
    ToolKit files, and 10 paired blocks against beta.27 and the host (`docs/releases/v0.4.0-beta.28.md`, Speed).
  - The gap to host parity is in the notes: the relayed WARP session is the limit; `warp proxy` of the host with no
    guest has the same limit.
- The black-box QA pass of `0.4.0-beta.28` found 15 faults (#1030 to #1044, entries T-893 to T-907). The notes list
  them under "Known faults". #1043 (T-906, P2, also in beta.27) stays open by a call of 2026-12-23
  (`docs/decisions.md`): its entry holds the rules of the next fix.
- After the beta: the COORD hand-off `(to all)` with the files and the steps of ToolKit; a ToolKit issue with the
  migration and the recommended settings; COORD issues to podssh (the rank file through `rank_store::update`), to all
  (the relay Worker: one `state=preferred` verdict for all clients) and to podos (the UML kernel patches syscall sites
  of musl binaries in the page cache).

## Next step

1. Finish the release steps above, then write the hand-off issues.
2. Take the open pull requests of the kernel mode, #1009 to #1012 (T-876), then #1026 and #1008.
3. T-906 (P2): the stop of a pod in `warp run`; then the P3 findings T-893 to T-907.
4. The open entries of the life of `route` from its last review: T-888, T-889, T-890, T-892; the probe and failover
   gaps of T-891; the guest wire measures of T-871; the peer-change test of T-868.

## Blockers

None. Notes for the session host: lease-1 and lease-2 run podos UML kernels that patch syscall sites of a musl
binary in the page cache: run a fresh copy of a musl binary for each process there.
