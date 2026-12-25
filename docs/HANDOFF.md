# Handoff

The current state for the next session, at 2026-12-23. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.29` is out (tag at `9c6b1326`, the hand-off COORD-199, #1074). It takes PodUtils/podcrates `v0.96.0`
  (COORD-187 of podcrates). It has the kernel mode of `route` (#1009 to #1012, T-876), the carrier mark (#1013,
  T-908), #1008 (T-877), #1026, #1046, the stop of `warp run` (#1043, T-906), `warp delete` (#1047, T-911) and the
  event `unverified` (T-913). Its notes are `docs/releases/v0.4.0-beta.29.md`.
- ToolKit has the migration and the recommended settings of `v0.4.0-beta.28` in Azathothas/ToolKit#164. The findings
  of its black-box QA pass that are open are T-893 to T-905 and T-907.
- The P1 and P2 findings of the QA pass of `v0.4.0-beta.29` are done (T-915 to T-920). Its P3 findings are open:
  T-921 to T-939 (#1054 to #1072).
- Open COORD issues of this cycle: COORD-194 (#1027, podssh: the rank file through `rank_store::update`), COORD-195
  (#1028, the relay Worker: one `state=preferred` verdict for all clients), COORD-196 (#1029, podos: the UML kernel
  patches syscall sites of musl binaries in the page cache),
  COORD-198 (#1073, podcrates: `socket_answers` for a socket that is not a stream).
- GitHub does not show the 111 issues of `Nemo-010`. The record has them as `deleted`. Their open entries stay open.
  `docs/reports/nemo-010-issues.md` and `docs/reports/nemo-010-issues-2.md` hold the text, and the first has the steps
  for the day they come back.

## Next step

1. The P3 findings T-893 to T-905, T-907, T-921 to T-943 and T-945 to T-950 and T-952.
2. The open entries of the life of `route` from its last review: T-888, T-889, T-890, T-892; the probe and failover
   gaps of T-891; the guest wire measures of T-871; the peer-change test of T-868.
3. T-909 (the kernel mode repairs a rule during a probe round) and T-910 (the rest of GitHub #1007).
4. T-912: a stop during a start of `seccomp` that hangs leaves the program.
5. T-914: an error page of the Cloudflare edge is not a proof of the public URL.

## Blockers

None of the code. Notes for the session host: lease-1 and lease-2 run podos UML kernels that patch syscall sites of a musl
binary in the page cache: run a fresh copy of a musl binary for each process there.
