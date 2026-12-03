# Handoff

The current state for the next session, at 2026-12-03. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- The release `v0.4.0-beta.22` on podcrates `v0.87.0` (`docs/decisions.md`, 2026-12-03). Each entry of the
  black-box QA pass (#831 to #863) is done, merged and pushed. The release notes
  (`docs/releases/v0.4.0-beta.22.md`) name each changed exit code and key. `ci`, `live` and `gate` run on the head
  `35ce8f32`; `secrets` and `deny` passed on it.
  - The earlier red runs and their fixes: the loopback tests with no guard (T-614, T-643, T-699), the schema 2 of
    `bench --json` in `scripts/live-bench-compare.sh` (T-711), the block id of the test-machine pin in
    `scripts/doc-commands.txt` (COORD-147), the secrets allow line of a test vector (T-698).
  - The `gate` case `way-tunnel` (lab `way-out`) failed one time on `4cec222e` with `demo exit 0` and no `verified`
    line, and passed on `09dc1807`. The case now prints the lines of podnet with the host masked (T-731): if it fails
    again, the line `podnet: NOT PROVED` or another line gives the cause.
- The take of podcrates `v0.88.0` (T-732, PodUtils/podcrates#295) is done on the branch `wip/take-088` (pushed; it
  holds `main` up to `35ce8f32`). Its full `check.sh` passed. It also closes COORD-142, 144, 146 and 157
  (#800, #802, #804, #825) in the record, sets T-414, T-488, T-002, T-210, T-316, T-476, T-623, T-625, T-626, T-630
  done and T-368 partial (#803 ask 2), and fixes the work order of `TODO/PROGRESS.md`. Do not merge it before the
  publish of `v0.4.0-beta.22`.

## Next step

1. Read the runs of `35ce8f32` (`ci`, `live`, `gate`). Fix each red job; a fix goes to `main` and runs them again.
2. When they pass: the dry run of `release.yml` (`publish` empty), then `publish=v0.4.0-beta.22`, then
   `release-proofs.yml` and the image job. Open the hand-off COORD issue `(to all)` with the SHA-256 sums and the
   digest of the image (`docs/maintenance.md`, Release).
3. After the publish: post `docs/reports/issue-89-guide-beta22.md` (without its first comment line) as the body of
   #89 (T-001).
4. Merge `wip/take-088` into `main` (`git merge --no-edit origin/wip/take-088`; the record and the work order are
   already correct on it), run `sh scripts/agent/check.sh` (set `TMPDIR` to a short path: a long one breaks the unix
   socket tests), push `main`, then delete the branch `wip/take-088` on the remote.
5. File the COORD issue of the take `(to podcrates)`: "podnet takes v0.88.0" with the merge commit, the asks answered
   (#800 asks 1 to 4: T-625, T-623, T-626, T-630; #802: T-414, T-488; #804: T-002, T-210; #756: T-476; #825: T-316;
   #803 ask 1: T-368; #803 ask 2 stays open), and three new asks: (1) pod-egress and pod-proxy: a failure of
   `Dial::dial` from a `DialError` has only the text "opening the connection"; keep the words of the dial in the text
   or document that a consumer reads `chain()` (podnet adds `podnet_core::network::with_dial_words`); (2) pod-derp:
   `far::home` records a miss with `why.to_string()`; use `why.chain()`; (3) pod-services: a DoT endpoint (`tls`,
   port 853) of `cloudflare-dns` (podnet builds `tls://IP` from the `udp` endpoints).
6. The black-box QA pass of `v0.4.0-beta.23` (the take of `v0.88.0`), then its release.

## Notes for the session host

- On a session host that signs git commits through a local server on the loopback, the git tests (`page::tests`,
  `tests/forge.rs`) fail under `unshare -n`. A GitHub runner has no such config.
- `scripts/restricted-host.sh` as root also fails the router tests and `a_resolv_conf_of_a_deleted_file_still_resolves`;
  as the runner user they skip or pass (the last green `ci`, `ec788452`).
- Do not kill all `cargo test` processes: workers on the same host build too.

## Blockers

- podcrates (asks not in `v0.88.0`): COORD-148 #816, COORD-149 #817 (T-660), COORD-151 #819, COORD-152 #820 (T-673),
  COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), COORD-158 to COORD-161 #826 to #829, COORD-162
  #830 (T-694), COORD-163 to COORD-169 #864 to #870 (the stopgaps of the QA fixes), COORD-130 #760.
- Each other blocked entry names who must act in its `## Blocker`.
