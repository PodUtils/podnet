# Handoff

The current state for the next session, at 2026-12-04. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.23` is out (tag at `bce9604`; hand-off COORD-177 #904). It holds the take of podcrates `v0.88.0`
  (T-732), the fixes of its black-box QA pass (#874 to #880: T-734 to T-740) and the fixes of its release runs (T-741
  to T-745).
- `issue-sync.yml` (not a dry run) on the head of `main` closes on GitHub the issues that the record closes; its
  request is the newest `[gh action] requested` issue in `TODO/issues.md`.
- Dispatch and push: this account cannot dispatch a workflow ("Actions has been disabled for this user"), and its pushes
  start no workflow run. Each run (`ci`, `live`, `deny`, `issue-sync`, the release) goes through a
  `[gh action] requested` issue (`docs/maintenance.md`, Run GitHub Actions). While a request runs against the head of
  `main`, push nothing to `main`.
- `forge.web.pkgforge.dev` answers 403 to the session and to the runners for now. Read GitHub with `gh api`. COORD-176
  #899 asks podcrates for a second path in the shared watchers.

## Next step

1. Read the run of `issue-sync`, and check that the issues that the record closes are closed on GitHub.
2. The next tag of podcrates after `v0.88.0` (T-137): take it first (`sh scripts/agent/podcrates.sh`).
3. The black-box QA pass of `0.4.0-beta.24` (`scripts/agent/qa-pass.md`) when a batch of changes is on `main`.
4. Each other entry of the work order is blocked; its `## Blocker` names who must act.

## Notes for the session host

- On a session host that signs git commits through a local server on the loopback, the git tests (`page::tests`,
  `tests/forge.rs`) fail under `unshare -n`. A GitHub runner has no such config.
- `scripts/restricted-host.sh` as root also fails the router tests and `a_resolv_conf_of_a_deleted_file_still_resolves`;
  as the runner user they skip or pass.
- Do not kill all `cargo test` processes: workers on the same host build too.
- The black-box QA pass needs a user that is not root (on a cloud host: `ubuntu`, uid 1000) and the binary and the
  documents in a directory that the lab user can read (for example `/opt/qaNN`); `SSL_CERT_FILE` of the host can point
  at a file that this user cannot read.
- A body of an issue holds one state block of `pod-todo` at most. When you replace a body (for example the guide of
  #89), keep the block of the current body, and add no second one: `issue-sync` stops at a body with two.
- The session cannot close an issue by hand or delete a remote branch: the record closes issues through
  `issue-sync.yml`. The branch `wip/take-088` is merged into `main` and can be deleted by the owner.

## Blockers

- podcrates (asks not in `v0.88.0`): COORD-148 #816, COORD-149 #817 (T-660), COORD-151 #819, COORD-152 #820 (T-673),
  COORD-153 to COORD-156 #821 to #824 (T-682, T-684, T-687, T-688), COORD-158 to COORD-169 #826 to #830 and #864 to
  #870, COORD-130 #760, COORD-145 #803 (ask 2), COORD-170 to COORD-174 (#883 to #887), and COORD-176 #899 (a second path of the watchers).
- Each other blocked entry names who must act in its `## Blocker`.
