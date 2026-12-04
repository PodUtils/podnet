# Handoff

The current state for the next session, at 2026-12-04. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.22` is out (tag at `f046207`; hand-off COORD-175 #892).
- The release `v0.4.0-beta.23`: `main` holds the take of podcrates `v0.88.0` (T-732), the fixes of its black-box QA pass
  (#874 to #880: T-734 to T-740), T-741 (a time limit for each try of `scripts/retry.sh`), T-742 and T-743 (the
  fixes of the red `live` and `ci` on `113a9e8`), T-744 (the fixes of the red runs on `51f2665`), and T-745 (the fixes of the dry run
  on `ff1c38c`: the license `bzip2-1.0.6` of the notices, and a refusal of the quick-tunnel service in the lane). The version is `0.4.0-beta.23`; the notes are
  `docs/releases/v0.4.0-beta.23.md`. The candidate is `bce9604`:
  `ci` #900, `live` #901, `deny` #902 and the release block #903 (it waits for the three runs, then runs the dry run
  and the publish).
- Dispatch and push: this account cannot dispatch a workflow ("Actions has been disabled for this user"), and its pushes
  start no workflow run. Each run (`ci`, `live`, `issue-sync`, the release) goes through a `[gh action] requested`
  issue (`docs/maintenance.md`, Run GitHub Actions). While a request runs against the head of `main`, push nothing to
  `main`.

## Next step

1. Read the runs of #900 to #903 with `gh api` (`forge.web.pkgforge.dev` answers 403 to the session for now; COORD-176
   #899 asks podcrates for a second path in the watchers). On a red run: fix it, push, and file new requests for the
   new head.
2. When the release run on the tag `v0.4.0-beta.23` ends: check `release-proofs.yml` and the image, and file the
   hand-off COORD `(to all)` with the SHA-256 of each file and the image digest (as COORD-175 #892).
3. Request `issue-sync.yml` (not a dry run) on the head of `main`, so that the issues that the record closes close on
   GitHub.
4. Then the work order of `TODO/PROGRESS.md`: the next tag of podcrates after `v0.88.0` (T-137) and the black-box QA
   pass of `0.4.0-beta.24`. Each other entry is blocked.

## Notes for the session host

- On a session host that signs git commits through a local server on the loopback, the git tests (`page::tests`,
  `tests/forge.rs`) fail under `unshare -n`. A GitHub runner has no such config.
- `scripts/restricted-host.sh` as root also fails the router tests and `a_resolv_conf_of_a_deleted_file_still_resolves`;
  as the runner user they skip or pass.
- Do not kill all `cargo test` processes: workers on the same host build too.
- The black-box QA pass needs a user that is not root (on a cloud host: `ubuntu`, uid 1000) and the binary and the
  documents in a directory that the lab user can read (for example `/opt/qaNN`); `SSL_CERT_FILE` of the host can point
  at a file that this user cannot read.
- The session cannot close an issue by hand or delete a remote branch: the record closes issues through
  `issue-sync.yml`. The branch `wip/take-088` is merged into `main` and can be deleted by the owner.

## Blockers

- podcrates (asks not in `v0.88.0`): COORD-148 #816, COORD-149 #817 (T-660), COORD-151 #819, COORD-152 #820 (T-673),
  COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), COORD-158 to COORD-169 #826 to #830 and #864 to
  #870, COORD-130 #760, COORD-145 #803 (ask 2), and the new asks COORD-170 to COORD-174 (#883 to #887).
- Each other blocked entry names who must act in its `## Blocker`.
