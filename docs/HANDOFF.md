# Handoff

The current state for the next session, at 2026-12-31. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

If the checkout has a local `.tmp/HANDOVER.md`, read it before the work order. It holds the work in progress that is not on `main`.

## In flight

- `v0.4.0-beta.32` is out. `main` has its code and no change of the program after it. The next beta is `v0.4.0-beta.33`.
- Work on local branches of one computer, not reviewed as a whole and not joined. Its `.tmp/HANDOVER.md` and `.tmp/BRANCHES.md` have each tip
  and state. A hosted checkout does not have them.
  - `local-t960`: a new version takes over a running router (T-960).
  - `local-set-warp`, `local-set-route`, `local-set-kernel`, `local-set-commands`: four sets of small defects of the QA passes.
  - `local-t1032`: a first form of the small program with the relay commands (T-1032).
  - `local-b31-opens` and `local-b31-opens-probes`: `rule_opens` and the tests of its safety review (T-1022). It does not land before
    the repairs.
  - `local-perf`: a copy with no buffer for an idle flow (T-961).
- podcrates has a patch from here: a second WARP session after a silent one (T-980). Another name after a quick-tunnel name with one more
  level (T-1016) is asked of podcrates. Both come with a tag of podcrates.
- Cloudflare gives most names of quick tunnels no DNS record. The lane of the gate gives podnet a second tunnel when the one of
  `cloudflared` works.
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization.
- GitHub does not show the issues of `Nemo-010`. The record has them as `deleted`, and `docs/reports/` holds their
  text.

## Next step

1. T-1060: a login to a pair with two ways takes 0.89 s. It must take 0.79 s or less, as in `v0.4.0-beta.31`.
2. T-960: read `local-t960` as a whole, then join it. Then the four sets.
3. T-1061: each file of a release has its line in `SHA256SUMS`, from `v0.4.0-beta.33` on.
4. The work order has the rest.

## Blockers

None.
