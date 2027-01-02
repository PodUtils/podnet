# Index

Each entry of the work record, one row each, sorted by id. The entry is in
the area file that its row links. It closes there, with its Prove run and
the result written.

`TODO/PROGRESS.md` has the only work order. `TODO/RULES.md` gives the rules
of the record. `TODO/issues.md` maps each GitHub issue to its entries.

`cargo todo set` and `cargo todo counts` derive the counts from the rows.
`cargo todo check` makes sure that the counts, the rows and the entries
agree.

## Values

**Priority.**

- **P0**: correctness fails, data is lost, or the process stops.
- **P1**: a documented capability does not work, or a flag does nothing.
- **P2**: worth doing; nothing is wrong without it.
- **P3**: worth recording, so that nobody must find it again.

**Effort.** S is less than one day. M is some days. L is one week. There
is no XL: make two entries.

**Status.** `open`, `partial`, `blocked` or `done` (`TODO/RULES.md`).

**Milestone.** `M0` to `M9`, as in `TODO/ROADMAP.md`: M0 Record, M1
Rename, M2 Split, M3 Crates, M4 Adapters, M5 Fixes, M6 Services, M7 Pods,
M8 Overlays, M9 Later.

**Category.** `defect`, `feature`, `measurement`, `release`, `chore`,
`research` or `docs`.

## Entries

**1059 entries: 75 open, 10 partial, 13 blocked, 961 done.**

| Priority | open | partial | blocked | done | total |
| --- | --- | --- | --- | --- | --- |
| P0 | 0 | 0 | 0 | 2 | 2 |
| P1 | 6 | 1 | 1 | 130 | 138 |
| P2 | 12 | 5 | 5 | 449 | 471 |
| P3 | 57 | 4 | 7 | 380 | 448 |
| **All** | 75 | 10 | 13 | 961 | 1059 |

| ID | Priority | Effort | Milestone | Category | Status | Item |
| --- | --- | --- | --- | --- | --- | --- |
| [T-001](deferred.md) | P3 | S | M9 | chore | blocked | Tracking: dev work in a sandbox with basic networking, and launch once and forget (GitHub #89) |
| [T-002](deferred.md) | P2 | M | M9 | feature | done | `warp proxy --l4`: the L4 door answers 403 to each form of the CONNECT (GitHub #140) |
| [T-003](deferred.md) | P2 | S | M9 | feature | partial | `warp register`: enrol through a Zero Trust team token (GitHub #149) |
| [T-004](deferred.md) | P3 | M | M9 | feature | done | TLS: send an encrypted ClientHello on the hops that publish a config (GitHub #151) |
| [T-005](deferred.md) | P2 | S | M9 | release | blocked | crates.io: publish the library and the CLI (GitHub #161) |
| [T-006](deferred.md) | P2 | S | M9 | release | blocked | crates.io: the workspace version and the `podnet-netns` requirement are prereleases (GitHub #222) |
| [T-007](deferred.md) | P2 | S | M9 | release | blocked | crates.io: the name `cfrs` belongs to another project; choose a package name (GitHub #224) |
| [T-008](record.md) | P1 | S | M0 | chore | done | A parity snapshot: the command tree, the public items and the test list, with a diff of two runs |
| [T-009](record.md) | P1 | S | M0 | chore | done | A size check: at most 800 lines in each source file, with an allowlist that can only shrink |
| [T-010](record.md) | P1 | M | M0 | chore | done | A layer check: no module refers to a module of a higher layer, with an allowlist of 18 references that can only shrink |
| [T-011](record.md) | P2 | M | M0 | chore | done | Loopback tests for the commands that have no behaviour test, before the splits |
| [T-012](record.md) | P2 | L | M0 | chore | done | WARP stand-ins on the loopback: the registration API and a MASQUE edge, with tests of the WARP commands |
| [T-013](record.md) | P2 | S | M0 | chore | done | A daily check that the record's list of GitHub numbers agrees with GitHub |
| [T-014](record.md) | P2 | S | M0 | docs | done | The milestones M0 to M9 in a roadmap, and the open work of the maintenance page in the record |
| [T-015](record.md) | P3 | S | M2 | chore | done | CI checks that each pushed commit moved the citations of the files that it changed |
| [T-016](rename.md) | P1 | M | M1 | chore | done | Rename `cfrs` to `podnet` in the code, the tests, the workflows, the scripts and the documents |
| [T-017](rename.md) | P2 | S | M1 | docs | done | The documents and the scripts state the facts of the old name |
| [T-018](rename.md) | P2 | S | M1 | docs | done | `CLAUDE.md` names `podnet`, its crates and the record |
| [T-019](rename.md) | P1 | M | M1 | chore | done | Drop the `pod-netns` binary, and move its integration tests to the root crate |
| [T-020](rename.md) | P1 | S | M1 | chore | done | Rename the crate `pod-netns` to `podnet-netns` |
| [T-021](rename.md) | P1 | S | M1 | chore | done | Verify the GitHub redirects after the transfer of the repository to PodUtils |
| [T-022](rename.md) | P1 | S | M1 | release | done | The version `0.4.0-beta.1`, and its release note with each breaking change |
| [T-023](rename.md) | P1 | S | M1 | release | done | Publish `v0.4.0-beta.1`: the dry run, the publish and the release proofs |
| [T-024](rename.md) | P2 | S | M1 | chore | done | The update checks pass against a podnet release again |
| [T-025](rename.md) | P2 | S | M1 | chore | done | The image `ghcr.io/podutils/podnet` is public |
| [T-026](split.md) | P2 | M | M2 | chore | done | Move the unit tests of nine files into their own files |
| [T-027](split.md) | P2 | M | M2 | chore | done | `src/main.rs` to a CLI module, part 1: the signals, the help, the argument rewrites and the shared options |
| [T-028](split.md) | P2 | M | M2 | chore | done | `src/main.rs` to a CLI module, part 2: the host commands and the `net` commands |
| [T-029](split.md) | P2 | M | M2 | chore | done | `src/main.rs` to a CLI module, part 3: the server commands |
| [T-030](split.md) | P2 | M | M2 | chore | done | `src/main.rs` to a CLI module, part 4: the WARP arguments, the client and `warp up` |
| [T-031](split.md) | P2 | M | M2 | chore | done | `src/main.rs` to a CLI module, part 5: the other WARP subcommands |
| [T-032](split.md) | P2 | M | M2 | chore | done | `src/main.rs` to a CLI module, part 6: the unit tests go to the modules that they test |
| [T-033](split.md) | P2 | M | M2 | chore | done | Split `src/egress.rs`, `crates/podnet-core/src/detach.rs`, `src/update.rs` and `src/doctor.rs` |
| [T-034](split.md) | P2 | M | M2 | chore | done | Split `crates/podnet-vnet/src/stack.rs` |
| [T-035](split.md) | P2 | M | M2 | chore | done | Split `src/warp/ip.rs`, `src/warp/session.rs` and `src/warp/wg.rs` |
| [T-036](split.md) | P2 | M | M2 | chore | done | Split `src/warp/mod.rs` and `src/warp/proxy.rs` |
| [T-037](split.md) | P2 | M | M2 | chore | done | Split `src/relay_reverse.rs` and `crates/podnet-serve/src/share/mod.rs` |
| [T-038](split.md) | P2 | M | M2 | chore | done | Split `crates/podnet-serve/src/feature/mod.rs` and `src/proxy.rs` |
| [T-039](split.md) | P2 | M | M2 | chore | done | Split `src/edge_h2.rs` and `src/tunnel.rs` |
| [T-040](split.md) | P2 | L | M2 | chore | done | Split the seccomp backend and the netns backend of the pod crate |
| [T-041](split.md) | P2 | M | M2 | chore | done | Split the four large test files |
| [T-042](split.md) | P2 | M | M2 | chore | done | Cut the upward references 1 to 7: `net`, `util`, `fetch`, `hop`, `report`, `detach` and `relay_reverse` |
| [T-043](split.md) | P2 | M | M2 | chore | done | Cut the upward references 8, 9 and 18: a WebSocket bridge and `Metered` in the core |
| [T-044](split.md) | P2 | L | M2 | chore | done | Cut the upward references 10 to 17: the WARP QUIC configuration, `ShareLink`, `RULE_KEYS`, `connect_tunnel` and the edge side of `ws` |
| [T-045](split.md) | P2 | S | M2 | chore | done | Each file is under 800 lines, and the allowlists of the size check and the layer check are empty |
| [T-046](crates.md) | P2 | M | M3 | chore | done | Prepare the workspace for more crates: the print macros, the build facts, the scans, the package list and the test helpers |
| [T-047](crates.md) | P2 | L | M3 | chore | done | Extract the crate `podnet-core` |
| [T-048](crates.md) | P2 | M | M3 | chore | done | Extract the crate `podnet-vnet`, with the C sources of the shims |
| [T-049](crates.md) | P2 | S | M3 | chore | done | The relay client of podnet becomes the shared crate `pod-relay` |
| [T-050](crates.md) | P2 | M | M3 | chore | done | Move the WARP adapter to the shared crate `pod-warp` in `PodUtils/podcrates` |
| [T-051](crates.md) | P2 | M | M3 | chore | done | Extract the crate `podnet-serve`, with the library-only modules |
| [T-052](crates.md) | P2 | M | M3 | chore | done | Move the Cloudflare adapter to the shared crate `pod-cloudflare` in `PodUtils/podcrates` |
| [T-053](crates.md) | P2 | M | M3 | chore | done | The root package is the CLI and a facade that keeps each library path |
| [T-054](crates.md) | P2 | S | M3 | release | done | A prerelease after the crate split, with the static builds of each target |
| [T-055](adapters.md) | P2 | M | M4 | feature | done | The network types in `podnet-core`: a target, a dialer, datagrams, a network and its link |
| [T-056](adapters.md) | P2 | M | M4 | feature | done | Dialers for direct, the egress proxy, the relay, the pod upstream chains, the tailnet front door and the virtual network |
| [T-057](adapters.md) | P2 | M | M4 | feature | done | A dialer and datagrams for WARP |
| [T-058](adapters.md) | P2 | M | M4 | feature | done | The combinators `Chain`, `Rules`, `Race` and `Failover` |
| [T-059](adapters.md) | P2 | M | M4 | feature | done | The registry of networks, the parser of network specs, and the rows of `doctor` |
| [T-060](adapters.md) | P2 | M | M4 | feature | done | `--via SPEC` on each command, with each old network flag as an alias |
| [T-061](adapters.md) | P2 | M | M4 | feature | done | One front door over a dialer for `warp proxy`, `pod --serve`, `net proxy` and `net tailscale` |
| [T-062](adapters.md) | P2 | M | M4 | feature | done | The service and ingress traits, with wrappers of the Cloudflare tunnel, the local listener, the relay node and the virtual network |
| [T-063](fixes.md) | P1 | M | M5 | defect | done | seccomp: a TCP socket stays tracked after its connect, and its options and addresses come from its entry |
| [T-064](fixes.md) | P1 | M | M5 | defect | done | seccomp: one entry for each socket of each process, and copies of a descriptor are tracked |
| [T-065](fixes.md) | P3 | S | M5 | feature | done | seccomp: hand a plain upstream descriptor to the program after its handshake |
| [T-066](fixes.md) | P2 | M | M5 | defect | done | seccomp: ICMP datagram sockets, `recvmmsg`, and UDP names over 255 bytes |
| [T-067](fixes.md) | P2 | M | M5 | defect | done | seccomp: a slow `connect` dial does not stop the supervisor for the other calls |
| [T-068](fixes.md) | P1 | M | M5 | defect | done | WARP: a probe of the TCP data path renews a session that carries no TCP |
| [T-069](fixes.md) | P1 | L | M5 | defect | done | `warp tun`: a SYN probe of the session, and `--session-max-age` |
| [T-070](fixes.md) | P1 | S | M5 | defect | done | `warp exec`, `warp shell` and `warp nc` find a running `warp up` with another state directory |
| [T-071](fixes.md) | P2 | M | M5 | feature | done | `warp exec` and `warp shell` take `--backend`, name the backend in one line, and log the seccomp emulation |
| [T-072](fixes.md) | P2 | S | M5 | defect | done | `warp tun` sets `rp_filter` to 0 on its interface |
| [T-073](fixes.md) | P2 | M | M5 | defect | done | `warp forward`: the pins of `--resolve`, and the list of forwards |
| [T-074](fixes.md) | P2 | L | M5 | defect | done | `warp export`: the reserved bytes in the file, `--check`, and a TCP probe on the WireGuard leg |
| [T-075](fixes.md) | P2 | S | M5 | defect | done | The datagram socket of the vnet shim takes the same user only |
| [T-076](fixes.md) | P3 | S | M5 | chore | done | A CI job runs the tests with the loopback down |
| [T-077](fixes.md) | P2 | S | M5 | defect | done | An ingress `path:` rule matches the decoded path, as cloudflared does |
| [T-078](fixes.md) | P3 | S | M5 | defect | done | `pod doctor` uses the verdict words of `doctor` and has a `schema` key |
| [T-079](fixes.md) | P3 | S | M5 | measurement | done | Read the numbers of #206 and #184 in a live run |
| [T-080](fixes.md) | P3 | M | M5 | feature | done | The errors of a config file name the line |
| [T-081](fixes.md) | P2 | S | M5 | feature | done | The tailnet front door warns when `tailscaled` is not logged in |
| [T-082](services.md) | P2 | S | M6 | feature | done | `connect --stdio` for an SSH `ProxyCommand` through `tunnel --forward` |
| [T-083](services.md) | P2 | S | M6 | feature | done | A relay node serves a handler in the process, with no socket file |
| [T-084](services.md) | P2 | M | M6 | feature | done | One HTTP authentication layer for the local listener, the tunnel and the relay |
| [T-085](services.md) | P2 | M | M6 | feature | done | A ustar writer and reader, and a directory as one tar download of the file server |
| [T-086](services.md) | P2 | L | M6 | feature | done | Take the resumable layer, the end-to-end channel, the key identity and UDP in a stream from the shared crates |
| [T-087](services.md) | P2 | M | M6 | feature | done | `relay node` and `relay connect` resume a session past the limits of the relay |
| [T-088](services.md) | P2 | S | M6 | feature | done | File server: a directory listing in HTML and JSON |
| [T-089](services.md) | P2 | M | M6 | feature | done | File server: users with read and write roles, and a PIN, on each listener |
| [T-090](services.md) | P2 | M | M6 | feature | done | File server: uploads into the served tree with PUT and a multipart form |
| [T-091](services.md) | P2 | M | M6 | feature | done | `podnet serve DIR --via`, a local `share`, a directory in `share`, and the live step of the file server |
| [T-092](services.md) | P2 | L | M6 | feature | done | Git: a CGI runner for `git http-backend`, and the smart HTTP router |
| [T-093](services.md) | P2 | M | M6 | feature | done | Git: an SSH server for upload-pack and receive-pack |
| [T-094](services.md) | P2 | M | M6 | feature | done | `podnet git serve`: the repository root, `git init`, `git urls`, the tunnel, the relay and the live step |
| [T-095](services.md) | P2 | M | M6 | feature | done | Router: several WARP identities in one process, each with its own counters |
| [T-096](services.md) | P2 | M | M6 | feature | done | Router: groups of networks with weights and a kill switch |
| [T-097](services.md) | P2 | M | M6 | feature | done | Router: a TCP health check for each member, and `podnet route status` |
| [T-098](services.md) | P2 | M | M6 | feature | done | Router: doors with a default network, and rules to a network, a group or a refusal |
| [T-099](services.md) | P2 | M | M6 | feature | done | Router: `podnet forward` for each network, UDP forwards, a DNS door, and `podnet expose` |
| [T-100](services.md) | P2 | M | M6 | feature | done | Router: a config file, and `podnet route` with `--detach` and autostart |
| [T-101](services.md) | P2 | M | M6 | measurement | done | Router: the live step with WARP, the relay and direct, and a failover |
| [T-102](services.md) | P2 | M | M6 | feature | done | Take the mailbox client, the code words and the SPAKE2 phases from `pod-wormhole` |
| [T-103](services.md) | P2 | L | M6 | feature | done | The file-transfer protocol and the transit protocol of magic-wormhole |
| [T-104](services.md) | P2 | M | M6 | feature | done | The podnet relay as a carrier of a transfer |
| [T-105](services.md) | P2 | M | M6 | feature | done | `podnet send` and `podnet receive` |
| [T-106](services.md) | P2 | M | M6 | measurement | done | An interop test with the Python magic-wormhole, and the live step of a transfer of 100 MiB |
| [T-107](pods.md) | P2 | M | M7 | feature | done | seccomp: the pod lives past its first program |
| [T-108](pods.md) | P2 | S | M7 | feature | done | netns: the pod lives past its first program |
| [T-109](pods.md) | P2 | M | M7 | feature | done | `warp exec --detach --name N` keeps a pod under the supervisor |
| [T-110](pods.md) | P2 | M | M7 | feature | done | `warp exec --join N` runs a command in a detached pod |
| [T-111](pods.md) | P2 | M | M7 | feature | done | netns: generic UDP |
| [T-112](pods.md) | P3 | S | M7 | feature | done | netns: the gateway address reaches the loopback of the host, when the user asks |
| [T-113](pods.md) | P2 | S | M7 | feature | done | `warp exec` and `warp shell` try the netns backend first |
| [T-114](overlays.md) | P2 | M | M8 | chore | done | A headscale harness in CI for the `tailscaled` sidecar |
| [T-115](overlays.md) | P3 | S | M8 | feature | done | The tailnet as a network of the registry and of the router |
| [T-116](overlays.md) | P3 | S | M8 | feature | done | WireGuard: read a wg-quick file into a peer, with optional reserved bytes |
| [T-117](overlays.md) | P3 | M | M8 | feature | done | WireGuard: `wg:FILE` as a network over UDP or over a carrier |
| [T-118](overlays.md) | P3 | M | M8 | research | done | Research: NetBird, Firezone and ZeroTier as networks |
| [T-119](later.md) | P3 | M | M9 | feature | done | Router kernel mode: tables, rules and multipath routes through rtnetlink |
| [T-120](later.md) | P3 | M | M9 | feature | done | Router kernel mode: masquerade, an MSS clamp, an unreachable kill switch and `rp_filter` |
| [T-121](later.md) | P3 | S | M9 | feature | done | Router: export the groups as a JSON file of the mwan form |
| [T-122](later.md) | P3 | M | M9 | research | done | Research: a native git server with no installed `git` |
| [T-123](later.md) | P3 | M | M9 | feature | blocked | Tailscale in the process: take the fork of tailscale-rs through `pod-ts` |
| [T-124](later.md) | P3 | L | M9 | feature | blocked | Tailscale in the process: an adapter crate behind a feature that is off by default, with the static build proven |
| [T-125](later.md) | P3 | L | M9 | feature | done | A userspace WireGuard responder: `podnet wg serve` |
| [T-126](later.md) | P3 | M | M9 | feature | done | Egress through an `https://` proxy and through wstunnel |
| [T-127](later.md) | P3 | L | M9 | feature | done | Egress through VLESS, Shadowsocks and Wisp |
| [T-128](later.md) | P3 | L | M9 | feature | done | The DERP carrier through `pod-derp` |
| [T-129](later.md) | P3 | M | M9 | feature | done | An ACME client for a public listener |
| [T-130](later.md) | P3 | M | M9 | research | done | Research: the iroh road, and a relay and mailbox of podnet's own |
| [T-131](later.md) | P3 | L | M9 | chore | done | A crate that podnet and podssh share for the layer, the channel and the identity |
| [T-132](later.md) | P3 | S | M9 | chore | done | `try_update` in place of the macro `update_atomic!` |
| [T-133](later.md) | P3 | S | M9 | chore | done | Zig from the community mirrors in the release workflow |
| [T-134](later.md) | P3 | M | M9 | chore | done | A weekly watch of the relay contract |
| [T-135](fixes.md) | P3 | S | M5 | defect | done | `podnet pod` prints its own program name in each message and in `--version` |
| [T-136](rename.md) | P1 | S | M1 | defect | done | live: two runs in a row failed before the transfer of the repository (GitHub #311) |
| [T-137](crates.md) | P1 | M | M3 | chore | partial | podnet uses the shared crates of `PodUtils/podcrates` |
| [T-138](fixes.md) | P2 | S | M5 | defect | done | live: two runs in a row failed on the edge and WARP services (GitHub #316) |
| [T-139](fixes.md) | P2 | S | M5 | defect | done | The start of a session changes the global git identity and can drop commits of main |
| [T-140](fixes.md) | P2 | S | M5 | feature | done | `data_path` and the time of the last TCP probe in `status`, the ready document and `warp status` |
| [T-141](fixes.md) | P1 | S | M5 | defect | done | live: two runs in a row failed after the take of pod-dns and pod-services (GitHub #325) |
| [T-142](fixes.md) | P2 | M | M5 | defect | done | seccomp: closing a UDP socket stops its relay and frees three descriptors (GitHub #347) |
| [T-143](fixes.md) | P1 | M | M5 | defect | done | seccomp: a datagram written with `write(2)` leaves the pod (GitHub #347) |
| [T-144](fixes.md) | P2 | S | M5 | defect | done | seccomp: `bind` on a datagram socket is recorded, and `getsockname` reports it (GitHub #348) |
| [T-145](fixes.md) | P2 | S | M5 | defect | done | fake DNS: the pool refuses at its end, and names match without case (GitHub #349) |
| [T-146](fixes.md) | P2 | S | M5 | defect | done | seccomp: `connect(AF_UNSPEC)` dissolves the association of a datagram socket (GitHub #350) |
| [T-147](fixes.md) | P2 | S | M5 | defect | done | seccomp: a connected datagram socket takes datagrams from its peer only (GitHub #350) |
| [T-148](fixes.md) | P3 | S | M5 | defect | done | seccomp: datagram and ICMP sockets keep their IP-level options (GitHub #350) |
| [T-149](fixes.md) | P3 | S | M5 | research | done | seccomp: decide and document the ICMP error and PMTU limit of the UDP relay (GitHub #350) |
| [T-150](pods.md) | P3 | S | M7 | feature | done | seccomp: an accepted inbound connection goes to the program with no relay (GitHub #351) |
| [T-151](pods.md) | P3 | M | M7 | measurement | done | seccomp: measure the relay throughput, then replace the copy with splice (GitHub #351) |
| [T-152](pods.md) | P3 | S | M7 | research | done | netns: measure in-namespace netfilter on the target hosts (GitHub #352) |
| [T-153](later.md) | P3 | L | M9 | feature | done | netns: a backend with an in-namespace netfilter data plane (GitHub #352) |
| [T-154](fixes.md) | P2 | M | M5 | chore | done | seccomp: fuzz targets for the notification handlers (GitHub #353) |
| [T-155](fixes.md) | P3 | M | M5 | chore | done | seccomp: a differential check of the socket calls against the host kernel (GitHub #353) |
| [T-156](pods.md) | P2 | M | M7 | feature | done | pod: a `reject` action in `-r`, for TCP and for datagrams (GitHub #354) |
| [T-157](pods.md) | P2 | M | M7 | feature | done | pod: `--default-action` and a JSON flow record (GitHub #355) |
| [T-158](pods.md) | P3 | M | M7 | feature | done | pod: `--learn` and `--fail-on-violation` (GitHub #355) |
| [T-159](fixes.md) | P3 | S | M5 | docs | done | research documents are readings; fix the stale counts of the record (GitHub #356) |
| [T-160](fixes.md) | P2 | S | M5 | defect | done | tunnel verify: a name that this host cannot resolve yet keeps the tunnel up (GitHub #357) |
| [T-161](crates.md) | P2 | M | M3 | feature | blocked | relay node: renew the pair before it expires (GitHub #358) |
| [T-162](crates.md) | P3 | M | M3 | feature | done | relay: a host that stalls is tried last on the next connect (GitHub #359) |
| [T-163](crates.md) | P2 | M | M3 | feature | done | relay: the session budget comes from the pool document (GitHub #360) |
| [T-164](fixes.md) | P3 | S | M5 | docs | done | Document `--no-verify` in the README, and say what it does not do (GitHub #361) |
| [T-165](later.md) | P3 | M | M9 | feature | done | The SSH forward-relay leg: supervise the session after `run()` returns (GitHub #362) |
| [T-166](later.md) | P3 | M | M9 | feature | done | The SSH relay leg: the relay, the user and the URL rule are data (GitHub #363) |
| [T-167](services.md) | P2 | M | M6 | feature | done | `net socksify`: route chosen destinations, not only the tailnet or all (GitHub #364) |
| [T-168](services.md) | P2 | S | M6 | feature | done | A passwd shim for any client on a host with no `/etc/passwd` (GitHub #365) |
| [T-169](fixes.md) | P2 | S | M5 | defect | done | `tunnel`: try the MASQUE door of the host's address family first, and take `--masque-endpoint` (GitHub #366) |
| [T-170](fixes.md) | P2 | S | M5 | defect | done | Quick-tunnel provisioning does not retry a DNS failure that cannot recover (GitHub #367) |
| [T-171](fixes.md) | P2 | S | M5 | defect | done | The verify loop names the remedy when the public name does not resolve (GitHub #367) |
| [T-172](later.md) | P3 | M | M9 | feature | done | A pin of the new public name while the process runs (GitHub #367) |
| [T-173](fixes.md) | P2 | S | M5 | feature | done | A WARP identity of another uid, with a consent variable (GitHub #368) |
| [T-174](pods.md) | P3 | M | M7 | feature | done | netns: a veth wire when `/dev/net/tun` is not there (GitHub #369) |
| [T-175](crates.md) | P2 | M | M3 | feature | done | DoH: keep one connection for each resolver server (an ask of pod-dns and pod-proxy) (GitHub #370) |
| [T-176](later.md) | P3 | S | M9 | research | done | Guest-wire router on smoltcp: the constraints of the TCP terminator and the UDP socket (GitHub #371 and #372) |
| [T-177](services.md) | P3 | S | M6 | feature | done | Router: `podnet route check`, a dry run of the rules (GitHub #375) |
| [T-178](later.md) | P3 | M | M9 | feature | done | Router: named group policies (`rr`, `minrtt`, `leastload`, `protect`) (GitHub #375) |
| [T-179](later.md) | P3 | S | M9 | research | done | Research: a direction split for asymmetric uplinks (GitHub #375) |
| [T-180](services.md) | P3 | M | M6 | feature | done | Router: write-side control of the members (select, rotate, reconnect, interval) (GitHub #376) |
| [T-181](pods.md) | P3 | M | M7 | feature | done | seccomp: a budget of tracked flows with counters, a documented ceiling and a doctor row (GitHub #376) |
| [T-182](fixes.md) | P2 | M | M5 | defect | done | `doctor --agent`: a row is `ok` only when the index host and the file host answer (GitHub #378) |
| [T-183](fixes.md) | P2 | S | M5 | defect | done | One port for an `http://` proxy URL with no port in podnet and podssh (GitHub #379) |
| [T-184](fixes.md) | P2 | S | M5 | defect | done | `doctor`: the relay row follows `--relay` and keeps a loopback relay (GitHub #380) |
| [T-185](fixes.md) | P1 | M | M5 | defect | done | A deadline for the client handshake of `net proxy`, `net tailscale` and `pod --serve` (GitHub #384) |
| [T-186](fixes.md) | P1 | S | M5 | defect | done | `net tailscale` and the other unix listeners claim the socket path first (GitHub #385) |
| [T-187](fixes.md) | P2 | M | M5 | defect | done | `net proxy --forward`: a real target may be a name, and the dial reports its hop (GitHub #386) |
| [T-188](fixes.md) | P2 | S | M5 | defect | done | `net proxy --forward` reports a failed bind before it prints the forward (GitHub #387) |
| [T-189](fixes.md) | P2 | S | M5 | defect | done | The switch counts each packet that it drops (GitHub #388, part 1) |
| [T-190](fixes.md) | P2 | M | M5 | defect | done | A stack over a switch link has bounded queues (GitHub #388, part 2) |
| [T-191](fixes.md) | P3 | S | M5 | defect | done | The listener table of `net doctor` names each command that listens (GitHub #389, part 1) |
| [T-192](fixes.md) | P3 | S | M5 | defect | done | A refused TCP bind exits 69 in each listener command (GitHub #389, part 2; GitHub #385 step 5) |
| [T-193](fixes.md) | P2 | M | M5 | defect | done | `net proxy --map` fills the gateway resolver and the shim table (GitHub #390) |
| [T-194](fixes.md) | P2 | S | M5 | defect | done | A relay `close` aborts the session task of the node (GitHub #391) |
| [T-195](fixes.md) | P2 | S | M5 | defect | done | `relay stop` checks the pair before it stops the local node (GitHub #392) |
| [T-196](fixes.md) | P2 | M | M5 | defect | done | The relay node drains and waits after a local end of stream (GitHub #393) |
| [T-197](fixes.md) | P2 | S | M5 | defect | done | The pair file is always mode 0600, and `load` checks the file (GitHub #394) |
| [T-198](fixes.md) | P3 | S | M5 | docs | done | `docs/protocol.md` and the test agree on the number of seed alternates (GitHub #395) |
| [T-199](fixes.md) | P2 | M | M5 | defect | done | `relay connect --listen` has the instance surface of `connect -L` (GitHub #396) |
| [T-200](crates.md) | P2 | M | M3 | feature | blocked | The reverse road of the relay uses the alternate hosts (GitHub #397) |
| [T-201](fixes.md) | P3 | S | M5 | defect | done | `WebSocketTunnel` dials through the egress layer and parses IPv6 (GitHub #398) |
| [T-202](fixes.md) | P3 | S | M5 | defect | done | `serve` of a directory with no `index.html` logs no WARN for the 404 at `/` (GitHub #399) |
| [T-203](fixes.md) | P2 | S | M5 | defect | done | The ready line of `share --json` has `schema` and `podnet` (GitHub #400) |
| [T-204](fixes.md) | P2 | S | M5 | defect | done | `tunnel --config` refuses the origin flags (GitHub #401) |
| [T-205](fixes.md) | P3 | S | M5 | defect | done | A nested detached start does not inherit `PODNET_DETACH_SUPERVISED` (GitHub #402) |
| [T-206](fixes.md) | P2 | S | M5 | feature | done | `agent status --json` (GitHub #403) |
| [T-207](fixes.md) | P2 | S | M5 | defect | done | The library static path decodes `+` as a literal plus (GitHub #404) |
| [T-208](fixes.md) | P2 | S | M5 | defect | done | `warp up --tun` forwards `--replace` and refuses the flags it cannot forward (GitHub #405) |
| [T-209](fixes.md) | P2 | S | M5 | defect | done | `warp status` names the `warp-tun` instance (GitHub #406) |
| [T-210](fixes.md) | P3 | S | M5 | defect | done | The WARP+ label names the paid account types (GitHub #407) |
| [T-211](fixes.md) | P2 | S | M5 | defect | done | `warp down` and `warp up --persist` own the fish file only when podnet wrote it (GitHub #408) |
| [T-212](fixes.md) | P3 | S | M5 | docs | done | The README states that the rules apply to `warp proxy --l4` (GitHub #409) |
| [T-213](fixes.md) | P2 | M | M5 | defect | done | The WireGuard endpoint of a device record has one derivation (GitHub #410) |
| [T-214](fixes.md) | P3 | S | M5 | defect | done | `warp ssh-config` prints a `ProxyCommand` with the same quote as `--write` (GitHub #411) |
| [T-215](fixes.md) | P2 | S | M5 | defect | done | `warp proxy --dns` has a bound and a counter (GitHub #412) |
| [T-216](fixes.md) | P1 | S | M5 | feature | done | Freeze `doctor --json` as schema 1, with `--quick` (PodUtils/podcrates#35, A-N-04) |
| [T-217](fixes.md) | P1 | S | M5 | feature | done | `doctor --json`: a fixed block for the egress lanes (PodUtils/podcrates#35, A-C-10) |
| [T-218](rename.md) | P0 | M | M1 | release | done | A connector profile that holds within a minor version (PodUtils/podcrates#35, A-N-05) |
| [T-219](services.md) | P1 | M | M6 | feature | done | `podnet service install`: a hardened system unit (PodUtils/podcrates#35, A-N-11) |
| [T-220](services.md) | P1 | S | M6 | feature | blocked | `relay node` as a system service, with no operator act (PodUtils/podcrates#35, A-N-12) |
| [T-221](services.md) | P2 | M | M6 | feature | done | `podnet bench URL --json` (PodUtils/podcrates#35, A-N-15) |
| [T-222](fixes.md) | P2 | S | M5 | feature | done | `llms.txt`, `llms-full.txt` and `--help --json` (PodUtils/podcrates#35, A-X-19) |
| [T-223](fixes.md) | P3 | M | M5 | defect | done | seccomp: the TCP gaps that the differential check finds |
| [T-224](crates.md) | P1 | S | M3 | chore | done | podnet-netns calls `pod_proxy::udp` for the SOCKS5 datagram path |
| [T-225](fixes.md) | P1 | S | M5 | defect | done | The send poller of the WARP QUIC socket keeps its wake-up |
| [T-226](fixes.md) | P1 | S | M5 | defect | done | The netns backend moves a large TCP download at full speed with a bounded buffer |
| [T-227](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.2`: the dry run, the publish and the release proofs |
| [T-228](fixes.md) | P1 | S | M5 | defect | done | Each sender that waits on the WARP QUIC socket gets its wake-up |
| [T-229](pods.md) | P2 | M | M7 | research | done | Measure `podnet pod` with the official runner and three CI payloads |
| [T-230](pods.md) | P3 | S | M7 | feature | done | `pod doctor --json` states the hold level and what the seccomp backend does not hold |
| [T-231](pods.md) | P3 | S | M7 | feature | done | `podnet pod` refuses a run with no hold, and can apply the rules to loopback |
| [T-232](crates.md) | P3 | S | M3 | chore | done | The hand-off of the generic hold of the pod backends to `pod-hold` |
| [T-233](pods.md) | P2 | S | M5 | defect | done | seccomp: a dual-stack connect to the IPv4-mapped form of a fake address goes to the proxy as an address |
| [T-234](pods.md) | P2 | S | M5 | defect | done | netns: `parse_tcp_syn` reads a SYN in a header under 20 bytes and in a later fragment |
| [T-235](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.3`: the dry run, the publish and the release proofs |
| [T-236](services.md) | P2 | S | M5 | defect | done | `serve --ingress relay --detach` and `git serve --ingress relay --detach` report ready before the node is connected |
| [T-237](adapters.md) | P3 | M | M4 | feature | done | Front door: an opt-in `--early-reply` answers the client before the upstream connect and pipelines the SOCKS5 upstream handshake (GitHub #428) |
| [T-238](fixes.md) | P2 | S | M5 | defect | done | `listen::bind_private`: bind in a private 0700 directory, chmod, then rename into place, so the socket never has a wider mode under its name (GitHub #429) |
| [T-239](fixes.md) | P2 | M | M5 | defect | done | `install.sh` checks the release tag and reads SHA256SUMS strictly, `podnet update` does the same, and the install tests assert the downloader flags (GitHub #430) |
| [T-240](fixes.md) | P2 | M | M5 | defect | done | `warp tun --default-route`: keep the resolver backup on disk, restore it after a kill, set the mode of `resolv.conf`, and test the route table with `ip route get` (GitHub #431) |
| [T-241](fixes.md) | P2 | M | M5 | defect | done | `warp`: register under a lock, save the device before the enrolment step, and fail over the registration POST only when no response came (GitHub #432) |
| [T-242](services.md) | P3 | M | M6 | feature | done | Rules: warn when an earlier domain or cidr rule shadows a later one, and fail when the shadowed rule is a `reject` (GitHub #433) |
| [T-243](overlays.md) | P3 | M | M8 | feature | done | `net tailscale`: `--tailnet NAME` refuses to start or to dial when the daemon is in another tailnet, a doctor row shows the status, and the docs name `TS_FORCE_NOISE_443` (GitHub #434) |
| [T-244](later.md) | P3 | L | M9 | feature | done | `tunnel --inspect`: capture each exchange beside the copy helpers of `forward_http`, keep a ring, redact by default, replay over a 0600 socket (GitHub #435) |
| [T-245](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.4`: the dry run, the publish and the release proofs |
| [T-246](overlays.md) | P3 | S | M8 | feature | done | NetBird: the network spec `netbird:[PORT]` over the SOCKS5 listener of netstack mode |
| [T-247](overlays.md) | P3 | M | M8 | measurement | done | NetBird: measure netstack mode on a proxy-only host |
| [T-248](later.md) | P3 | L | M9 | feature | done | Router: a guest-wire router that ends guest TCP on smoltcp |
| [T-249](pods.md) | P2 | M | M7 | chore | done | netns: the router of the namespace runs on the interface of `pod-netstack` |
| [T-250](pods.md) | P2 | S | M7 | chore | done | CI: a root step that runs the netns tests that skip on a runner |
| [T-251](services.md) | P2 | S | M6 | feature | done | Transfer: the hosted magic-wormhole mailboxes on 443 as the default, with a choice that the code carries |
| [T-252](services.md) | P3 | M | M6 | feature | done | Transfer: a piping-server relay as a transit carrier of last resort |
| [T-253](services.md) | P3 | S | M6 | measurement | done | Live: probe the hosted mailboxes and relays from a proxy-only runner |
| [T-254](fixes.md) | P2 | M | M5 | chore | done | Housekeeping: one footnote for cfrs, no narrative history |
| [T-255](pods.md) | P2 | S | M7 | defect | done | seccomp: an IPv4-mapped loopback address is loopback |
| [T-256](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.5`: the dry run, the publish and the release proofs |
| [T-257](pods.md) | P2 | S | M7 | defect | done | doctor: the probes of the namespace allocate in a fork child |
| [T-258](fixes.md) | P3 | S | M5 | docs | done | Docs: stale or misleading comments and records (GitHub #459) |
| [T-259](fixes.md) | P2 | M | M5 | docs | done | The user documentation by topic: a short README and one document for each area |
| [T-260](fixes.md) | P2 | M | M5 | feature | done | doctor: probes for the lanes `masque_udp443` and `ws_upgrade` (GitHub #461, A-C-10) |
| [T-261](link.md) | P3 | M | M9 | feature | done | link: an Ed25519 key for each install, its fingerprint and an allow list (GitHub #466) |
| [T-262](link.md) | P3 | L | M9 | feature | done | link: the session of streams with credit flow control and keepalive (GitHub #466) |
| [T-263](link.md) | P3 | M | M9 | feature | done | link: the 10-minute resume of a session through pod-session (GitHub #466) |
| [T-264](link.md) | P3 | M | M9 | feature | done | link: a registry of carriers with an available() reason (GitHub #466) |
| [T-265](link.md) | P3 | M | M9 | feature | done | link: the commands listen, dial, status, close and carriers (GitHub #466) |
| [T-266](link.md) | P3 | M | M9 | feature | done | link: `peer:FINGERPRINT/SERVICE` as a network target and `forward -L LISTEN=peer:...` (GitHub #466 and #471) |
| [T-267](link.md) | P3 | M | M9 | feature | done | link: the control socket, its discipline and the status verb (GitHub #466) |
| [T-268](link.md) | P3 | L | M9 | feature | done | link: the TCP carrier with TLS 1.3, the accept side and the peer handshake (GitHub #467) |
| [T-269](link.md) | P3 | M | M9 | feature | done | link: the WebSocket carrier, its server half and its wrapper (GitHub #467) |
| [T-270](link.md) | P3 | M | M9 | feature | done | link: the HTTP/2 carrier with one bidirectional POST (GitHub #467) |
| [T-271](link.md) | P3 | M | M9 | feature | done | link: the HTTP/1.1 long-poll carrier (GitHub #467) |
| [T-272](link.md) | P3 | M | M9 | feature | done | link: the SSE and chunked-stream carrier (GitHub #467) |
| [T-273](link.md) | P3 | M | M9 | feature | done | link: the QUIC carrier (GitHub #467) |
| [T-274](link.md) | P3 | S | M9 | feature | done | link: the unix-socket carrier and its socketpair half (GitHub #467) |
| [T-275](link.md) | P3 | S | M9 | feature | done | link: the in-process memory carrier (GitHub #467) |
| [T-276](link.md) | P3 | L | M9 | feature | done | link: the UDP carrier with KCP (GitHub #468) |
| [T-277](link.md) | P3 | L | M9 | feature | done | link: a selective-repeat ARQ for any lossy carrier (GitHub #468) |
| [T-278](link.md) | P3 | L | M9 | feature | done | link: the DNS simplex carrier (GitHub #468) |
| [T-279](link.md) | P3 | L | M9 | feature | done | link: the object-storage simplex carrier (GitHub #468) |
| [T-280](link.md) | P3 | M | M9 | feature | done | link: the HTTP poll simplex carrier (GitHub #468) |
| [T-281](link.md) | P3 | L | M9 | feature | done | link: the DNS stream carrier with a pipelined query window (GitHub #469) |
| [T-282](link.md) | P3 | L | M9 | feature | done | link: the ICMP echo carrier (GitHub #469) |
| [T-283](link.md) | P3 | M | M9 | feature | blocked | link: a WireGuard peer as a carrier (GitHub #469) |
| [T-284](link.md) | P3 | L | M9 | feature | blocked | link: NAT traversal with a relay fallback (GitHub #469) |
| [T-285](link.md) | P3 | L | M9 | feature | done | link: signed route announcements (GitHub #470) |
| [T-286](link.md) | P3 | M | M9 | feature | done | link: the path-vector route table (GitHub #470) |
| [T-287](link.md) | P3 | L | M9 | feature | done | link: multi-hop forwarding of a session stream (GitHub #470) |
| [T-288](link.md) | P3 | M | M9 | feature | done | link: load balancing across link groups (GitHub #470) |
| [T-289](link.md) | P3 | M | M9 | feature | done | link: the local topology and the status view of a mesh (GitHub #470) |
| [T-290](link.md) | P3 | M | M9 | feature | done | link: per-hop access control for services and forwarding (GitHub #470) |
| [T-291](link.md) | P3 | M | M9 | feature | done | link: a SOCKS5 service at a peer (GitHub #471) |
| [T-292](link.md) | P3 | M | M9 | feature | done | link: an HTTP forward proxy service at a peer (GitHub #471) |
| [T-293](link.md) | P3 | S | M9 | feature | done | link: a raw passthrough service at a peer (GitHub #471) |
| [T-294](link.md) | P3 | M | M9 | feature | done | link: a Shadowsocks AEAD service at a peer (GitHub #471) |
| [T-295](link.md) | P3 | M | M9 | feature | done | link: a Trojan service at a peer (GitHub #471) |
| [T-296](link.md) | P3 | M | M9 | feature | done | link: an exec adapter that runs a program for each stream (GitHub #471) |
| [T-297](link.md) | P3 | M | M9 | feature | done | link: serve a file tree at a peer (GitHub #471) |
| [T-298](link.md) | P3 | L | M9 | feature | done | link: the AEAD record layer with negotiated suite and rekey (GitHub #472) |
| [T-299](link.md) | P3 | S | M9 | feature | done | link: snappy compression of records (GitHub #472) |
| [T-300](link.md) | P3 | S | M9 | feature | done | link: padding of records to buckets (GitHub #472) |
| [T-301](link.md) | P3 | M | M9 | feature | done | link: the replay window and the RESUME record (GitHub #472) |
| [T-302](link.md) | P3 | L | M9 | feature | done | link: split one session across an up carrier and a down carrier (GitHub #473) |
| [T-303](link.md) | P3 | M | M9 | feature | done | link: chain composition with a peer element and --check (GitHub #473) |
| [T-304](link.md) | P3 | L | M9 | feature | done | link: a C ABI with a header, a shared library and a static library (GitHub #474) |
| [T-306](link.md) | P3 | M | M9 | feature | done | link: the query keys of a carrier URL (GitHub #476) |
| [T-307](link.md) | P3 | M | M9 | feature | done | link: the write verbs of the control plane (GitHub #476) |
| [T-308](link.md) | P3 | S | M9 | feature | done | link: names for live links (GitHub #476) |
| [T-309](link.md) | P3 | M | M9 | feature | done | link: the redacted state dump and bug-report --include-link (GitHub #476) |
| [T-310](link.md) | P3 | M | M9 | feature | done | link: the component inventory command (GitHub #476) |
| [T-311](link.md) | P3 | M | M9 | feature | done | link: Cargo features for the link carriers and services (GitHub #476) |
| [T-312](fixes.md) | P2 | S | M5 | defect | done | tests/signals.rs: the test sends a stop signal before the ready of the command (flaky under load) |
| [T-313](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.6`: the dry run, the publish and the release proofs |
| [T-314](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.7`: the dry run, the publish and the release proofs |
| [T-315](fixes.md) | P1 | M | M5 | defect | done | live: `relay connect` hangs on the runner after the take of pod-relay (GitHub #483) |
| [T-316](fixes.md) | P2 | L | M5 | feature | done | A local stand-in of the quick-tunnel service and the edge, so that CI runs the quick tunnel with no call to Cloudflare |
| [T-317](pods.md) | P1 | S | M7 | defect | done | seccomp: a mapped loopback address is dialed direct, not through the chain (PodUtils/podrunner#69) |
| [T-318](fixes.md) | P2 | M | M5 | defect | done | ssh-relay: try the authentication methods the relay offers, and verify an RSA host key (GitHub #505) |
| [T-319](fixes.md) | P2 | S | M5 | feature | done | ssh-relay: a remote port from a flag, and from the service data (GitHub #506) |
| [T-320](later.md) | P3 | L | M9 | feature | done | net: a Dev Tunnels network for TCP streams (GitHub #503) |
| [T-321](later.md) | P3 | L | M9 | feature | done | net: a TURN network for UDP flows (GitHub #507) |
| [T-322](fixes.md) | P2 | S | M5 | defect | done | doctor: resolve the ssh-relay probe through the configured proxy (GitHub #504) |
| [T-323](fixes.md) | P2 | S | M5 | defect | done | live: the WebSocket step leaves its echo server, and waits 30 s for the DNS of a new name (GitHub #511) |
| [T-324](fixes.md) | P3 | S | M5 | defect | done | doctor: the test of a refused direct dial holds its port |
| [T-325](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.8`: the dry run, the publish and the release proofs |
| [T-326](fixes.md) | P2 | S | M5 | chore | done | Remove the ignore of RUSTSEC-2023-0071 when russh takes `rsa` 0.10.0 |
| [T-327](services.md) | P3 | M | M6 | feature | done | Router: add and remove a door and a network while the router runs (N-1) |
| [T-328](services.md) | P3 | S | M6 | feature | done | Router: rules by port, also on the loopback (N-2) |
| [T-329](services.md) | P3 | M | M6 | feature | done | `podnet exit --stdio`: a SOCKS5 exit on stdin and stdout (N-3) |
| [T-330](pods.md) | P3 | S | M7 | feature | done | `podnet pod --report FILE`: a JSON report of the backend and the hold (N-5) |
| [T-331](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.9`: the dry run, the publish and the release proofs |
| [T-332](fixes.md) | P1 | S | M5 | defect | done | QUIC over WARP after the take of pod-warp: the socket binds one address family (GitHub #523) |
| [T-333](fixes.md) | P1 | S | M5 | defect | done | link door: --resolve-at local tries only the first address of a name |
| [T-334](link.md) | P3 | S | M9 | feature | done | pod: the seccomp rule of a raw ICMP socket (GitHub #469) |
| [T-335](link.md) | P3 | S | M9 | feature | done | link: keep the routes of two next hops for one announcement (GitHub #470) |
| [T-336](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.10`: the dry run, the publish and the release proofs |
| [T-337](overlays.md) | P3 | S | M8 | feature | done | WireGuard: take the preshared key of `pod-wg` |
| [T-338](services.md) | P3 | S | M6 | feature | done | `podnet send --words N`: the count of words of a code |
| [T-339](fixes.md) | P2 | S | M5 | chore | done | Fuzz targets for the parsers of peer and file input that came after 2026-11-12 |
| [T-340](fixes.md) | P2 | S | M5 | chore | done | The parity checklist after the take of pod-warp, the router, the transfer and the carriers |
| [T-341](fixes.md) | P1 | S | M5 | defect | done | podnet receive: a directory can land more bytes and entries than the offer that the person accepted |
| [T-342](fixes.md) | P1 | S | M5 | defect | done | wg serve: a peer can send with the address of another peer when their AllowedIPs overlap |
| [T-343](fixes.md) | P2 | S | M5 | defect | done | link record: a middle node makes an end take 16 MiB for each record header that it sends |
| [T-344](fixes.md) | P2 | S | M5 | defect | done | podnet receive and send: the other end of a transfer can make this end dial thousands of hosts |
| [T-345](fixes.md) | P2 | M | M5 | defect | done | wg serve: one peer can take each flow of the server from the other peers |
| [T-346](fixes.md) | P2 | M | M8 | defect | done | link mesh: a neighbour can claim a direct link to each origin that it hears, and attract its routes |
| [T-347](fixes.md) | P3 | M | M5 | defect | done | Hardening: the low findings of the security review of 2026-11-14 |
| [T-348](fixes.md) | P1 | S | M5 | defect | done | capnp: a list in a segment that does not exist panics the reader of a message of the edge |
| [T-349](fixes.md) | P1 | S | M5 | defect | done | proxy: a password in the URL form of a Unix proxy shows in each line that names the proxy |
| [T-350](fixes.md) | P2 | S | M5 | defect | done | pod: a packet socket opens in a seccomp pod, and the raw rule of T-334 is in the supervisor |
| [T-351](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.11`: the dry run, the publish and the release proofs |
| [T-352](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.12`: the dry run, the publish and the release proofs |
| [T-353](link.md) | P3 | S | M9 | defect | done | link: a closed half can end the listener of a split session with "the carrier of the link ended" |
| [T-354](later.md) | P3 | S | M9 | feature | done | net: `devtunnel://` with a tunnel access token, or with no token |
| [T-355](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.13`: the dry run, the publish and the release proofs |
| [T-356](fixes.md) | P2 | S | M5 | defect | done | vnet shim: an IPv4-mapped IPv6 address gets the IPv4 abstract name |
| [T-357](fixes.md) | P2 | S | M5 | feature | done | vnet shim: `PODNET_VNET_FORWARD` sends a TCP destination to a unix socket path |
| [T-358](fixes.md) | P1 | L | M5 | chore | done | The release gate: each beta passes a scenario run of its own binary on restricted hosts |
| [T-359](fixes.md) | P2 | M | M3 | chore | done | One shared crate for the help and the manual of each PodUtils command line |
| [T-360](fixes.md) | P2 | S | M5 | defect | done | install.sh: a second run with the same version changes nothing and says so |
| [T-361](fixes.md) | P2 | S | M5 | defect | done | git init: make the root when it does not exist |
| [T-362](fixes.md) | P3 | S | M5 | defect | done | docs/cli.md: the completion command writes to a directory that can be absent |
| [T-363](fixes.md) | P2 | S | M5 | defect | done | net passwd-shim: the home of the entry is $HOME, not /state/home |
| [T-364](fixes.md) | P3 | S | M5 | measurement | done | live: two runs in a row failed at the quick tunnel; the rerun passed (GitHub #516) |
| [T-365](deferred.md) | P3 | L | M9 | feature | done | Deferred: carry a session in NTPv4 extension fields, SMTP and IMAP (GitHub #484) |
| [T-366](deferred.md) | P3 | L | M9 | feature | done | Deferred: carry a session through a TURN allocation, with RFC 6062 (GitHub #485) |
| [T-367](deferred.md) | P3 | L | M9 | feature | done | Deferred: close four QUIC gaps: MASQUE enrolment, HTTP/3 shape, version, connection ID (GitHub #486) |
| [T-368](deferred.md) | P3 | L | M9 | feature | partial | Deferred: register third-party services as roads, with a watch, a date and a count (GitHub #489) |
| [T-369](deferred.md) | P3 | L | M9 | feature | done | Deferred: switch after a real handshake, with a cover script and multiplexed cover (GitHub #491) |
| [T-370](deferred.md) | P3 | L | M9 | feature | done | Deferred: shape the record layer: padding profiles, entropy, first flight, pacing (GitHub #493) |
| [T-371](deferred.md) | P3 | L | M9 | feature | done | Deferred: shape the application: deferred responses, a generator, carriers in the payload (GitHub #494) |
| [T-372](deferred.md) | P3 | L | M9 | feature | done | Deferred: add a packet sidecar: desync search, disagreement probe, fake TCP, bonding (GitHub #495) |
| [T-373](deferred.md) | P3 | L | M9 | feature | done | Deferred: keep the session end to end: opaque destination and keys from the ends (GitHub #496) |
| [T-374](deferred.md) | P3 | L | M9 | feature | done | Deferred: make the pool live, the budget per deployment, tokens expiring, hosts movable (GitHub #497) |
| [T-375](deferred.md) | P3 | L | M9 | feature | done | Deferred: resume a session across hours, and serve the full service surface at a peer (GitHub #498) |
| [T-376](deferred.md) | P3 | L | M9 | feature | done | Deferred: carry a session with no network: serial, HF, spool, discovery, pairing (GitHub #499) |
| [T-377](deferred.md) | P3 | L | M9 | feature | done | Deferred: state the host runtime: no open port, classified egress, stated limits (GitHub #500) |
| [T-378](deferred.md) | P3 | L | M9 | feature | done | Deferred: build the verification harness: classifier, exit codes, conformance matrix (GitHub #501) |
| [T-379](fixes.md) | P1 | S | M5 | defect | done | A unix listener of podnet fails with EXDEV in a Landlock domain |
| [T-380](fixes.md) | P1 | S | M5 | defect | done | link listen over the unix carrier fails with EXDEV in a Landlock domain (pod-link) |
| [T-381](fixes.md) | P2 | S | M5 | defect | done | The netns backend of podnet pod needs an AF_INET datagram socket (pod-hold) |
| [T-382](fixes.md) | P1 | S | M5 | defect | done | podnet pod takes the netns backend where each TCP connect of the program is refused (Landlock) |
| [T-383](fixes.md) | P2 | M | M5 | defect | done | podnet pod: no name resolves when the program cannot make a UDP socket (udp-denied) |
| [T-384](fixes.md) | P3 | S | M5 | defect | done | podnet pod --backend netns-kernel reads the ports of its listeners with getsockname (getsockname-denied) |
| [T-385](crates.md) | P2 | S | M3 | chore | done | Take podcrates v0.58.0 and remove the glue of the gaps of pod-manual |
| [T-386](crates.md) | P2 | S | M3 | chore | done | Take podcrates v0.59.0 (the fixes of pod-link and pod-hold for T-380 and T-381) |
| [T-387](crates.md) | P2 | S | M3 | chore | done | Take podcrates v0.60.0 (the network labs of pod-lab, clap's requires in pod-manual) |
| [T-388](crates.md) | P2 | S | M3 | chore | done | Take podcrates v0.61.0 (a way out of a network lab, the rows that send a packet out) |
| [T-389](crates.md) | P2 | S | M5 | chore | done | The installer core of podcrates v0.61.0: the cosign check of the core |
| [T-390](fixes.md) | P1 | S | M5 | defect | done | vnet shim: fcntl reads the struct flock pointer of the lock commands as an int |
| [T-391](fixes.md) | P1 | S | M5 | defect | done | vnet shim: a bind to the wildcard address gets a name that no peer dials |
| [T-392](fixes.md) | P2 | M | M5 | defect | done | vnet shim: answer netlink route dumps with the virtual interfaces |
| [T-393](crates.md) | P2 | S | M3 | chore | done | Take podcrates v0.62.0 (the servers of the command in a network lab, the resume line of pod-session) |
| [T-394](crates.md) | P2 | S | M3 | chore | done | Take podcrates v0.63.0 and its installer core (one signature check for the copy of the tree) |
| [T-395](fixes.md) | P2 | S | M5 | defect | done | live: the check of agent up fails when the resolver of the runner caches NXDOMAIN for the new name |
| [T-396](link.md) | P3 | S | M9 | chore | done | link: remove the entry 305 and the empty feature `portable` (GitHub #475) |
| [T-397](fixes.md) | P2 | S | M5 | defect | done | live: two quick tunnels over WARP within a minute register two devices, and WARP answers HTTP 429 |
| [T-398](fixes.md) | P2 | M | M5 | chore | done | The release gate: a scenario for each experimental command |
| [T-399](fixes.md) | P2 | S | M5 | defect | done | live: the WebSocket client of a --url origin dials a name that has no IPv4 answer yet |
| [T-400](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.14`: the gate, the dry run, the publish and the release proofs |
| [T-401](fixes.md) | P2 | S | M5 | defect | done | --detach and autostart stop on a host with no /proc: podnet cannot find its own file |
| [T-402](fixes.md) | P2 | M | M5 | defect | done | a quick tunnel over quic+warp does not recover when its MASQUE session closes |
| [T-403](later.md) | P3 | M | M9 | feature | done | link: an exec service with the exit status and stderr of its program (`exec-status:`, `link dial --status`) (GitHub #600) |
| [T-404](later.md) | P3 | M | M9 | feature | done | forward: a name table (`--name NAME=HOST:PORT`, `--alias-port`) with an address of 127.0.0.0/8 for each name and the DNS door (GitHub #601) |
| [T-405](later.md) | P3 | L | M9 | feature | done | route: a rate, a quota, a period and `on_exhaust` for each door, with the usage kept across a restart (GitHub #602) |
| [T-406](fixes.md) | P2 | S | M5 | defect | done | live: the relay keeps a lost socket of a node for minutes after a reset (409), and SSH through it hangs |
| [T-407](fixes.md) | P2 | S | M5 | defect | done | podnet connect resets a local connection when one WebSocket dial fails |
| [T-408](fixes.md) | P2 | S | M5 | defect | done | a detached tunnel stops at 60 s while the check of its new public name may take 180 s |
| [T-409](crates.md) | P1 | S | M3 | chore | done | Take podcrates v0.64.0 |
| [T-410](crates.md) | P1 | S | M3 | chore | done | Take podcrates v0.65.0; a node that the relay holds by its lost socket takes the next pair |
| [T-411](fixes.md) | P2 | S | M5 | defect | done | live: speed.cloudflare.com answers HTTP 429 to the shared address of WARP, and the rate check fails |
| [T-412](crates.md) | P1 | S | M3 | chore | done | Take podcrates v0.66.0 |
| [T-413](fixes.md) | P2 | S | M5 | defect | done | live: warp scan gets no answer from a front door once, and the step fails |
| [T-414](fixes.md) | P2 | S | M5 | defect | done | live: after a kill of its MASQUE connection, the WARP proxy opens no new session in 60 s |
| [T-415](fixes.md) | P2 | S | M5 | defect | partial | live: the first request through the WARP proxy gets a reset 5 s after the start |
| [T-416](crates.md) | P1 | S | M3 | chore | done | Take podcrates v0.67.0 |
| [T-417](crates.md) | P2 | S | M3 | chore | done | One durable replace of a private file: podnet's copies call `pod_core::files::replace_private` |
| [T-418](fixes.md) | P2 | S | M5 | defect | done | ssh-relay asks for a remote forward on 0.0.0.0, and localhost.run reads it as a custom domain |
| [T-419](fixes.md) | P2 | S | M5 | release | done | Publish `v0.4.0-beta.15`: the gate, the dry run, the publish and the release proofs |
| [T-420](crates.md) | P1 | S | M3 | chore | done | Take podcrates v0.68.0 |
| [T-421](fixes.md) | P1 | S | M5 | defect | done | The WebSocket and relay connections ignore `--ca-file`, and a proxy's refusal of the upgrade reads as a bad token |
| [T-422](fixes.md) | P1 | S | M5 | release | done | Publish `v0.4.0-beta.16`: the gate, the dry run, the publish and the release proofs |
| [T-423](crates.md) | P1 | M | M3 | chore | done | Take podcrates v0.69.0 with `pod-cloudflare` |
| [T-424](fixes.md) | P2 | S | M6 | defect | done | `git init` of an existing bare repository fails (GitHub #614) |
| [T-425](fixes.md) | P3 | S | M6 | chore | done | `warp ssh-config` prints a `GIT_SSH_COMMAND` line with three layers of quotes (GitHub #615) |
| [T-426](fixes.md) | P3 | S | M6 | docs | done | The unlock flow of a PIN is not documented (GitHub #618) |
| [T-427](fixes.md) | P2 | S | M6 | defect | done | `route` writes `router-usage.json` to the global state directory, not to `state_dir` (GitHub #619) |
| [T-428](fixes.md) | P2 | S | M6 | docs | done | The release binaries have no optional link carrier, and the notes do not say it (GitHub #620) |
| [T-429](fixes.md) | P3 | S | M6 | defect | done | Small output faults of the QA round (GitHub #622) |
| [T-430](fixes.md) | P1 | S | M7 | defect | done | `pod -x` with a dead upstream: a non-blocking connect() looks connected, then hangs (GitHub #610) |
| [T-431](fixes.md) | P2 | S | M7 | docs | done | `pod -r 'cidr:...=reject'` does not refuse a name (GitHub #611) |
| [T-432](fixes.md) | P3 | S | M7 | defect | done | `pod -x direct` prints a false warning (GitHub #621) |
| [T-433](fixes.md) | P3 | S | M7 | defect | done | `net proxy` and a target outside the virtual network (GitHub #609) |
| [T-434](fixes.md) | P2 | S | M6 | defect | done | `serve` drops a client that half-closes before the answer (GitHub #613) |
| [T-435](fixes.md) | P2 | S | M6 | defect | done | `expose ... -- --detach` stays in the foreground (GitHub #612) |
| [T-436](fixes.md) | P3 | S | M6 | defect | done | A syntax error of the command line names `podnet update --check` (GitHub #616) |
| [T-437](fixes.md) | P2 | S | M6 | defect | done | A command that ends at once prints the line "runs in the foreground" (GitHub #617) |
| [T-438](fixes.md) | P3 | S | M6 | defect | done | `exit` needs `--stdio`, its only mode (GitHub #623) |
| [T-439](fixes.md) | P3 | S | M6 | defect | done | `autostart run` needs `--dir`, whose default is known (GitHub #624) |
| [T-440](fixes.md) | P3 | S | M6 | defect | done | `forward --name` needs `--alias-port` (GitHub #625) |
| [T-441](fixes.md) | P3 | S | M6 | feature | done | `warp env` gives nothing for a unix socket of `warp up` (GitHub #626) |
| [T-442](fixes.md) | P3 | S | M6 | defect | done | `warp scan` names a command that does not exist (GitHub #627) |
| [T-443](fixes.md) | P3 | S | M6 | feature | done | The output of `serve --pin` does not say how to unlock (GitHub #628) |
| [T-444](fixes.md) | P3 | S | M6 | feature | done | `serve --list --tar`: the listing has no tar link (GitHub #629) |
| [T-445](fixes.md) | P3 | S | M6 | feature | done | `autostart`: no `--json` for `list`, no `--manual` for a host with no manager (GitHub #630) |
| [T-446](fixes.md) | P3 | S | M6 | feature | done | `relay node` has no `--json` (GitHub #631) |
| [T-447](fixes.md) | P3 | S | M6 | feature | done | `ssh-relay` has no `--run-for`, and `-q` prints the banner (GitHub #632) |
| [T-448](fixes.md) | P3 | S | M6 | feature | done | No way to add a user to the users file of `serve` (GitHub #633) |
| [T-449](fixes.md) | P1 | S | M5 | defect | done | live: four checks read the log lines of the tunnel before the take of `pod-cloudflare` |
| [T-450](fixes.md) | P1 | S | M5 | chore | done | Rule: an issue closes only with a test that reproduces it |
| [T-451](fixes.md) | P1 | M | M5 | chore | done | Contract tests from the manual: each flag of the help exists, each example parses, each JSON document has one schema |
| [T-452](fixes.md) | P1 | M | M5 | chore | done | Error-path rows of the lane: dead, refused, rejected, unreachable, no DNS |
| [T-453](fixes.md) | P1 | S | M5 | chore | done | A lab of the host class of the testers: no AF_INET bind, no netns, no write of the memory of a program |
| [T-454](fixes.md) | P1 | M | M5 | chore | done | A black-box QA pass before each beta |
| [T-455](fixes.md) | P2 | M | M5 | chore | done | Readiness: the promises with a test, in place of the commands with a scenario |
| [T-456](fixes.md) | P1 | S | M7 | defect | done | `pod --backend seccomp`: a connect to a loopback port gives EOPNOTSUPP (PodUtils/podrunner#213) |
| [T-457](fixes.md) | P1 | S | M7 | defect | done | `pod --backend seccomp`: the runner times out to github.com under the hold (PodUtils/podrunner#142) |
| [T-458](fixes.md) | P2 | S | M5 | defect | done | `link`: the address scheme does not select the carrier; a `unix:` prefix is taken as a file name (GitHub #634) |
| [T-459](fixes.md) | P2 | S | M5 | defect | done | Error messages repeat the cause twice (GitHub #635) |
| [T-460](fixes.md) | P2 | S | M5 | defect | done | `serve --local --pin`: a plain-HTTP listener sets a Secure cookie, so the PIN unlock does not persist (GitHub #636) |
| [T-461](fixes.md) | P2 | S | M5 | defect | done | `route`: a door quota can be overshot by a full 64 KiB buffer per flow (GitHub #637) |
| [T-462](fixes.md) | P2 | S | M5 | defect | done | `forward --dns`: the DNS door is printed as up before it binds; a bind failure exits 1 after the success line (GitHub #638) |
| [T-463](fixes.md) | P2 | S | M5 | defect | done | `bench` exits 0 when each request fails (GitHub #639) |
| [T-464](fixes.md) | P2 | S | M5 | defect | done | `autostart add` exits 69 but still creates the entry (GitHub #640) |
| [T-465](fixes.md) | P2 | S | M5 | defect | done | Detached `--json` documents do not share a schema (`url` and `http`, `doors`, `forward`) (GitHub #641) |
| [T-466](fixes.md) | P2 | S | M5 | defect | done | `--json` is accepted by some commands and refused by others (GitHub #642) |
| [T-467](fixes.md) | P2 | S | M5 | defect | done | `serve --check` refuses `--local`, so a plan of a local file server cannot be checked (GitHub #643) |
| [T-468](fixes.md) | P2 | S | M5 | defect | done | The default log level prints an INFO line on stderr for `status` (GitHub #644) |
| [T-469](fixes.md) | P3 | S | M5 | defect | done | `podnet-install.sh --dry-run` prints the proxy line twice; the default directory can be noexec (GitHub #645) |
| [T-470](fixes.md) | P2 | S | M5 | defect | done | `expose --via switch` refuses the `http://` target that `expose` documents (GitHub #646) |
| [T-471](fixes.md) | P2 | S | M5 | defect | done | `ssh-relay --no-restart`: the help names `--stop-after`, `--idle-secs` and `--run-for`, which the command refuses (GitHub #647) |
| [T-472](fixes.md) | P3 | S | M5 | defect | done | `serve --list`: the HTML listing omits the modified time and the upload limit (GitHub #648) |
| [T-473](fixes.md) | P2 | M | M3 | chore | done | A survey of podnet's copies of shared code against podcrates and the siblings (PodUtils/podcrates#221) |
| [T-474](fixes.md) | P1 | S | M5 | defect | done | `ssh-relay` ignores `--proxy`, `--egress`, `--resolve` and the proxy variables |
| [T-475](fixes.md) | P2 | S | M5 | defect | done | `warp up` reads its own list of 4 system CA bundles; the manual and `pod_tls` have 6 |
| [T-476](fixes.md) | P2 | S | M6 | defect | done | `transfer_over_the_relay_crosses_the_cap` fails under load: a session meets the cap before its move |
| [T-477](fixes.md) | P2 | S | M5 | defect | done | A refusal for now (HTTP 429, exit 75) gets the hint "does not change with a retry" |
| [T-478](fixes.md) | P3 | M | M6 | defect | open | Two parallel SSH sessions through one relay node: one hung with no line |
| [T-479](fixes.md) | P2 | S | M5 | defect | done | Tests free a port to get a refused address; another test can take the port |
| [T-480](crates.md) | P1 | S | M3 | chore | done | Take podcrates v0.70.0 |
| [T-481](fixes.md) | P1 | S | M5 | release | done | Publish `v0.4.0-beta.17` for podrunner: the fixes of T-456 and T-457, and the QA round |
| [T-482](fixes.md) | P3 | S | M5 | defect | done | `pod --backend netns` prints a second, false cause after a refused network namespace |
| [T-483](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.71.0 |
| [T-484](fixes.md) | P1 | S | M5 | docs | done | The version line is a contract that podrunner reads |
| [T-485](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.72.0 |
| [T-486](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.73.0 |
| [T-487](fixes.md) | P1 | S | M5 | release | done | The image on ghcr.io: an attestation of its provenance, and its digests in the release notes |
| [T-488](fixes.md) | P3 | S | M5 | research | done | A quick tunnel with two edge connections gets HTTP 530 for some requests |
| [T-489](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.74.0 |
| [T-490](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.75.0 |
| [T-491](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.76.0 |
| [T-492](fixes.md) | P2 | S | M5 | defect | done | Tests free a port and then bind it; another test can take the port first |
| [T-493](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.77.0 |
| [T-494](fixes.md) | P2 | M | M3 | chore | done | Take `pod-release` in place of podnet's own update |
| [T-495](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.78.1 |
| [T-496](fixes.md) | P1 | S | M7 | defect | done | `pod`: a failed connect of the program gives no line at the default level |
| [T-497](fixes.md) | P2 | S | M5 | defect | done | The error lines of `tunnel`, `warp proxy` and `connect` name one cause two times (code of podcrates) |
| [T-498](fixes.md) | P2 | S | M5 | defect | done | A direct dial that timed out names its step two times |
| [T-499](fixes.md) | P2 | M | M7 | defect | done | `pod --backend netns`: no name resolves when `/etc/resolv.conf` is a mount of a deleted file |
| [T-500](fixes.md) | P2 | S | M5 | defect | done | `podnet pod --help --json` prints text, and the manual of `pod` has no flag of `pod` |
| [T-501](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.79.0 |
| [T-502](fixes.md) | P2 | S | M5 | defect | done | `forward` ends with a bare `Operation not supported` where the host refuses getsockname |
| [T-503](fixes.md) | P1 | S | M7 | defect | done | `pod --backend netns`: the second path of the resolver does not answer a loopback nameserver of the host |
| [T-504](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.80.0 |
| [T-505](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.81.0 |
| [T-506](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.82.0 |
| [T-507](fixes.md) | P1 | S | M7 | defect | done | `pod --backend seccomp`: refuse `listen(2)` on a kernel socket with `EPERM` (H-02) |
| [T-508](fixes.md) | P2 | M | M7 | defect | done | `pod --backend netns`: reassemble IPv4 UDP fragments up to 65,507-byte payloads (H-04) |
| [T-509](fixes.md) | P2 | S | M5 | defect | done | `net shim`: per-run `PODNET_VNET_PREFIX`, 59-byte cap, pre-build validation, and stderr warning (H-05) |
| [T-510](fixes.md) | P2 | S | M5 | defect | done | live: the check of agent up cannot connect to the address that the resolver of the runner gives |
| [T-511](fixes.md) | P2 | S | M5 | defect | done | ci: the test of the HTTP/3 qlog reads the QUIC trace of noq before noq flushes it |
| [T-512](fixes.md) | P1 | S | M5 | defect | done | ci: the new loopback tests of 4df28952 fail on a host with no bind(AF_INET) and with the loopback down |
| [T-513](fixes.md) | P2 | S | M5 | defect | done | live: the edge did not know a new quick tunnel, and the second line said that a retry does not help |
| [T-514](fixes.md) | P1 | S | M5 | defect | done | gate: get-podlab.sh fails when the podcrates tag of Cargo.toml has no GitHub release |
| [T-515](fixes.md) | P1 | S | M5 | defect | done | connect: a TCP or unix listener that cannot bind exits 1; net proxy, forward and warp proxy exit 69 (GitHub #689) |
| [T-516](fixes.md) | P1 | S | M5 | defect | done | pod: with the seccomp backend, a program that cannot run exits 127 with no line (GitHub #690) |
| [T-517](fixes.md) | P1 | M | M5 | defect | done | pod: SIGTERM, SIGINT or SIGHUP to podnet ends podnet and leaves the program running (GitHub #691) |
| [T-518](fixes.md) | P1 | S | M5 | defect | done | rules check: a policy file that cannot be read or parsed exits 1; PODNET_POLICY gives 78 (GitHub #700) |
| [T-519](fixes.md) | P2 | S | M5 | defect | done | JSON documents without the stamp: warp status, pod doctor and rules check (GitHub #693, #694) |
| [T-520](fixes.md) | P2 | S | M5 | defect | done | send: the timeout line gives the wrong time, "within its 1 minutes" for --timeout 5 (GitHub #687) |
| [T-521](fixes.md) | P2 | M | M5 | defect | done | error lines: a hint of the wrong hop (quick tunnel), and no hint for a dead proxy or a name that does not resolve (GitHub #695, #697, #698) |
| [T-522](fixes.md) | P2 | M | M5 | defect | done | error lines and rows name one cause two to six times, with the Debug text of a Rust struct, and one line holds three resolvers (GitHub #696, #697, #698) |
| [T-523](fixes.md) | P2 | S | M5 | defect | done | a listener that cannot bind: two lines for one cause, no next step, and the bind comes after the WARP session (GitHub #705, #706) |
| [T-524](fixes.md) | P2 | S | M5 | defect | done | net doctor: a host with no loopback gets "not needed", and a TCP loopback listener starts and cannot be reached (GitHub #692) |
| [T-525](fixes.md) | P2 | S | M5 | defect | done | net shim: the documented `--out /tmp/podnet-vnet` example prints a working LD_PRELOAD line on a noexec /tmp (GitHub #699) |
| [T-526](fixes.md) | P2 | S | M5 | defect | done | docs/host-runtime.md: the examples `podnet fetch` and `podnet init generate --node` do not run (GitHub #701) |
| [T-527](fixes.md) | P2 | S | M5 | defect | done | pod --serve: a refused target gives SOCKS5 reply 0x01; docs/proxies.md says 0x04 for "refused" (GitHub #702) |
| [T-528](fixes.md) | P2 | S | M5 | defect | done | doctor: exit 1 when no leg works; `podnet man exit-status` says 69 for "no edge leg worked" (GitHub #703) |
| [T-529](fixes.md) | P2 | S | M5 | defect | done | state directory: the warning names a path that does not exist, and `warp register` prints it three times (GitHub #704) |
| [T-530](fixes.md) | P3 | S | M5 | defect | done | bench: the text output shows `null` for the latency of a run with no answer (GitHub #698) |
| [T-531](fixes.md) | P2 | S | M5 | defect | done | pod: a bad PODNET_RESOLVE is ignored; the manual says exit 78 for each command (GitHub #687, end of the pass) |
| [T-532](fixes.md) | P3 | S | M5 | defect | done | pod: the seccomp backend counts each refused connect twice; autostart remove of an unknown name exits 1 (GitHub #687, end of the pass) |
| [T-533](fixes.md) | P1 | S | M5 | release | done | Publish `v0.4.0-beta.18`: the fixes of the QA pass of 2026-11-23, `pod-release` and podcrates `v0.82.0` |
| [T-534](fixes.md) | P1 | S | M5 | defect | done | The release commit 9f3c8a2 fails the lane and the restricted host: the row warp-proxy-dead-proxy and a dead unix socket that a forked child holds |
| [T-535](fixes.md) | P2 | S | M5 | defect | done | live: the check of a WebSocket through a --url origin gives no line of podnet when the tunnel is not ready |
| [T-536](fixes.md) | P3 | S | M5 | defect | done | a refused unix bind says that the directory is not writable when the host refuses the socket itself |
| [T-537](fixes.md) | P2 | S | M5 | chore | done | the build image of Dependabot #680 cannot link loongarch64: --no-rosegment |
| [T-538](fixes.md) | P1 | S | M5 | defect | done | The job image of the release of v0.4.0-beta.18 fails: a docker logout before the push of the attestation |
| [T-539](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.82.1 |
| [T-540](fixes.md) | P3 | S | M5 | feature | done | release.yml writes `release-index.json` before `SHA256SUMS` |
| [T-541](fixes.md) | P3 | S | M5 | defect | done | tests of a tool or of IPv6 of the host fail on a host without it, in place of a skip |
| [T-542](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.83.0 |
| [T-543](fixes.md) | P2 | M | M5 | feature | done | Take `pod-natprobe`: the class of the NAT of the host for `link p2p` and `doctor` |
| [T-544](fixes.md) | P3 | S | M5 | chore | done | Take the script `runs.py` of podcrates in place of podnet's `watch-runs.sh` and `runs.py` |
| [T-545](fixes.md) | P2 | M | M5 | defect | done | temp files and sockets named by the pid alone: two processes in two PID namespaces meet on one path |
| [T-546](fixes.md) | P2 | S | M5 | defect | done | warp proxy: a client with no WARP session gets a TCP reset, and the live step hides the line of pod_warp |
| [T-547](fixes.md) | P2 | S | M5 | defect | done | pod doctor: the netns backend is ok on a host where its TCP connect is refused (bind-denied) |
| [T-548](fixes.md) | P2 | S | M5 | defect | done | logs: the log of a detached instance does not hold the lines that the start shows before the ready |
| [T-549](fixes.md) | P2 | S | M5 | defect | done | warp proxy: a MASQUE door behind a TLS middlebox gives the step --ca-file |
| [T-550](fixes.md) | P2 | S | M5 | defect | done | pod-warp: a pin mismatch blames WARP for the certificate of a middlebox and says the cause two times |
| [T-551](fixes.md) | P2 | S | M5 | defect | done | tunnel, send, receive, relay, offline: a JSON event with no schema and no podnet key |
| [T-552](fixes.md) | P2 | S | M5 | defect | done | pod --serve: a listener that cannot bind gives the bare error of the system and exit 3 |
| [T-553](fixes.md) | P2 | S | M5 | defect | done | doctor: the leg quic+warp is ok where a TLS middlebox answers at the MASQUE door |
| [T-554](fixes.md) | P2 | S | M5 | defect | done | exit: a name with no address and a dial time limit get SOCKS5 0x01, not 0x04 |
| [T-555](fixes.md) | P2 | S | M5 | defect | done | net proxy: a closed virtual port gets SOCKS5 0x01 |
| [T-556](fixes.md) | P2 | S | M5 | defect | done | init enroll: a failed dial of the relay drops the cause and gives no next step |
| [T-557](fixes.md) | P2 | S | M5 | defect | done | init enroll: a relay URL that is not a relay prints the raw chunked HTML body |
| [T-558](fixes.md) | P2 | S | M5 | defect | done | host probe, stat --json: schema is a string and the podnet key is missing |
| [T-559](fixes.md) | P2 | S | M5 | defect | done | rules check: the documents do not give the fields of a policy rule |
| [T-560](fixes.md) | P2 | S | M5 | defect | done | ci check: a declaration with schema 1 is refused, and each string is taken |
| [T-561](fixes.md) | P2 | S | M5 | defect | done | man --json SECTION: docs/cli.md names the keys variables, exits and table as sections |
| [T-562](fixes.md) | P2 | S | M5 | defect | done | autostart add: refuses a binary under /var/tmp as temporary, with exit 64 |
| [T-563](fixes.md) | P2 | S | M5 | defect | done | offline bundle build: the example of docs/offline.md (--file ./site:/site) does not run |
| [T-564](fixes.md) | P2 | S | M5 | defect | done | serve --local: on a host with no loopback address the listener is ready, and no client can connect |
| [T-565](fixes.md) | P2 | S | M5 | docs | done | docs/virtual-network.md says that curl does not take a unix-socket SOCKS proxy |
| [T-566](fixes.md) | P2 | S | M5 | defect | done | --log-format json: the last ERROR object has no timestamp |
| [T-567](fixes.md) | P2 | S | M5 | defect | done | route --config: a missing or bad file exits 64; tunnel --config gives 78 |
| [T-568](fixes.md) | P2 | S | M5 | defect | done | wg serve: on a host that refuses UDP, the step says to give a port above 1023 or a unix socket |
| [T-569](fixes.md) | P2 | S | M5 | defect | done | serve --local, net proxy --listen: where getsockname is refused, a bare Not supported and exit 1 |
| [T-570](fixes.md) | P2 | S | M5 | defect | done | --egress, forward --network: an unknown spec is read as a proxy HOST:PORT |
| [T-571](fixes.md) | P1 | S | M5 | defect | done | forward: a UDP forward and the DNS door over the way of the process carry no datagram |
| [T-572](fixes.md) | P1 | S | M5 | defect | done | pod: PODNET_POLICY does not refuse a destination |
| [T-573](fixes.md) | P2 | S | M5 | defect | done | bench, connect: a refusal of PODNET_POLICY gives the next step of a connect failure |
| [T-574](fixes.md) | P2 | S | M5 | defect | done | warp status, rotate, delete, license: a missing identity file exits 78, not 66 |
| [T-575](fixes.md) | P2 | S | M5 | defect | done | bench, connect, tunnel, relay connect, forward: the line of a name that does not resolve is cut with ... in a cause |
| [T-576](fixes.md) | P2 | S | M5 | defect | done | warp up: the failure prints two lines of about 1500 characters that repeat each cause |
| [T-577](fixes.md) | P2 | S | M5 | defect | done | pod --report: the backend netns-kernel is not a value of pod-report.schema.json |
| [T-578](fixes.md) | P2 | S | M5 | defect | done | pod --backend netns (userns-off): the start failure gives no next step, and the report has no true reason |
| [T-579](fixes.md) | P2 | S | M5 | defect | done | tunnel: behind a proxy the start waits about 35 s in DNS over HTTPS with no line |
| [T-580](fixes.md) | P2 | S | M5 | defect | done | --proxy http+exec: a command that does not exist floods stderr and ends with a wrong cause |
| [T-581](fixes.md) | P2 | S | M5 | defect | done | pod doctor: seccomp and netns are ok in no-proc and proc-masked, where the pod cannot start |
| [T-582](fixes.md) | P2 | S | M5 | defect | done | update --check: a proxy that does not answer costs 60 s and the error gives no next step |
| [T-583](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.84.0 |
| [T-584](fixes.md) | P3 | S | M5 | defect | done | send --json: the sent event of a text gives "bytes": 0 |
| [T-585](fixes.md) | P1 | S | M5 | release | done | Publish `v0.4.0-beta.19`: the fixes of the QA pass of 2026-11-25 and podcrates `v0.84.0` |
| [T-586](fixes.md) | P3 | M | M8 | feature | blocked | link p2p: take the relay first when the NAT classes of both ends rule out the direct path |
| [T-587](fixes.md) | P2 | S | M5 | defect | done | live: a second run of doctor sees the leg quic+warp as not ok, and the step prints no reason |
| [T-588](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.85.0 |
| [T-589](fixes.md) | P3 | S | M5 | defect | done | live: the quick-tunnel service refuses the runner for an hour (HTTP 429, error 1015), and each later step fails |
| [T-590](fixes.md) | P2 | S | M5 | defect | done | The crash log and the harness name podcrates 0.79.0, and podnet takes v0.85.0 |
| [T-591](fixes.md) | P2 | S | M5 | defect | done | podnet cover with no --name answers each request with the 404 page, also / |
| [T-592](fixes.md) | P2 | S | M5 | defect | done | link p2p drops the answer of the peer when stdin ends first |
| [T-593](fixes.md) | P2 | S | M5 | defect | done | connect: the timeout line says "timed out after 0s" after a wait of 20 s |
| [T-594](fixes.md) | P2 | S | M5 | defect | done | connect: a target that fails behind a working proxy is reported as a proxy failure |
| [T-595](fixes.md) | P2 | S | M5 | defect | done | connect: a name that does not resolve exits 69, not 68 (no-host) |
| [T-596](fixes.md) | P2 | S | M5 | defect | done | net proxy: --switch tcp://NAME:PORT is refused as a "bad TCP listen address" |
| [T-597](fixes.md) | P3 | S | M5 | defect | done | wait: the help says exit 69 at --timeout, the command exits 124 |
| [T-598](fixes.md) | P3 | S | M5 | defect | done | doctor: on bind-denied the TCP carrier rows give "Address family not supported", not the refused bind |
| [T-599](fixes.md) | P2 | S | M5 | defect | done | link dial: a bad --peer value exits 78 and names "line 1" |
| [T-600](fixes.md) | P2 | S | M5 | defect | done | net proxy: --switch to an address that does not answer waits 135 s, past --run-for, with no line |
| [T-601](fixes.md) | P3 | S | M5 | defect | done | tunnel: the warning "DNS discovery of the edge failed" comes two times at one start |
| [T-602](fixes.md) | P2 | S | M5 | defect | done | pod --serve: SIGINT or SIGTERM kills it with no clean stop, and the socket file stays |
| [T-603](fixes.md) | P3 | S | M5 | defect | done | offline: the help says "a four-word pairing code", the code has eight words |
| [T-604](fixes.md) | P3 | S | M5 | defect | done | offline pair accept: it waits for the code on stdin with no prompt, and the help does not say so |
| [T-605](fixes.md) | P2 | S | M5 | defect | done | expose --via switch: the example of docs/forward.md exits 64 "--switch needs --address" |
| [T-606](fixes.md) | P2 | S | M5 | defect | done | forward: a refused bind of port 18000 tells the user to "give a port above 1023" |
| [T-607](fixes.md) | P3 | S | M5 | defect | done | init check: a missing file is reported as "the configuration is not schema 1" |
| [T-608](fixes.md) | P1 | S | M5 | release | done | Publish `v0.4.0-beta.20`: the carriers of the feature `release` and the fixes of the QA pass of 2026-11-26 |
| [T-609](fixes.md) | P2 | S | M5 | feature | done | The release set holds each carrier of the link: s3, icmp, ntp, smtp and imap join the feature release |
| [T-610](fixes.md) | P3 | S | M5 | defect | done | link carriers names the cost class of a carrier two times |
| [T-611](later.md) | P3 | L | M9 | feature | done | The direction split of a TCP flow of a router group, over a split session of the link |
| [T-612](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.86.0 |
| [T-613](fixes.md) | P3 | S | M5 | defect | done | offline spool take --out exits 65 for a file that exists, and the document does not say it |
| [T-614](fixes.md) | P3 | S | M9 | feature | done | An https:// proxy of the process (--proxy, HTTPS_PROXY) through a TLS hop of pod-proxy |
| [T-615](fixes.md) | P2 | S | M5 | defect | done | offline announce gives a raw I/O error and exit 1 on a host with no UDP |
| [T-616](fixes.md) | P2 | S | M5 | defect | done | A Unix socket of net proxy and net switch stays after a clean stop, and a foreign socket gives exit 1 |
| [T-617](fixes.md) | P3 | S | M5 | defect | done | The reason of a policy refusal says "refuse it", not "refuses it" |
| [T-618](fixes.md) | P3 | S | M5 | defect | done | With a CA file, podnet-ca.pem beside the binary is not read, and no line says so |
| [T-619](pods.md) | P1 | S | M5 | defect | done | podnet pod leaves its inbound sockets and their directory after its end (PodUtils/podrunner#369) |
| [T-620](fixes.md) | P2 | S | M5 | defect | done | podnet: an unknown flag or command says that a newer release knows it |
| [T-621](fixes.md) | P2 | S | M5 | defect | done | exit: the run does not end when the client closes stdin |
| [T-622](fixes.md) | P2 | S | M5 | defect | done | stat: a peer name that does not resolve exits 1, not 68 |
| [T-623](fixes.md) | P2 | S | M5 | defect | done | derp node: the error line repeats the same proxy cause for each of about 100 servers |
| [T-624](fixes.md) | P2 | S | M5 | defect | done | ssh-relay: a relay that is never reached makes the command retry with no end and no exit code |
| [T-625](fixes.md) | P3 | S | M5 | defect | done | connect: a TLS server that does not answer gets a hint that names a wrong cause |
| [T-626](fixes.md) | P3 | S | M5 | defect | done | relay connect: a pair name with an upper-case letter passes the check, and the relay refuses it with exit 69 |
| [T-627](fixes.md) | P3 | S | M5 | defect | done | serve: --add-user writes the notice of a foreground server |
| [T-628](fixes.md) | P3 | S | M5 | defect | done | serve: the upload example of docs/serve.md gets 409 as written |
| [T-629](fixes.md) | P2 | S | M5 | defect | done | connect: a CONNECT that the proxy refuses with 403 is reported as "could not reach the proxy" |
| [T-630](fixes.md) | P3 | S | M5 | defect | done | warp: a WARP identity file with mode 0644 exits 78, but man exit-status gives 71 |
| [T-631](fixes.md) | P3 | S | M5 | defect | done | warp proxy: the help and docs/warp.md give two rule kinds, but the binary takes four |
| [T-632](fixes.md) | P3 | S | M5 | defect | done | pod: --log-format json does not apply to the podnet pod: lines |
| [T-633](services.md) | P2 | L | M6 | feature | done | route: add and remove a guest wire at run time over the control socket, one socket for each guest (GitHub #805) |
| [T-634](services.md) | P2 | L | M6 | feature | done | route: the policy of a guest wire: fake-IP DNS with domain rules, the default blocks, and a host-gateway pinhole (GitHub #805) |
| [T-635](fixes.md) | P2 | M | M5 | feature | done | doctor: `--offline` and `--private-only --probe-target URL`, with no dial to a public host (GitHub #811) |
| [T-636](services.md) | P2 | M | M6 | feature | done | route: egress chained behind an HTTP or SOCKS5 proxy keeps the names, takes a custom CA, and reuses `warp.json` (GitHub #812) |
| [T-637](pods.md) | P2 | M | M7 | chore | done | CI: a matrix of `podnet pod` beside `podvm` on the namespace, userland and syscall tiers (GitHub #813) |
| [T-638](fixes.md) | P1 | S | M3 | chore | done | Take podcrates v0.87.0 |
| [T-639](fixes.md) | P2 | S | M3 | chore | done | The stand-ins of pod-egress replace src/networks/road_stand.rs and servers_stand.rs |
| [T-640](fixes.md) | P3 | S | M3 | chore | done | Wisp: the road wisp::Reopening of pod-egress replaces Held and connection_ended |
| [T-641](fixes.md) | P2 | S | M3 | feature | done | Shadowsocks: the key file is read by shadowsocks::access_key (Outline keys, wss://, the prefix) |
| [T-642](fixes.md) | P2 | S | M3 | feature | done | Wisp: the password of Wisp version 2 (PODNET_WISP_LOGIN_FILE, PODNET_WISP_LOGIN) |
| [T-643](fixes.md) | P3 | M | M7 | defect | done | pod: an upstream https:// sends CONNECT in cleartext |
| [T-645](later.md) | P3 | S | M9 | feature | done | ACME: the contact of the account (`--acme-email`), and an order against the stand-in CA of `pod-acme` (GitHub #780) |
| [T-651](fixes.md) | P3 | S | M5 | defect | done | test: `doctor_quick_ends_in_the_limit` takes more than 17 s on a loaded host |
| [T-654](services.md) | P2 | M | M6 | feature | done | route: a name of a guest flow can resolve to a blocked address through a network that resolves on this host |
| [T-658](fixes.md) | P2 | S | M5 | defect | done | live: the documented download of tuic-server gives HTTP 404, because upstream deleted the pinned release |
| [T-659](fixes.md) | P2 | S | M5 | defect | done | live: the step shell passes a step with a FAIL of a sub-step when another sub-step met HTTP 429 |
| [T-660](pods.md) | P2 | M | M7 | defect | done | `podnet pod --backend seccomp` in a `podvm` unit on the native-static rung waits at its time limit |
| [T-666](fixes.md) | P2 | S | M5 | chore | done | live: the step of coturn fails at `apt-get install`, because the package index of the runner names a deleted file |
| [T-673](services.md) | P3 | S | M6 | chore | done | tests: take a proxy stand-in that refuses IP-literal targets and maps names from pod-egress |
| [T-674](services.md) | P3 | S | M6 | feature | done | route: a network of the router for the proxy of the process (`--proxy`, `HTTPS_PROXY`) |
| [T-676](fixes.md) | P3 | S | M5 | defect | done | `--egress https://HOST` of a command other than pod says that an HTTPS proxy is not a proxy of the process |
| [T-677](fixes.md) | P3 | S | M7 | defect | done | pod: `-x` does not percent-decode the user and the password of a proxy URL |
| [T-679](link.md) | P3 | S | M9 | chore | done | The MQTT road takes the MQTT codec of `pod-wormhole`; the IRC and Syncthing codecs go to podcrates |
| [T-680](later.md) | P3 | S | M9 | feature | done | relay: read the alternates of the pool again at each connect of a long run (GitHub #497) |
| [T-681](later.md) | P3 | S | M9 | feature | done | relay: a session budget for each deployment from a setting of the user (GitHub #497) |
| [T-682](later.md) | P3 | S | M9 | feature | done | relay: the HTTP/2 edge leg takes the session budget of the deployment (GitHub #497) |
| [T-683](later.md) | P3 | S | M9 | feature | done | relay: `status` shows the time that is left of the relay token and of each pair (GitHub #497) |
| [T-684](later.md) | P3 | M | M9 | feature | blocked | relay server: a state file that rebuilds a deployment, and a pair that renews and moves with its name (GitHub #497) |
| [T-685](link.md) | P3 | M | M9 | feature | done | link: `--resume WINDOW` runs a link over the resumable session, with a window of 10 minutes to 72 hours (GitHub #498) |
| [T-686](link.md) | P3 | M | M9 | feature | done | link: at the loss of a carrier, the session resumes on the next carrier of a list, the cheapest first (GitHub #498) |
| [T-687](link.md) | P3 | M | M9 | feature | done | link: a degraded-link profile that sets each timeout of the session (GitHub #498) |
| [T-688](link.md) | P3 | M | M9 | feature | done | offline: a queue of jobs that a peer collects by id on the next connection (GitHub #498) |
| [T-689](link.md) | P3 | S | M9 | measurement | done | link: the ARQ carries 1 MiB at 5 % loss, and small writes are counted as records (GitHub #498) |
| [T-690](link.md) | P3 | S | M9 | feature | done | link: the `http` service takes a request head of 16 KiB, and a half-closed stream carries 1 MiB (GitHub #498) |
| [T-691](link.md) | P3 | S | M9 | defect | done | pod-core: `http1::Exact` takes a head of its limit and 1 byte |
| [T-692](link.md) | P3 | S | M9 | feature | done | pod-link: a bounded delay in the writer of a link, so that small writes share an ARQ record (GitHub #498) |
| [T-693](fixes.md) | P2 | S | M5 | chore | done | live: the bench step fails when `cloudflared` gets HTTP 429 at the start of its quick tunnel |
| [T-694](fixes.md) | P2 | S | M5 | chore | done | live: the step of the second WARP host fails when the WARP API answers HTTP 500 once |
| [T-695](fixes.md) | P2 | S | M5 | defect | done | route: --check exits 78 for a wrong key; the help and router.md:461 say 64 |
| [T-696](fixes.md) | P2 | S | M5 | defect | done | route: --check exits 0 for a network spec that the run refuses |
| [T-697](fixes.md) | P2 | S | M5 | defect | done | route: a bad network spec in --config exits 1, not 78 |
| [T-698](fixes.md) | P2 | S | M5 | defect | done | forward: the error of a bad --network spec hides the form `https://[user:password@]HOST` and adds a wrong "connect hop" line |
| [T-699](fixes.md) | P2 | S | M5 | defect | done | pod: an upstream that timed out at the start still makes each connect wait 30 s and print a second line |
| [T-700](fixes.md) | P3 | S | M5 | defect | done | pod: -x direct prints no line for a refused target without -v |
| [T-701](fixes.md) | P2 | S | M5 | defect | done | link dial: --resume to a listener with no --resume starts a link with no resume and no line |
| [T-702](fixes.md) | P3 | S | M5 | defect | done | bench: the error line names the HTTP 502 of the proxy two times, and its hint asks for --proxy that is in use |
| [T-703](fixes.md) | P3 | S | M5 | defect | done | connect, relay connect: the step after HTTP 502 names --masque-endpoint and --url, which these commands do not have |
| [T-704](fixes.md) | P3 | S | M5 | defect | done | connect, net proxy, warp proxy: a refused bind of port 18501 says "give a port above 1023" |
| [T-705](fixes.md) | P2 | S | M5 | defect | done | service install: --print-unit --user root prints User=root and exits 0 |
| [T-706](fixes.md) | P3 | S | M5 | defect | done | service remove: the line with no root says "or as an administrator on Windows" |
| [T-707](fixes.md) | P3 | S | M5 | defect | done | link: --resume=259201 says "the window of 72 h is out of the range 10 min to 72 h" |
| [T-708](fixes.md) | P3 | S | M5 | defect | done | autostart add: the error line tries and names launchctl (macOS) on a Linux host |
| [T-709](fixes.md) | P2 | S | M5 | defect | done | doctor: --relay http://127.0.0.1:PORT gives http2+relay unknown "no TLS result" and exit 1 |
| [T-710](fixes.md) | P2 | S | M5 | defect | done | pod: a chain with an https:// hop before another hop starts the program; each connect fails with "is Https" |
| [T-711](fixes.md) | P3 | S | M5 | defect | done | bench: the JSON key "ok" is a count of requests; in each other document "ok" is a boolean verdict |
| [T-712](fixes.md) | P3 | S | M5 | defect | done | --name with no --detach: a name that a live instance holds exits 75 (tempfail); --detach gives 69 |
| [T-713](fixes.md) | P3 | S | M5 | chore | done | QA pass: a local build for the pass needs the feature `release` |
| [T-714](fixes.md) | P2 | S | M5 | defect | done | rules check, ci check: an unknown key ("defualt", "famly", "upd") is dropped with no word |
| [T-715](fixes.md) | P3 | S | M5 | defect | done | offline pair offer: an --out file that exists exits 65 with a raw "File exists (os error 17)" |
| [T-716](fixes.md) | P3 | S | M5 | defect | done | forge clone: an --expect of 10 or 42 hex digits exits 65 'does not match', not 64 for a bad value |
| [T-717](fixes.md) | P3 | S | M5 | defect | done | link dial: a name that does not resolve exits 69 on quic and udp, and 68 on tcp, ws and h2 |
| [T-718](fixes.md) | P3 | S | M5 | defect | done | link dial: a closed port on quic and udp waits 10 s and exits 124, not 69 'no listener answers' |
| [T-719](fixes.md) | P2 | S | M5 | defect | done | link: an unpinned key prints a debug dump 'Other(OtherError(Unpinned(PublicKey(..))))' and names the key 3 to 5 times |
| [T-720](fixes.md) | P2 | S | M5 | defect | done | link listen: with a list of carriers, 'listens' of the ready and detached document holds only the first door |
| [T-721](fixes.md) | P3 | S | M5 | defect | done | link dial: the loss and handover lines carry a docs.rs/rustls URL as the cause of the loss |
| [T-722](fixes.md) | P3 | S | M5 | defect | done | net doctor: a bad --network spec gives a fail row and exits 0, not 64 |
| [T-723](fixes.md) | P3 | S | M5 | defect | done | link listen: a refused TCP bind names a loopback probe, not the address, and gives no next step |
| [T-724](fixes.md) | P3 | S | M5 | defect | done | net proxy: a malformed --import value exits 1, not 64 |
| [T-725](fixes.md) | P3 | S | M5 | defect | done | net proxy: --import and --control without --switch are dropped with no word |
| [T-726](fixes.md) | P2 | S | M5 | defect | done | serve, net proxy, wg serve, forward: with a closed stdout pipe, SIGTERM and SIGINT do not stop the server |
| [T-727](fixes.md) | P3 | S | M5 | defect | done | wg serve: an MTU above 9000 starts, and the error names 576 to 65535; the help says 576 to 9000 |
| [T-728](fixes.md) | P2 | S | M5 | defect | done | cover: no help or document gives the keys of the --script TOML; a user cannot start the cover |
| [T-729](fixes.md) | P3 | S | M5 | defect | done | pod: a chain whose hops do not answer gives no warning at the start |
| [T-730](fixes.md) | P3 | S | M5 | defect | done | wg serve: the error of a fault of the parse names the WireGuard file two times |
| [T-731](fixes.md) | P2 | S | M5 | defect | done | live: two steps hide the error line of podnet when a tunnel does not get ready |
| [T-732](fixes.md) | P1 | M | M3 | chore | done | Take podcrates v0.88.0 |
| [T-733](fixes.md) | P2 | S | M5 | defect | done | live: one stalled flow of the `warp proxy --l4` download fails the second batch with no log of the proxy |
| [T-734](fixes.md) | P2 | S | M5 | defect | done | connect, bench: a roots file of SSL_CERT_FILE that cannot be used is "not a WebSocket URL" and exit 69, not 78 |
| [T-735](fixes.md) | P2 | S | M5 | defect | done | net proxy, net switch, net tailscale: a malformed --listen exits 1, not 64 |
| [T-736](fixes.md) | P2 | S | M5 | defect | done | pod: -r rules or --default-action reject with no upstream run the program; docs/pods.md says exit 64 |
| [T-737](fixes.md) | P2 | S | M5 | defect | done | offline spool: a spool directory that does not exist gives "ok: no fault" (check) and "the spool is empty" (take) |
| [T-738](fixes.md) | P3 | S | M5 | defect | done | share and tunnel: a missing --unix socket gives exit 69 for share and exit 64 for tunnel |
| [T-739](fixes.md) | P2 | M | M5 | defect | done | tunnel, share: --run-for does not bound the start (84 s with --run-for 5) |
| [T-740](fixes.md) | P2 | S | M5 | defect | done | tunnel: SIGINT or SIGTERM during the start kills the process (exit 130 or 143, no line) |
| [T-741](fixes.md) | P2 | S | M5 | defect | done | ci: a hung `apt-get` of `scripts/retry.sh` holds the job until its time limit, with no try again |
| [T-742](fixes.md) | P2 | S | M5 | docs | done | docs: the nested WARP session starts the second proxy before the first listens |
| [T-743](fixes.md) | P2 | S | M5 | defect | done | test: the `connect` rows of the roots test bind a TCP listener, which fails on a host with no loopback |
| [T-744](fixes.md) | P2 | S | M5 | defect | done | the llms files were not written again after a docs edit, and one live block reads the GitHub API through a service that answers 403 at times |
| [T-745](fixes.md) | P1 | S | M5 | defect | done | the dry run of `v0.4.0-beta.23` stops at the license notices (`bzip2-1.0.6`) and at a refusal of the quick-tunnel service in the lane |
| [T-746](crates.md) | P1 | M | M3 | chore | done | Take podcrates v0.89.0 |
| [T-747](fixes.md) | P2 | S | M6 | chore | done | route: the default blocks of a guest wire take the deny list of `pod_core::deny`, with no `pod-broker` |
| [T-748](fixes.md) | P3 | S | M9 | chore | done | relay: the hosts of a long run come from `pod_relay::relay::LiveList`, with no own copy |
| [T-749](fixes.md) | P3 | S | M9 | feature | done | status: the part `relay` lists each cached relay token with `Cache::peek_all` |
| [T-753](fixes.md) | P2 | S | M3 | feature | done | TLS: the hybrid group X25519MLKEM768 first in the provider of podnet, and the key exchange in podnet doctor |
| [T-754](fixes.md) | P3 | S | M3 | chore | done | link: take the words and the quick end of pod-link; remove the stopgaps of T-717, T-718, T-719 and T-723 |
| [T-755](fixes.md) | P3 | S | M3 | chore | done | link --resume: the dialer requires the layer of pod-session; remove the check of Client::found of T-701 |
| [T-756](fixes.md) | P3 | S | M3 | chore | done | pod-unit: the root check and the probe name the forms of Linux alone; remove the stopgaps of T-706 and T-708 |
| [T-757](fixes.md) | P3 | S | M3 | chore | done | egress: give the refusal of a proxy as a Failure::said; remove the stopgap of T-702 in exit::tidy |
| [T-758](fixes.md) | P3 | S | M3 | chore | done | cover: the parser of pod-cover names each fault of the script; remove the wrapper of T-728 |
| [T-759](fixes.md) | P2 | S | M5 | defect | done | link dial: a dialer without --seal gets exit 0 and the text `podssh-e2e/1` from a listener that runs --seal |
| [T-760](fixes.md) | P3 | S | M5 | defect | done | link dial / link connect: a dialer with no --resume against a --resume listener says `the peer broke the link protocol` |
| [T-761](fixes.md) | P2 | S | M5 | defect | done | link dial: when the listener dies in the middle of a stream, dial exits 0 with no line |
| [T-762](fixes.md) | P2 | S | M5 | defect | done | link p2p: a refused direct path exits 77 and a timed-out direct path exits 124, and the line hides the cause |
| [T-763](fixes.md) | P3 | S | M5 | defect | done | link dial --seal against a listener with no --seal: the line is `the node's message failed Noise's check (input error)` |
| [T-764](fixes.md) | P2 | S | M5 | defect | done | serve --at peer:BADFP/SERVICE: exit 78 with the path of an internal allow list; the document says 64 |
| [T-765](fixes.md) | P2 | S | M5 | defect | done | serve --acme: --listen HOST:PORT (no tcp://) is accepted and runs; the document says it exits 64 |
| [T-766](fixes.md) | P2 | S | M5 | defect | done | serve --acme --check with a bad --listen: the row says --local bogus and the exit is 1, not 64 |
| [T-767](fixes.md) | P2 | S | M5 | defect | done | forward --dns: a TCP query to a door whose upstream dial fails gets a connection reset, not SERVFAIL |
| [T-768](fixes.md) | P2 | S | M5 | defect | done | cover: SIGTERM and SIGINT kill the process (exit 143 or 130); each other server exits 0 |
| [T-769](fixes.md) | P2 | S | M5 | defect | done | cover: --key and --switch-key files with mode 0666 are accepted with no line |
| [T-770](fixes.md) | P2 | S | M5 | defect | done | bench and doctor: a stop signal kills the process (143 or 130) and no result is printed |
| [T-771](fixes.md) | P3 | S | M5 | defect | done | relay pair: the line says `the relay refused a pair` when the relay was not reached at all |
| [T-772](fixes.md) | P3 | S | M5 | defect | done | relay node / connect / stop: an unreadable pair file gives a path that does not exist and the advice `chmod 600` |
| [T-773](fixes.md) | P3 | S | M5 | defect | done | status: `relay.tokens[].minted_at` holds the deployment host name, not a time |
| [T-774](fixes.md) | P2 | S | M5 | defect | done | share: a missing --file exits 78 and a --dir that cannot be made exits 1; serve and git serve give 64 |
| [T-775](fixes.md) | P3 | S | M5 | defect | done | link --carrier hf:/dev/null: `No such file or directory` for a file that exists, and the path is printed twice |
| [T-776](fixes.md) | P3 | S | M5 | defect | done | ssh-relay (default relay): `SSH session failed: handshake failed: Disconnected` names no cause and no step |
| [T-777](fixes.md) | P3 | S | M5 | defect | done | tunnel --token with a bad token: the line does not name --token and does not say what to do |
| [T-778](fixes.md) | P2 | S | M5 | defect | done | route, pod -x, net doctor --network: a proxy host with an unterminated bracket passes the parse |
| [T-779](fixes.md) | P2 | S | M5 | defect | done | route: a failed dial of a door leaves no log line |
| [T-780](fixes.md) | P2 | S | M5 | defect | done | pod: --egress relay and --egress wg:FILE after the word pod give the line of a bad SOCKS5 address |
| [T-781](fixes.md) | P2 | S | M5 | defect | done | offline capture merge: a missing --secret-file exits 1 and does not name the flag |
| [T-782](fixes.md) | P2 | S | M5 | defect | done | offline spool take: "the spool is empty" (exit 66) when the only entry is corrupt |
| [T-783](fixes.md) | P2 | S | M5 | defect | done | offline replica merge: docs/offline.md gives no record format |
| [T-784](fixes.md) | P2 | S | M5 | defect | done | git serve: a missing --authorized-keys file gives "reading nonexist: I/O error: entity not found" |
| [T-785](fixes.md) | P3 | S | M5 | defect | done | send: with no PATH and no --text, the usage error says that <PATH> is required |
| [T-786](fixes.md) | P2 | S | M5 | defect | done | pod doctor: the row of netns-kernel gives no cause of a fail |
| [T-787](fixes.md) | P2 | S | M5 | defect | done | net doctor --json: the key verdict is a sentence; docs/doctor.md says it has the value of status |
| [T-788](fixes.md) | P3 | S | M5 | defect | done | docs/background.md: service install refuses a binary in /tmp, and the page does not say it |
| [T-789](fixes.md) | P2 | S | M5 | defect | done | link listen --carrier memory: the listener spins at 90% CPU and writes about 500 warning lines a second |
| [T-790](fixes.md) | P3 | S | M5 | defect | done | link dial --carrier dns: the timeout line names ZONE:53, not the --dns-server that was queried |
| [T-791](fixes.md) | P3 | S | M5 | defect | done | link carriers says available for tcp, ws, h2 and poll on a host that refuses each TCP socket |
| [T-792](fixes.md) | P3 | S | M5 | defect | done | link dial over a TCP carrier: a connect that gets EACCES is told to check the host, the port and the service |
| [T-793](fixes.md) | P3 | S | M5 | defect | done | link listen quic, udp, poll, sse, chunked, httppoll, dns: a refused bind gives the bare error of the system |
| [T-794](fixes.md) | P3 | S | M5 | defect | done | docs/background.md: a second start with other arguments, and the form of listen, do not agree with link |
| [T-795](fixes.md) | P2 | S | M5 | defect | done | test: the positive control of the acme listen test binds the loopback, which fails on a host with no loopback |
| [T-796](fixes.md) | P2 | S | M5 | defect | done | lane: the case local-tcp writes the cover keys with mode 644, which cover now refuses |
| [T-797](fixes.md) | P3 | S | M3 | chore | done | networks, link chain, connect: read the words of a dial in Failure::chain; remove with_dial_words |
| [T-798](fixes.md) | P3 | S | M3 | chore | done | warp proxy --l4: take the DoT endpoints of cloudflare-dns for the default resolvers |
| [T-799](fixes.md) | P3 | S | M5 | chore | done | TLS: a roots file that cannot be used gives 78 on each TLS path, so that trust::roots_fault can go |
| [T-800](fixes.md) | P3 | S | M3 | chore | done | listen flags: take pod_core::Listen in place of the copy of pod_warp::forward::Listen |
| [T-801](fixes.md) | P3 | S | M3 | chore | done | tunnel, share: name the step of a slow start from the tunnel.wait events of pod-cloudflare |
| [T-807](link.md) | P3 | S | M9 | chore | done | The IRC and Syncthing roads take the carriers `irc` and `syncthing` of `pod-link` (GitHub #819) |
| [T-811](fixes.md) | P3 | S | M3 | chore | done | doctor, link dns, pods: the nameservers of /etc/resolv.conf come from pod_hostprobe::net::resolv |
| [T-820](fixes.md) | P1 | S | M5 | defect | done | connect, resolve: the line of a failed resolve says "opening the connection" two times |
| [T-821](fixes.md) | P2 | S | M5 | defect | done | warp proxy, warp register: --egress relay and relay:URL fail with a clap error that names a flag the user did not type |
| [T-822](fixes.md) | P2 | S | M5 | defect | done | pod: where no user namespace works, the default backend fails with a raw errno and no cause or next step |
| [T-823](fixes.md) | P2 | S | M5 | defect | done | pod: the start probe dials the upstream proxy although PODNET_POLICY refuses it |
| [T-824](fixes.md) | P1 | S | M5 | defect | done | stat --serve: SIGTERM and SIGINT end it with exit 143 and 130, and it prints no address |
| [T-825](fixes.md) | P1 | S | M5 | defect | done | offline discover listen: SIGTERM and SIGINT end it with exit 143 and 130, and the summary is lost |
| [T-826](fixes.md) | P2 | S | M5 | defect | done | stat: a bad --count, --size or --rate exits 1, not 64 |
| [T-827](fixes.md) | P2 | S | M5 | defect | done | serve --check: a --acme-directory that is not https:// passes, but the start exits 64 |
| [T-828](fixes.md) | P2 | S | M5 | defect | done | serve: docs say --replace takes over a unix socket, but a foreground serve exits 64 with --replace |
| [T-829](fixes.md) | P2 | M | M5 | defect | done | forward, wg serve, exit, cover: no --detach, and --name of forward means a forward name, so ps, logs and stop cannot manage it |
| [T-830](fixes.md) | P2 | S | M5 | defect | done | forward: the Address in use line says port 0 gives a free port, but -L 0=HOST:PORT and -L udp:0=... exit 64 |
| [T-831](fixes.md) | P3 | S | M5 | defect | done | connect: -L tcp://127.0.0.1:0 prints the requested address, not the bound port |
| [T-832](fixes.md) | P2 | S | M5 | defect | done | send: with a proxy that refuses the WebSocket, the error names the same cause three times and gives no next step |
| [T-833](fixes.md) | P3 | S | M5 | defect | done | route: the health-threshold error names K and R, not the keys of the file |
| [T-834](fixes.md) | P2 | S | M5 | defect | done | agent up: the error line says `exited exit status: 69` and the JSON document is printed on stdout with exit 69 |
| [T-835](fixes.md) | P2 | S | M5 | defect | done | status: instances use the key `at`, while ps --json and the detach document use url and listen |
| [T-836](fixes.md) | P2 | S | M5 | chore | done | CI: move the pins of zig and cargo-deny to the versions of static-pkgs (PodUtils/static-pkgs#32) |
| [T-837](fixes.md) | P1 | S | M5 | defect | done | live: an HTTP 429 of the speed service fails the l4 download check |
| [T-838](fixes.md) | P3 | S | M5 | chore | done | relay budget: take Settings::session_budget_check of pod-relay; remove the own parser of the size |
| [T-839](fixes.md) | P3 | S | M5 | chore | done | TLS: take pod_tls::crypto::ring_hybrid and ring_classical; remove net::ring_provider |
| [T-840](fixes.md) | P3 | S | M5 | chore | done | relay pair file: take the line of pod-relay for a file that does not parse, and minted_by |
| [T-841](fixes.md) | P3 | S | M5 | chore | done | tunnel --token: take the typed TokenError of pod-cloudflare; remove the match of its words |
| [T-842](fixes.md) | P3 | S | M5 | chore | done | offline spool take: take Spool::receive_counted; offline replica merge: take the lines of Record::decode |
| [T-843](fixes.md) | P3 | S | M5 | chore | done | ts-headscale: the plant unknown-key proves the refusal of headscale |
| [T-844](fixes.md) | P3 | S | M5 | chore | done | link: the first bytes of a far end that does not start pod-link; take the dns lines of pod-link; remove link_dns::named |
| [T-845](fixes.md) | P3 | S | M5 | chore | done | resolve: take the words of pod-dns for a failed resolver dial; remove network::Worded |
| [T-846](fixes.md) | P3 | S | M5 | chore | done | link: take the plain lines of pod-link for a refused key and a CarrierError; keep each cause once |
| [T-847](fixes.md) | P1 | S | M5 | defect | done | live: a fixed port of a step is in the range of the ephemeral ports, so another socket can hold it |
| [T-848](fixes.md) | P2 | S | M5 | defect | done | forward: `--network peer:...` exits 69, not 64, when no link instance runs |
| [T-849](fixes.md) | P2 | S | M5 | defect | open | pod: `--name-backend` names the seccomp backend when no backend can run |
| [T-850](fixes.md) | P2 | S | M5 | defect | done | pod doctor: the row `TCP connect (127.0.0.1)` says ok on a host with no loopback |
| [T-851](fixes.md) | P2 | S | M5 | defect | done | link dial: the error line names the cause two times and gives no step |
| [T-852](fixes.md) | P2 | S | M5 | defect | done | link listen: a target with `tcp:` gives a wrong line about IPv6 brackets |
| [T-853](fixes.md) | P3 | S | M5 | defect | done | bench: a dead proxy or a refused port gives about 25000 failed requests each second, with no pause |
| [T-854](fixes.md) | P3 | S | M5 | defect | open | tunnel: an unreachable service URL waits 184 s before exit 69 |
| [T-855](fixes.md) | P3 | S | M5 | defect | open | relay: a refused token exits 78, while the exit table of the help gives 77 for a failed authentication |
| [T-856](services.md) | P2 | M | M6 | feature | partial | route: a unix-eth guest wire (Ethernet frames over SOCK_SEQPACKET) and published ports, for a User-Mode Linux guest |
| [T-857](services.md) | P2 | S | M6 | defect | done | route: the first SYN of a published port waits for the backoff of the stack while the guest has sent no frame |
| [T-858](services.md) | P2 | S | M6 | feature | done | route: the default TCP buffer of a guest grows with the MTU |
| [T-859](services.md) | P3 | S | M6 | chore | done | route: the frames of a guest wire with one copy less in each direction |
| [T-860](services.md) | P1 | L | M6 | measurement | done | route: the speed of a guest through `unix-eth:` and `warp`, against beta.27 and the host (GitHub #1006) |
| [T-861](services.md) | P2 | M | M6 | feature | done | warp: a pool of parallel MASQUE sessions of one device for the TCP flows of `warp proxy` and of a `warp` network |
| [T-862](services.md) | P2 | S | M6 | chore | done | take podcrates v0.95.0: MASQUE sends on partial credit, DNS over UDP with a cache inside WARP |
| [T-863](services.md) | P2 | M | M6 | feature | done | route: published UDP ports of a guest (GitHub #1021) |
| [T-864](services.md) | P2 | S | M6 | defect | done | route: `--check` exits 0 with `warp:tor=` when the build has no `tor` feature |
| [T-865](services.md) | P3 | S | M6 | feature | done | route: the probes of the members of a group run at the same time |
| [T-866](services.md) | P2 | L | M6 | feature | done | route: balance and fail over between the eligible members of a group by default (GitHub #1005) |
| [T-867](services.md) | P3 | S | M6 | defect | done | networks: a WireGuard datagram longer than 2048 bytes is cut |
| [T-868](services.md) | P3 | S | M6 | defect | partial | route: a second peer of a `unix-eth:` wire takes the wire of the guest with no line in the log |
| [T-869](services.md) | P1 | M | M6 | defect | done | warp: a reopen of a WARP session stays on a far relay host |
| [T-870](services.md) | P1 | L | M6 | feature | done | route: the life of a router for a program that starts it (ready file, exit codes) |
| [T-871](services.md) | P2 | M | M6 | feature | partial | route: the guest wire answers as a host does (RST, ICMP, echo) and UDP goes to a member that carries it (GitHub #1004) |
| [T-872](services.md) | P3 | L | M6 | feature | open | route: IPv6, TTL and PMTU on guest wires, and IPv6 and ICMP in kernel mode (GitHub #1004) |
| [T-873](services.md) | P2 | M | M6 | defect | open | route: a guest name that resolves to a blocked address at the far end (GitHub #1020) |
| [T-874](services.md) | P3 | M | M6 | feature | open | route: answers of fake DNS for TXT, MX and SRV, with an explicit authority |
| [T-875](services.md) | P3 | M | M6 | feature | open | route: a `unix-stream:` guest wire with a length before each frame (QEMU) |
| [T-876](services.md) | P2 | L | M6 | feature | done | route kernel mode: rules after Tailscale, rules kept, WAN devices followed, failover (GitHub #1005) |
| [T-877](services.md) | P3 | S | M6 | feature | done | native development setup: the static profile and a refusal of incomplete tools (GitHub #1007) |
| [T-878](services.md) | P3 | M | M6 | feature | open | doctor: probe the Noise and relay protocols of Tailscale (GitHub #1016) |
| [T-879](services.md) | P3 | M | M6 | feature | open | Tailscale control transport: one managed relay CONNECT door with a scoped proxy environment (GitHub #1015) |
| [T-880](services.md) | P3 | S | M6 | feature | open | net ts-shims: helpers for a minimal rootless session with no compiler (GitHub #1014) |
| [T-881](services.md) | P2 | M | M6 | defect | open | route: UDP output of an old peer of a guest wire can reach the new peer |
| [T-882](services.md) | P3 | S | M6 | measurement | open | route: measure the receive storage of each UDP flow of a guest |
| [T-883](services.md) | P2 | L | M6 | feature | open | route: owner locks of the paths and a safe takeover of a stale socket |
| [T-884](services.md) | P2 | S | M6 | defect | open | route: a group source MAC passes the address binding of an Ethernet guest wire |
| [T-885](services.md) | P3 | S | M6 | defect | open | route: the echo reply checks its size late, and an all-zero reply has a wrong checksum |
| [T-886](services.md) | P2 | M | M6 | defect | done | warp: the fixes of pull request #1025 (GitHub #1022, #1023, #1024) |
| [T-887](services.md) | P2 | M | M6 | feature | done | route: UDP to a name of fake DNS goes through a network that carries UDP |
| [T-888](services.md) | P3 | S | M6 | defect | done | route: `--check-bind` does not see a listener in another network namespace |
| [T-889](services.md) | P3 | S | M6 | defect | done | route: the watchdog writes no line when stderr is a regular file |
| [T-890](services.md) | P3 | S | M6 | chore | open | route: the start-failure line hides secrets by rules for known kinds of text |
| [T-891](services.md) | P3 | M | M6 | defect | open | route: the shared probe, a confirmed Down, the end of published UDP mappings and the failover gate (review E14) |
| [T-892](services.md) | P3 | S | M6 | defect | done | route: a stop signal before the watchdog takes it, with a runtime that stalls and no start deadline |
| [T-893](services.md) | P3 | S | M6 | defect | done | route: a ready file that another file replaced logs "route start failed ... exit=78" while the router runs on and exits 0 (GitHub #1030) |
| [T-894](services.md) | P3 | S | M6 | defect | done | route: publish takes the network and the broadcast address of the guest net as a guest address (GitHub #1031) |
| [T-895](services.md) | P3 | S | M6 | docs | done | man exit-status: the row 75 does not name route --start-timeout (no case of route in the page) (GitHub #1032) |
| [T-896](services.md) | P3 | S | M6 | defect | done | route: --json with --detach, which "changes nothing", makes a second start of the same instance exit 69 (GitHub #1033) |
| [T-897](services.md) | P3 | S | M6 | defect | done | route: a busy DNS door fails the start with resource= of the TCP door, not of the DNS door (GitHub #1034) |
| [T-898](services.md) | P3 | S | M6 | defect | done | route: an address in use gives reason=refused at a door, reason=in-use at a published port (GitHub #1035) |
| [T-899](services.md) | P3 | S | M6 | defect | open | relay connect: a connect token that the relay refuses (403) exits 78, the help table gives 77 for relay (GitHub #1036) |
| [T-900](services.md) | P3 | S | M6 | defect | open | relay connect: a missing pair file exits 69 (and a missing --token-file 64), not 66 (GitHub #1037) |
| [T-901](services.md) | P3 | S | M6 | defect | done | forward / route: the error that lists the forms of a warp network spec leaves out warp:lanes=N (GitHub #1038) |
| [T-902](services.md) | P3 | S | M6 | defect | done | route: --check-bind says the ready file is free (exit 0) on a host with no /proc, where the start fails 69 for it (GitHub #1039) |
| [T-903](services.md) | P3 | S | M6 | defect | done | warp run: --backend netns-raw on a host with no user namespace exits 69, not 3 (no-backend) (GitHub #1040) |
| [T-904](services.md) | P3 | S | M6 | defect | done | warp proxy: a dead proxy is named three times (a WARN line, then twice in the error line, once for each address of the front door) (GitHub #1041) |
| [T-905](services.md) | P3 | S | M6 | defect | done | route --control: a refused --add-guest / --add-door (answer 502) exits 69, the code of "no router answers" (GitHub #1042) |
| [T-906](services.md) | P2 | S | M6 | defect | done | warp run: SIGTERM or SIGINT ends podnet (143/130) but leaves the program running as an orphan, with each backend (GitHub #1043) |
| [T-907](services.md) | P3 | S | M6 | defect | done | route: a door and a published port at one address pass --check; the start says "another process has this address" (GitHub #1044) |
| [T-908](services.md) | P2 | M | M6 | feature | done | route kernel mode: a mark for the carriers of the WANs (warp tun --mark, --bind-dev; kernel.carrier_mark) (GitHub #1005) |
| [T-909](services.md) | P3 | S | M6 | feature | done | route kernel mode: repair a rule or a route while a probe round runs (GitHub #1005) |
| [T-910](services.md) | P3 | S | M6 | feature | open | native development setup: an opt-in static build smoke check, and the cold and offline paths (GitHub #1007) |
| [T-911](services.md) | P2 | S | M6 | defect | done | warp delete: a device that the service no longer has can never be deleted, and a record that is not enrolled registers a new device first (GitHub #1047) |
| [T-912](services.md) | P3 | S | M6 | defect | open | warp run: a stop while the start of a seccomp pod hangs leaves the child of that start |
| [T-913](services.md) | P2 | S | M6 | defect | done | tunnel, serve, share and demo --json: the event "verified" for a public URL that podnet did not prove |
| [T-914](services.md) | P3 | M | M6 | defect | partial | tunnel, serve and share: an error page of the Cloudflare edge counts as a proof of the public URL |
| [T-915](services.md) | P1 | S | M6 | defect | done | warp run: --backend netns-raw ignores each -r rule and gives no message; a bad --backend opens a session first (GitHub #1048) |
| [T-916](services.md) | P2 | S | M6 | defect | done | warp up: --no-proxy, --proxy and --egress have no effect (GitHub #1049) |
| [T-917](services.md) | P2 | S | M6 | defect | done | warp nc: a failed connect exits 1, not 69, when warp up runs (GitHub #1050) |
| [T-918](services.md) | P2 | S | M6 | defect | done | podnet route: a second router takes the guest wire of a router that runs, and the first one stays up with no guest (GitHub #1051) |
| [T-919](services.md) | P1 | S | M6 | defect | done | podnet route: a WAN device that is down ends the router or blocks failover, the kill switch and the probe (GitHub #1052) |
| [T-920](services.md) | P2 | S | M6 | defect | done | podnet route: a start after a SIGKILL leaves the old kernel rules for ever when the first priority changed (GitHub #1053) |
| [T-921](services.md) | P3 | S | M6 | defect | done | podnet relay node --run-for: a node that never reached the relay exits 0, not 124 (GitHub #1054) |
| [T-922](services.md) | P3 | S | M6 | defect | done | podnet route --check: an error of a wrong value type names no key and no line (GitHub #1055) |
| [T-923](services.md) | P3 | S | M6 | defect | done | podnet route: health.target is read only at the start of the kernel mode: IPv6 passes --check, and a DNS fault exits 78 (GitHub #1056) |
| [T-924](services.md) | P3 | S | M6 | defect | done | podnet route: the lines of the kernel mode: no CAP_NET_ADMIN gives two errors that do not name it; the rp_filter line comes two times (GitHub #1057) |
| [T-925](services.md) | P3 | S | M6 | defect | done | route, offline: errors show <hidden> in place of words and ids that are no secret (GitHub #1058) |
| [T-926](services.md) | P3 | S | M6 | defect | done | podnet forward: a unix listener in a directory that does not exist exits 1 with no next step (GitHub #1059) |
| [T-927](services.md) | P3 | S | M6 | defect | done | podnet link status --control: a socket that does not exist exits 66 and names a token file, not 69 (GitHub #1060) |
| [T-928](services.md) | P3 | S | M6 | defect | done | podnet route: a TCP door on a host with no loopback starts and --check-bind says free, but no client can reach it (GitHub #1061) |
| [T-929](services.md) | P3 | S | M6 | defect | done | podnet route --help: the texts of --interval and --check-bind do not agree with the program (GitHub #1062) |
| [T-930](services.md) | P3 | S | M6 | defect | done | podnet route: --metrics with --config and no --status is ignored with no error (GitHub #1063) |
| [T-931](services.md) | P3 | S | M6 | defect | done | tunnel: a refusal of the quick-tunnel service gives the advice for an edge registration (GitHub #1064) |
| [T-932](services.md) | P3 | S | M6 | defect | done | warp status, warp h3: the default h3-shape "common" reports no control stream and no SETTINGS (GitHub #1065) |
| [T-933](services.md) | P3 | S | M6 | defect | done | warp status, rotate, license: a refusal of the WARP API gives three exit codes, and comes three times with no next step (GitHub #1066) |
| [T-934](services.md) | P3 | S | M6 | defect | done | warp tun: a bad --interface name exits 69, not 64 (GitHub #1067) |
| [T-935](services.md) | P3 | S | M6 | defect | done | warp tun: --bind-dev with a device that does not exist prints "bound to" the device (GitHub #1068) |
| [T-936](services.md) | P3 | S | M6 | defect | done | offline discover: a bad --to or --bind address exits 1, not 64 (GitHub #1069) |
| [T-937](services.md) | P3 | S | M6 | defect | done | offline job collect: a queued job gives the advice for a service that refuses (GitHub #1070) |
| [T-938](services.md) | P3 | S | M6 | defect | done | tunnel: a missing --token-file exits 64; the manual gives 66 or 78 (GitHub #1071) |
| [T-939](services.md) | P3 | S | M6 | defect | done | warp export --check: with no UDP on the host it says that the device is dead and asks for a new one (GitHub #1072) |
| [T-940](services.md) | P3 | S | M6 | defect | open | a claim of a unix socket path waits with no limit when the backlog of the socket is full |
| [T-941](services.md) | P3 | S | M6 | defect | done | warp nc: a refusal of the SOCKS5 server gives only its number ("failed: code 4") |
| [T-942](services.md) | P3 | S | M6 | defect | done | podnet route, kernel mode: a WAN device with no carrier keeps the aggregate route when there is no `health` |
| [T-943](services.md) | P3 | S | M6 | defect | done | podnet route, kernel mode: a second router in one network namespace replaces the table `podnet_router` of the first one |
| [T-944](services.md) | P2 | M | M6 | defect | done | podnet route: with a umask of 0002, a new state_dir is writable by the group, and podnet then refuses it |
| [T-945](services.md) | P3 | S | M6 | defect | open | the claim of a unix socket: a socket name with a newline forges a line of /proc/net/unix, and a relative name counts in one check only |
| [T-946](services.md) | P3 | S | M6 | defect | open | the claim of a unix socket: three starts at one time on a stale path can leave a live socket at a .pnc- name |
| [T-947](services.md) | P3 | S | M6 | defect | open | one shared claim of a unix socket path: podnet-netns has a copy that reads no /proc/net/unix and removes by name |
| [T-948](services.md) | P3 | S | M6 | defect | open | podnet route, kernel mode: each program of the network namespace can take the name of the lock of the rules |
| [T-949](services.md) | P3 | S | M6 | defect | done | podnet route, kernel mode: each check reads all the routes of the host one time for each WAN |
| [T-950](services.md) | P3 | S | M6 | defect | done | podnet route, kernel mode: a WAN that lost its address leaves the aggregate route after 10 s, not at once |
| [T-951](services.md) | P2 | S | M6 | defect | done | podnet link dial --listen unix:PATH deletes the file at PATH, also a live socket or a file of the user |
| [T-952](services.md) | P3 | S | M6 | defect | open | The error line of a name that does not resolve has 304 bytes on a host with no route |
| [T-953](services.md) | P1 | S | M6 | defect | done | warp register: the answer for a team device has a string in `account.managed`, and the registration fails after the service made the device (GitHub #1075) |
| [T-954](services.md) | P1 | M | M6 | feature | done | podnet route: a network of the file can be optional, with a stated fallback |
| [T-955](services.md) | P1 | S | M6 | feature | done | podnet route: one key of a guest sends stock Tailscale through a network |
| [T-956](services.md) | P1 | M | M6 | feature | done | podnet route: a rules file of the user beside the built-in rules, which never costs the network |
| [T-957](services.md) | P1 | S | M6 | defect | done | podnet route: the fake addresses of a guest are lost at a restart, and an address can then name another host |
| [T-958](services.md) | P1 | M | M6 | feature | done | warp tun: a new session is reachable at once, and new inbound flows are closed (GitHub #1075, last section) |
| [T-959](services.md) | P2 | L | M6 | feature | open | Two machines of one owner reach each other by name with only HTTPS out |
| [T-960](services.md) | P2 | L | M6 | feature | open | podnet route: a new version takes over while the guests run |
| [T-961](services.md) | P1 | M | M6 | measurement | open | Measure podnet route against passt on one guest, and be ahead on each line |
| [T-962](services.md) | P2 | M | M6 | feature | done | relay: a new pair speaks the resumable layer by default, and a pair can travel as a file |
| [T-963](services.md) | P2 | S | M6 | defect | done | relay connect --resume --seal: ssh hangs when the target closes at once |
| [T-964](services.md) | P2 | S | M6 | defect | done | relay connect: a node that is offline for a moment ends the command at once |
| [T-965](services.md) | P2 | S | M6 | defect | done | forward --network relay: a name goes to the relay as an address that only this host knows |
| [T-966](services.md) | P2 | M | M6 | measurement | open | relay --seal: the node uses 1.1 cores at 5.2 MB/s |
| [T-967](services.md) | P3 | S | M6 | defect | done | relay node --seal: the refusal of a session past the limit has the exit code of a refused key |
| [T-968](services.md) | P3 | S | M6 | defect | open | warp tun --default-route: a front door that no record named at the start goes into the tunnel |
| [T-969](services.md) | P1 | S | M6 | defect | done | podnet route: the memory grows with each connection, because the stack keeps events that nobody reads |
| [T-970](services.md) | P2 | S | M6 | defect | done | podnet route: the control socket stops a reconnect or a rotate that takes longer than 5 s |
| [T-971](services.md) | P1 | M | M6 | defect | done | podnet route: a router stops to take new flows after some hours, because dead flows keep their places |
| [T-972](services.md) | P3 | S | M6 | defect | done | net: the TURN network opens its TCP relays one after the other, from a queue with no limit |
| [T-973](services.md) | P2 | M | M6 | defect | done | podnet route: a guest that asked for 131072 different names gets SERVFAIL for each new name |
| [T-974](services.md) | P2 | M | M6 | defect | done | warp tun: in a network namespace it changes the DNS of the host |
| [T-975](services.md) | P2 | S | M6 | defect | done | podnet route: an optional proxy that is dead from the start counts as up |
| [T-976](services.md) | P3 | S | M6 | defect | done | podnet route: a door on a busy address gives reason=refused, not in-use |
| [T-977](services.md) | P3 | S | M6 | defect | done | podnet route: a guest that connects again gets no DNS answer for 5 s from the same source port |
| [T-978](services.md) | P3 | S | M6 | defect | done | podnet route: a value of a wrong type gives an error with no key and no line |
| [T-979](services.md) | P3 | S | M6 | defect | done | podnet route: a WARP member of a group on the relay path stays down with the default probe |
| [T-980](services.md) | P3 | M | M6 | defect | partial | warp nc: a second run at once after the first one gets no answer on one relay host |
| [T-981](services.md) | P3 | S | M6 | defect | done | podnet route: a TCP door on a host with no loopback is ready, but no client reaches it |
| [T-982](services.md) | P3 | S | M6 | defect | done | warp status: control-stream=no for each --h3-shape |
| [T-983](services.md) | P3 | S | M6 | defect | done | bug-report hides the commit of podnet |
| [T-984](services.md) | P3 | S | M6 | defect | done | Two error lines name the wrong thing: a shadowed rule and a refused quick tunnel |
| [T-985](services.md) | P3 | S | M6 | defect | done | podnet route: an optional process network whose proxy is dead from the start counts as up |
| [T-986](services.md) | P2 | S | M6 | defect | done | podnet route: after the update from a version with no table, a fake address goes to another name |
| [T-987](services.md) | P3 | S | M6 | defect | done | --detach --replace keeps the old program after an update of the binary |
| [T-988](services.md) | P3 | S | M6 | defect | done | warp nc: the line names the same cause two times, and the exit code is 69 for a name with no address |
| [T-989](services.md) | P3 | M | M6 | defect | done | podnet route: small growths of a router that runs for months |
| [T-990](services.md) | P3 | S | M6 | defect | done | wg: and other networks inside podnet: a flow whose far side vanished does not end |
| [T-991](services.md) | P3 | S | M6 | defect | done | podnet pod: datagrams to a slow proxy wait in a queue with no limit |
| [T-992](services.md) | P2 | M | M6 | defect | done | The egress policy of the process does not see the target of a flow that goes through the relay |
| [T-993](services.md) | P3 | S | M6 | defect | open | Four tests of the life of route fail at times on a loaded host |
| [T-994](services.md) | P2 | S | M6 | defect | done | podnet route: a full table of UDP flows refuses each new flow for up to two minutes, and no number shows the open ones |
| [T-995](services.md) | P3 | S | M6 | defect | done | podnet route: the flow that meets the loss of an optional network is refused, though no byte was sent |
| [T-996](services.md) | P3 | S | M6 | defect | done | warp tun: the count of the refused packets grew on a host that nobody reached |
| [T-997](services.md) | P3 | M | M6 | defect | done | podnet route: the router ends with an abort when the host limits its address space |
| [T-998](services.md) | P1 | S | M6 | defect | done | A hostile TCP peer can stop a stack of pod-netstack with one segment |
| [T-999](services.md) | P2 | S | M6 | defect | done | podnet route: a request to a guest in two small writes waits 40 ms for an ACK |
| [T-1000](services.md) | P3 | S | M6 | defect | done | The tests of the kept fake addresses fail when the disk needs more than 20 ms for the first mark |
| [T-1001](services.md) | P3 | S | M6 | defect | done | The tests of an enrolment depend on their order |
| [T-1002](services.md) | P3 | S | M6 | defect | done | link: a hop that does not answer in time is named as a hop with no stream to give |
| [T-1003](services.md) | P3 | S | M6 | defect | done | serve: a test of the first start needs a resolver that answers within one second |
| [T-1004](services.md) | P3 | S | M6 | defect | done | podnet route: small faults of the checks of an optional proxy, and of the dry run |
| [T-1005](services.md) | P3 | S | M7 | defect | done | podnet pod: a pod that starts while another one ends can fail on the shared inbound directory |
| [T-1006](services.md) | P3 | S | M6 | defect | done | podnet route: a guest that closed its side first and stops to read for a minute loses the end of a download |
| [T-1007](services.md) | P3 | S | M7 | defect | done | pods: a test of the early reply compares two times of the clock |
| [T-1008](services.md) | P2 | S | M6 | defect | done | podnet route: a slow download from a published port loses its last bytes when the client closed its side first |
| [T-1009](services.md) | P3 | S | M6 | defect | done | relay connect: in the plain mode, a copy that writes at once is refused before the node is ready |
| [T-1010](services.md) | P1 | S | M6 | defect | done | podnet route: an upload or a download loses its last bytes when the guest resets a flow that it ended before |
| [T-1011](services.md) | P2 | S | M6 | defect | done | podnet route: a flow that the guest aborts has a clean end at the other side |
| [T-1012](services.md) | P3 | S | M6 | defect | done | podnet route: a host of the guest net that uses the address of another one can end its flows |
| [T-1013](services.md) | P3 | S | M6 | defect | done | podnet route: two limits of a flow that the guest forgot and that a slow reader still drains |
| [T-1014](services.md) | P3 | S | M7 | defect | done | Some tests fail at times on a busy host |
| [T-1015](services.md) | P3 | S | M7 | defect | done | podnet route: the wire tests of a late reset pass also without the repair of T-1010 |
| [T-1016](services.md) | P2 | S | M6 | defect | done | A quick tunnel whose name has one more level is refused |
| [T-1017](services.md) | P1 | M | M6 | defect | done | podnet route: a client of a published port that stands still loses bytes when the program of the guest aborts |
| [T-1018](services.md) | P2 | S | M6 | defect | done | podnet route: a start with `via: warp` ends after some seconds when WARP shows another key (GitHub #1078) |
| [T-1019](services.md) | P1 | M | M5 | defect | done | relay connect: a full node gives exit 0 with no byte, and a session ended by SIGHUP or SIGKILL keeps its place (GitHub #1079) |
| [T-1020](services.md) | P1 | M | M5 | defect | done | relay node: after many sessions at one time, the node closes each new session and says that it is ready |
| [T-1021](services.md) | P2 | M | M6 | defect | done | podnet pod: a door gives a clean end after a reset, and drops the bytes that its copy holds |
| [T-1022](services.md) | P2 | M | M6 | defect | done | podnet route: an explicit rule opens a private net, and a rule that can never count is named |
| [T-1023](services.md) | P2 | S | M6 | feature | done | podnet route: a `dial_timeout` key for a guest and a network |
| [T-1024](services.md) | P2 | M | M6 | defect | done | podnet route: a half-closed connection of a guest can wait for ever |
| [T-1025](services.md) | P3 | L | M6 | feature | done | podnet route: change the settings of a connected guest |
| [T-1026](services.md) | P2 | M | M5 | defect | done | relay: when one end of a session is killed, the other end learns nothing |
| [T-1027](services.md) | P3 | M | M6 | feature | done | podnet route: a check that the router still passes traffic (`--alive`) |
| [T-1028](services.md) | P2 | M | M6 | feature | done | podnet route: a guest does not reach the addresses of its own host (`block_host`) |
| [T-1029](services.md) | P3 | S | M6 | feature | done | podnet route: with `dns: fake`, a name that does not exist answers NXDOMAIN |
| [T-1030](services.md) | P3 | L | M5 | feature | open | relay: one command that copies files and folders between two hosts, with several streams and a resume |
| [T-1031](services.md) | P3 | M | M5 | measurement | open | relay: one stream with `--resume` reaches 15 MB/s |
| [T-1032](services.md) | P3 | M | M5 | feature | open | relay: an asset below 8 MB with the four relay commands |
| [T-1033](services.md) | P3 | M | M5 | measurement | open | relay: a login between two hosts below 1 s, and a pair near the node |
| [T-1034](services.md) | P3 | S | M5 | feature | done | relay: the state of a pair for programs (`relay status NAME --json`) |
| [T-1035](services.md) | P3 | M | M5 | feature | open | relay: seal a session with one secret from a file (`--seal-secret-file`) |
| [T-1036](services.md) | P3 | M | M5 | feature | done | relay node: options for a program that owns the node (end with the parent, ready file, log limit) |
| [T-1037](services.md) | P3 | M | M6 | feature | done | podnet route: an optional WARP network that opens at the first flow (`start: on-demand`) |
| [T-1038](services.md) | P3 | S | M6 | feature | done | podnet route: `--config` takes JSON |
| [T-1039](services.md) | P3 | L | M6 | feature | open | podnet route: the private net of a platform as an optional network, with several connections for one flow |
| [T-1040](services.md) | P3 | S | M5 | docs | done | docs: `docs/relay.md` gives a limit of 64 MiB that the relay does not have |
| [T-1041](services.md) | P3 | M | M6 | feature | done | podnet route: a reset of a guest does not cross a proxy, the relay, WARP or `wg:` |
| [T-1042](services.md) | P3 | M | M6 | defect | done | podnet route: a guest loses the last bytes of a side that resets its connection |
| [T-1043](services.md) | P1 | S | M5 | defect | done | relay node: a lost link costs about a minute while the relay holds the old socket, and two hosts with one pair take the name from each other |
| [T-1044](services.md) | P2 | S | M6 | defect | done | podnet route: a rules file that a writer has emptied gives no rule until the next look |
| [T-1045](services.md) | P3 | S | M7 | defect | done | The test of an optional process network fails at times on a busy host |
| [T-1046](services.md) | P2 | S | M6 | defect | done | A rules file that a slow program writes opens the blocked targets for that time, and the one of `podnet warp` too |
| [T-1047](services.md) | P1 | L | M5 | feature | done | relay: one name with several relays, and a change by itself when a relay is away |
| [T-1048](services.md) | P1 | S | M5 | defect | done | derp: a session that ssh ends keeps its place, and the node refuses each new one after 16 of them |
| [T-1049](services.md) | P3 | S | M6 | defect | open | `vless://` with a wrong ID says `broken pipe` at times, not that the server refused the ID |
| [T-1050](services.md) | P1 | S | M7 | release | done | The gate and `live` cannot tell a quick-tunnel service that is down from a fault of podnet |
| [T-1051](services.md) | P3 | S | M6 | defect | done | derp connect: a node that is stopped gives exit 124, and the line does not say what to do |
| [T-1052](services.md) | P3 | S | M6 | defect | done | Six small faults of lines and help texts from the QA pass of `v0.4.0-beta.31` |
| [T-1053](services.md) | P1 | M | M5 | defect | done | derp node: after some minutes with no network, no client of the old ticket finds the node |
| [T-1054](services.md) | P2 | S | M5 | defect | done | podnet update --rollback: a binary that its group can write is refused |
| [T-1055](services.md) | P2 | S | M5 | defect | done | demo --exit-on-verify exits 0 with an address that did not answer, and two checks call it a proof |
| [T-1056](services.md) | P3 | S | M5 | defect | done | relay pair: a relay that limits new pairs gives exit 69, not 75 |
| [T-1057](services.md) | P3 | M | M5 | measurement | open | relay: 16 uploads at one time into one node are slower in all than 4 |
| [T-1058](services.md) | P3 | S | M5 | feature | done | relay: a verb that says which ways of a host answer now |
| [T-1059](services.md) | P3 | M | M5 | defect | done | relay: the small findings of the readings of the several ways |
| [T-1060](services.md) | P1 | M | M5 | defect | done | relay: a login to a pair with two ways takes 0.1 s more than in `v0.4.0-beta.31` |
| [T-1061](services.md) | P2 | S | M5 | release | done | release: two files of a release have no line in `SHA256SUMS` |
| [T-1062](services.md) | P3 | S | M5 | docs | open | docs: one machine and many clients over one pair |
| [T-1063](services.md) | P3 | S | M6 | defect | open | warp down: after a killed `warp tun`, the resolver file of a network namespace keeps the address of the tunnel |
| [T-1064](services.md) | P1 | M | M6 | feature | done | podnet route: the status names the way in use, an event comes at each change, and `fallback: reject` (TOOL-120) |
| [T-1065](services.md) | P2 | S | M5 | defect | done | relay: a pair file `NAME.json` that a user wrote is not found |
| [T-1066](services.md) | P2 | S | M5 | defect | done | live: a public server that refuses the address of WARP fails the step and hides the steps after it |
| [T-1067](services.md) | P2 | M | M6 | feature | partial | warp: one download through the tunnel has 10 MB/s where the direct way has 42 to 60 |
| [T-1068](services.md) | P2 | M | M5 | feature | done | relay: the exit codes of the commands that carry stdin and stdout |
| [T-1069](services.md) | P3 | S | M6 | defect | open | podnet route: two TCP doors at `0.0.0.0:PORT` and `127.0.0.1:PORT` pass the file check and fail at the bind |
| [T-1070](services.md) | P3 | S | M7 | defect | open | tests: some tests take a port that another test or program can get |
| [T-1071](services.md) | P0 | M | M6 | defect | done | route, pod: the rules of addresses do not hold for an address that comes as a name (GHSA-r5cg-77x9-rx25) |
| [T-1072](services.md) | P2 | S | M6 | defect | done | route: a door asks the resolver of the host for the name in a UDP datagram (GHSA-5ww8-gp2q-fm7p) |
| [T-1073](services.md) | P3 | S | M5 | defect | open | relay status: a stopped pair with two ways says `absent` |
| [T-1074](services.md) | P3 | S | M5 | defect | open | relay: log lines of level INFO come before the JSON failure line |
| [T-1075](services.md) | P3 | S | M5 | defect | open | relay: a second node that waits for the lock of the pair says nothing |
| [T-1076](services.md) | P3 | S | M6 | defect | open | route: `CONNECT a b:18080` closes with no 403 |
| [T-1077](services.md) | P3 | S | M5 | defect | open | relay: a hint about `--resume` comes before the refusal of a wrong token |
| [T-1078](services.md) | P3 | S | M6 | defect | open | route: some errors of a config value name no line |
| [T-1079](services.md) | P3 | S | M6 | defect | open | route --check-bind: three cases of a unix path are judged wrong |
| [T-1080](services.md) | P3 | S | M6 | defect | open | warp nc: a dial that fails ends with no word |
| [T-1081](services.md) | P3 | S | M5 | defect | open | relay: the choice of the nearest DERP server asks twice |
| [T-1082](services.md) | P3 | S | M9 | measurement | open | build: the short table of relocations is not tried on an old kernel |
| [T-1083](services.md) | P3 | S | M7 | defect | open | pod: `-r` direct refuses a name at `0.0.0.0`, and the cause is not known |
| [T-1084](services.md) | P3 | S | M6 | defect | open | route: a `domain:` rule that no reader takes as an address loads and never matches |
| [T-1085](services.md) | P3 | S | M5 | defect | open | relay: `--exit-on-eof` on a descriptor that is at its end from the start gives 143 |
| [T-1086](services.md) | P3 | S | M7 | chore | done | tests: the lab row `bench-no-name` needs more time than the DNS of the lab |
| [T-1087](services.md) | P2 | S | M7 | chore | open | ci: the job `test` needs about 45 of its 75 minutes |
| [T-1088](services.md) | P1 | M | M6 | feature | open | warp over a relay: a relay session that ends costs no gap that a user feels |
| [T-1089](services.md) | P1 | M | M6 | feature | open | warp over a relay: a relay that is full or away gives a word and the next relay |
| [T-1090](services.md) | P1 | M | M6 | feature | open | warp over a relay: few connections for each guest |
| [T-1091](services.md) | P1 | M | M6 | feature | open | warp over a relay: `way` names the relay |
| [T-1092](services.md) | P1 | M | M6 | feature | open | warp over a relay: one flow of 30 MB/s or more |
| [T-1093](services.md) | P2 | M | M6 | feature | open | route: a strict form for the names that a far end resolves |
| [T-1094](services.md) | P3 | S | M5 | release | open | release: a compressed file of the program |
| [T-1095](services.md) | P3 | M | M6 | feature | open | route: a home PC as the way out, with WARP as the second way |
| [T-1096](services.md) | P3 | M | M6 | feature | open | route: ways by name |
| [T-1097](services.md) | P3 | M | M6 | feature | open | route: live rules by name, with a log |
| [T-1098](services.md) | P3 | S | M5 | defect | done | live: the check of the download fails while a tag has no release |
| [T-1099](services.md) | P3 | S | M6 | defect | open | route: `wg:FILE` sends each handshake of a start from one UDP port |
| [T-1100](services.md) | P2 | M | M6 | defect | open | warp: an idle session wakes the processor 27 times a second |
| [T-1101](services.md) | P2 | M | M6 | defect | open | warp: a way that loses packets is much slower than with the TCP of the Linux kernel |
| [T-1102](services.md) | P3 | S | M5 | chore | open | tests: one test of the router asks for a host that is silent |
| [T-1103](services.md) | P3 | S | M6 | defect | open | warp: `warp run` can leave a file of the names in the directory for temporary files |
