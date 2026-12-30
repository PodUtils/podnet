# Handoff

The current state for the next session, at 2026-12-30. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.32` is out. `main` has its code. The next beta is `v0.4.0-beta.33`.
- Work on local branches, not reviewed as a whole and not joined: `local-t960` (a new version takes over a running router, T-960), and
  four sets of small defects: `local-set-warp`, `local-set-route`, `local-set-kernel`, `local-set-commands`.
- podcrates gets two patches from here: a second WARP session after a silent one (T-980), and another name after a quick-tunnel name with one
  more level (T-1016). They come with a tag of podcrates.
- Cloudflare gives most names of quick tunnels no DNS record. The lane of the gate gives podnet a second tunnel when the one of
  `cloudflared` works.
- `local-b31-opens` (a local branch): `rule_opens` (T-1022). It does not land before the repairs of its safety review; the entry has the
  findings.
- `local-perf` (a local branch) has a copy with no buffer for an idle flow (T-961).
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization.
- GitHub does not show the issues of `Nemo-010`. The record has them as `deleted`, and `docs/reports/` holds their
  text.

## Next step

1. T-960: the second reading of `local-t960`, then the join.
2. T-1032: the small program with the relay commands. Its files are on `main` now (T-1047).
3. The work order has the rest.

## Blockers

None.