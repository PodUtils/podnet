# Handoff

The current state for the next session, at 2026-12-03. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- The release `v0.4.0-beta.22` on podcrates `v0.87.0`: each entry of the black-box QA pass (#831 to #863) is done
  and merged on `main`. The release notes name each changed exit code and key. The release waits for a green `ci`
  and `live` on the merged tree (`docs/decisions.md`, 2026-12-03).
- The take of podcrates `v0.88.0` (T-732, PodUtils/podcrates#295): a worker works on the local worktree branch
  `take-088` (`/workspace/podnet-wt-take088`, not pushed). It goes into `v0.4.0-beta.23`.
- T-731: the steps of `live` print the error lines of podnet when a tunnel does not get ready. The next `live` that
  meets HTTP 429 of the quick-tunnel service shows the proof.

## Next step

1. When `ci` and `live` pass on `main`: the dry run of `release.yml`, `publish=v0.4.0-beta.22`, `release-proofs.yml`,
   the hand-off COORD issue with the SHA-256 sums and the digest of the image. Then post the refreshed guide of #89
   (T-001).
2. Merge `take-088` when its worker reports; close the entries of the asks of #800, #802, #804, #756 and #825; file
   the COORD issue of the take `(to podcrates)`.

## Blockers

- podcrates (asks not in `v0.88.0`): COORD-148 #816, COORD-149 #817 (T-660), COORD-151 #819, COORD-152 #820 (T-673),
  COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), COORD-158 to COORD-161 #826 to #829, COORD-162
  #830 (T-694), COORD-163 to COORD-169 #864 to #870 (the stopgaps of the QA fixes), COORD-130 #760.
- Each other blocked entry names who must act in its `## Blocker`.
