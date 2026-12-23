# Handoff

The current state for the next session, at 2026-12-23. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.28` is out (tag at `a816a8d9`, the hand-off COORD-197, #1045). It takes PodUtils/podcrates `v0.95.0`
  (COORD-186 of podcrates). ToolKit has the migration and the recommended settings in Azathothas/ToolKit#164.
- The black-box QA pass of `0.4.0-beta.28` found 15 faults (#1030 to #1044, entries T-893 to T-907). The notes list
  them under "Known faults". #1043 (T-906, P2, also in beta.27) stays open by a call of 2026-12-23
  (`docs/decisions.md`): its entry holds the rules of the next fix.
- Open COORD issues of this cycle: COORD-194 (#1027, podssh: the rank file through `rank_store::update`), COORD-195
  (#1028, the relay Worker: one `state=preferred` verdict for all clients), COORD-196 (#1029, podos: the UML kernel
  patches syscall sites of musl binaries in the page cache).

## Next step

1. Take the open pull requests of the kernel mode, #1009 to #1012 (T-876), then #1026 and #1008.
2. T-906 (P2): the stop of a pod in `warp run`; then the P3 findings T-893 to T-907.
3. The open entries of the life of `route` from its last review: T-888, T-889, T-890, T-892; the probe and failover
   gaps of T-891; the guest wire measures of T-871; the peer-change test of T-868.

## Blockers

None. Notes for the session host: lease-1 and lease-2 run podos UML kernels that patch syscall sites of a musl
binary in the page cache: run a fresh copy of a musl binary for each process there.
