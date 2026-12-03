# Handoff

The current state for the next session, at 2026-12-03. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- podnet takes podcrates `v0.87.0` and `pod-unit` (T-638, T-219; COORD-150 #818). The test-machine scripts of
  podcrates are taken (`docs/hosted-sessions.md`, Test machines).
- Done on `main` in this session: the asks of the owner for `podnet route` (#805, #811, #812: T-633 to T-636,
  T-674), the TLS upstream of a pod (T-643), the MQTT road on the codec of `pod-wormhole` (T-679), the flake of
  `doctor --quick` (T-651), and the split of the deferred #497 and #498 into T-680 to T-690.
- Local worktree branches of workers (not pushed; merge each after its report is checked):
  - `pod-upstream-tls`: T-676 and T-677 (the line of `--egress https://`, the percent-decoding of the user info).
  - `link-deferred`: T-690, then T-689.
  - `relay-pool`: T-680, T-681, T-683.
- T-637 is partial until a green job of the pod matrix in `ci`. T-658, T-659 and T-666 wait for a green `live`.

## Next step

1. Read `ci`, `live`, `fuzz` and `secrets` on the newest push of `main`. `secrets` may name a new test vector: add
   its line to `.github/secrets-allow.txt` with the reason.
2. Merge each worker branch; run `sh scripts/agent/check.sh` on the merged tree; push once.
3. Then T-685 and T-686 (the resume of a link in hours, the handover of a carrier).
4. Release `v0.4.0-beta.22` when the batch is green: the QA pass and the full lane of `gate.yml` first
   (`docs/maintenance.md`, Release). Then refresh the guide of #89 (T-001).

## Blockers

- podcrates: COORD-148 #816 (T-654), COORD-149 #817 (T-660), COORD-151 #819 (the IRC and Syncthing codecs),
  COORD-152 #820 (T-673), COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), and the asks of
  COORD-142, 144, 145 and 146 (#800, #802 to #804). COORD-130 (#760) waits for podcrates.
- The Dependabot pull requests #807 to #810 and #815 are applied on `main`; a member of the team closes each with a
  link to its commit.
- Each other blocked entry names who must act in its `## Blocker`.
