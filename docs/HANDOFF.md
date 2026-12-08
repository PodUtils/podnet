# Handoff

The current state for the next session, at 2026-12-08. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- podcrates `v0.90.0` is taken (T-137, 792d28f; hand-off COORD-188 #976). Its answered asks are taken: T-687,
  T-688 (#823, #824), T-797, T-798, T-800, T-801 (#883 to #887), T-807 and T-673 (#819, #820), T-811 (#816 ask 3).
  T-799 removed `trust::roots_fault`. T-114 and T-115 (the headscale harness `ts-headscale.yml`, #760) are done.
- The release gate of `0.4.0-beta.25` runs:
  - The black-box QA pass runs on the test machine of #978 (`eph-12081213-bcdb`; `/opt/qa25`: the `ci` artifact
    of 744fd57, `README.md`, `docs/`, podlab `v0.90.0`). Its findings are issues titled `[qa 0.4.0-beta.25] ...`.
    Triage each into an entry; fix each P1 and P2 finding before the release.
  - `gate.yml` 48057186592 on 744fd57 failed one row, `connect-no-name`: "opening the connection" comes two
    times in the line of a failed name lookup (since T-797). a new entry fixes it.
- Dispatch: this session dispatches workflows directly (`gh api .../dispatches`). Probe it again in a new session.
- rcgen stays at 0.14.10 (0.14.11 makes P-384 the default key; `pod_tls::server` takes P-256 only). rustls is
  0.23.48; `podnet_core::net::ring_provider()` holds the one call of the deprecated ring provider and fixes the
  order of the groups. Asks in COORD-187 #975.

## Next step

1. Triage the QA findings of `0.4.0-beta.25`, merge the fix of the gate row, fix the P1 and P2 findings, then the full lane of
   `gate.yml` again, and the release of `v0.4.0-beta.25` (`docs/maintenance.md`, Release). Release the test machine
   of #978 when the pass ends (`sh scripts/test-machine.sh release PodUtils/podnet#978`).
2. Update COORD-186 #971 (the catalogue of the open issues) with the issues that the record closed in this session.
3. The next tag of podcrates after `v0.90.0` (T-137).

## Notes for the session host

- On a session host that signs git commits through a local server on the loopback, the git tests (`page::tests`,
  `tests/forge.rs`) fail under `unshare -n`. A GitHub runner has no such config.
- Under `unshare -rn` (the uid map of one user), the tests of another uid fail (`link_unix`, `shim_datagram_user`,
  `shim_direct`, `warp_register`, `listen::tests::the_inbound_directory_is_private`). A TMPDIR that another uid
  cannot enter fails `link::a_dialer_of_another_uid_needs_allow_other_uid`.
- The test `the_llms_files_equal_the_model` fails after a change of a document that the llms files copy: run
  `cargo test --bin podnet -- --ignored write_the_llms_files`.
- The `ts-headscale` test of the shims needs root for the target `tailscaled`; the workflow runs it with sudo.
- The black-box QA pass needs a user that is not root (the test machine has `user`, uid 1000) and the files in a
  directory that this user can read (`/opt/qaNN`).
- A body of an issue holds one state block of `pod-todo` at most. Keep the block when you replace a body.
- The session cannot close an issue by hand: the record closes issues through `issue-sync.yml`.

## Blockers

- podcrates (asks not in `v0.90.0`): COORD-145 #803 (ask 2), COORD-154 #822 (T-684),
  COORD-176 #899 (answered on `main` of podcrates), COORD-179 #908, COORD-180 #909, COORD-181 to COORD-184 (#950 to
  #953), COORD-187 #975, COORD-189 #977.
- Each other blocked entry names who must act in its `## Blocker`.
