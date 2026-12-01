# podnet: the studies of 2026-11-05

These reports are the input of the plan in `TODO/` and of the rulings of
2026-11-05 in `docs/decisions.md`. They describe the code at commit
3bed023 (0.3.0-beta.12 and one fix). Paths and line numbers in them refer to
that commit and can differ now. The record in `TODO/` is the plan; these reports are the
evidence behind it.

## The goal

* podnet is the main CLI and crate. The Cloudflare tunnel part is one
  adapter among others.
* `podnet-netns` is the netns crate of podnet (library only).
* podnet runs in restricted hosts (sandboxes, containers with no
  `CAP_NET_ADMIN`, proxy-only egress) and gives networking there, with
  more networks and more features.
* With all the pieces, podnet is also a router, a file server, a file
  transfer tool and a git host.
* Overlay networks are built (`docs/networks.md`): Tailscale through
  `tailscaled`, NetBird and WireGuard. Tailscale in the process waits for
  `pod-ts` (T-123, T-124).
* Plan tracking is the record in `TODO/`. GitHub issues are its inbox, and
  the record sets their state.
* No feature or capability of the code may be lost. Compatibility with
  older releases is not required (beta).
* One static binary for each target; no change by the server provider is
  necessary; the user brings the network; the defaults work.

## The reports

| Report | Subject |
| --- | --- |
| `rename.md` | The names of podnet by kind, the self-update chain, the rules for a change of a name |
| `architecture.md` | File sizes, the module graph, the adapter traits, the order of steps (it plans 8 crates; podnet ships five, `docs/decisions.md`, 2026-11-05, Shared crates, plus `podnet-todo` and `podnet-capi` outside the release build) |
| `parity-checklist.md` | Each command, flag, variable, JSON document and live step, to tick after each step |
| `capabilities.md` | Router, file server, file transfer, git hosting: what exists, what is missing |
| `mwan-field.md` | The multi-WAN experiment, the lab kit bugs, the field report of beta.12 |
| `vn.md` | The vn virtual network prototype: what to port |
| `podssh.md` | The TODO model of podssh, its overlays, its conventions |
| `overlays.md` | NetBird, Firezone and ZeroTier as networks (T-118, 2026-11-11) |
| `iroh-relay.md` | The iroh road, and a relay and mailbox of podnet's own (T-130, 2026-11-11) |
| `native-git.md` | A native git server with no installed `git`: gix, the protocol, the size, what podnet writes (T-122, 2026-11-11) |
| `guest-wire-router.md` | The constraints of a guest-wire router on `pod-netstack`: tuple reuse, the dial and the handshake, the UDP queue (T-176, 2026-11-12) |
| `direction-split-tcp.md` | The design of the TCP part of the direction split of a router group (T-179) |
| `podssh-copy.md` | What podnet copies from podssh, and in which order |
| `hosted-relays.md` | The relays and mailboxes that others host for free: the magic-wormhole mailbox on 443, piping-server, the n0 iroh relays, Pinggy (2026-11-11) |
| `cf-edge-standins.md` | Stand-ins for the Cloudflare Tunnel edge and the quick-tunnel service: what exists, what podnet built for CI (T-316, 2026-11-12) |
| `hard-problems.md` | 32 hard or blocked problems of podnet and podcrates (H-01 to H-32, 2026-11-20) |
| `hard-problems-results.md` | Research answers, grades, and landed fixes for H-01 to H-32 (2026-11-20 to 2026-11-23) |

The field report itself is in `docs/reports/field-report-2026-11-05.md`.
The attachments (the mwan program, the lab kit, the vn kit) are not in the
repository. The lab kit holds private keys of WARP devices.
