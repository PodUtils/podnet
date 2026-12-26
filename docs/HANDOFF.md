# Handoff

The current state for the next session, at 2026-12-26. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.30` is the release of this commit. It takes PodUtils/podcrates `v0.97.0`. It has the network of the
  guests of ToolKit's `dot_bridge` (GitHub #1075): `optional:` (T-954, T-975), `tailscale:` (T-955), `user_rules:`
  (T-956), kept fake addresses (T-957), the team token (T-953), `warp tun` closed by default (T-958), and a router that
  runs for days (T-969, T-971, T-994, T-998, T-1010). Its notes are `docs/releases/v0.4.0-beta.30.md`.
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization. The team of #1075 tests
  them with the release. Their result goes into the notes of the next version.
- ToolKit's `dot_bridge` 0.2.0 takes `v0.4.0-beta.30`, and `podnet relay` pairs for groups of machines.
- The relay pair by file, its renewal and `relay connect --wait` (T-962, T-964, T-967) are on the local branch
  `local-pair`, for `v0.4.0-beta.31`.
- GitHub does not show the 111 issues of `Nemo-010`. The record has them as `deleted`. Their open entries stay open.
  `docs/reports/nemo-010-issues.md` and `docs/reports/nemo-010-issues-2.md` hold the text.

## Next step

1. Finish the release: `ci`, `live`, `deny` and `gate` green on this commit, the dry run, the publish, the proofs
   (`docs/maintenance.md`, Release), and the hand-off to the consumers.
2. `v0.4.0-beta.31`: take podcrates `v0.98.1` (the rest of T-969, the WARP stack, and T-1008) and `v0.99.0` (one allocator, a faster
   guest path) by T-137; merge `local-pair`.
3. T-970, T-973 and the findings of the QA pass of `v0.4.0-beta.30` (T-976 to T-985, T-987, T-988), then T-972, T-989 to
   T-992, T-995 to T-997, T-1002 to T-1009 and T-1011 to T-1017. Many of them are done on the local branches `local-31` and
   `local-qa31`: merge them first.
4. The network between machines (T-959) with `podssh net`; the restart of `podnet route` in place (T-960); the comparison
   against passt (T-961); the CPU of a sealed node after the change of the allocator (T-966).
5. The P3 findings T-893 to T-905, T-907, T-921 to T-943, T-945 to T-950 and T-952; T-888 to T-892, T-871, T-868, T-909,
   T-910, T-912 and T-914.

## Blockers

None of the code. A release of podnet follows the tag of podcrates that it takes.
