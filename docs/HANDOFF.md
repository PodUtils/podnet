# Handoff

The current state for the next session, at 2026-12-03. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- podnet takes podcrates `v0.87.0` (T-638, partial). Done from its asks: T-244 (#781), T-295 (#785), T-645 (#780),
  T-128 (#783, no change). In local worktree branches, not yet on `main`: the egress asks (#779 ask 1, T-614; #779
  ask 2 and #782 asks 1 to 4) on `take-egress`.
- Local worktree branches of workers: `doctor-offline` (T-635), `route-guests` (T-633, T-634), `pod-matrix`
  (T-637), `pod-unit` (T-219, the take of `pod-unit`). A branch that is not merged is not pushed.
- The test-machine scripts of podcrates are taken at `6927902` (`docs/hosted-sessions.md`, Test machines; COORD-147
  #814).
- Dependabot #807 to #810: each is applied on `main`. The pull requests are still open: close each with a link to
  its commit.

## Next step

1. Merge each worker branch after its report is checked; run the checks on the merged tree; push.
2. Write the COORD issue of the take of `v0.87.0` (to podcrates; it answers PodUtils/podcrates#286) with the commits,
   and close #779 to #783 and #785 in the record. After T-219, write the `taken` of `pod-unit` in the same way.
3. T-636 (route behind a proxy) after T-634 and the egress branch.
4. The deferred issues that can start: T-003 (#149: `pod-warp` has `Api::with_team`), T-374 and T-375 (#497, #498:
   the podnet parts).

## Blockers

The asks of COORD-142, 144, 145 and 146 (#800, #802 to #804) wait for the next tag of podcrates. COORD-130 (#760)
waits for podcrates. Each other blocked entry names who must act in its `## Blocker`.
