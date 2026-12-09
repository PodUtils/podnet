# Handoff

The current state for the next session, at 2026-12-09. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.25` is out (tag at 6ff1797; hand-off COORD-191 #995).
- The take of podcrates `v0.91.0` is on `main` (T-137, 47c13d29; T-838 to T-846; hand-off COORD-192 #996). ci,
  live, deny and ts-headscale passed on ad9c3b0d. The answered asks are closed. #950 stays open for its optional asks 3
  and 4. The new ask COORD-193 #997 (`chain_of` of a `CarrierError`) keeps `plain` and `exit::tidy` in
  `link::words::Stepped`.
- The beta `v0.4.0-beta.26` (with the take of `v0.91.0`) is not cut:
  - The black-box QA pass ran in part (25 minutes, ended by the owner). Its closing comment on #999 names each command
    and lab profile that it did not reach. The findings are open entries: T-848 to T-852 (P2; #999 to #1003). The
    observations of the comment are T-853 to T-855 (P3; not yet verified). The machine of #998 is released.
  - `gate.yml` 48259746472 (the full lane) ran on 3e9255ee: read its result. A fault of a row is a new entry.
- The pins of static-pkgs#32 are moved: zig `0.17.1`, cargo-deny `0.22.2` (T-836, done).
- The fixed ports of `live` are reserved (T-847, done; live 48250115056).
- Dispatch: this session dispatches workflows directly (`gh api .../dispatches`). Probe it again in a new session.
- rcgen is 0.14.11 and rustls 0.23.48. Each key of podnet is P-256 by name (`clippy.toml` refuses the two
  default-key functions of rcgen). TLS takes `pod_tls::crypto::ring_hybrid()` and `ring_classical()`.

## Next step

1. Read `gate.yml` 48259746472; fix each failed row.
2. Fix T-848 to T-852 (P2), then verify T-853 to T-855.
3. Request a test machine and run the rest of the QA pass of `0.4.0-beta.26` (start with the commands and labs that
   the comment on #999 names as not reached). Triage each finding; fix each P1 and P2 finding.
4. Cut `v0.4.0-beta.26` (`docs/maintenance.md`, Release): the version, the notes (the breaking lines of the take of
   `v0.91.0`: the refusal line of `--relay-budget` and `32MB` taken as 32 MiB (T-838); the line of `tunnel --token`
   (T-841); the first bytes in the line of a wrong preface of `link` (T-844)), the gate, the dry run, publish, the
   proofs, then the hand-off COORD issue `(to all)`.
5. Keep COORD-186 #971 (the catalogue of the open issues) current.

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
