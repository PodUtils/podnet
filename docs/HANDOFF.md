# Handoff

The current state for the next session, at 2026-12-09. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.25` is out (tag at 6ff1797; hand-off COORD-191 #995).
- The take of podcrates `v0.91.0` is on `main` (T-137, 47c13d29; T-838 to T-846; hand-off COORD-192 #996). The
  answered asks #907, #909, #951 to #953, #975, #977 and #994 close through the record. #950 stays open for ask 3.
  The new ask COORD-193 #997 (`chain_of` of a `CarrierError`) keeps `plain` and `exit::tidy` in
  `link::words::Stepped`. The runs of `ci`, `live` and `deny` on the head prove the take.
- T-836 (zig `0.17.1`, cargo-deny `0.22.2`): the dry run 48228013209 passed each of the eight targets. `deny` failed
  on the yanked serde 1.0.229; the take moves serde to 1.0.230. Set T-836 done when `deny` passes on the head.
- T-847 (the reserved ports of `live`) is pushed; the next `live` run proves it.
- Dispatch: this session dispatches workflows directly (`gh api .../dispatches`). Probe it again in a new session.
- rcgen stays at 0.14.10 (0.14.11 makes P-384 the default key; `pod_tls::server` takes P-256 only). rustls is
  0.23.48; `podnet_core::net::ring_provider()` holds the one call of the deprecated ring provider and fixes the
  order of the groups. Asks in COORD-187 #975.

## Next step

1. Read the runs of the head; set T-836 done when `deny` passes; fix each failure.
2. The next beta, `v0.4.0-beta.26` (it holds the take of `v0.91.0`): the black-box QA pass and the full lane of
   `gate.yml` first (`docs/maintenance.md`, Release).
3. Keep COORD-186 #971 (the catalogue of the open issues) current.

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

- podcrates (asks not in `v0.91.0`): COORD-145 #803 (ask 2), COORD-154 #822 (T-684), COORD-179 #908, COORD-181 #950 (ask 3), COORD-193 #997.
- Each other blocked entry names who must act in its `## Blocker`.
