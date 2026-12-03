# Handoff

The current state for the next session, at 2026-12-03. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- podnet takes podcrates `v0.87.0` and `pod-unit` (T-638, T-219; COORD-150 #818). The test-machine scripts of
  podcrates are taken (`docs/hosted-sessions.md`, Test machines).
- The record has no open entry. Each partial or blocked entry waits for podcrates, the owner or a run of `live`.
- The release `v0.4.0-beta.22`: the bump and the notes are on `main` (`24c86a9a`; later commits change documents
  only). `ci`, `live` and the full lane of `gate.yml` run on `main`. The black-box QA pass runs on a static build of
  `24c86a9a` (`/opt/qa-022/`). Push only when `ci` is queued, not in progress: a push cancels `ci`.
- T-637 is partial until a green job of the pod matrix in `ci`. T-658, T-659 and T-666 wait for a green `live`.
  T-694 (a retry after an HTTP 5xx of the WARP API in `live`) waits for COORD-162 #830 for the shared form.

## Next step

1. Read `ci`, `live`, `fuzz` and `secrets` on the newest push of `main`. `secrets` may name a new test vector: add
   its line to `.github/secrets-allow.txt` with the reason.
2. Triage each `[qa 0.4.0-beta.22]` issue into an entry. Fix each P1 and P2 finding before the release.
3. When `ci`, `live`, `gate.yml` pass and the QA findings allow it: the dry run of `release.yml`,
   `publish=v0.4.0-beta.22`, `release-proofs.yml`, and the hand-off COORD issue. Then refresh the guide of #89 (T-001).

## Blockers

- podcrates: COORD-148 #816, COORD-149 #817 (T-660), COORD-151 #819 (the IRC and Syncthing codecs), COORD-152 #820
  (T-673), COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), COORD-157 #825 (the QUIC stand-in),
  COORD-158 to COORD-161 #826 to #829 (T-691, T-692, the pool and the tokens of `pod-relay`), COORD-162 #830 (T-694),
  and the asks of COORD-142, 144, 145 and 146 (#800, #802 to #804). COORD-130 (#760) waits for podcrates.
- Each other blocked entry names who must act in its `## Blocker`.
