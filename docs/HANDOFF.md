# Handoff

The current state for the next session, at 2026-12-04. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.24` is out (tag at `366c665`; hand-off COORD-185 #967). It holds the take of podcrates `v0.89.0`
  (T-746), the fixes of its black-box QA pass (T-759 to T-794, #914 to #949) and the fixes of the release runs (T-795,
  T-796).
- `issue-sync` 47502096567 on `3185523` closed the issues that the record closes (#813, #914 to #949, #954 to #966).
  The open issues are the deferred ones, the asks to podcrates (COORD) and the hand-offs.
- New asks to podcrates from the QA fixes: COORD-181 to COORD-184 (#950 to #953).
- Dispatch and push: this account cannot dispatch a workflow ("Actions has been disabled for this user"), and its pushes
  start no workflow run. Each run goes through a `[gh action] requested` issue (`docs/maintenance.md`, Run GitHub
  Actions). While a request runs against the head of `main`, push nothing to `main`.
- `forge.web.pkgforge.dev` answers 403 at times. Then read GitHub with `gh api`. COORD-176 #899 asks podcrates for a
  second path in the shared watchers.

## Next step

1. The next tag of podcrates after `v0.89.0` (T-137): take it, then the black-box QA pass of `0.4.0-beta.25`
   (`scripts/agent/qa-pass.md`) on the build of the head of `main`, its fixes, and the release of `v0.4.0-beta.25`
   (`docs/maintenance.md`, Release).
2. Each other entry of the work order is blocked; its `## Blocker` names who must act.

## Notes for the session host

- On a session host that signs git commits through a local server on the loopback, the git tests (`page::tests`,
  `tests/forge.rs`) fail under `unshare -n`. A GitHub runner has no such config.
- Under `unshare -rn` (the uid map of one user), the tests of another uid fail (`link_unix`, `shim_datagram_user`,
  `shim_direct`, `warp_register`, `listen::tests::the_inbound_directory_is_private`). The job `no-loopback` has no such
  map.
- `scripts/restricted-host.sh` as root also fails the router tests and `a_resolv_conf_of_a_deleted_file_still_resolves`;
  as the runner user they skip or pass.
- Do not kill all `cargo test` processes: workers on the same host build too.
- The black-box QA pass needs a user that is not root (on a cloud host: `ubuntu`, uid 1000) and the binary and the
  documents in a directory that the lab user can read (for example `/opt/qaNN`); `SSL_CERT_FILE` of the host can point
  at a file that this user cannot read.
- A body of an issue holds one state block of `pod-todo` at most. When you replace a body (for example the guide of
  #89), keep the block of the current body, and add no second one: `issue-sync` stops at a body with two.
- The session cannot close an issue by hand or delete a remote branch: the record closes issues through
  `issue-sync.yml`.
- Remote branches other than `main` hold no work that `main` does not have; the owner can delete them:
  `wip/take-088` (merged into `main`), and `wip/beta21-release-notes`, `wip/worktree-agent-a0fa474aa2d48b577` and
  `wip/worktree-agent-a1b55fa9cb5648e19` (2026-11-26, from the history before the rewrite of `main`; their release
  notes, scenarios and T-358 work are on `main` or replaced by later edits).

## Blockers

- podcrates (asks not in `v0.89.0`): COORD-148 #816 (asks 2 and 3: T-635, T-654), COORD-151 #819, COORD-152 #820
  (T-673), COORD-154 to COORD-156 #822 to #824 (T-684, T-687, T-688), COORD-130 #760, COORD-145 #803 (ask 2),
  COORD-170 to COORD-174 (#883 to #887), COORD-176 #899, COORD-179 #908, COORD-180 #909 and COORD-181 to COORD-184
  (#950 to #953).
- Each other blocked entry names who must act in its `## Blocker`.
