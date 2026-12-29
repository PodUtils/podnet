# Handoff

The current state for the next session, at 2026-12-29. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.31` is the code of `main`. It holds the take of podcrates `v0.99.0`. Its notes are
  `docs/releases/v0.4.0-beta.31.md`.
- `local-b31-opens` (a local branch): `rule_opens` (T-1022), for beta.32. It does not land before the repairs of its safety
  review; the entry has the findings.
- `local-perf` (a local branch) has a copy with no buffer for an idle flow (T-961).
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization.
- GitHub does not show the issues of `Nemo-010`. The record has them as `deleted`, and `docs/reports/` holds their
  text.

## Next step

1. The release of `v0.4.0-beta.31`, when it is not out: `ci`, `gate`, the dry run, the publish and the release proofs
   (`docs/maintenance.md`, Release).
2. The first commit of beta.32 writes the ruling of the owner into `docs/decisions.md`: public servers of other parties
   (DERP, iroh, WARP) are in use by default, and a flag or a key turns each off.
3. T-1047: one name with several ways. The work order has the rest.

## Blockers

None.
