# Handoff

The current state for the next session, at 2026-12-29. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.30` is the newest release. ToolKit's `dot_bridge` uses it.
- `v0.4.0-beta.31` is on the local branch `local-b31` (worktree `podnet-wt/b31`), linear on `main`. Nothing of it is
  pushed.
- `local-b31` holds: the take of podcrates `v0.98.1` (T-137), the small faults of the QA pass, the updates of #1076
  and #1077, the reset of an aborted connection (T-1017, T-1011, T-1021), T-1008, T-969, the entries T-1018 to
  T-1041, and a draft of `docs/releases/v0.4.0-beta.31.md`.
- `local-b31-pair`: the relay pair and the node (T-962, T-964, T-967, T-1019, T-1020). The commits are work in
  progress. T-1020 is first in priority.
- `local-b31-fix`: `via: warp` and another key (T-1018), T-1015, T-1014 and the tests that fail at times.
- `local-b31-opt`: `rule_opens` (T-1022) and `dial_timeout` (T-1023). They go into beta.31 if they are ready, else
  into beta.32.
- Code with no entry in `local-b31`, on local branches: `local-open` has `rule_opens` with tests (T-1022);
  `local-qa` has a repair of T-977; `local-perf` has a copy with no buffer for an idle flow (T-961).
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization.
- The scheduled workflow `record-issues` fails on `main`. It needs a triage.
- GitHub does not show the issues of `Nemo-010`. The record has them as `deleted`, and `docs/reports/` holds their
  text.

## Next step

1. Merge `local-b31-pair`, `local-b31-fix` and `local-b31-opt` into `local-b31`.
2. Make the counts, the citations and `llms.txt` (`cargo todo counts`, `remap`), and set the version.
3. Complete the release notes: the marks `@PAIR@`, `@FIX@` and `@OPT@`.
4. Run all tests, the kernel tests as root on a guest, the image build, the smoke test, the upgrade test and the QA
   pass. Repeat the abort row of the team of #1075 (T-1017) with 163 transfers.
5. Land on `main`, then `ci`, `gate`, the dry run, the publish and the release proofs (`docs/maintenance.md`,
   Release).
6. After beta.31: T-960, T-1030, T-1024, T-1026, T-1031, T-1025, T-1027, T-1028, T-1032, then the other entries.

## Blockers

None.
