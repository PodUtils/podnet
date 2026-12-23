# Handoff

The current state for the next session, at 2026-12-23. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.28` is out (tag at `a816a8d9`, the hand-off COORD-197, #1045). It takes PodUtils/podcrates `v0.95.0`
  (COORD-186 of podcrates). ToolKit has the migration and the recommended settings in Azathothas/ToolKit#164.
- The black-box QA pass of `0.4.0-beta.28` found 15 faults (#1030 to #1044, entries T-893 to T-907). The notes list
  them under "Known faults". #1043 (T-906, P2) is fixed on `main` for the next beta: a stop signal to `warp run` goes to
  its program.
- Open COORD issues of this cycle: COORD-194 (#1027, podssh: the rank file through `rank_store::update`), COORD-195
  (#1028, the relay Worker: one `state=preferred` verdict for all clients), COORD-196 (#1029, podos: the UML kernel
  patches syscall sites of musl binaries in the page cache).

- The pull requests of the kernel mode (#1009 to #1012, T-876), #1008 (T-877) and #1026 are on `main` for the next
  beta.

- #1047 (T-911, P2) is fixed on `main` for the next beta: `warp delete` registers no device, and ends when the service
  no longer has the device.

- GitHub does not show the 111 issues of `Nemo-010`. The record has them as `deleted`. Their open entries stay open.
  `docs/reports/nemo-010-issues.md` holds the text, and the steps for the day they come back.

## Next step

1. The P3 findings T-893 to T-905 and T-907.
2. The open entries of the life of `route` from its last review: T-888, T-889, T-890, T-892; the probe and failover
   gaps of T-891; the guest wire measures of T-871; the peer-change test of T-868.
3. T-909 (the kernel mode repairs a rule during a probe round) and T-910 (the rest of GitHub #1007).
4. The notes of the next beta name in their Breaking section that the kernel rules of `route` start at 6000, not at
   1000, on a host with Tailscale and no `kernel.priority` (T-876).

## Blockers

T-908 (pull request #1013, the carrier mark) waits for a tag of podcrates that holds PodUtils/podcrates#343. Notes for the session host: lease-1 and lease-2 run podos UML kernels that patch syscall sites of a musl
binary in the page cache: run a fresh copy of a musl binary for each process there.
