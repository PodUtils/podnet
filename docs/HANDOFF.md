# Handoff

The current state for the next session, at 2026-12-29. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.30` is the newest release. ToolKit's `dot_bridge` uses it.
- `v0.4.0-beta.31` WAITS for the tag `v0.99.0` of podcrates. Do not release it before: a plain upload through
  `relay connect` can stop for ever with an older podcrates.
- `local-b31` (worktree `podnet-wt/b31`), linear on `main`, holds all of the work with podcrates `v0.98.1`. Nothing of
  it is pushed. The notes are `docs/releases/v0.4.0-beta.31.md`.
- `local-b31-pc99` is `local-b31` and one commit: the take of podcrates `v0.99.0` with its notes. Before the tag, the lock
  files are missing. It is the branch that lands.
- `local-b31-model`: the third review of the ends of a flow (T-1011, T-1021), with a random test.
- `local-b31-opens`: `rule_opens` (T-1022), for beta.32. It does not land before the repairs of its safety review; the
  entry has the findings.
- `local-perf` has a copy with no buffer for an idle flow (T-961).
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization.
- GitHub does not show the issues of `Nemo-010`. The record has them as `deleted`, and `docs/reports/` holds their
  text.

## Next step

1. Take the result of the third review. Test `local-b31-pc99` on the candidate of podcrates.
2. A candidate build for the team that leases machines.
3. After the tag: the lock files, `.github/workflows/issue-sync.yml`, T-1009 to done, the counts, the citations and the llms
   files, the version, all tests, the final build in the pinned image, the whole table of measurements, the smoke and
   upgrade tests and the QA pass.
4. Land on `main`, then `ci`, `gate`, the dry run, the publish and the release proofs (`docs/maintenance.md`,
   Release).

## Blockers

The tag `v0.99.0` of PodUtils/podcrates.
