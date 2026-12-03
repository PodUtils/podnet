# Handoff

The current state for the next session, at 2026-12-03. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- podnet takes podcrates `v0.87.0` and `pod-unit` (T-638, T-219; COORD-150 #818). The test-machine scripts of
  podcrates are taken (`docs/hosted-sessions.md`, Test machines).
- The record has no open entry. Each partial or blocked entry waits for podcrates, the owner or a run of `live`.
- The release `v0.4.0-beta.22`: the bump and the notes are on `main`. The full lane of `gate.yml` passed on
  `24c86a9a`; `live` passed on `df55b476`. The black-box QA pass ended: its findings #831 to #863 are T-695 to T-728
  (T-713 is done). The release waits for the P2 entries (`TODO/PROGRESS.md`, item 2).
- Local worktree branches of workers (not pushed; merge each after its report is checked): `qa-route` (T-695 to
  T-698, then T-722, T-728), `qa-pod` (T-699, T-700, T-710), `qa-link` (T-701, T-707, T-720), `qa-texts` (T-702 to
  T-706, T-708, T-723), `qa-more` (T-709, T-711, T-712, T-724, T-725), `qa-policy` (T-714 to T-716), `qa-carriers`
  (T-717 to T-719, T-721), `qa-signals` (T-726, T-727).
- T-637 is partial until a green job of the pod matrix in `ci`. T-658, T-659 and T-666 wait for a green `live`.
  T-694 (a retry after an HTTP 5xx of the WARP API in `live`) waits for COORD-162 #830 for the shared form.

## Next step

1. Merge each worker branch when it reports; set the issue rows of its entries closed in `TODO/issues.md` and
   `TODO/github.txt` after `ci` passes; run `sh scripts/agent/check.sh`; push.
2. Add the breaking changes of the fixes to `docs/releases/v0.4.0-beta.22.md` (for example the key `ok` of
   `bench --json`, T-711).
3. When `ci` and `live` pass on the merged tree: the dry run of `release.yml`, `publish=v0.4.0-beta.22`,
   `release-proofs.yml`, and the hand-off COORD issue. Then post the refreshed guide of #89 (T-001).

## Blockers

- podcrates: COORD-148 #816, COORD-149 #817 (T-660), COORD-151 #819 (the IRC and Syncthing codecs), COORD-152 #820
  (T-673), COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), COORD-157 #825 (the QUIC stand-in),
  COORD-158 to COORD-161 #826 to #829 (T-691, T-692, the pool and the tokens of `pod-relay`), COORD-162 #830 (T-694),
  and the asks of COORD-142, 144, 145 and 146 (#800, #802 to #804). COORD-130 (#760) waits for podcrates.
- Each other blocked entry names who must act in its `## Blocker`.
