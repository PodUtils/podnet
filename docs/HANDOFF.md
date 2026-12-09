# Handoff

The current state for the next session, at 2026-12-09. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.25` is out (tag at 6ff1797; hand-off COORD-191 #995). COORD-185 #967 closes through the record.
- The take of podcrates `v0.91.0` (T-137; hand-off PodUtils/podcrates#321) runs in a local worktree. It takes the
  answered asks: #907, #909, #950 (asks 1 and 2), #951, #952, #953, #975, #977, #994. After it lands: write the
  take as a comment on podcrates#321 through a COORD issue `(to podcrates)`, and close each answered COORD issue
  through the record (#950 stays open for ask 3).
- T-836 (the pins of static-pkgs#32): zig `0.17.1` and cargo-deny `0.22.2` are pushed. Each checksum is checked
  against an own download. The release dry run (each of the eight targets) and `deny.yml` prove it; then set T-836
  done.
- Dispatch: this session dispatches workflows directly (`gh api .../dispatches`). Probe it again in a new session.
- rcgen stays at 0.14.10 (0.14.11 makes P-384 the default key; `pod_tls::server` takes P-256 only). rustls is
  0.23.48; `podnet_core::net::ring_provider()` holds the one call of the deprecated ring provider and fixes the
  order of the groups. Asks in COORD-187 #975.

## Next step

1. Land the take of `v0.91.0` (T-137) and its asks; run the checks; push; watch the runs.
2. Finish T-836 (the dry run and `deny.yml` with the new pins).
3. Then the next beta, `v0.4.0-beta.26`: the black-box QA pass and the full lane of `gate.yml` first.
4. Keep COORD-186 #971 (the catalogue of the open issues) current.

## Notes for the session host

- Start the watchers detached so that they survive the time limit of a task of the harness:
  `setsid -f flock -nF .work/watch.lock python3 -I .work/podcrates-agent/PIN/watch.py podnet --state .work/agent`
  (and `runs.py --repo PodUtils/podnet --branch main --every 120` with `.work/runs.lock`), or run
  `sh scripts/session-start.sh` with no argument.
- On a session host as root, `sh scripts/restricted-host.sh --no-fail-fast` fails the router tests and
  `a_resolv_conf_of_a_deleted_file_still_resolves`; a GitHub runner passes them.
- On a session host that signs git commits through a local server on the loopback, the git tests (`page::tests`,
  `tests/forge.rs`) fail under `unshare -n`. A GitHub runner has no such config.
- Under `unshare -rn` (the uid map of one user), the tests of another uid fail (`link_unix`, `shim_datagram_user`,
  `shim_direct`, `warp_register`, `listen::tests::the_inbound_directory_is_private`). A TMPDIR that another uid
  cannot enter fails `link::a_dialer_of_another_uid_needs_allow_other_uid`.
- A new test that binds the loopback starts with `pod_testkit::need_loopback!()`; else the jobs `restricted-host` and
  `no-loopback` of `ci` fail.
- The test `the_llms_files_equal_the_model` fails after a change of a document that the llms files copy: run
  `cargo test --bin podnet -- --ignored write_the_llms_files`.
- The speed service of Cloudflare can answer HTTP 429 to a runner; the l4 check of `live` gives a warning for it
  (T-837).
- The black-box QA pass needs a user that is not root (the test machine has `user`, uid 1000) and the files in a
  directory that this user can read (`/opt/qaNN`).
- A body of an issue holds one state block of `pod-todo` at most. Keep the block when you replace a body.
- The session cannot close an issue by hand: the record closes issues through `issue-sync.yml`.

## Blockers

- podcrates (asks not in `v0.90.0`): COORD-145 #803 (ask 2), COORD-154 #822 (T-684), COORD-179 #908, COORD-180 #909,
  COORD-181 to COORD-184 (#950 to #953), COORD-187 #975, COORD-189 #977, COORD-190 #994.
- Each other blocked entry names who must act in its `## Blocker`.
