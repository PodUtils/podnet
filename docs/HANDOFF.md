# Handoff

The current state for the next session, at 2026-12-26. Replace the content of this file at the end of each turn; do
not add a log. Git keeps the history. The work order is `TODO/PROGRESS.md`; each entry is in `TODO/INDEX.md`.

## In flight

- `v0.4.0-beta.30` takes PodUtils/podcrates `v0.97.0`. It has the network of the guests of ToolKit's `dot_bridge` (GitHub
  #1075): `optional:` (T-954), `tailscale:` (T-955), `user_rules:` (T-956), the kept fake addresses (T-957), the token of
  a team (T-953) and `warp tun` closed by default (T-958). Its notes are `docs/releases/v0.4.0-beta.30.md`.
- `--team-token` and the closed ports of `warp tun` were not seen with a real organization. The team of #1075 tests them with
  the release. Their result goes into the notes of the next version.
- ToolKit's `dot_bridge` 0.2.0 takes `v0.4.0-beta.30`, and `podnet relay` pairs for groups of machines.
- GitHub does not show the 111 issues of `Nemo-010`. The record has them as `deleted`. Their open entries stay open.
  `docs/reports/nemo-010-issues.md` and `docs/reports/nemo-010-issues-2.md` hold the text.

## beta.30, before the release

- Committed in the release branch: the guest network of `dot_bridge` (T-953 to T-958), the relay repairs (T-963, T-965),
  the fake-name table that begins above the first addresses after an update (T-986), the UDP table that makes room
  (T-994), and the guard against a hostile TCP segment that stopped a stack (T-998; `window_buffer`). Each `StackConfig`
  of podnet gives its buffer a size of 65535 shifted left.
- Three repairs are not merged yet. `warp tun` DNS in a namespace (T-974): reviewed, each finding repaired, ready. The
  dead flows (T-971): the code is done, and a review found two flows that must not end (a client that sent all its bytes
  and closed; a new wire of the same guest that kills its container flows); repair both before the merge. The optional
  proxy that is dead from the start (T-975): in its last checks.
- One restart test of the fake names failed once under load (9176 against 9192); run it on a quiet machine before the
  release.

## Next step

`v0.4.0-beta.31` takes podcrates `v0.98.0`:

1. The rest of T-969 (the stack of WARP), and the pair of `podnet relay`: a file for the operator, the resumable layer by
   default, the renewal (T-962), T-964, T-967, T-968, T-970.
2. An explicit rule that opens exactly its blocked net, off by default (`rule_opens`), and `--check --to` with the policy
   of a guest.
3. The findings of the QA pass of `v0.4.0-beta.30`: T-976 to T-985, T-987, T-988. The findings of the audit of the memory:
   T-972, T-973, T-989 to T-991. The egress policy and the relay: T-992. The flow that meets a lost WARP: T-995.
4. One allocator for the release builds of podcrates, podnet and podssh (`docs/decisions.md`, 2026-12-25). Then the CPU of a
   sealed node (T-966) and of the guest path again.
5. The network between machines (T-959) with `podssh net`; `podnet route` that replaces itself in place (T-960); the
   measurement against passt (T-961).
6. The P3 findings T-893 to T-905, T-907, T-921 to T-943, T-945 to T-950 and T-952; T-888 to T-892, T-871, T-868, T-909,
   T-910, T-912 and T-914.

## Blockers

None of the code. A release of podnet follows the tag of podcrates that it takes.
