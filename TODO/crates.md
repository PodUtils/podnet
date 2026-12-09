This file holds the entries of milestone M3: the extraction of the crates from the bottom up, one
crate in each commit. podnet has five crates (`docs/decisions.md`, 2026-11-05, Shared crates):
`podnet` (the CLI, at the root), `podnet-core`, `podnet-netns`, `podnet-vnet` and
`podnet-serve`. `podnet-netns` exists after T-020. The relay client, the WARP adapter and the
Cloudflare adapter are crates of `PodUtils/podcrates` (`pod-relay`, `pod-warp`, `pod-cloudflare`):
T-049, T-050 and T-052 are takes of these crates through T-137, not work in podnet. The shared
crates come by a git tag, not from crates.io.
`docs/research/podnet/architecture.md`, sections 4.1, 4.2, 4.5 and 4.6 (step E), gives the
contents of each crate and the edges between them. In each commit: a new manifest with a subset
of the dependencies, a `pub use` in the root library for each old path, `pub` (with
`#[doc(hidden)]`) only where a higher crate needs an item, `fuzz/Cargo.toml` and
`fuzz/Cargo.lock`, the MSRV check of `.github/workflows/ci.yml`, and the table "The code" of
`docs/maintenance.md`.

# T-046: Prepare the workspace for more crates: the print macros, the build facts, the scans, the package list and the test helpers

**Source:** `docs/research/podnet/architecture.md`, section 4.2 (the rows Macros, Build info,
Environment scan, cargo package and Versions).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

Several facts of the root crate assume one library. A second library crate cannot build, or its
checks do not run, until they change.

## Premise

- The write-safe print macros and `update_atomic!` are defined in `src/lib.rs`.
- `build.rs` sets the build commit, target and date for the root crate only. `src/fetch.rs`,
  `crates/podnet-core/src/report.rs`, `src/config.rs`, `src/quicktunnel.rs` and `src/tunnel.rs` read them.
- The variable scan of `src/manual/facts.rs` reads fixed directories.
- `.github/workflows/ci.yml` lists two packages for `cargo package --list`.
  `tests/docs.rs::podnet_netns_ships_the_license` checks the licence of one crate.
- `need_loopback!` and `need_localhost!` are in `tests/test_host/mod.rs`, included by
  `#[path]`. A crate cannot include a file outside its directory and still package.

## Approach

1. Define the print macros and `update_atomic!` in one macro of the core that each crate calls at
   its root, or copy their 25 lines into each crate.
2. Give the core a version function that the binary sets at start, from the build facts of
   `build.rs`.
3. Make the variable scan read `src`, each `crates/*/src` and the directory of the shims.
4. Make the package list of `ci.yml` read each member of the workspace. Check a `LICENSE` copy in
   each crate.
5. Put `need_loopback!` and `need_localhost!` into the core, behind a feature `testkit` that only
   the dev-dependencies of the crates turn on.
6. Measure the build before the split: `cargo build --timings`, and the rebuild after a touch of
   the WARP CLI module and of the egress module. Write the numbers in the Done section.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Crates): the test helpers go into the core behind a
feature, not into an extra crate of podnet.

## Prove

```sh
sh scripts/agent/check.sh
cargo build --timings
```

## Start condition

T-045 is done.

## Correction

2026-11-05, the ruling "Shared crates" (`docs/decisions.md`) supersedes "Crates: eight crates": podnet has
five crates. `pod-testkit` (wave 1 of PodUtils/podcrates) is a shared crate for tests. Before step
5, read `pod-testkit`. When it has `need_loopback!` and `need_localhost!`, take them from it. When it has
not, open an issue in PodUtils/podcrates. Step 1 to 4 stay.

2026-11-10: step 1, 2 and 5 changed. Step 1: one macro of the core that makes `macro_rules!
println` in the crate that calls it does not compile (E0659: the name is ambiguous with the
`println!` of the prelude; measured with Rust 1.99.1). Each crate has a copy of the 25 lines.
Step 2: the core has its own `build.rs` (as `crates/podnet-netns/build.rs`), not a value that the
binary sets at start: a library user and the tests get the commit with no call. Step 5:
`pod-testkit` at `v0.10.0` has `need_loopback!` and `need_localhost!`. The core takes them from it
as a dev-dependency. The core has no feature `testkit`, and `tests/test_host/mod.rs` (frozen, it
goes to `pod-testkit`) does not change.

## Done

2026-11-10, commit dede6df. `crates/podnet-core` is a member of the workspace with
`podnet_core::build` (`VERSION`, `COMMIT`, `version()`), its own `build.rs`, a copy of the print
macros and `update_atomic!`, and `pod-testkit` as a dev-dependency. `crates/podnet-core/src/report.rs` reads the
version line from the core. The variable scan of `src/manual/facts.rs` reads `src`, `shim`,
`build.rs`, and `src` and `build.rs` of each directory of `crates/`. `.github/workflows/ci.yml`
packs each member that cargo may publish (`cargo metadata`) and checks `LICENSE`, `README.md`
and `Cargo.toml` in each list. `tests/docs.rs::each_crate_ships_the_license` (the former
`podnet_netns_ships_the_license`) checks each crate. `scripts/check-layers.py` reads the crates
of `CRATES` (self-test: 4 new cases).

- `sh scripts/agent/check.sh`: fmt 0, clippy 0, record 0, size 0, doc 0, layers 0, test 0.
- Parity (`sh scripts/agent/parity-snapshot.sh`, one rename in the map): commands 1295 of 1295,
  items 1297 of 1294, tests 1110 of 1109.
- Step 6, the build before the split (`cargo build --timings`, debug, `CARGO_PROFILE_DEV_DEBUG=0`,
  4 jobs, the dependencies built): the crates of the workspace 30.5 s; the rebuild after a touch
  of `src/cli/cmd/warp/up.rs` 2.0 s, and of `src/egress.rs` 5.6 s.
- CI: at the merge.

# T-047: Extract the crate `podnet-core`

**Source:** `docs/research/podnet/architecture.md`, sections 3.2, 4.1 and 4.6, step E.
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** L
**Status:** done

## Problem

The core modules (about 11,700 lines) are in the root crate. Each edit of the CLI or of an
adapter checks them again, and the compiler does not hold the layers.

## Premise

- The core is: `exit`, `hop`, `state`, `report`, `decisions`, `metrics` (with `Metered`),
  `rlimit`, `yaml`, `race`, `util`, `qr`, `ports`; the I/O part of `net`, `trust`, `egress`,
  `proxy_auth`, `resolve`, `fetch`, `udp`, `connect`, the WebSocket bridge of
  T-043; `detach`, `instances` and `autostart`.
- After T-045, no core module refers to a higher layer.
- A `pub use` of a moved module keeps `crate::module::Item` valid inside the root crate.

## Approach

1. Make crates/podnet-core. Move the modules with `git mv`.
2. In `src/lib.rs`, add `pub use podnet_core::{exit, state, egress, ...};` for each moved module.
3. Make `pub` (with `#[doc(hidden)]`) only the items that a higher crate needs.
4. Change the fuzz manifests, the MSRV check and the table "The code".

## Prove

```sh
sh scripts/agent/check.sh
cargo test -p podnet-core
sh scripts/agent/parity-snapshot.sh /tmp/after /tmp/before
cargo check --manifest-path fuzz/Cargo.toml --bins
gh workflow run live.yml
```

## Start condition

T-046 is done.

## Correction

2026-11-05, the module tls_fragment is gone (the split of the ClientHello is in `pod-tls`), and
`crates/podnet-core/src/trust.rs` is glue over `pod-tls`. `src/egress.rs`, `PodUtils/podnet:src/proxy_auth.rs` and `src/fetch.rs` move to
`pod-proxy`, `src/resolve.rs` to `pod-dns`, and the WebSocket bridge of `src/ws.rs` to `pod-ws`
(T-137). Extract `podnet-core` from what stays in podnet after these takes. Recount the module list
when the entry starts. Step 4 names the MSRV job: it stays, and its plant step is gone.

2026-11-10, the recount. The core holds 20 modules: `exit`, `hop`, `state`, `report`,
`decisions`, `metrics`, `rlimit`, `yaml`, `race`, `util`, `qr`, `ports`, `net`, `trust`, `udp`,
`connect`, `services`, `detach`, `instances`, `autostart` (about 8,000 lines). The differences from
the Premise and from `docs/research/podnet/architecture.md`, section 4.1: `src/egress.rs` and
`src/fetch.rs` (they go to `pod-proxy`), `src/resolve.rs` (it goes to `pod-dns` and it uses
`egress`) and the WebSocket bridge of `src/ws.rs` (it goes to `pod-ws`) stay in the root crate
until podnet takes their crates. `proxy_auth` and `tls_fragment` are gone. `metrics` has no
`Metered` now. `services` (glue over `pod-services`) is new in the core: `hop`, `util`, `trust`
and `udp` use it. `error_line` of `report` reads the refusal of `egress`: it stays in
`src/report.rs`, which gives the rest of the core `report` at its old path. The tests that read a
higher layer (`warp`, `config`, `origin`) or a file of the repository (`Cargo.lock`, the scan of
the verifiers) stay in the root crate. Step 4: the MSRV job reads `rust-version` of the root, and
the core has the same; it needs no change. The fuzz manifest needs no change; `fuzz/Cargo.lock`
gets the core.

## Done

2026-11-10, commit 4693062. `crates/podnet-core` holds the 20 modules of the Correction (moved
with `git mv`). `src/lib.rs` gives each at its old path with `#[doc(inline)] pub use`, so
`crate::exit::Item` and `podnet::exit::Item` stay valid. One item became public with
`#[doc(hidden)]`: `net::split_host_port` (`crates/podnet-serve/src/origin/dial.rs` uses it). Five tests moved to the
root crate: `core_tests::services::the_nameservers_of_the_service_are_1_1_1_1_and_1_0_0_1`,
`core_tests::yaml::a_config_error_names_its_line`, the two tests of `core_tests::trust`, and
`origin::dial::tests::an_unverified_origin_is_named_one_time`. The core tests take
`need_loopback!` from `pod-testkit`. The documents, the plants of `.github/workflows/ci.yml`, the
layer check (`scripts/check-layers.py`, `core_tests`) and the table "The code" of
`docs/maintenance.md` name the new paths.

- `sh scripts/agent/check.sh`: fmt 0, clippy 0, record 0, size 0, doc 0, layers 0, test 0.
- `cargo test -p podnet-core`: 102 passed.
- `unshare -n -- cargo test --offline --workspace --no-fail-fast`: exit 0, 1109 passed, 0 failed.
- `sh scripts/restricted-host.sh --no-fail-fast`: exit 0, 101 tests skipped.
- `cargo check --manifest-path fuzz/Cargo.toml --bins`: exit 0.
- Parity (`sh scripts/agent/parity-snapshot.sh`, against the tree before T-046, with a map of the
  moved tests; the map now takes `OLD<TAB>NEW`): commands 1295 of 1295, items 1566 of 1294 (the
  1202 items of `podnet` all kept), tests 1110 of 1109. No item is lost.
- The build after the split (as in T-046, step 6): the crates of the workspace 28.5 s; the rebuild
  after a touch of `src/cli/cmd/warp/up.rs` 1.8 s, of `src/egress.rs` 5.0 s, and of
  `crates/podnet-core/src/state.rs` 5.2 s.
- CI and `gh workflow run live.yml`: at the merge.

# T-048: Extract the crate `podnet-vnet`, with the C sources of the shims

**Source:** `docs/research/podnet/architecture.md`, sections 4.1 and 4.2 (the row cargo package).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The userspace network (the module `vnet`, about 8,400 lines) is in the root crate. Its shims are C
files in the directory shim of the root, which `vnet::shim` includes with `include_str!`.

## Premise

- `include_str!` must name a file inside the crate, or `cargo package` fails.
- `.github/workflows/ci.yml` checks the C file of the shim in the package list of the root
  crate.
- `podnet-vnet` depends on the core and on `podnet-netns`
  (`docs/research/podnet/architecture.md`, section 4.1).

## Approach

1. Make crates/podnet-vnet with the module `vnet`. Move the files of the directory shim into the crate.
2. Move the package check of the shim to `podnet-vnet`.
3. Keep `tests/shim_direct.rs`, `tests/shim_no_socket.rs`, `tests/shim_socks.rs` and
   `tests/af_inet_kernel.rs` in the root crate: they run the binary.

## Prove

```sh
sh scripts/agent/check.sh
cargo test -p podnet-vnet
cargo test --test shim_direct --test shim_no_socket --test shim_socks
cargo package --list -p podnet-vnet | grep shim
```

## Start condition

T-047 is done.

## Correction

2026-11-05, the module `vnet` uses smoltcp 0.12 (`Cargo.toml`). The pin has no reason in the toolchain now
(Rust 1.99). The userspace stack of `pod-netstack` (wave 2 of PodUtils/podcrates) uses smoltcp 0.14.
Before the extraction, read whether the module `vnet` takes `pod-netstack` (T-137); if it does, do not extract the
stack code into `podnet-vnet`.

2026-11-10, the read of T-137. The module `vnet` does not take `pod-netstack`: T-137, step 2, puts the
userspace stack of `src/warp/` on `pod-netstack`, and no `crates/*/SOURCES` of PodUtils/podcrates
names a file of the module (`sh scripts/agent/podcrates.sh`). PodUtils/podcrates has no crate
`pod-netstack` on main now. The extraction goes on. The module uses `state`, `net` and `udp` of the
core and `podnet-netns`; it uses no module that goes to PodUtils/podcrates (`src/egress.rs`,
`src/resolve.rs`, `src/ws.rs`, the relay, `src/warp/`, `PodUtils/podnet@7fe60e0:src/cloudflare/`), so each file moves. The crate
is the module itself: `crates/podnet-vnet/src/lib.rs` is the old `mod.rs`, and `podnet_vnet::stack` is
the old `podnet::vnet::stack`. `crates/podnet-vnet/shim/unixsockd.c` and `crates/podnet-vnet/shim/loginshell` are not in an `include_str!`:
`tools/ts-sshd.sh` compiles them, and they move with the other shims. No workflow compiles a shim:
the binary has the C sources and compiles them at run time; `release.yml` names no shim path.

## Done

2026-11-10, commit b333b53. `crates/podnet-vnet` holds the module `vnet` (moved with `git mv`, the
crate root is the old `mod.rs`) and the shims in `crates/podnet-vnet/shim/` (`podnet-vnet.c`, `podnet-socks.c`,
`fakepwd.c`, `tsgetent`, `tsid`, `unixsockd.c`, `loginshell`). `src/lib.rs` gives the crate at its
old path (`#[doc(inline)] pub use podnet_vnet as vnet`), so `crate::vnet::Item` and
`podnet::vnet::Item` stay valid. No item became public. The package check of
`.github/workflows/ci.yml` reads the five shims of `include_str!` in the package of `podnet-vnet`.
`scripts/check-layers.py` has the crate in `CRATES` and `ONE_MODULE` (each file is the module
`vnet`; a `podnet_vnet::` path is a reference to it). The test
`manual::facts::tests::each_variable_in_the_manual_is_read_by_the_source` reads the directory shim
of each crate. `tools/ts-sshd.sh`, the documents and the record name the new paths.

- `sh scripts/agent/check.sh`: fmt 0, clippy 0, record 0, size 0, doc 0, layers 0, test 0.
- `cargo test -p podnet-vnet`: 88 passed.
- `cargo test --test shim_direct --test shim_no_socket --test shim_socks`: 11, 6 and 1 passed.
- `cargo package --list -p podnet-vnet`: the directory shim has the seven files; the package of
  `podnet` has no file of it.
- `unshare -n -- cargo test --offline --workspace --no-fail-fast`: exit 0, 1109 passed, 0 failed.
- `sh scripts/restricted-host.sh --no-fail-fast`: exit 0, 100 tests skipped.
- `cargo check --manifest-path fuzz/Cargo.toml --bins`: exit 0.
- Parity (`sh scripts/agent/parity-snapshot.sh`, against the tree before the move, with the map
  `src/lib.rs podnet vnet::<TAB>src/lib.rs podnet_vnet `): commands 1295 of 1295, items 1786 of 1566,
  tests 1110 of 1110. No item is lost.
- CI: at the merge.

# T-049: The relay client of podnet becomes the shared crate `pod-relay`

**Source:** `docs/research/podnet/architecture.md`, section 4.1.
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The relay client and the reverse road (about 2,400 lines) are in the root crate.

## Premise

- The crate takes the client of `src/ws_relay.rs` (`Relay`, `Host`, the mint, the token cache,
  `RelayBudget`, `websocket_at`), src/relay_pool.rs and `src/relay_reverse.rs`.
- The HTTP/2 leg through the relay stays for the Cloudflare crate (T-052).
- `tests/relay_reverse.rs` calls the library of the reverse road.

## Approach

1. Take `pod-relay` of PodUtils/podcrates (a git tag) in place of the relay modules. Remove
   `src/ws_relay.rs`, src/relay_pool.rs and `src/relay_reverse.rs` from podnet when the crate has
   their code.
2. Leave the HTTP/2 leg of `src/ws_relay.rs` in the root crate until T-052.

## Decision

The podcrates design of 2026-11-05 (`docs/decisions.md`): `podnet-relay` merges into `pod-relay` of
`PodUtils/podcrates`, with the relay client of podssh. podnet has no crate `podnet-relay`.

## Prove

```sh
sh scripts/agent/check.sh
cargo tree -p podnet --depth 1 | grep pod-relay
cargo test --test relay_reverse
gh workflow run live.yml
```

## Start condition

T-047 is done.

The crate of this entry has a release in `PodUtils/podcrates`, with its hand-off `adoption/podnet/CRATE.patch` (T-137; `docs/maintenance.md`, Shared crates).

## Correction

2026-11-05, The work goes to `pod-relay` in PodUtils/podcrates. podnet only takes the crate (T-137). Do not do it in podnet. The Approach names the take. A fix of the relay
code before the take goes to the podcrates session too (`docs/decisions.md`, Who edits a shared crate).

## Done

2026-11-12, the take of podcrates v0.30.0 with `adoption/podnet/pod-relay.patch` (trial at 98d8a71: `adoption.yml`
43191076065, 22 steps). `src/ws_relay.rs` (353 lines, was 994) is glue over `pod-relay` with one `Context` of the
process; `ws_relay::{set, active}` stay. the pool and the session files of the old client are gone;
`src/relay_reverse.rs` (532 lines, was 891) runs over `pair::{create, stop}`, `reverse::run` and `operator::run`.
`pod-relay` has the features `pair` and `plain-ws`. Changes for a user: a node whose name another node holds exits 69
after 30 s; a Close 1008 with "token" does not stop a node (a 401 or 403 of its upgrade does); a pair file is
`relay/pair-NAME.json` and an old `relay/NAME.json` is not read; a bad pair name of `relay connect` exits 64. The
steps of `pod-relay.run` that ran here passed: the record, size, layers, build, `cargo deny check bans sources`, the
features in the tree, the files and the items gone, clippy, the tests, the fuzz check, rustfmt; `cargo test
--workspace --no-fail-fast`: 0 failed. Not run here: `check-consumer-toolchains.py` and the zig build (CI builds
the static binaries).


# T-050: Move the WARP adapter to the shared crate `pod-warp` in `PodUtils/podcrates`

**Source:** `docs/research/podnet/architecture.md`, section 4.1.
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The WARP adapter (`src/warp/`, 21 files, about 14,500 lines) is in the root crate.

## Premise

- The WARP adapter depends on the core, on `podnet-vnet` (`device::LinkDevice`), on the relay
  client (MASQUE through the relay) and on `podnet-netns` (the backends of `warp run`).
- The stand-ins of T-012 move with it.

## Approach

1. Move `src/warp/` to `pod-warp` in `PodUtils/podcrates`, with the stand-ins of T-012 as its tests.
2. Replace the links to the crates of podnet with traits of `pod-warp`.
3. podnet depends on `pod-warp` by a git tag of PodUtils/podcrates, and keeps the WARP CLI in the root crate.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Shared crates): the WARP adapter moves to `PodUtils/podcrates` as `pod-warp`. A shared crate cannot depend on the crates of podnet: the links to `podnet-vnet`, the relay client and `podnet-netns` become traits of the shared crate, or move to shared crates too.

## Prove

```sh
sh scripts/agent/check.sh
cargo tree -p podnet --depth 1 | grep pod-warp
cargo test --workspace -- warp_stand_in_
gh workflow run live.yml
```

## Start condition

T-048 and T-049 are done.

The crate of this entry has a release in `PodUtils/podcrates`, with its hand-off `adoption/podnet/CRATE.patch` (T-137; `docs/maintenance.md`, Shared crates).

## Correction

2026-11-05, The work goes to `pod-warp` in PodUtils/podcrates. podnet only takes the crate (T-137). Do not do it in podnet. `pod-warp` is in wave 3 and uses smoltcp 0.14 and
Rust 1.99. A fix in `src/warp/` before the take stays a fix, and the podcrates session ports it.

## Done

2026-11-13: the take of podcrates `v0.37.0` with `adoption/podnet/pod-warp.patch` (T-137). `pod-warp` of
PodUtils/podcrates holds the WARP adapter; podnet depends on it by `tag = "v0.37.0"` and keeps the WARP CLI and the glue in
`src/warp/`. The stand-ins of T-012 are the tests of `pod-warp` in podcrates. Checks: the steps of
`adoption/podnet/pod-warp.run` and `sh scripts/agent/check.sh` (fmt, clippy, record, size, doc, layers and test: 0).

# T-051: Extract the crate `podnet-serve`, with the library-only modules

**Source:** `docs/research/podnet/architecture.md`, sections 3.2 and 4.1.
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The services (about 9,300 lines) are in the root crate. About 5,600 lines of them have no caller
in the binary.

## Premise

- The crate takes `crates/podnet-serve/src/share/mod.rs`, `crates/podnet-serve/src/gate.rs`, `crates/podnet-serve/src/service.rs`, `crates/podnet-serve/src/ingress.rs`,
  `crates/podnet-serve/src/origin/`, `crates/podnet-serve/src/feature/`, src/transport/, `crates/podnet-serve/src/relay.rs` and the client of the
  WebSocket forward.
- `crates/podnet-serve/src/feature/`, `crates/podnet-serve/src/origin/`, src/transport/ and `crates/podnet-serve/src/relay.rs` are a capability of the
  library. The owner's ruling on regressions keeps them.

## Approach

1. Make crates/podnet-serve with these modules. It depends on the core.
2. Keep each public path through the facade (`tests/api_surface.rs`).

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Regressions): no feature or capability of the code
is lost. The library-only modules stay.

## Prove

```sh
sh scripts/agent/check.sh
cargo test -p podnet-serve
cargo test --test api_surface
```

## Start condition

T-047 is done.

## Correction

2026-11-05, `podnet-serve` stays in podnet. The modules that use `PodUtils/podnet:src/proxy_auth.rs`, `src/egress.rs` or
`src/ws.rs` use `pod-proxy` and `pod-ws` after T-137. Recount the module list when the entry starts.

2026-11-10, the recount. The crate holds 7 modules: `share`, `gate`, `service`, `ingress`,
`origin`, `feature` and `relay` (about 6,300 lines). The differences from the Premise:
src/transport/ stays in the root crate, because src/transport/websocket.rs dials through
`src/egress.rs` (it goes to `pod-proxy`). The client of the WebSocket forward (`src/ws.rs`) stays
in the root crate: it goes to `pod-ws`, and it uses `cloudflare`, `proxy` and `relay_reverse`.
`ingress` uses `pod-proxy` (the credentials of a served proxy) and `origin` uses `pod-tls`: these
are crates of PodUtils/podcrates, not modules of the root. The test
`feature::tests::share_link::a_quick_tunnel_link_is_built_from_the_provisioned_url` reads
`quicktunnel`: it moves to `src/serve_tests.rs` in the root crate. Three items of `ingress` that
`src/config.rs` uses become public with `#[doc(hidden)]`: `RawIngress`, `RawOriginOptions` and
`ingress_from_raw`.

## Done

2026-11-10, commit 585acd0. `crates/podnet-serve` holds the 7 modules of the Correction (moved with
`git mv`): `share`, `gate`, `service`, `ingress`, `origin`, `feature`, `relay`. It depends on
`podnet-core`. `src/lib.rs` gives each at its old path with `#[doc(inline)] pub use`, so
`crate::share::Item` and `podnet::share::Item` stay valid. A module of the crate names the core as
`podnet_core::MODULE`. Three items became public with `#[doc(hidden)]`: `ingress::RawIngress`,
`ingress::RawOriginOptions`, `ingress::ingress_from_raw` (`src/config.rs` uses them). One test moved
to the root crate: `serve_tests::feature::a_quick_tunnel_link_is_built_from_the_provisioned_url`.
src/transport/ and `src/ws.rs` stay in the root crate. The layer check
(`scripts/check-layers.py`: `CRATES`, the paths `podnet_serve::`, `serve_tests`, three new self-test
cases), a plant of `.github/workflows/ci.yml`, the table "The code" and the release steps of
`docs/maintenance.md`, the crate table of `README.md` and the record name the new paths. The package
list of `ci.yml` reads the members of the workspace: it takes the crate with no change.

- `sh scripts/agent/check.sh`: fmt 0, clippy 0, record 0, size 0, doc 0, layers 0, test 0.
- `cargo test -p podnet-serve`: 111 passed.
- `cargo test --test api_surface`: 2 passed.
- `unshare -n -- cargo test --offline --workspace --no-fail-fast`: exit 0, 1109 passed, 0 failed.
- `sh scripts/restricted-host.sh --no-fail-fast`: exit 0, 100 tests skipped.
- `cargo check --manifest-path fuzz/Cargo.toml --bins`: exit 0.
- Parity (`sh scripts/agent/parity-snapshot.sh`, against the tree before the split, with a map of
  the moved tests): commands 1295 of 1295, items 1657 of 1566 (the 1226 items of `podnet` all
  kept), tests 1110 of 1110. No item is lost.
- CI: at the merge.

# T-052: Move the Cloudflare adapter to the shared crate `pod-cloudflare` in `PodUtils/podcrates`

**Source:** `docs/research/podnet/architecture.md`, sections 4.1 and 4.2 (the row cargo package).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

The Cloudflare tunnel (about 12,000 lines) is in the root crate. The owner made it one adapter of
podnet.

## Premise

- The crate takes `PodUtils/podnet@7fe60e0:src/cloudflare/` (with `PodUtils/podnet@7fe60e0:src/cloudflare/cf-edge-roots.pem`,
  `PodUtils/podnet@7fe60e0:src/cloudflare/cloudflared-pin.txt` and `PodUtils/podnet@7fe60e0:src/cloudflare/schemas/`), `src/tunnel.rs`,
  `src/edge_h2.rs`, `src/edge_discovery.rs`, `src/quicktunnel.rs`, `src/config.rs`,
  `src/proxy.rs`, the edge side of the WebSocket forward, the HTTP/2 leg through the relay and
  the QUIC client configuration of the quic+warp leg.
- A test of `PodUtils/podnet@7fe60e0:src/cloudflare/http2.rs` includes `PodUtils/podnet@7fe60e0:tools/header-oracle.txt` from outside the crate.
  A test of the trust store reads `Cargo.lock`.
- `PodUtils/podnet@7fe60e0:tools/check-upstream.py` and `PodUtils/podnet@7fe60e0:.github/workflows/upstream.yml` read the pin file.

## Approach

1. Move the edge client, the tunnel and the quick tunnels to `pod-cloudflare` in `PodUtils/podcrates`.
2. Replace the links to the crates of podnet with traits of `pod-cloudflare`.
3. podnet depends on `pod-cloudflare` by a git tag of PodUtils/podcrates, and keeps the tunnel CLI in the root crate.
4. Move the two tests that read files outside the crate to the root crate of podnet.
5. Move the pin file of `PodUtils/podnet@7fe60e0:tools/check-upstream.py` and the watch of `PodUtils/podnet@7fe60e0:.github/workflows/upstream.yml`
   to `PodUtils/podcrates` with the edge client.

## Decision

The owner, 2026-11-05 (`docs/decisions.md`, Name): the Cloudflare tunnel code is one adapter of
podnet.

The owner, 2026-11-05 (`docs/decisions.md`, Shared crates): the Cloudflare adapter (the edge client of `PodUtils/podnet@7fe60e0:src/cloudflare/`, the tunnel, the quick tunnels) moves to `PodUtils/podcrates` as `pod-cloudflare`. podssh uses it for its quick tunnels.

## Prove

```sh
sh scripts/agent/check.sh
cargo tree -p podnet --depth 1 | grep pod-cloudflare
python3 -I tools/check-upstream.py
gh workflow run live.yml
```

## Start condition

T-049, T-050 and T-051 are done.

The crate of this entry has a release in `PodUtils/podcrates`, with its hand-off `adoption/podnet/CRATE.patch` (T-137; `docs/maintenance.md`, Shared crates).

## Correction

2026-11-05, The work goes to `pod-cloudflare` in PodUtils/podcrates. podnet only takes the crate (T-137). Do not do it in podnet. The rule "no dependency for the edge protocol"
stays: `pod-cloudflare` implements it.

## Done

2026-11-17, the take of `pod-cloudflare` of podcrates `v0.69.0` (T-423): the hand-off
`adoption/podnet/pod-cloudflare.patch` and its `.run`. The edge client, the tunnel legs, the quick tunnels, the
configuration file and the stand-in servers of the tests left podnet; podnet keeps the glue (`src/tunnel.rs`: 299
lines, `src/proxy.rs`). Each step of the `.run` passes here; see T-423.

# T-053: The root package is the CLI and a facade that keeps each library path

**Source:** `docs/research/podnet/architecture.md`, sections 4.1, 4.2 (the row Fuzz crate), 4.5
and 4.6, step E; `docs/research/podnet/podssh.md`, section 3 (the path map).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

After T-052, the root package holds the CLI, the diagnostics and the facade. The fuzz targets
use crate-private items of several crates. No document maps each crate to its purpose.

## Premise

- The root keeps `doctor`, `preflight`, `agent`, `status`, `bug_report`, `manual`, `update` and
  `fuzzing` (`docs/research/podnet/architecture.md`, section 4.1).
- Some fuzz targets use `pub(crate)` items, for example the request head builder of the proxy
  (`src/fuzzing.rs`).
- `tests/api_surface.rs` checks the shapes of the library.

## Approach

1. Make `src/lib.rs` a facade: `pub use pod_warp as warp;`, `pub use podnet_vnet as vnet;` and
   the other modules and root re-exports.
2. Give each crate a `#[doc(hidden)] pub mod fuzzing`. Make the facade module call them.
3. Write the path map in `docs/maintenance.md`, section "The code": each crate, its purpose and
   its main modules.
4. Measure the build again, as in T-046. Write both numbers in the Done section.

## Prove

```sh
sh scripts/agent/check.sh
cargo test --test api_surface
cargo check --manifest-path fuzz/Cargo.toml --bins
sh scripts/agent/parity-snapshot.sh /tmp/after /tmp/before
cargo build --timings
```

## Start condition

T-052 is done.

## Correction

2026-11-05, The facade re-exports `pod-warp`, `pod-cloudflare` and `pod-relay` (shared crates), and
`podnet-core`, `podnet-vnet` and `podnet-serve` (podnet). Each fuzz target that uses a private item of
a shared crate needs a `#[doc(hidden)] pub mod fuzzing` in that crate: open an issue in
PodUtils/podcrates.

2026-11-11, T-059: the registry of networks (`src/networks.rs`) has no cargo features yet. The facade adds
the features `warp`, `cloudflare`, `relay` and `vnet`, and each row of the table depends on its feature.

## Done

2026-11-26, the commit of this entry. The work of the steps came with the splits and the takes: `src/lib.rs` is the
facade (the modules of `podnet-core`, `podnet-serve` and `podnet-vnet` at their old paths; the glue of the shared
crates of podcrates in its own modules, so `pub use pod_warp as warp` does not apply: `podnet::warp` is the glue over
`pod-warp`); `src/fuzzing.rs` and `crates/podnet-netns/src/fuzzing.rs` are the `#[doc(hidden)] pub mod fuzzing` of the
fuzz targets, and a parser of a crate of podcrates is fuzzed in podcrates. This commit brings the path map of
`docs/maintenance.md`, section "The code", to the present (`src/ws.rs` over `pod-ws`, `podnet-capi`, `src/doctor/`,
`canrun.rs`, the fuzz entries). Proofs: `cargo test --test api_surface` (2 passed); `cargo check --bins` in `fuzz/`
(18 targets, passed); `cargo todo check`. The build (step 4) with `CARGO_INCREMENTAL=0`: the rebuild of the `podnet`
binary after a touch of `crates/podnet-core/src/state.rs` takes 31.6 s, and of `src/egress.rs` 27.1 s (T-046 measured
5.2 s and 5.0 s with incremental builds on).
# T-054: A prerelease after the crate split, with the static builds of each target

**Source:** `docs/research/podnet/architecture.md`, section 4.2 (the rows Release build and
cargo package); `docs/maintenance.md`, section "Release"; `CLAUDE.md` (Releases).
**Category:** release
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The crate split changes the build of each release binary: five crates and the shared crates, each with its own
dependencies, and the C shims inside a crate. Only a release run proves the eight static targets
of cargo-zigbuild and the image.

## Premise

- `.github/workflows/release.yml` builds x86-64 and ARM64 in the build image, and the other
  targets (armv7 too) with cargo-zigbuild.
- `docs/maintenance.md`, section "Release", gives the steps.

## Approach

1. Set the next version `0.4.0-beta.N`. Write its note. Its `## Breaking` says "None." for the
   command line, when the parity snapshot is empty.
2. Run the dry run, then the publish, then `release-proofs.yml`.

## Decision

The owner (`CLAUDE.md`, Releases): cut the next prerelease unattended when a batch is green.

## Prove

```sh
gh workflow run release.yml --ref main
gh workflow run release.yml --ref main -f publish=v0.4.0-beta.N
gh workflow run release-proofs.yml -f tag=v0.4.0-beta.N
```

## Start condition

T-053 is done.

## Correction

2026-11-05, The ruling "Order" (`docs/decisions.md`): no podnet release now. Start this entry only when the
owner allows releases again. A `pod-*` dependency by a git tag stops `cargo publish` (the ruling
"Git dependencies and the publish"): the release builds with the git source and the publish stays off.

2026-11-13: the ruling "Releases" of 2026-11-09 allows betas (`docs/decisions.md`), and the betas up to v0.4.0-beta.8 are out. The line "no podnet release now" above is old. This entry stays open for its own work: a prerelease after the crate split, which waits for T-053.

## Done

2026-11-26: `v0.4.0-beta.19` (T-585, the tag at `2ef8e3a`) is a prerelease after the split (T-053 done) and after the
takes of the shared crates. Its release run 45660048233 built each of the eight static targets (x86-64 and ARM64 in
the build image, the others with cargo-zigbuild), passed the lane, `proofs` and `image`; `release-proofs.yml`
45668331159 passed. Its `## Breaking` is not "None.": the QA pass of 2026-11-25 changed exit codes and verdicts.
# T-137: podnet uses the shared crates of `PodUtils/podcrates`

**Source:** the owner, 2026-11-05 (`docs/decisions.md`, Shared crates and Order); the proposal of
the podssh session of 2026-11-05 for `PodUtils/podcrates`.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** M
**Status:** partial

## Problem

The ruling "Order" of 2026-11-05 held each plan of the record until the shared crates existed; the ruling "Order" of 2026-11-06 lets podnet's own work go on beside the takes.
podnet copies no code of podssh: the shared crates hold it. The WARP adapter and the Cloudflare
adapter of podnet move to the shared repository (T-050, T-052).

## Premise

- The design of `PodUtils/podcrates` (`docs/decisions.md`, podcrates design): 26 crates in four
  waves, and 8 names held only. podnet uses `pod-todo`, `pod-identity`, `pod-tls`, `pod-dns`,
  `pod-proxy`, `pod-ws`, `pod-netstack`, `pod-wg`, `pod-relay`, `pod-session`, `pod-e2e`,
  `pod-warp`, `pod-cloudflare`, `pod-wormhole`, `pod-transit` and `pod-testkit`.
- A shared crate takes a stream or dialer trait and a rustls `CryptoProvider`; the binary chooses
  the provider (podnet keeps ring). podnet takes each crate by a git tag of
  `PodUtils/podcrates` (`deny.toml`, `allow-git`), not from crates.io.
- podcrates is edition 2024 with `rust-version` 1.99 (`pod-todo` v0.1.0 needs 1.97). `pod-netstack` and `pod-warp` use smoltcp
  0.14. podnet has `rust-version` 1.99 and pins smoltcp 0.12 (`Cargo.toml`); the move to 0.14 comes with `pod-netstack`.
- podcrates v0.1.0 has `pod-todo`, `pod-core`, `pod-testkit`, `pod-term` and `pod-identity`. Its
  hand-off for podnet is `adoption/podnet/CRATE.patch` in `PodUtils/podcrates`.

## Approach

1. When wave 1 exists: replace `crates/podnet-todo` with `pod-todo` (done), and the TLS, DNS and proxy
   code of podnet (`crates/podnet-core/src/trust.rs`, `src/resolve.rs`, `src/egress.rs`) with `pod-tls` (done), `pod-dns`
   and `pod-proxy`.
2. When wave 2 exists: replace the relay client (`src/ws_relay.rs`, `src/relay_reverse.rs`) with
   `pod-relay` (no crate `podnet-relay`: T-049), and the userspace stack and WireGuard of
   `src/warp/` with `pod-netstack` and `pod-wg`; move to smoltcp 0.14 and Rust 1.99.
3. When wave 3 exists: replace `src/warp/` and `PodUtils/podnet@7fe60e0:src/cloudflare/` with `pod-warp` and
   `pod-cloudflare` (T-050, T-052 hand their code to the podcrates session), and add
   `send`/`receive` on `pod-wormhole` and `pod-transit`.
4. Replace each copy entry of the record with its shared crate (T-012, T-086, T-102, T-114,
   T-123, T-128, T-131, T-134), and write the new order of the record in `TODO/PROGRESS.md`.

## Prove

```sh
cargo tree --workspace --depth 1
sh scripts/agent/check.sh
```

The tree shows the shared crates from the git tags of `PodUtils/podcrates`.

## Correction

2026-11-05, the rulings "Delivery of the shared crates", "Who edits a shared crate" and
"Toolchain" (`docs/decisions.md`): the crates come by a git tag of `PodUtils/podcrates`, not
from crates.io; the toolchain is Rust 1.99, not 1.91. The blocker is gone: `PodUtils/podcrates`
exists and its session runs.

Done so far:

- `pod-todo` v0.1.0 (6c210ed): `crates/podnet-todo` is a wrapper (`main` calls
  `pod_todo::main()`; the facts of podnet are in `TODO/todo.toml`).
- `pod-tls` and `pod-core` v0.2.0 (the patch `adoption/podnet/pod-tls.patch` of podcrates):
  `crates/podnet-core/src/trust.rs` is the glue (one context of the process on ring, the edge roots of Cloudflare as
  extra roots); the module `tls_fragment` is gone (the split is in `pod-tls`). Each `pod-*`
  dependency names `tag = "v0.2.0"`. The `rust-version` is 1.99 and each toolchain pin is 1.99.1;
  the `msrv` job has no plant step (no stable API is newer than 1.99).
- `pod-proxy` v0.3.0 (the patch `adoption/podnet/pod-proxy.patch` of podcrates): the module
  `proxy_auth` is gone; `src/egress.rs` and `src/fetch.rs` are glue over `pod-proxy` (podnet's
  rules of the variables, `--proxy`, the resolver chain, the counters, the words of a failure).
  `socks5://` resolves the name in podnet, `socks5h://` sends it. Each `pod-*` dependency names
  `tag = "v0.3.0"` with `version = "0.3.0"`.
- `pod-dns` and `pod-services` v0.4.0 (bf0c7ca; the patch `adoption/podnet/pod-dns.patch` of
  podcrates): `src/resolve.rs` is the glue of `pod-dns`; each value of a service of another party
  is a read of `pod-services` through `crates/podnet-core/src/services.rs`; `report::log_filter` gives `-v` the debug
  lines of the pod crates. Each `pod-*` dependency names `tag = "v0.4.0"`. The COORD issue is
  PodUtils/podnet#320.
- v0.5.0 (dfd8bd8): each `pod-*` dependency names `tag = "v0.5.0"`; no API change for podnet.
  The COORD issue is PodUtils/podnet#321.
- v0.6.0 (872a276): `rules()` sets `http_proxy_vars`; `live.yml` checks the DoH server again. The
  COORD issue is PodUtils/podnet#333. CI run 42263403147 at 872a276 and live run 42265938003 at 4094fee:
  success.
- v0.9.0 (191f2b4): each `pod-*` dependency names `tag = "v0.9.0"`; no API change for podnet.
  T-224 (127c095) ends the freeze of the datagram path of `crates/podnet-netns/src/upstream.rs`:
  podnet-netns calls `pod_proxy::udp`.
- `pod-ws` v0.13.0 (5eace6e; the patch `adoption/podnet/pod-ws.patch` of podcrates, PodUtils/podcrates#49):
  `src/ws.rs` takes the WebSocket client, the server session, `accept_key` and `close_hint` of `pod-ws`,
  and keeps its error words, `serve_websocket`, `forward_path`, `forward_url`, `LocalSpec` and the
  tokio-tungstenite bridge of the relay client until `pod-relay`. Each `pod-*` dependency names
  `tag = "v0.13.0"`. Each line of `adoption/podnet/pod-ws.run` passed; the static binary was built with
  clang for musl, as `cargo-zigbuild` is not on the host. The freeze of `src/ws.rs` ends.
- `pod-quic` v0.14.0 (b7b0aef; the patch `adoption/podnet/pod-quic.patch` of podcrates, PodUtils/podcrates#50):
  podnet moves from quinn to noq through `pod-quic` (`cloudflare/{mod,quic,rpc}`, `proxy`, `tunnel`,
  `warp/{h3,l4,quic,session}`, `ws`); no quinn stays in the tree. `warp::quic::endpoint` and
  `client_config` stay as glue. `src/warp/quic.rs` takes the version of the patch: `pod-quic` has the
  shared waker of T-228. Each `pod-*` dependency names `tag = "v0.14.0"`. Each line of
  `adoption/podnet/pod-quic.run` passed; the static binary was built with clang for musl.
- `pod-hold` v0.15.0 (the patch `adoption/podnet/pod-hold.patch` of podcrates, PodUtils/podcrates#54, T-232):
  the generic core of the hold of `crates/podnet-netns` (`seccomp/{filter,notif,mem}.rs`, `fdtable.rs`,
  `netns/fdpass.rs`, the setup of `netns/tun.rs`) is glue over `pod-hold` with podnet's names;
  `seccomp/mod.rs` starts the program with `pod_hold::spawn` and takes each notification with
  `pod_hold::listen`; `netns/mod.rs` enters the namespace with `pod_hold::netns`. `src/warp/tun.rs`
  takes `TUNSETIFF` of `pod-hold` (the number of the target: powerpc64le had a wrong number). Each
  `pod-*` dependency names `tag = "v0.15.0"`. Each line of `adoption/podnet/pod-hold.run` passed, except
  the static build with zig (no zig on the host; CI builds the static musl binaries).
- v0.17.0 (PodUtils/podcrates#57 and #58): each `pod-*` dependency names `tag = "v0.17.0"`, `pod-todo` too.
  v0.16.0 carries `pod_hold::connect` and `pod_hold::packet`; the patch that makes `connect.rs` and
  `netns/packet.rs` glue comes with a later release. No API change for podnet. `sh scripts/agent/check.sh`:
  each step 0.
- `pod_hold::connect` and `pod_hold::packet` (the patch `adoption/podnet/pod-hold-connect.patch` of podcrates
  8af9fb6, PodUtils/podcrates#59): `crates/podnet-netns/src/connect.rs` is glue over the dial state of
  `pod_hold::connect` (`Dials`, `Finished`, `write_error_to_task`); `netns/packet.rs` takes `parse_tcp_syn`,
  `rst_reply_for_syn` and `ipv4_checksum` of `pod_hold::packet` and keeps `dns_reply_packet`. Four tests moved
  to `pod-hold` with their names. Each line of the `.run` passed, except the static build with zig (no zig
  on the host) and the check of the toolchains of podcrates (no change of a toolchain).
- `pod-netstack` v0.20.0 (the patch `adoption/podnet/pod-netstack.patch` of podcrates, PodUtils/podcrates#64): the
  stack of `podnet-vnet` (the cut of PodUtils/podnet#427) is the crate, on smoltcp 0.14; `Acl`, the resolver and
  `Recorder` are podnet's parts behind `Admit`, `GatewayService` and `PacketTap`. Each smoltcp of podnet is 0.14;
  `.cargo/config.toml` sets `SMOLTCP_IFACE_MAX_ADDR_COUNT = "8"`. `tests/tcp_window.rs` uses
  `CongestionControl::None`, the default of podnet's stacks: on smoltcp 0.14, Reno and CUBIC grow the window by
  one segment for each ACK, so `warp --cc reno|cubic` is slower (podcrates T-188). Each pod-* dependency names
  `tag = "v0.20.0"`. Each line of the `.run` passed, except the zig build and the check of the toolchains.
- `pod-netstack` v0.27.0 (PodUtils/podcrates#85; 28c0e3d, ce28780): each `pod-*` dependency names
  `tag = "v0.27.0"`. `StackConfig` loses `accept_pool` and has `linger`; `tests/vnet_regressions.rs` no longer sets
  `accept_pool`. The close of a listener and of a stream, the RST of `abort`, `ConnectionReset` for a RST of the
  peer and no RST for a burst of SYNs close the gaps of PodUtils/podnet#457. The tests of T-176 pin the new
  behaviour (`crates/podnet-vnet/tests/guest_wire.rs`). T-249 drops its workarounds for these gaps.
- `pod-netstack` v0.28.0 (PodUtils/podcrates#86): each `pod-*` dependency names `tag = "v0.28.0"`. The UDP
  asks 3 to 5 of PodUtils/podnet#464 are closed: a backlog for each socket, the counters `udp_rx_dropped`,
  `udp_tx_dropped` and `udp_oversize`, `max_datagram` (a larger send is `InvalidInput`), and the feature
  `ipv4-fragmentation` (off). The test `guest_wire_udp_over_the_mtu_is_refused_without_fragmentation` pins the
  refusal. `cargo test --workspace --no-fail-fast`: 0 failed.
- `pod-hold` v0.29.0 (PodUtils/podcrates#87; hand-off `adoption/podnet/pod-hold-syn.patch`, trial at a7350b2): each
  `pod-*` dependency names `tag = "v0.29.0"`, and `podnet-netns` takes the feature `syn-hold`. `netns/backend.rs`
  takes `pod_hold::syn_hold::SynHold`: the hold of each SYN with its dial, the release or the RST, the listeners of
  the ports and the late dial. podnet keeps the dial (`TcpRoute` as `Dial`), the flow log, the copy of a flow, the
  DNS, the UDP flows and the device of the wire. The crate fixes four defects of the router of T-249 (a SYN past
  the budget, the late dial to the gateway, a second accept of a tuple, stale cites). `cargo test --workspace
  --no-fail-fast`: 0 failed; the netns tests as root: 0 failed.
- `pod-relay` v0.30.0 (PodUtils/podcrates#89; hand-off `adoption/podnet/pod-relay.patch`, trial at 98d8a71): each `pod-*`
  dependency names `tag = "v0.30.0"`. The relay client is glue over `pod-relay` (T-049).
- v0.31.0 (PodUtils/podcrates#90): each `pod-*` dependency names `tag = "v0.31.0"`; no hand-off for podnet.
  `pod_identity::DisplayFingerprint` (ask A1) is in the crate. `cargo test --workspace --no-fail-fast`: 0 failed.
- v0.32.0 (PodUtils/podcrates#93): each `pod-*` dependency names `tag = "v0.32.0"`; no hand-off. The operator of
  `pod-relay` flushes each frame (podnet keeps its writer of T-315). The crate `pod-link` exists
  (podcrates T-300, T-311): T-262 can take it. `cargo test --workspace --no-fail-fast`: 0 failed.
- v0.33.0 (PodUtils/podcrates#103): each `pod-*` dependency names `tag = "v0.33.0"`; no hand-off. `pod-session`
  gives a typed cause in `End::GaveUp` (A12): `src/session.rs` maps `UnknownSession` and `WindowEnded` to
  `ResumeExpired`. `pod-turn` and `pod-devtunnel` exist (T-321, T-320). `cargo test --workspace`: 0 failed (one flaky
  stand-in test fixed, T-316).
- v0.34.0 (PodUtils/podcrates#104): each `pod-*` dependency names `tag = "v0.34.0"`; no hand-off. `pod-link` has
  the TCP carrier with TLS 1.3 and a pinned Ed25519 key (feature `tcp`, for T-268). A read after the stop of a
  `pod-netstack` stack returns `ConnectionReset`. `cargo test --workspace --no-fail-fast`: 0 failed.
- v0.35.0 (PodUtils/podcrates#127): each `pod-*` dependency names `tag = "v0.35.0"` and `version = "0.35.0"`; no
  hand-off for podnet at the tag. `pod-warp` holds the rest of the WARP chain; the adoption trial of `src/warp/` passes at
  9c1fc4b (`adoption/podnet/pod-warp.patch` on `main` of podcrates after the tag); the COORD issue that holds
  `src/warp/` to fixes follows the trial of podssh. Breaking in `pod-netstack` (a socket that the TCP timeout ends reads
  `TimedOut`) and `pod-warp` (`DataPathCheck::servers`): no podnet code uses them yet. `cargo test --workspace
  --no-fail-fast`: 81 test binaries, 0 failed. `cargo deny --locked check bans sources`: ok.
- v0.36.0 (PodUtils/podcrates#129): each `pod-*` dependency names `tag = "v0.36.0"` (and `version = "0.36.0"` where a
  version is named; `pod-todo` names the tag only); no hand-off for podnet. The trial of `pod-warp` in `src/warp/` passes
  at podcrates (adoption run 43347062071); the COORD issue of the freeze follows the next tag. `cargo test --workspace
  --no-fail-fast`: 82 test binaries, 0 failed. `cargo deny --locked check bans sources`: ok.
- v0.37.0 (PodUtils/podcrates#134, #135): each `pod-*` dependency names `tag = "v0.37.0"`. The hand-off
  `adoption/podnet/pod-warp.patch` (the entry 412 of podcrates, at 9c1fc4b) is applied with `git apply -3`: `pod-warp` holds the
  WARP chain, and `src/warp/` is glue over it (34 files: 1163 lines in, 12437 lines out). `export.rs`, `up.rs`, `pod.rs`,
  `ssh_config.rs`, the record of the instance, the bind of the listeners, nc's search and relay leg and the lint of the
  rules stay in podnet. `src/warp/` holds fixes only from now on; each fix goes to podcrates as a COORD issue. The checks of
  `adoption/podnet/pod-warp.run` pass: the record, the size and the layers, `cargo deny` bans and sources, `pod-warp` in the
  tree, no moved file or item left, clippy of the workspace, `sh scripts/agent/check.sh` (each test), the fuzz targets.
- v0.38.0 (PodUtils/podcrates#136): each `pod-*` dependency names `tag = "v0.38.0"`. Breaking: `RuleMatch::matches` of
  `pod-warp` takes the port of the target (`tests/rule_words.rs` gives `None`). New in the tag: the port rules of
  `pod-warp` (T-328), `pod_dns::txt` (T-281), the record layer of `pod-e2e` (T-298, T-300, T-301), `pod_ws::serve` and
  the carriers `ws` and `h2` of `pod-link` (T-269, T-270). `cargo deny --locked check bans sources`: ok.
- v0.39.0 (PodUtils/podcrates#137): each `pod-*` dependency names `tag = "v0.39.0"`; nothing breaks. The datagrams of
  `WarpNet` send an IPv4-mapped destination as IPv4 and give the answers in the mapped form (PodUtils/podnet#524): podnet
  drops src/warp/one_family.rs at `ca53a72` (T-332) and takes `pod_core::Dial::datagrams` of the session again for QUIC and nc; the
  fix of podnet's own `nc_session` (the session lives until the pipe ends) stays. The `ws` carrier takes the subprotocol
  `podnet/1` (`ws::Ws::with_protocol`). `pod_link::arq` is the ARQ of T-277. `cargo deny --locked check bans sources`: ok.
- v0.40.0 (PodUtils/podcrates#140): each `pod-*` dependency names `tag = "v0.40.0"`; nothing breaks in podnet (no struct
  literal of `pod_link::Facts` or of the reports of `pod-job`). The tag has no hand-off for podnet. New in the tag: the
  carriers `poll`, `quic`, `udp` (KCP), `dns` and `icmp` of `pod-link`, each behind its own feature (T-271 to T-273,
  T-276, T-278, T-280), and `pod_dns::txt::question` and `txt::answer`. The profile `[profile.dev.package.kcp]
  overflow-checks = false` (PodUtils/podcrates#139) comes with the feature `udp` of podnet (T-276): before it, `kcp` is not
  in the build. `sh scripts/agent/check.sh`: each step 0.
- v0.41.0 (PodUtils/podcrates#143): each `pod-*` dependency names `tag = "v0.41.0"`; nothing breaks in podnet (podnet reads
  no `tox-tcp-relay` service; `pod_term::termios` is new and podnet does not use it). The tag has no hand-off for podnet.
  `sh scripts/agent/check.sh`: each step 0.
- v0.42.0 (PodUtils/podcrates#145): each `pod-*` dependency names `tag = "v0.42.0"`. The tag has no new hand-off for
  podnet. Breaking for podnet: `Calls::sockets()` of `pod-hold` refuses a raw socket and a ping socket with `EPERM` in the
  filter (the entry 544 of podcrates). The pod emulates each ping socket in the supervisor (T-066), so the take broke
  `seccomp_icmp_echo_to_the_gateway`, `seccomp_icmp_socket_keeps_its_options` and `seccomp_udp_errqueue_read_is_eagain`.
  The call (the owner is away): the filter of the pod is `Calls::sockets().allow_raw()`
  (`crates/podnet-netns/src/seccomp/filter.rs`, `calls`), the behaviour of v0.41.0; the rule of a raw socket is T-334.
  `CarrierErrorKind::KeyRefused`, `Code::make` with a count, `Dial::proxy_label` and `Route::One` need no change in
  podnet (no `match` of `CarrierErrorKind` with no wildcard, no call of `Code::make`). `pod_tls::ROOTS_VERSION` is 1.0.11:
  `webpki-roots` stays at 1.0.11 in `Cargo.lock` (`cargo update -p webpki-roots --precise 1.0.11`;
  `the_roots_version_is_the_one_of_cargo_lock`). `cargo test --workspace --no-fail-fast`: 1943 passed, 3 failed (the
  three above); with the call, `cargo test --test pod_seccomp_dgram`: 17 passed, `cargo test -p podnet-netns`: 145
  passed. What the tag unblocked: T-103 (the transit key, f23031f), T-338 (`send --words N`, 6034277), the
  stand-in mailbox and the TCP transit relay (df08245, T-106 and T-251), T-334 (780a005), exit 77 from `KeyRefused`
  (d0ff66b, T-273 and T-278). After them, `cargo test --workspace --no-fail-fast`: 1954 passed, 0 failed (120 targets).
- v0.43.0 (PodUtils/podcrates#149): each `pod-*` dependency names `tag = "v0.43.0"` (and `pod-todo` of
  `crates/podnet-todo/Cargo.toml`). The tag has no new hand-off for podnet (`adoption/podnet/` holds the hand-off of
  `pod-warp` of v0.37.0 only). Breaking for podnet: `pod_wg::Keys` has the field `preshared`; each literal sets
  `preshared: None` (`src/networks/wg.rs`, `src/wg_quick_tests.rs`, and `src/warp/wg.rs`: a compile fix of frozen code,
  the line that the adoption trial of podcrates sets too). The nine new variants of `pod_wg::Error` need no change
  (`Error` is `non_exhaustive`, and podnet has no `match` of it). `cargo update` moves `webpki-roots` to 1.0.12;
  `pod_tls::ROOTS_VERSION` is 1.0.11, so it stays at 1.0.11 (`cargo update -p webpki-roots --precise 1.0.11`).
  `sh scripts/agent/check.sh`: each step 0 (`cargo test --workspace`: 1954 passed, 120 targets). ci 43567820518 on b92c100 passed (GitHub #553).
  `cargo check --workspace --target i686-unknown-linux-musl`: exit 0. What the tag unblocks: T-337 (`PresharedKey`)
  and T-125 (`podnet wg serve` on `pod_wg::Responder`).
- v0.44.0 (PodUtils/podcrates#154): each `pod-*` dependency names `tag = "v0.44.0"` (and `pod-todo` of
  `crates/podnet-todo/Cargo.toml`). No new hand-off for podnet. Breaking for podnet: `Calls::allow_raw()` of `pod-hold`
  no longer opens the ping sockets, and `AF_PACKET`, `AF_XDP` and `SOCK_PACKET` are in the raw part: the filter of the
  pod is `Calls::sockets().allow_ping()`, with `.allow_raw()` under `--allow-raw icmp`, and the supervisor refuses each
  packet socket (T-350). The other breaking changes (`pod-actions-workflow`, `pod-supervise`) are of crates that podnet
  does not take. The scheme `tcp` of an endpoint (their entry 575) is a line of the README of `pod-services`: podnet
  parses `tcp://HOST:PORT` of a transit relay since df08245 (`Relay::parse`; the live run 43590951009 went "via relay
  tcp:transit.magic-wormhole.io:4001"), so nothing changes. `cargo update` moves `webpki-roots` to 1.0.12;
  `pod_tls::ROOTS_VERSION` is 1.0.11, so it stays at 1.0.11 (also in `fuzz/Cargo.lock`). `sh scripts/agent/check.sh`:
  each step 0 (`cargo test --workspace`: 1991 passed, 0 failed, 120 targets). `CC_i686_unknown_linux_musl=clang cargo
  check --workspace --target i686-unknown-linux-musl`: exit 0. Commit 6e9e9ee.
- v0.45.0 (PodUtils/podcrates#157): each `pod-*` dependency names `tag = "v0.45.0"` (and `pod-todo` of
  `crates/podnet-todo/Cargo.toml`). No new hand-off for podnet (`adoption/podnet/` holds the hand-off of `pod-warp` of
  v0.37.0 only). Breaking for podnet: none that needs a change of code. podnet has no struct literal of
  `pod_relay::Road` (no use of `dial_alpn`). `pod-proxy` refuses a Unix path that starts with `//HOST` or holds `@`;
  `SCHEME+unix:///PATH` (an empty host) stays valid in the crate, so the form of the pod hops that T-349 keeps is not a
  breaking change. The other breaking changes (`pod-guest`, `pod-enter`, `pod-oci`, `pod-actions-workflow`,
  `pod-actions-results`, `pod-extract`) are of crates or items that podnet does not use. `cargo update` moves
  `webpki-roots` to 1.0.12; `pod_tls::ROOTS_VERSION` is 1.0.11, so it stays at 1.0.11 (also in `fuzz/Cargo.lock`).
  `sh scripts/agent/check.sh`: each step 0 (`cargo test --workspace`: 1991 passed, 0 failed, 120 targets). What the
  tag carries for podnet: their entry 612 (T-349), 589 (`bind_udp` with port 0: T-117) and 557 (`KeyRefused` on the
  listener of dns, icmp, udp and ws: T-273, T-278).
- v0.46.0 (PodUtils/podcrates#159): each `pod-*` dependency names `tag = "v0.46.0"` (and `pod-todo` of
  `crates/podnet-todo/Cargo.toml`). No new hand-off for podnet (`adoption/podnet/` holds the hand-off of `pod-warp` of
  v0.37.0 only). Breaking for podnet: none that needs a change of code. podnet makes each `pod_link::poll::Poll` with
  `Poll::new` (no struct literal), so the field `max_connections` (1024 by default) needs no change. podnet uses
  `pod_extract::safety::components` only; the limit `MAX_DEPTH` (4096, `TooDeep`) is of `open_tree`. `cargo update`
  keeps `webpki-roots` at 1.0.11, the value of `pod_tls::ROOTS_VERSION` (also in `fuzz/Cargo.lock`). What the tag
  carries for podnet: their entry 494 (`s3::S3`: T-279), 500 (`split::Split`: T-302) and 525 (a poll listener keeps no
  whole body and caps its connections). `sh scripts/agent/check.sh`: each step 0, and `cargo test --workspace
  --no-fail-fast`: 1993 passed, 0 failed, 120 targets (`relay_reverse::resume::relay_session_moves_past_the_cap` failed once
  under load in the first run and passed alone three times). `cargo clippy --features full`: exit 0. Commit 27cdf19.
- v0.47.0 (PodUtils/podcrates#160): each `pod-*` dependency names `tag = "v0.47.0"` (and `pod-todo` of
  `crates/podnet-todo/Cargo.toml`). No new hand-off for podnet (`adoption/podnet/` holds the hand-off of `pod-warp` of
  v0.37.0 only). Breaking for podnet: none that needs a change of code. podnet makes no struct literal of
  `pod_relay::code::run::Ends` (the `Ends` of `src/transfer/mod.rs` is of `pod_wormhole`, with no new field). The call:
  podnet does not fill `ntfy`, `relays` or `trackers`. These meeting points are asks of podssh, and podnet adds no
  new hardcoded host of another party (`docs/decisions.md`, Services crate). `pod-devtunnel`: podnet gives a
  `UserToken` to `Relay::connect`; `From<UserToken> for Credential` gives `Credential::User`, so the path of the user's
  token does not change. `Credential::Access` (a tunnel access token) and `Credential::Anonymous` (a tunnel with
  anonymous access) are a possible next entry of `devtunnel://` (a setting for the access token; no token when no
  setting is given); podnet does not build them now. `pod-turn`: podnet makes each `Settings` with `Settings::udp` and
  `Settings::tls`, so `Transport::Tls { alpn }` and `Settings::allocation` keep their defaults and the behaviour does
  not change. podnet does not take `pod-guest`. `cargo update` keeps `webpki-roots` at 1.0.11, the value of
  `pod_tls::ROOTS_VERSION` (also in `fuzz/Cargo.lock`); the lock gets `k256` (Nostr of `pod-wormhole`). What the tag
  carries for podnet: `pod_link::s3::standin` behind the feature `s3-standin` (their entry 627; T-279, 556708a), and the
  doors of a new key record in `pod-warp` (their entry 624). `sh scripts/agent/check.sh`: each step 0 (`cargo test
  --workspace`: 2004 passed, 0 failed, 122 targets). `cargo clippy --features full`: exit 0. `CC_i686_unknown_linux_musl=clang cargo check
  --workspace --target i686-unknown-linux-musl` (default and `--features full`): exit 0. Commit 1d4d7f1.
- v0.48.0 (PodUtils/podcrates#162): each `pod-*` dependency names `tag = "v0.48.0"` and `version = "0.48.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag changes `pod-guest` only (`ready::Sign::After`, the screen
  sign); podnet does not take `pod-guest`, so no code changes. No new hand-off for podnet. `cargo update` keeps
  `webpki-roots` at 1.0.11, the value of `pod_tls::ROOTS_VERSION` (also in `fuzz/Cargo.lock`), and changes no other
  crate than the crates of podcrates.
- v0.49.0 (PodUtils/podcrates#163): each `pod-*` dependency names `tag = "v0.49.0"` and `version = "0.49.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag changes `pod-guest` (podnet does not take it), `pod-relay`
  (the Nostr end of a code; podnet fills no `Ends::relays`) and `pod-turn` (the answers carry MESSAGE-INTEGRITY-SHA256,
  checked; the `turn://` network of podnet takes it with no change of code). No new hand-off for podnet. `cargo update`
  keeps `webpki-roots` at 1.0.11, the value of `pod_tls::ROOTS_VERSION`, and changes no other crate than the crates of
  podcrates.
- v0.50.0 (PodUtils/podcrates#164): each `pod-*` dependency names `tag = "v0.50.0"` and `version = "0.50.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag adds five crates from podssh (`pod-transit`, `pod-acme`,
  `pod-piping`, `pod-opentunnel`, `pod-derp`) and changes no crate that podnet takes; podnet takes the new crates in their
  own entries: T-104 (the piping server), T-128 (DERP), T-129 (ACME); the transit is their entry 214. No new hand-off for podnet. `cargo update` keeps `webpki-roots`
  at 1.0.11, the value of `pod_tls::ROOTS_VERSION`, and changes no other crate than the crates of podcrates.
- v0.51.0 (PodUtils/podcrates#172): each `pod-*` dependency names `tag = "v0.51.0"` and `version = "0.51.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag adds `pod-egress` (part 1, from podssh; podnet takes it in
  T-126 and T-127) and carries the fix of PodUtils/podnet#572 (their entry 639; podnet T-353): a closed half of a split
  session gives `Lost`. No new hand-off for podnet. `cargo update` keeps `webpki-roots` at 1.0.11, the value of
  `pod_tls::ROOTS_VERSION`, and changes no other crate than the crates of podcrates.
- v0.52.0 (PodUtils/podcrates#176): each `pod-*` dependency names `tag = "v0.52.0"` and `version = "0.52.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag adds parts 2 and 3 of `pod-egress` (podnet T-127) and changes
  `pod-enter` (`Plan::hostname`) and `pod-hostprobe`; podnet takes neither, so no code changes. No new hand-off for podnet.
  `cargo update` keeps `webpki-roots` at 1.0.11, the value of `pod_tls::ROOTS_VERSION`, and changes no other crate than
  the crates of podcrates.
- v0.53.0 (PodUtils/podcrates#185): each `pod-*` dependency names `tag = "v0.53.0"` and `version = "0.53.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag changes `pod-ws` (numbered HTTP/2 connections), `pod-relay` (the
  resumable layer rides a new connection after a loss), `pod-services` (one `node-*` id less) and `pod-enter`; no call of
  podnet changes. No new hand-off for podnet. `cargo update` keeps `webpki-roots` at 1.0.11, the value of
  `pod_tls::ROOTS_VERSION`, and changes no other crate than the crates of podcrates.
- v0.54.0 (PodUtils/podcrates#188): each `pod-*` dependency names `tag = "v0.54.0"` and `version = "0.54.0"` (and
  `pod-todo` of `crates/podnet-todo/Cargo.toml`). The tag adds `pod-lab` (part 1) and `pod-manual` (part 1; podnet takes
  it in T-359), and changes `pod-hostprobe` and the tests of `pod-enter`; podnet takes none of these at the bump, so no
  code changes. No new hand-off for podnet. `cargo update` keeps `webpki-roots` at 1.0.11, the value of
  `pod_tls::ROOTS_VERSION` (also in `fuzz/Cargo.lock`), and changes no other crate than the crates of podcrates.
- v0.56.0 (PodUtils/podcrates#194; podnet did not take v0.55.0, and this line covers it): each `pod-*` dependency names
  `tag = "v0.56.0"` and `version = "0.56.0"` (and `pod-todo` of `crates/podnet-todo/Cargo.toml`). v0.55.0 changes
  `pod-todo` (the kind of an issue, the rules of the state of an issue, `issues --block`) and `pod-lab` (18 profiles;
  `profile::Call` takes `When::Bits`); v0.56.0 adds the kind `reference` to `pod-todo`. podnet does not take `pod-lab`,
  so no code changes. No new hand-off for podnet. The resolve keeps `webpki-roots` at 1.0.11, the value of
  `pod_tls::ROOTS_VERSION` (also in `fuzz/Cargo.lock`), and changes no other crate than the crates of podcrates.
  `fuzz/Cargo.lock` gets the entry of `pod-manual` that T-359 did not write into it.
- v0.58.0 (PodUtils/podcrates#200; podnet did not take v0.57.0, and this line covers it): each `pod-*` dependency names
  `tag = "v0.58.0"` and `version = "0.58.0"`. `pod-manual` closes the gaps of T-359, and podnet removes its glue (T-385).
  podnet does not take `pod-lab`, so `Options::allow_connect` needs no change. No new hand-off for podnet.
- v0.59.0 (PodUtils/podcrates#204): each `pod-*` dependency names `tag = "v0.59.0"` and `version = "0.59.0"`. `pod-link`
  listens over the unix carrier under Landlock with no `REFER` (T-380), and `pod-hold` opens a stream socket for the
  interface ioctls, with a datagram socket as the fallback (T-381). The probe of `pod doctor` opens the same sockets
  (T-386). podnet does not take `pod-enter`, so `Plan::volumes` needs no change. No new hand-off for podnet.
- Next: `pod-relay` (`src/relay_reverse.rs`, the bridge of `src/ws.rs`).
- The owner, 2026-11-05 (`docs/decisions.md`, Services crate): the lists of services of other
  parties, their measurements and the watch workflows move to `pod-services`. podnet takes it
  like each other crate.

2026-11-13: the line "Next: `pod-relay`" above is old: `pod-relay` is taken (v0.30.0). The next take is `pod-warp` (`adoption/podnet/pod-warp.patch` on `main` of podcrates; the trial passes). podnet applies it at the tag that follows the COORD issue of the freeze (COORD-063, GitHub #520). `pod-cloudflare` follows. Taken at v0.36.0: `pod-todo`, `pod-core`, `pod-tls`, `pod-proxy`, `pod-dns`, `pod-services`, `pod-ws`, `pod-quic`, `pod-hold`, `pod-wg`, `pod-netstack`, `pod-relay`, `pod-identity`, `pod-session`, `pod-link`, `pod-turn` and `pod-devtunnel` (`Cargo.toml`).

2026-11-24: v0.82.1 is taken (T-539; PodUtils/podcrates#257, COORD-152): each `pod-*` dependency names `tag = "v0.82.1"` and `version = "0.82.1"`. `pod-cloudflare` answers COORD-113 (the retry budget of 30 s, TempFail through "no edge leg worked"); `pod-testkit` has `need_route!`. No hand-off for podnet.

2026-11-24: v0.83.0 is taken (T-542; PodUtils/podcrates#259, COORD-154): each `pod-*` dependency names `tag = "v0.83.0"` and `version = "0.83.0"`. It answers COORD-115 (the rest of T-516 and T-522) and COORD-117 (`pod_core::files::socket_answers`). `pod-natprobe` (T-543) and `runs.py` (T-544) are entries of their own. No hand-off for podnet.

2026-12-08: v0.90.0 is taken (792d28f; PodUtils/podcrates#310, COORD-174): each `pod-*` dependency names `tag = "v0.90.0"` and `version = "0.90.0"`; `Cargo.lock` and `fuzz/Cargo.lock` name `5b8b2fd`; `rust-version` stays 1.99. `serde_json` moves to 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650). `issue-sync.yml`, `release.yml`, `scripts/install/SOURCES` and `docs/hosted-sessions.md` name `5b8b2fd`; the files of podcrates that podnet copies have the same SHA-256. Build changes: the readers of a spool call `Spool::existing`, and `store_error` maps `SpoolMissing`, `SpoolNotDirectory` and `SpoolUnreadable` to 66 (#884); `ConnectError::Roots` is 78 and final (#885); each literal `standin::via::Plan` names `mitm` and `names`; `pairfile::file_of` refuses a bad name with `pod_core::names::check_named`. `cargo test --workspace --no-fail-fast`, `sh scripts/agent/check.sh` and `cargo deny --locked check` pass. The other asks of COORD-174 for podnet (#816 ask 3, #819, #820, #823, #824, #883, #886, #887) are the work of their own entries. No hand-off for podnet.

2026-12-09: v0.91.0 is taken (47c13d29; PodUtils/podcrates#321, COORD-178 of podcrates; tag commit `f688116`): each `pod-*` dependency names `tag = "v0.91.0"` and `version = "0.91.0"`; `Cargo.lock` and `fuzz/Cargo.lock` name `f688116`; `pod-relay-core` is a new package; `rust-version` stays 1.99. rcgen moves to 0.14.11 (each key of podnet is P-256 by name; `clippy.toml` refuses the default key), serde to 1.0.230 (the yank of 1.0.229). `pod-tls` takes the feature `ring`. `issue-sync.yml`, `release.yml`, `ts-headscale.yml`, `scripts/install/SOURCES`, `scripts/session-start.sh` and `docs/hosted-sessions.md` name `f688116`; `scripts/test-machine.sh` and `scripts/test-machine-test.sh` are the files of the tag. Build changes: `Acme::new` takes `Names`; `pod_dns::Settings` names `hosts`, `step` and `stagger`; `FrameError::Preface(_)`; `Peek::minted_by`. The asks that the tag answers are T-838 (#907), T-839 (#975), T-840 (#951), T-841 (#952), T-842 (#953), T-843 (#977), T-844 (#950), T-845 (#994) and T-846 (#909). No hand-off for podnet.

# T-161: relay node: renew the pair before it expires (GitHub #358)

**Source:** GitHub #358 (https://github.com/PodUtils/podnet/issues/358); PodUtils/podcrates#35 (cfb), ask A-N-12.
**Category:** feature
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** blocked

## Problem

A pair lasts at most 72 h (`src/cli/cmd/relay.rs:29`). The node stops with "the pair NAME expired;
make a new pair" (`relay_reverse.rs:290-298`, the matching branch of the same file). A node with an explicit name cannot follow
to a next pair (`cmd/relay.rs:118-121`). A node that has no name rolls to the next stored pair, which
an operator must mint and distribute (`relay_reverse.rs:403-440`). Unattended hosts (T-001, GitHub #89)
stop after 72 h. Proposed: `POST /v1/pair/NAME/renew` with the node token; the answer has a new
`expires`; node token only (the connect token must not extend its own life).

## Premise

- Read: no renew call exists in `relay_reverse.rs`. `Relay::post_json` sends any path with a token
  (`ws_relay.rs:572`).
- Measured on 2026-11-09: the published contract `https://tcp.ssh.relay.ajam.dev/llms-full.txt` says for
  close 1001 "The 72h pair TTL elapsed. Create a new pair with `POST /v1/pair`". It lists no renew call.
  So the client change needs a relay-server change first. The server is not in this repository.
- Self-minting needs no server change for the mint, but the connector must learn the new name and
  token, so it does not remove the operator.
- `src/relay_reverse.rs` goes to `pod-relay` (T-049, not released in podcrates). T-087 covers session
  resume, not the pair lease.

## Approach

1. Ask podcrates: a COORD issue `(to podcrates)` for `pod-relay` (renew call, node thresholds at half
   the TTL and at the first warning band). The owner of the relay adds the endpoint (see Decision).
2. After `pod-relay` exists and the endpoint exists: take it (T-049, T-137). Add the podnet test.
3. Keep the clean stop when the renewal fails.
4. PodUtils/podcrates#35 (cfb), ask A-N-12, routed by PodUtils/podcrates#40: the renewal needs no
   operator act, so a node under a system unit (T-220) runs past 72 h.

## Decision

The lead, 2026-11-09: add a renew call to the relay server through the session of `PodUtils/podcrates` (`pod-relay`), not in podnet. The call is `POST /v1/pair/NAME/renew`, with the node token only. The owner can rule otherwise (`docs/decisions.md`).

## Prove

```sh
cargo test --test relay_reverse -- a_node_renews_its_pair_before_the_expiry a_lapsed_renewal_stops_the_node
```

## Blocker

The owner of the relay server and the session of `PodUtils/podcrates` (the crate `pod-relay`). No relay of the contract serves a renew call (`tcp.ssh.relay.ajam.dev` publishes none). The crate has a call that differs from the Decision (see the Correction), and its node does not renew. Send a COORD issue (to podcrates) to ask whether the node renews at half the TTL with the call of the Decision or with the call of the crate. The entry is unblocked when a relay serves a renew call and the node of `pod-relay` renews. The ask is GitHub #482 (COORD-051).

## Start condition

A relay serves a renew call, and the node of `pod-relay` renews a pair (T-049 is done).

## Correction

2026-11-12, the take of `pod-relay` v0.30.0 (83e0c93). The crate has `pod_relay::pair::renew::renew`: `POST /v1/renew/NAME` with the stop token (not the node token), and the answer `{expires}`. A 404 or 405 is `Renewed::NotServed`. It is the call of the relay role of podssh, beside the contract. The contract and `tcp.ssh.relay.ajam.dev` do not serve it. The path and the token differ from the Decision (`POST /v1/pair/NAME/renew`, node token). The node of the crate renews nothing: `NodeConfig::repair` is asked only after the pair has expired (a 401 or 403 after the expiry), when a renew with the stop token would be refused for a pair that ended. PodUtils/podcrates#89 does not list this entry. Not measured: any relay that serves the call.

2026-11-12: podcrates answered #482 (PodUtils/podcrates#90): the relay contract has no renew path. `pair::renew::renew` (`POST /v1/renew/NAME`, the stop token) is the call of the relay role of podssh; a relay of the contract answers it with 404 or 405. podcrates T-121 plans a setting of `reverse::run` that renews with that call where the relay serves it. The node-token call of the Decision waits for the owner of the public relay to add it to the contract.


# T-162: relay: a host that stalls is tried last on the next connect (GitHub #359)

**Source:** GitHub #359 (https://github.com/PodUtils/podnet/issues/359)
**Category:** feature
**Milestone:** M3
**Priority:** P3
**Effort:** M
**Status:** done

## Problem

The relay host order is fixed at start. A host that accepts TCP and stalls the upgrade stays first, and
each reconnect waits the 2 s stagger before the second host starts. The pool is read again only after a
mint, and only the cache file changes, not the running list.

## Premise

- Read: `Relay::new` builds the list once (`ws_relay.rs:231-271`); `connect` never changes it
  (`:428-497`); `refresh_pool` writes the cache only (`:389-421`) and does not run for a listed list
  (`:363`). `alternates_of` takes pool order (`relay_pool.rs:108-121`); `STALE_AFTER` is 7 days.
- Correction of the issue: a stalled host costs the stagger (2 s), not the full timeout. The race starts
  the next host after the stagger and the first success wins (`PodUtils/podnet@7fe60e0:crates/podnet-core/src/race.rs:1-9`). The loopback test of
  the issue must assert a connect time near 2 s before and near 0 s after, not a full timeout.
- Precedent: the front door orders the address that worked first (src/warp/mod.rs:911 at `9c1fc4b`, issue 124).
- `ws_relay.rs` and `relay_pool.rs` go to `pod-relay` (T-049): a new feature waits for the crate.
  T-056 and T-058 plan the dialer combinators; T-097 plans router health.

## Approach

1. Ask podcrates for the health memory in `pod-relay` (COORD `(to podcrates)`): count failures and
   losses of a race for each host; demote after 2; restore on success; the order stays stable.
2. After the take, adopt the pool at an exhausted connect.
3. Add the loopback test in podnet's tests for the taken crate.

## Prove

```sh
cargo test -p podnet --lib -- a_stalled_relay_host_is_tried_last_on_the_next_connect a_demoted_relay_host_recovers_on_success
```

## Start condition

T-049 is done.

## Correction

2026-11-11, the comment on GitHub #359 from the donor review (airhand.md block 3; MIT;
https://github.com/PodUtils/podnet/issues/359#issuecomment-6789136771). It adds a rank among the hosts that are not dead, to the demotion by
failure counter of this entry: the host order uses the least of the last K connect times, a switch of the head
needs a margin of `max(5 ms, 10%)` that holds for a dwell (a count of consecutive connects, not seconds), and a
head that is lost is held off the head for a time. Only the connect that wins, or that ends before the winner,
gives a time (a cancelled attempt gives none), so an alternate that never leads is never sampled and the rule
cannot promote it. A lower bound for a cancelled attempt is the time of the winner minus the stagger offset of
the loser. Whether to sample a host that is not the head, or to store the bound, is open. A host that the
operator named first moves at most one place. The values `K`, the dwell and the hold have no number yet: they
need a measurement on two hosts of one deployment. Add the text of the comment to the COORD ask (to
podcrates) of the Approach, item 1, when that ask is written. The donor values are starting values only.

2026-11-12, the take of `pod-relay` v0.30.0 (83e0c93). The health memory is in the crate (`failures.rs`; PodUtils/podcrates#89, ask 2 of GitHub #413, podcrates T-122): a host that failed with an error that another host can repair, or that said nothing while a host after it opened, is tried last for 10 minutes. A host that opens is tried first for the same time. One failure moves a host, not two, so the names of the Prove (`..._after_two_losses`) are changed: the tests are `a_stalled_relay_host_is_tried_last_on_the_next_connect` and `a_demoted_relay_host_recovers_on_success` (`src/ws_relay/relay_tests.rs`). The rank among the hosts that are not dead (the comment of the Correction above) is `rank.rs` of the crate (a rank of measured connect times, kept for one day). podnet runs no rank of its own. The values K, the dwell and the hold of the donor comment are not podnet's.

## Done

2026-11-12, commit 7e462ec over the take 83e0c93. `cargo test -p podnet --lib -- a_stalled_relay_host_is_tried_last_on_the_next_connect a_demoted_relay_host_recovers_on_success`: 2 passed. Two loopback relays (`127.0.0.1` stalls after the TCP accept, `127.0.0.2` carries): the first connect takes the stagger (2 s), and the second connect takes under 1 s. When the roles change, the third connect pays the stagger and the fourth goes to the restored host first. With the record of failures off (a cache with no directory), both tests fail on a timing assertion (the second connect takes the stagger again). `sh scripts/agent/check.sh`: exit 0. Not proven: a stall on the live relay.

# T-163: relay: the session budget comes from the pool document (GitHub #360)

**Source:** GitHub #360 (https://github.com/PodUtils/podnet/issues/360)
**Category:** feature
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

`SESSION_BYTES` (60 MiB) and `SESSION_AGE` (11.5 h) are constants for the default deployment
(`ws_relay.rs:49-52`). A relay that the user selects (`PODNET_RELAY`) has other limits. A smaller cap
cuts streams with no replacement. A larger cap wastes sessions.

## Premise

- Read: constants at `ws_relay.rs:49-52`. `RelayBudget::meter` applies them (`:66`) and `meter_with`
  takes values (`:70`). Other users: src/warp/session.rs:413 at `9c1fc4b` (through `meter`), `PodUtils/podnet@7fe60e0:src/edge_h2.rs:409`
  and `:644` (direct, outside `RelayBudget`). `parse_pool` reads only `pool[].host`
  (`relay_pool.rs:83-100`). `CachedPool` has no limits (`:121-129`).
- Measured on 2026-11-09: `https://tcp.ssh.relay.ajam.dev/relays.json` already has a `limits` object
  with `max_session_ms` 43200000, `max_session_bytes` 67108864, `idle_timeout_ms` 180000 and
  `connect_timeout_ms` 10000. The key names differ from the issue (`session_bytes`). No relay-server
  change is needed for the default deployment.
- `docs/decisions.md:78` (2026-11-05): the limits of `/relays.json` are data of `pod-services`; the
  relay client goes to `pod-relay`.
- `src/edge_h2.rs` is frozen (pod-core): fixes only.
- Not measured: the limits of a third-party relay.

## Approach

1. Ask podcrates (COORD `(to podcrates)`): `pod-relay` parses `limits` with the published names, stores
   them with the cached pool, and passes them to `meter_with`. The floor: the constants. Accept values
   in a clamped range. Keep the 60/64 and 11.5/12 margins.
2. For `edge_h2.rs:408` and `:749`: send a COORD issue `(to podcrates)` with the minimal plumbing change
   (pod-core owns that code). Do it in podnet only as a fix when podcrates agrees.
3. After the take, add the tests in podnet.

## Prove

```sh
cargo test -p podnet --lib -- a_pool_with_limits_sets_the_budget a_pool_with_no_limits_keeps_the_constants the_age_of_the_budget_follows_the_limits_of_the_relay
```

## Start condition

T-049 is done; podcrates answers the COORD issue for `edge_h2.rs`.

## Correction

2026-11-12, the take of `pod-relay` v0.30.0 (83e0c93). The crate parses the `limits` of `/relays.json` with the published names, stores them with the cached pool, and gives them to the budget (`RelayBudget::meter_for`; PodUtils/podcrates#89, ask 3 of GitHub #413, podcrates T-123). `ws_relay::meter` uses it. The WARP leg through the relay (`src/warp/session.rs`) has its budget under the limits of the relay: 4 MiB under `max_session_bytes` and 30 min under `max_session_ms`, never over 60 MiB and 11.5 h. Proven by `a_pool_with_limits_sets_the_budget`, `a_pool_with_no_limits_keeps_the_constants` and `the_age_of_the_budget_follows_the_limits_of_the_relay` (`src/ws_relay/relay_tests.rs`, 3 passed, commit 7e462ec). With the constants in place of `meter_for`, the first and the third fail. What is left: the HTTP/2 edge leg. `PodUtils/podnet@7fe60e0:src/edge_h2.rs:409` and `PodUtils/podnet@7fe60e0:src/edge_h2.rs:644` (frozen: `pod-cloudflare`) count `ws_relay::SESSION_BYTES` and `SESSION_AGE` directly, outside `RelayBudget`. The edge leg of a tunnel through a relay with smaller caps still uses the constants. The change is `RelayBudget::meter_for` in place of the constants in `serve_h2` and `Budget::relay`. Send a COORD issue (to podcrates) with this change (Approach, item 2). Do it in podnet only as a fix when podcrates agrees. The entry is done when the edge leg uses the limits, or when podnet takes `pod-cloudflare` (T-052).

## Done

2026-11-25, by the take of `pod-cloudflare` (T-542, T-583, T-588; podcrates `v0.85.0`). The HTTP/2 edge leg through a
relay takes its budget from the relay in use: `pod_cloudflare::edge_h2::Budget::relay` gives the age
`pod_relay::relay::time_budget(&context.in_use())` and the bytes `pod_relay::relay::byte_budget(context, None)`, the
limits of `/relays.json` under the constants. podnet keeps no copy of `SESSION_BYTES` or `SESSION_AGE` in the edge leg.
The tests of the limits are in the crate; podnet's `src/ws_relay/relay_tests.rs` keeps the three tests of 7e462ec.
# T-175: DoH: keep one connection for each resolver server (an ask of pod-dns and pod-proxy) (GitHub #370)

**Source:** GitHub #370 (https://github.com/PodUtils/podnet/issues/370)
**Category:** feature
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** done

## Problem

Each DoH query opens a TCP and TLS connection through the egress and sends one request: `get.rs`
(`get_now`), `h2.rs:67` ("of its own"), `ask.rs:92`. The HTTP/1.1 client sends `Connection: close`
(`pod-proxy` `http.rs:116`). A lookup costs a CONNECT and a TLS handshake each time. The router health
checks (T-097) resolve names on this chain.

## Premise

- Read in the cargo checkout of podcrates; podnet only consumes it (`src/resolve.rs:112-132`,
  `names: Names::Last` at `:124`). The fix belongs to `pod-dns` and `pod-proxy`.
- A second part is in podnet: no startup note when the egress takes names only. Each resolver then pays
  one failed literal try.
- Not measured: the 3x cost of the issue.

## Approach

1. COORD issue `(to podcrates)`: a kept connection for each `(server, dial)` in `Resolver`, idle close
   after about 5 s, one reconnect, the deadline for one exchange; `keep-alive` in `exchange`.
2. Then take the tag (T-137). Add the test of the issue: N queries, one connection at a loopback DoH server.
3. In podnet: one startup line when `names_inside()` is true and literals cannot pass.

## Prove

```sh
cargo test -p podnet resolve:: -- doh_queries_share_one_connection
```

## Correction

2026-11-09: the blocker cleared. podcrates v0.8.0 has `pod_dns::Kept` and `Way::kept` (podcrates T-125); podnet takes v0.8.0 in 0df677d.

## Done

2026-11-09, commit b61a90e. The resolver of pod-dns v0.8.0 keeps one connection for each server, so the wiring needs no code. egress writes one info line when the egress resolves names. Test: resolve::kept_tests::doh_queries_share_one_connection. check.sh: exit 0. CI: at the merge.

# T-200: The reverse road of the relay uses the alternate hosts (GitHub #397)

**Source:** GitHub #397 (https://github.com/PodUtils/podnet/issues/397)
**Category:** feature
**Milestone:** M3
**Priority:** P2
**Effort:** M
**Status:** blocked

## Problem

`Relay::connect` races all hosts with a 2 s stagger. `Relay::websocket` and `Relay::post_json` use `hosts[0]` only.
`relay node` builds `Relay::single` (no pool). `relay pair` and `relay stop` build `Relay::new` (the alternates load and
are never used). A node whose primary host stops answering retries that host for ever (1 s to 30 s backoff).
`relay pair --json` prints the primary only.

## Premise

- `src/ws_relay.rs` lines 561-568 at `98d8a71` (`websocket`, `hosts[0]`), lines 572-592 at `98d8a71` (`post_json`,
  `self.url()`), lines 326-328 at `98d8a71` (`url()`), lines 428-497 at `98d8a71` (`connect`), lines 254-264 at
  `98d8a71` (`new` adds up to 3 alternates), lines 275-284 at `98d8a71` (`single`).
- `src/relay_reverse.rs` line 341 at `98d8a71` (`run_node` builds `Relay::single`), lines 215-257 at `98d8a71`
  (reconnect loop).
- `src/cli/cmd/relay.rs:124`, `:180` (validation only), `:338`.
- Not measured: whether the relay accepts a node socket for a pair on every host of the deployment.
  `docs/protocol.md:211-218` measures the forward road only.

## Approach

1. Ask in a COORD issue `(to podcrates)`: failover on the reverse road in `pod-relay`, with the measurement of item 2.
2. Measure first (live step): a pair minted on host A, a node socket on host B of the same pool.
3. After the take (T-049): one host loop for `connect`, `websocket` and `post_json`; `run_node` uses `Relay::new`; the
   pair output lists the hosts (additive JSON key). Keep the `Relay::single` tests.
4. If the relay refuses the alternate, keep one host and print a clear error.

## Decision

The lead, 2026-11-09: the failover of the reverse road is done in `pod-relay` of `PodUtils/podcrates`, not in podnet. podnet takes it with T-049. The owner can rule otherwise (`docs/decisions.md`).

## Prove

`cargo test -p podnet --test relay_reverse node_moves_to_alternate_host` (new test: two fake relays, stop A).
`cargo test -p podnet --test relay_reverse` (old tests still pass).

## Blocker

The relay contract and the session of `PodUtils/podcrates` (the crate `pod-relay`). The relay makes a pair on the control host only (PodUtils/podcrates#89, 2026-11-12), and the reverse road of the crate (`reverse::run`, `operator::run`, `pair::create`) uses `Relay::primary()`, the first host. A relay of the contract does not serve the node socket of that pair on another host, so the measure of the Approach, item 2, has no host to test. Send a COORD issue (to podcrates). The entry is unblocked when podcrates or the owner of the relay says that an alternate host serves the node socket of a pair. The ask is GitHub #482 (COORD-051).

## Correction

2026-11-12, the take of `pod-relay` v0.30.0 (83e0c93). The forward road of the crate (`open`, `Request::relays`) tries all the hosts of a list with the stagger, and `Relay::connect` of podnet uses it. The reverse road has no host loop. `Relay::single` for the node stays, and `relay pair --json` still prints the first host only. Not measured: a node socket on host B for a pair of host A.

2026-11-12: podcrates answered #482 (PodUtils/podcrates#90): blocked: the relay contract makes a pair on the control host only and moves none (podcrates T-124).


# T-224: podnet-netns calls `pod_proxy::udp` for the SOCKS5 datagram path

**Source:** T-137 (the take of v0.9.0 of `PodUtils/podcrates`); PodUtils/podcrates#42 and
PodUtils/podcrates#43 (the module `udp` of `pod-proxy`, entry T-083 of podcrates).
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

The SOCKS5 datagram path of `crates/podnet-netns/src/upstream.rs` (UDP ASSOCIATE, the command
0x83, the frames and the datagram header) is frozen: `pod-proxy` v0.9.0 holds it as
`pod_proxy::udp`. The freeze ends when podnet calls the crate. Until then podnet keeps a second
copy of the same code.

## Premise

- `PodUtils/podcrates:crates/pod-proxy/SOURCES` at v0.9.0 (b7c3e6a) maps the lines 584-775 of
  `crates/podnet-netns/src/upstream.rs` at `29ba18a` to `PodUtils/podcrates:crates/pod-proxy/src/socks5/udp.rs`.
- `pod_proxy::udp` has `open_in_stream`, `associate`, `write_frame`, `read_frame`, `wrap`,
  `wrap_name` and the constants `CMD_UDP_IN_STREAM` and `REPLY_COMMAND_NOT_SUPPORTED`. A reply
  0x07 to 0x83 is `DialError::UdpRefused`. The functions take a `pod_proxy::Proxy` (the
  credentials and the name in a message) and a stream that the caller dialed.
- `wrap_name` refuses a name over 255 bytes (`DialError::InvalidTarget`); podnet's
  `wrap_udp_name` cut the name. In a pod, `crate::dgram::fits_relay` refuses such a name with
  EINVAL before the wrap (T-066), so a pod sees no change.
- `pod-proxy` sends the user and the password of RFC 1929 with no check of their length;
  podnet checks them first (`SOCKS5_CREDENTIAL_MAX`).
- The callers: `crates/podnet-netns/src/udp.rs`, `crates/podnet-netns/src/frontdoor.rs`,
  `crates/podnet-netns/src/inbox.rs` (a test), `src/warp/nc.rs` and `src/warp/proxy.rs`.
- Not measured: a SOCKS5 server of another party with the command 0x83.

## Approach

1. Add `pod-proxy` to `crates/podnet-netns/Cargo.toml` with the git tag of the root.
2. Remove the copy from `crates/podnet-netns/src/upstream.rs`. Keep two functions of glue,
   `socks5_udp_in_stream` and `socks5_udp_associate`: they check the credentials, make the
   `pod_proxy::Proxy` of podnet's `Proxy`, and call `open_in_stream` and `associate`.
3. The callers call `pod_proxy::udp` for the constants, the frames and the headers.

## Prove

```sh
cargo test -p podnet-netns
cargo test -p podnet --test pod_seccomp_dgram
cargo test --workspace
sh scripts/agent/check.sh
```

## Done

2026-11-09, commit 127c095. `crates/podnet-netns/src/upstream.rs` has no copy of the datagram
path: 111 lines out, 52 in (the glue `shared_proxy` and its percent escape). The callers in
`crates/podnet-netns/src/udp.rs`, `crates/podnet-netns/src/frontdoor.rs`, `src/warp/nc.rs` and
`src/warp/proxy.rs` call `pod_proxy::udp`. `UdpInStreamRefused` is gone: a reply 0x07 to 0x83 is
`pod_proxy::DialError::UdpRefused` in the `anyhow` error. A name over 255 bytes: in a pod,
`crate::dgram::fits_relay` refuses it with EINVAL before the wrap, as before; `podnet warp nc`
refuses it with `invalid destination: ... is longer than the 255 bytes of SOCKS5` before the
association (before, the name was cut). Other changes: `pod-proxy` refuses a reply with a version
other than 5, and the error words are those of `pod-proxy`. New tests:
`upstream::tests::udp_in_the_stream_goes_through_pod_proxy`,
`upstream::tests::udp_associate_refuses_a_long_user`,
`upstream::tests::a_udp_header_refuses_a_name_over_255_bytes`. `cargo test -p podnet-netns`: 68
passed; `pod_seccomp_dgram`: 17 passed. `sh scripts/agent/check.sh`: exit 0 (1107 passed, 0
failed); `unshare -n -- cargo test --offline --workspace --no-fail-fast`: exit 0;
`sh scripts/restricted-host.sh --no-fail-fast`: exit 0. CI: at the merge.

# T-232: The hand-off of the generic hold of the pod backends to `pod-hold`

**Source:** PodUtils/podvm#228 (COORD-022 of podvm, 2026-11-10), ask 2; PodUtils/podnet#414
(COORD-007, "The view on pod-hold"); PodUtils/podcrates T-109.
**Category:** chore
**Milestone:** M3
**Priority:** P3
**Effort:** S
**Status:** done

## Problem

podnet#414 put two conditions on the move of the generic hold to the shared crate `pod-hold`: the time
(after T-040 and the M5 fixes of the seccomp backend), and the cut (the generic core only). podvm asks if
the time has come.

## Premise

- T-040 and T-142 to T-158 are done at `31d040f`, except T-153 (parked research, M9).
- The generic core: the seccomp user notification loop, the reading of the child memory, the descriptor
  table and the reply, and the netns hold of a `connect`. The pod CLI, the rules of the upstreams and the
  routes stay in `podnet-netns`.

## Approach

1. Tell podcrates that the time has come (a COORD issue (to podcrates)), with the cut of podnet#414.
2. When podcrates publishes `pod-hold` with `adoption/podnet/pod-hold.patch`, take it (T-137).

## Decision

2026-11-10, a call of the podnet session: the time of podnet#414 has come. From the take, the files of the
generic core take fixes only. The pod work that is left (T-174, T-229 to T-231) uses the CLI, the rules and
the doctor, which stay in `podnet-netns`.

## Prove

```sh
sh scripts/agent/podcrates.sh   # the pod-hold block of crates/pod-hold/SOURCES lists the files
```

## Done

2026-11-11, commit b759937. podnet took `pod-hold` of podcrates v0.15.0 (T-137): the generic core of the
hold (the cut of podnet#414) is glue over `pod-hold`. The adoption run passed each line except the
static build with zig (no zig on the host). The questions of podcrates T-169 (the dial state of a held
`connect`) and T-170 (the netns hold of a SYN) are answered in a COORD issue (to podcrates).

# T-385: Take podcrates v0.58.0 and remove the glue of the gaps of pod-manual

**Source:** PodUtils/podcrates#200 (COORD-116 of podcrates, 2026-11-16); the entry 725 of podcrates (PodUtils/podnet#589).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podcrates v0.58.0 is at the commit `ca1107f1`. COORD-116 says: "podnet: the gaps of `pod-manual` are fixed (their entry 725,
PodUtils/podnet#589). Drop `fill_env`, the filter of the rules, and 7 words of `EXEMPT`; `--help` can come from the
model (`Command::groups`, `Command::lead`). `check-strings.py --data` with the `services/` of the same tag gives no
false positive on your binary." Breaking: struct literals of `pod_manual::Command` and `Arg` name `groups`, `lead`
and `env`, or take `..Default::default()`; `pod_lab::Options` has the field `allow_connect`.

## Premise

- Read at the tag: `PodUtils/podcrates:docs/releases/v0.58.0.md` and `adoption/podnet/` (only the old hand-off of
  `pod-warp`, which podnet took at v0.37.0).
- The glue of T-359 in `src/manual/mod.rs`: `fill_env` (the variable of each flag from the clap tree) and the filter
  that keeps the rules of flags only. `EXEMPT` of `src/cli/manual_tests.rs` has 9 words: `TARGET` and `RUST_LOG`
  (no fact needed), and 7 quoted words that are no variable.
- podnet does not use `pod_lab`. Its only literal of a `pod_manual` struct takes `..pod_manual::Flag::default()`.

## Approach

1. Move each podcrates tag of the `Cargo.toml` files to `v0.58.0`; update `Cargo.lock` and `fuzz/Cargo.lock`.
2. Remove `fill_env`, the filter of the rules and the 7 words; keep a piece only if a test of the crate fails.
3. Compare `podnet --help`, `podnet man`, `podnet man --roff`, `podnet man --json` and `COMMAND --help --json` before
   and after: no text is lost.
4. Move `uses:` and `podcrates_ref` of `.github/workflows/issue-sync.yml` to the commit of the tag.

## Prove

```sh
cargo test --locked -p podnet --bin podnet manual
cargo todo check
sh scripts/agent/check.sh
```

## Done

2026-11-16, commit dd903e3 and the commit of this record. Each podcrates tag is `v0.58.0`; `Cargo.lock` and
`fuzz/Cargo.lock` change only the crates of podcrates. `fill_env`, the filter of the rules and 7 words of `EXEMPT`
(`pod_proxy`, `F_GETFL`, `F_SETFL`, `SO_ORIGINAL_DST`, `AF_INET`, `AF_INET6`, `SHA2_256`) are removed; the tests of
`src/cli/manual_tests.rs` pass with no glue. `TARGET` and `RUST_LOG` stay in `EXEMPT` (no fact names them). The
filter of the flags of clap for help and version (`is_clap_flag`) stays: the crate does not remove them.

The output before and after (debug binary): `podnet --help` and `COMMAND --help` of 13 commands are the same.
`podnet man`, `man --roff` and `man --json` lose no line: the commands of a command come before its options, and 6
rules with a positional are new (serve: `--dir`/`DIR`, `--hash-password`/`DIR`; send: `--text`/`PATH`; autostart add:
`--from`/`ARGS`; stop: one of `NAME`/`--all`, and not both). The variable of each flag is the same. The JSON gets
the fields `env`, `groups` and `lead`. `llms-full.txt` is written again.

`PodUtils/podcrates:scripts/check-strings.py` with `--data` of the `services/` of the tag on the release musl binary:
no fault (exit 0); `--self-test` holds 14 cases. `PodUtils/podcrates:scripts/check-man.sh`: each check is ok,
also the plant (exit 0). `sh scripts/agent/check.sh` exits 0; `cargo clippy --locked --workspace --all-targets
--features full -- -D warnings` exits 0; `cargo check --workspace --target i686-unknown-linux-musl` exits 0.

Not done: `--help` from the model (`Command::groups`, `Command::lead`). The help of clap (`src/cli/help.rs`) stays.

# T-386: Take podcrates v0.59.0 (the fixes of pod-link and pod-hold for T-380 and T-381)

**Source:** PodUtils/podcrates#204 (COORD-118 of podcrates, 2026-11-16); PodUtils/podnet#592.
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podcrates v0.59.0 is at the commit `0e782114`. Its notes say: "podnet: drop the waits on your T-380 and T-381."
`pod-link` (the entry 742 of podcrates): "The unix carrier listens under Landlock with no `REFER`: on `EXDEV` it binds at the
path". `pod-hold` (the entry 743 of podcrates): "the interface ioctls use a TCP socket, with a datagram socket as the
fallback". Breaking: "`pod_enter::Plan` has the field `volumes`: a plan built with a struct literal names it".

## Premise

- Read at the tag: `PodUtils/podcrates:docs/releases/v0.59.0.md`, `adoption/podnet/` (only the old hand-off of
  `pod-warp`, the same blobs as at v0.58.0) and `PodUtils/podcrates:crates/pod-hold/src/netns/tun.rs` (`control`:
  `socket(AF_INET, SOCK_STREAM)`, else `socket(AF_INET, SOCK_DGRAM)`).
- podnet does not use `pod_enter`.
- The probe of `pod doctor` (`crates/podnet-netns/src/doctor/child.rs`, `ioctl_socket_opens`) opens only the datagram
  socket (T-381, Correction).

## Approach

1. Move each podcrates tag of the `Cargo.toml` files to `v0.59.0`; update `Cargo.lock` and `fuzz/Cargo.lock`.
2. The probe opens the stream socket, else the datagram socket, as `control` of `pod-hold`. It fails only when the host
   refuses the two types.
3. Move `uses:` and `podcrates_ref` of `.github/workflows/issue-sync.yml` to the commit of the tag.
4. Run the lane and the consumer pod in `udp-denied` with the release musl binary as uid 65534.

## Prove

```sh
sh scripts/lab-lane.sh .work/podlab-v0.59.0 PODNET
sh scripts/consumer-pod.sh PODNET PODLAB udp-denied
sh scripts/agent/check.sh
```

## Done

2026-11-16, commit 1f5088f and the commit of this record. Each podcrates tag is `v0.59.0`; `Cargo.lock` and
`fuzz/Cargo.lock` change only the crates of podcrates. `ioctl_socket_opens` opens `socket(AF_INET, SOCK_STREAM)`, else
`socket(AF_INET, SOCK_DGRAM)`, as `control` of `pod-hold`; the reason of `PROBE_NO_IOCTL_SOCKET` names the two types.
`issue-sync.yml` calls the workflow of podcrates at `0e78211437c62799a82b55c8d043345f74cfca8f` with `podcrates_ref:
v0.59.0`.

The lane with `podlab` v0.59.0 (`sh scripts/get-podlab.sh v0.59.0 .work/podlab-v0.59.0`: SHA-256 OK) and the release
musl binary of 1f5088f, as uid 65534: exit 0, 187 rows pass, 0 fail, 20 n.a. (with v0.58.0: 181 pass and 6 fail).
T-380 and T-381 are done. `sh scripts/consumer-pod.sh PODNET PODLAB udp-denied`: the netns rows fail on name
resolution only (T-383, Correction).

`sh scripts/agent/check.sh` exits 0; `cargo clippy --locked --workspace --all-targets --features full -- -D warnings`
exits 0; `cargo check --workspace --target i686-unknown-linux-musl` exits 0.

# T-387: Take podcrates v0.60.0 (the network labs of pod-lab, clap's requires in pod-manual)

**Source:** PodUtils/podcrates#206 (COORD-119 of podcrates, 2026-11-16).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podcrates v0.60.0 is at the commit `725b7297`. Its notes give the network labs of `pod-lab` (`proxy-only`,
`proxy-tls-reterminate`, `proxy-per-name`, `sni-allowlist`, `no-proxy-no-dns`, `ws-upgrade-refused`, `ipv6-only`),
20 new rows of `pod-hostprobe`, and clap's `requires` as `Rule::Needs` in `pod-manual`. Breaking:
`pod_hostprobe::probes::Kind::Here`, the removed `LabFact` variants of `pod_lab`, and the field `value` of
`pod_manual::Rule::Needs`.

## Premise

- Read at the tag: `PodUtils/podcrates:docs/releases/v0.60.0.md` (through COORD-119) and `adoption/podnet/` (only the
  old hand-off of `pod-warp`, the same blobs as at v0.59.0).
- podnet does not use `pod_hostprobe`, `pod_lab` or `pod_manual::Rule`.
- `src/cli/opts.rs` has two `requires` rules: they now come into the manual.

## Approach

1. Move each podcrates tag of the `Cargo.toml` files to `v0.60.0`; update `Cargo.lock` and `fuzz/Cargo.lock`.
2. Move `uses:` and `podcrates_ref` of `.github/workflows/issue-sync.yml` to the commit of the tag.
3. Run the check. The network labs go into the lane under T-358.

## Prove

```sh
sh scripts/agent/check.sh
```

## Done

2026-11-16, the commit of this entry. Each podcrates tag is `v0.60.0`; `Cargo.lock` and `fuzz/Cargo.lock` change only
the crates of podcrates. `issue-sync.yml` calls the workflow of podcrates at `725b7297aa9218c098527970897118abbcf5ff3d`
with `podcrates_ref: v0.60.0`. No code change: podnet does not use the changed APIs. The manual now gives the
`requires` rules of `tunnel`, `serve` and `share` (`--auth-user` needs `--auth-password-file`, and the reverse;
`--max-upload` needs `--upload`; `--at` and `--at-listen` need each other); `llms-full.txt` is written again.
`sh scripts/agent/check.sh`: each step passes (the record after this section).

# T-388: Take podcrates v0.61.0 (a way out of a network lab, the rows that send a packet out)

**Source:** PodUtils/podcrates#209 (COORD-121 of podcrates, 2026-11-16).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podcrates v0.61.0 is at the commit `cbbd0168`. Its notes give `podlab run --way-out` (their entry 746), the network rows of
`pod-hostprobe` behind `Settings::network` (their entry 751), the fix of `chroot_usable` (their entry 758, podvm), and the signed installer
core (their entries 717 and 718). Breaking: `pod_hostprobe::Settings::network`, `probes::Kind::Network` and `pod_lab::Options::way_out`.

## Premise

- Read at the tag: the notes through COORD-121 and `adoption/podnet/` (only the old hand-off of `pod-warp`).
- podnet does not use `pod_hostprobe` or `pod_lab`.

## Approach

1. Move each podcrates tag of the `Cargo.toml` files to `v0.61.0`; update `Cargo.lock` and `fuzz/Cargo.lock`.
2. Move `uses:` and `podcrates_ref` of `.github/workflows/issue-sync.yml` to the commit of the tag.
3. The installer core of the tag is T-389. A live lane with `--way-out` goes under T-358.

## Prove

```sh
sh scripts/agent/check.sh
```

## Done

2026-11-16, the commit of this entry. Each podcrates tag is `v0.61.0`; `Cargo.lock` and `fuzz/Cargo.lock` change only
the crates of podcrates. `issue-sync.yml` calls the workflow of podcrates at `cbbd0168d467e9a09372a5e948aaef10b651734c`
with `podcrates_ref: v0.61.0`. No code change. `sh scripts/agent/check.sh` passed.

# T-389: The installer core of podcrates v0.61.0: the cosign check of the core

**Source:** PodUtils/podcrates#209 (COORD-121, their entries 717 and 718).
**Category:** chore
**Milestone:** M5
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

The installer core of podcrates v0.61.0 is two files, `core.sh` and `core-net.sh`. The core checks the keyless cosign
signature of `SHA256SUMS` before a download, where `cosign` is there and the run is not offline, with the knob
`PODNET_COSIGN`. It also compares the file it runs from with the line of `podnet-install.sh` in the signed
`SHA256SUMS`. podnet vendors the core of v0.58.0.

## Premise

- `scripts/install.sh` runs the core with podnet's hooks. The copy of the tree checks the signature itself
  (`verify_signature`), then takes the pin of the binary from `SHA256SUMS`.
- With the core of v0.61.0 and no change, a copy of the tree that runs from a file on a host with `cosign` stops: it is
  not `podnet-install.sh` of the release.

## Approach

1. Take `core.sh`, `core-net.sh` and `pins.py` of the tag; write their SHA-256 in `scripts/install/SOURCES`.
2. `scripts/check-install.py` checks and writes the two files inline, in the order of `pins.py`.
3. The copy of the tree turns off `inst_signature` of the core after its own check. podnet's check takes
   `PODNET_COSIGN` (a command, or none) through `inst_detect_cosign` of the core.
4. `scripts/install-test.sh`: the copy of a release gets the check of the core with the identity of `release.yml`;
   `PODNET_COSIGN=none` skips the check; a bad signature stops the copy of a release.

## Prove

```sh
python3 -I scripts/check-install.py --self-test
sh scripts/install-test.sh dash
cargo test --test install_script
```

## Done

2026-11-16, the commit of this entry. `scripts/install/` holds `core.sh`, `core-net.sh` and `pins.py` of podcrates
`v0.61.0` (`cbbd016`), unchanged, with their SHA-256 in `SOURCES`; `check-install.py` passes, and its self-test finds each
plant. `scripts/install-test.sh` passes 12 cases in `dash` and `bash --posix` (case 7: the copy of a release checks the
signature with `--certificate-identity https://github.com/PodUtils/podnet/.github/workflows/release.yml@refs/tags/v9.9.9`;
case 12: `PODNET_COSIGN=none` runs no cosign and says so, and a bad signature stops the copy of a release). `cargo test
--test install_script`: 33 passed. `docs/install.md` and `docs/decisions.md` (2026-11-16, The installer core v0.61.0)
give the change.

# T-393: Take podcrates v0.62.0 (the servers of the command in a network lab, the resume line of pod-session)

**Source:** PodUtils/podcrates#210 (COORD-122 of podcrates, 2026-11-16).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podcrates v0.62.0 is at the commit `b6b1f479`. Its notes give `podlab run --serve PORT` (a server of the command behind
the rules of a network lab, their entry 759), the event `session.resume` of the far end of `pod-session` (their entry
767), `pod_enter::Plan::userns_ids` (their entry 786), and the proxy variables of other tools in a network lab (their
entry 760). Breaking: `pod_hostprobe::userns::map_line`, `pod_enter::Plan::userns_ids`, `pod_lab::Options::serve` and
`serve_ca`, and the builder `by` of `pod_session::far::Accepted`.

## Premise

- Read at the tag: the notes through COORD-122. The installer core (`core.sh`, `core-net.sh`, `pins.py`) is the same as
  at v0.61.0.
- podnet does not use `pod_hostprobe`, `pod_enter`, `pod_lab` or `pod_session::far::Accepted`.

## Approach

1. Move each podcrates tag of the `Cargo.toml` files to `v0.62.0`; update `Cargo.lock` and `fuzz/Cargo.lock`.
2. Move `uses:` and `podcrates_ref` of `.github/workflows/issue-sync.yml` to the commit of the tag.
3. A row of the lane with `--serve` (the relay of podnet in a network lab) goes under T-358.

## Prove

```sh
sh scripts/agent/check.sh
```

## Done

2026-11-16, the commit of this entry. Each podcrates tag is `v0.62.0`; `Cargo.lock` and `fuzz/Cargo.lock` change only
the crates of podcrates. `issue-sync.yml` calls the workflow of podcrates at `b6b1f479bd3978359f1dbe7dc3ed3b79c9949740`
with `podcrates_ref: v0.62.0`. No code change. `sh scripts/agent/check.sh` passed.

# T-394: Take podcrates v0.63.0 and its installer core (one signature check for the copy of the tree)

**Source:** PodUtils/podcrates#211 (COORD-123 of podcrates, 2026-11-16), the answer to podnet's finding in GitHub #597.
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podcrates v0.63.0 is at the commit `d21fd638`. Its notes: "A copy whose block of pins is empty, and that sets its pins
at run time (podnet's copy of its tree does so from the signed `SHA256SUMS`), is not compared with `NAME-install.sh` of
`SHA256SUMS`; one line says so. [...] podnet: the replacement of `inst_signature` in your copy of the tree is no longer
necessary." Also: `pod_manual::Rule::Needs` has the field `one` (a `requires` of a group), and `Plan::userns_ids` for a
foreground run of podvm.

## Premise

- podnet's copy of the tree checked the signature itself (`verify_signature`), then turned off the check of the core
  (T-389). With the core of v0.63.0 the check of the core runs for the copy of the tree with no compare of the file.
- The check of the core is as strong: it gets `SHA256SUMS` and its signature before a download, and each pin (which
  podnet takes from the same `SHA256SUMS`) must agree with the signed lines.
- podnet builds no `pod_manual::Rule`.

## Approach

1. Move each podcrates tag to `v0.63.0`; update `Cargo.lock`, `fuzz/Cargo.lock` and `issue-sync.yml`.
2. Take `core.sh` and `core-net.sh` of the tag (`pins.py` is the same); write the SHA-256 in `scripts/install/SOURCES`.
3. Remove `verify_signature` and the replacement of `inst_signature` from `scripts/install.sh`.
4. `scripts/install-test.sh`: the first run of the copy of the tree shows the check of the core and the line of no compare.

## Prove

```sh
sh scripts/install-test.sh dash
cargo test --test install_script
sh scripts/agent/check.sh
```

## Done

2026-11-16, the commit of this entry. Each podcrates tag is `v0.63.0`; the lock files change only the crates of
podcrates; `issue-sync.yml` names `d21fd638d8aa82465643eb33b80537a1d1ddd00f`. `scripts/install/` holds `core.sh` and
`core-net.sh` of the tag, unchanged (`check-install.py` passes). `scripts/install.sh` has no `verify_signature` and does
not replace `inst_signature`: one cosign check for each run. `scripts/install-test.sh`: 12 cases pass in `dash` and `bash
--posix` (case 1 shows "the signature of SHA256SUMS: ok (cosign, https://github.com/PodUtils/podnet/.github/workflows/release.yml@refs/tags/v9.9.9)"
and "this installer holds no pins of its own"; cases 5 and 12 still stop on a bad signature and skip with
`PODNET_COSIGN=none`). `cargo test --test install_script`: 33 passed. `docs/decisions.md`, 2026-11-16, The installer core
v0.63.0.

# T-409: Take podcrates v0.64.0

**Source:** PodUtils/podcrates#214 (COORD-124, 2026-11-16): the tag `v0.64.0` at `6a965ef`.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

podnet takes the crates of podcrates by the tag `v0.63.0`. The tag `v0.64.0` brings `pod-tor` and `pod-iroh` (the move of
podssh), the line `session.stall` of `pod-session`, the roots of the host in a lab with `--way-out` (their entry 792),
the SIGPIPE of the lab, and the answers to COORD-097 (#603) and COORD-098 (#604).

## Premise

- `adoption/podnet/` at the tag has no new hand-off for podnet (`sh scripts/agent/podcrates.sh`).
- The installer core of the tag (`core.sh`, `core-net.sh`, `pins.py`) has the SHA-256 of `v0.63.0`.
- The breaking changes of the API (`pod_session::pump::Watch`, `pod_lab::net::Net`, `NetFact`) name no code of podnet.

## Approach

1. Each `pod-*` dependency names the tag `v0.64.0`; `Cargo.lock` and `fuzz/Cargo.lock` follow.
2. `scripts/install/SOURCES` and `issue-sync.yml` name the tag and its commit.

## Prove

```sh
sh scripts/agent/check.sh
```

## Done

2026-11-16, the commit of this entry. The tags, the two lock files, `scripts/install/SOURCES` (the same SHA-256) and
`issue-sync.yml` (`6a965ef1`, `podcrates_ref: v0.64.0`). `cargo clippy --workspace --all-targets` is clean;
`sh scripts/agent/check.sh` passes.

# T-410: Take podcrates v0.65.0; a node that the relay holds by its lost socket takes the next pair

**Source:** PodUtils/podcrates#215 (COORD-125, 2026-11-17): the tag `v0.65.0` at `4122f39`, with the answer to ask 2 of
COORD-098 (#604, T-406).
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

The tag `v0.65.0` brings `Settings::lost_hold` of `pod-relay` (their entry 805): after a loss, a node that the relay
answers 409 for its own socket for 60 s ends with `Exit::NameInUse` and one line. "Take it: on `NameInUse`, take a new
pair or another relay of the pool." podnet said "another node holds the name" for each `NameInUse`.

## Premise

- `adoption/podnet/` at the tag has no new hand-off for podnet. The installer core has the SHA-256 of `v0.63.0`.
- `run_node_with` of `src/relay_reverse.rs` takes the next stored pair (a pair directory) only at the expiry of a pair.

## Approach

1. Each `pod-*` dependency names the tag `v0.65.0`; the lock files, `scripts/install/SOURCES` and `issue-sync.yml` follow.
2. `NameInUse` says "the relay holds the name (409): another node, or the lost socket of this node; make a new pair or use
   another relay". With a pair directory, the node takes the next stored pair, as at an expiry.

## Prove

```sh
sh scripts/agent/check.sh
```

## Done

2026-11-17, the commit of this entry. The tag `v0.65.0` (commit `4122f39`) in each manifest, `Cargo.lock`,
`fuzz/Cargo.lock`, `scripts/install/SOURCES` and `issue-sync.yml`. `src/relay_reverse.rs`: the message of `NameInUse` and
the next stored pair for it; `docs/relay.md`. `cargo clippy --workspace --all-targets` is clean.

# T-412: Take podcrates v0.66.0

**Source:** PodUtils/podcrates#216 (COORD-126, 2026-11-17): the tag `v0.66.0` at `b317117`.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

podnet takes the crates of podcrates by the tag `v0.65.0`. The tag `v0.66.0` brings the init of a PID namespace that keeps
no descriptor of the caller (`pod-enter`) and the writes of `pod-devtunnel`. No public API changed.

## Premise

- `adoption/podnet/` at the tag has no new hand-off for podnet. The installer core has the SHA-256 of `v0.63.0`.

## Approach

1. Each `pod-*` dependency names the tag `v0.66.0`; the lock files, `scripts/install/SOURCES` and `issue-sync.yml` follow.

## Prove

```sh
sh scripts/agent/check.sh
```

## Done

2026-11-17, the commit of this entry. The tag `v0.66.0` (commit `b317117`) in each manifest, `Cargo.lock`,
`fuzz/Cargo.lock`, `scripts/install/SOURCES` and `issue-sync.yml`. `cargo clippy --workspace --all-targets` is clean;
`sh scripts/agent/check.sh` passes.

# T-416: Take podcrates v0.67.0

**Source:** PodUtils/podcrates#218 (COORD-128, 2026-11-17): the tag `v0.67.0` at `1d7e983`.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

podnet takes the crates of podcrates by the tag `v0.66.0`. The tag `v0.67.0` brings the fact `remote-port` = 80 of
localhost.run (their entry 839, the answer to COORD-100, #607), a node of the relay that keeps a session while its local
side reads (their entry 837), and `pod_core::files::replace_private` (their entry 192). No public API breaks.

## Premise

- `adoption/podnet/` at the tag has no new hand-off for podnet. The installer core has the SHA-256 of `v0.63.0`.
- Each dependency names the version of the crate with the tag: `version = "0.67.0"`.
- The move of podnet's copies of a durable file replace to `replace_private` is a separate step (PodUtils/podnet#437).

## Approach

1. Each `pod-*` dependency names the tag `v0.67.0` and the version `0.67.0`; the lock files, `scripts/install/SOURCES`
   and `issue-sync.yml` follow.

## Prove

```sh
sh scripts/agent/check.sh
# live: the step "A unix socket through a public SSH relay" passes on localhost-run
```

## Done

2026-11-17, the commit of this entry. The tag `v0.67.0` (commit `1d7e983`) in each manifest, `Cargo.lock`,
`fuzz/Cargo.lock`, `scripts/install/SOURCES` and `issue-sync.yml`. `sh scripts/agent/check.sh` passes.

# T-417: One durable replace of a private file: podnet's copies call `pod_core::files::replace_private`

**Source:** PodUtils/podnet#437 (COORD-019, the proposal "one private-file replace with a durable commit"),
PodUtils/podcrates#218 (COORD-128, v0.67.0: `replace_private`, their entry 192).
**Category:** chore
**Milestone:** M3
**Priority:** P2
**Effort:** S
**Status:** done

## Problem

podnet had its own copies of a replace of a private file. `state::replace_file`, `instances::write` and
`instances::write_secrets` did not sync the file; no copy synced the directory; `link_alias` wrote the key record of a
peer in place. After a power cut, such a file can come back empty under its name.

## Premise

- `pod_core::files::replace_private(path, body, mode, in_place_fallback)` (v0.67.0) writes a file beside the path,
  syncs it, renames it, then syncs the directory. Its result tells a durable commit from one whose directory sync failed.
- The WARP files are `pod-warp`'s own (`pod_warp::files::write_private`). `serve_at::write_private` creates a new file in
  a new private directory: it is not a replace.

## Approach

1. `state::replace_file` calls `replace_private` with no write in place. A failed directory sync gives one warning.
2. `instances::write`, `instances::write_secrets`, `autostart::write_private` and `link_alias::write_private` call
   `state::replace_file` (mode 0600).

## Prove

```sh
cargo test -p podnet-core state:: instances:: autostart::
cargo test -p podnet --lib link_alias::
sh scripts/agent/check.sh
```

## Done

2026-11-17, the commit of this entry. The five copies are gone; each write of a private file of podnet-core and
`link_alias` goes through `replace_private`. `state::replace_file_does_not_follow_a_symlink` passes on the new code
(the symlink is replaced, the target keeps its text, no temporary file stays). `sh scripts/agent/check.sh` passes.

# T-420: Take podcrates v0.68.0

**Source:** PodUtils/podcrates#219 (COORD-129, 2026-11-17): the tag `v0.68.0` at `4efa604`.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

podnet takes the crates of podcrates by the tag `v0.67.0`. The tag `v0.68.0` brings webpki-roots 1.0.12 and `rsa` 0.10
in `pod-tls` (their entries 840 and 841), the liveness offer of a relay, and the headers of Cloudflare Access in
`pod-ws`. New fields have defaults; no public API breaks.

## Premise

- `adoption/podnet/` at the tag has no hand-off for podnet: the trial of `pod-cloudflare` waits for the next tag.
- The tag asks each consumer for `cargo update -p webpki-roots` and a russh that takes `rsa` 0.10.0 (russh 0.65.2).

## Approach

1. Each `pod-*` dependency names the tag `v0.68.0` and the version `0.68.0`; the lock files, `scripts/install/SOURCES`
   and `issue-sync.yml` follow.
2. `cargo update -p webpki-roots` and `cargo update -p russh --precise 0.65.2` in both lock files (T-326).

## Prove

```sh
sh scripts/agent/check.sh
cargo deny --locked check advisories bans sources   # the deny workflow
```

## Done

2026-11-17, the commit of this entry. The tag `v0.68.0` (commit `4efa604`) in each manifest, `Cargo.lock`,
`fuzz/Cargo.lock`, `scripts/install/SOURCES` and `issue-sync.yml`; the installer core has the same SHA-256.
webpki-roots 1.0.11 -> 1.0.12, russh 0.65.1 -> 0.65.2, `rsa` 0.10.0-rc.18 -> 0.10.0. `sh scripts/agent/check.sh` passes.

# T-423: Take podcrates v0.69.0 with `pod-cloudflare`

**Source:** PodUtils/podcrates#220 (COORD-130, 2026-11-17): the tag `v0.69.0` at `d85f2d2`, with the hand-off of
`pod-cloudflare` (their T-029).
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

podnet's Cloudflare tunnel (the edge client, Cap'n Proto RPC, the legs and their race, the ingress, the quick tunnels,
the configuration file, the counters, the UDP probe) is code that `pod-cloudflare` of podcrates holds now. podnet held
it frozen (fixes only) until the take.

## Premise

- The hand-off is `adoption/podnet/pod-cloudflare.patch` and `.run` at the tag. The trial of podcrates passed at podnet
  `7fe60e0`.
- The tag changes the text of `pod_core::text::one_line` and `multi_line` for an escape sequence, and the stand-in of
  `pod-cloudflare` is behind its feature `standin`.

## Approach

1. Apply the patch on the head (`git apply --3way`); the three manifests that conflict take the line of
   `pod-cloudflare`. Each podcrates tag is `v0.69.0`; the lock files, `scripts/install/SOURCES` and `issue-sync.yml`
   follow.
2. Run each command of the `.run`.
3. The lane: the row `way-tunnel` checks the new verify line of the crate (`verified URL HTTP 200`).

## Prove

```sh
PODCRATES=PATH sh -c "$(grep -v '^#' adoption/podnet/pod-cloudflare.run)"
LANE_DIR=/var/tmp/lane/out sh scripts/lab-lane.sh PODLAB PODNET way-out way-ws
```

## Done

2026-11-17, the commit of this entry. The patch applied with the head of `main` (T-421 inside); the three manifests
took the line of `pod-cloudflare`. Each command of the `.run` passes here (the record, the size, the layers, the build,
`cargo deny` bans and sources, `pod-cloudflare` in the tree, no moved file and no moved item left, clippy, the tests of
the libraries, of the tunnel, of the trust, of the egress, of the signals, of the doctor, of the services, of the
surface, the docs, the commands, the CLI and the binary, the fuzz check, rustfmt, the toolchains of podcrates). The
static build here is `CC_x86_64_unknown_linux_musl=clang cargo build --target x86_64-unknown-linux-musl` (no
cargo-zigbuild in this container), and `scripts/check-static.sh` passes on it. The lane with that binary and podlab
v0.68.0: `way-tunnel` (a quick tunnel of `demo` from a host whose only way out is a proxy: registered, verified, HTTP 200),
`way-relay` and `way-relay-refused` pass. The verify line of the crate is `verified URL HTTP 200 ...`; the row
`way-tunnel` checks it. The installer core has the same SHA-256.

# T-480: Take podcrates v0.70.0

**Source:** PodUtils/podcrates#222 (COORD-132, 2026-11-18): the tag `v0.70.0` at `ed6d84c`; the coordinator's order
PodUtils/podcrates#227 (COORD-136): podnet takes it after the asks of podrunner.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** S
**Status:** done

## Problem

podnet named podcrates `v0.69.0`. The tag `v0.70.0` has the new installer core (T-469, GitHub #645), the CA file of
`Trust::Default` (PodUtils/podcrates@T-858, COORD-101), the shared lock and clock (PodUtils/podcrates@T-877, PodUtils/podcrates@T-878), and the handshakes, answers and bundles
that podnet asked for in COORD-105 (PodUtils/podcrates@T-896, PodUtils/podcrates@T-898, PodUtils/podcrates@T-901, PodUtils/podcrates@T-881).

## Premise

- The tag has no hand-off patch for podnet: `adoption/podnet/` names only the commit of the trial (`57cfc0b`).
- podnet's code builds against the changed APIs with no change (`cargo check --workspace --all-targets`).
- `podnet_core::trust::ws_trust` stays: it gives the roots of `--ca-file` and of the bundle beside the binary, which a
  `Trust::Default` of the default settings of `pod-ws` does not read. It sits in frozen files.

## Approach

1. Each podcrates tag is `v0.70.0`: the manifests, `Cargo.lock`, `scripts/install/SOURCES` and `issue-sync.yml`.
2. Take `core.sh` and `core-net.sh` of the tag; `python3 -I scripts/check-install.py --write` puts the core inline.
3. The replacement of podnet's copies by `pod_proxy::hop`, `pod_dns::txt::error_answer`,
   `pod_ws::handshake::build_probe_request`, `pod_tls::env_bundle`, `pod_core::lock` and `pod_core::clock` is T-473.

## Prove

```sh
sh scripts/agent/check.sh
sh scripts/install-test.sh
```

## Done

2026-11-18, the commit of this entry. The tag `v0.70.0` (commit `ed6d84c`) in each manifest, `Cargo.lock`,
`scripts/install/SOURCES` and `issue-sync.yml`; the core of the installer is the file of the tag (SHA-256 in
`SOURCES`). `sh scripts/agent/check.sh` passes; `sh scripts/install-test.sh` passes 14 cases.

# T-746: Take podcrates v0.89.0

**Source:** PodUtils/podcrates#297 (COORD-166 of podcrates, to all, 2026-12-04): the tag `v0.89.0` at `8d47a4c`. It
answers the asks of podnet #814, #816, #817, #821, #826 to #830 and #864 to #870.
**Category:** chore
**Milestone:** M3
**Priority:** P1
**Effort:** M
**Status:** done

## Problem

podnet takes the crates of podcrates by the tag `v0.88.0`. The tag `v0.89.0` holds the answers of the asks of podnet
in COORD-166 and changes the API of `pod-link` (`Settings::linger`), `pod-proxy` (`DialError::Denied`), `pod-session`
(`ClientError::NoLayer`), `pod-relay` (`Settings::session_budget`), `pod-cover` (the refusal of an unknown key) and
the head limit of `pod_core::http1::Exact`.

## Premise

- Read: the section "podnet" of PodUtils/podcrates#297 and the release notes of podcrates `v0.89.0` ("Breaking
  changes", "Error texts").
- `adoption/podnet/` of the tag holds no patch.
- The asks of COORD-166 are the work of their own entries. This entry is the bump and the build fixes.

## Approach

1. Each `pod-*` dependency names `tag = "v0.89.0"`, `version = "0.89.0"`; `Cargo.lock`, `fuzz/Cargo.lock`,
   `scripts/install/SOURCES`, `issue-sync.yml` (`uses:` and `podcrates_ref`) and the checkout of `release.yml` name
   the commit `8d47a4c`. Read the files of podcrates that podnet copies (`scripts/install/`, `release-index.py`, the
   test-machine scripts) for a change.
2. The build changes of the notes. A test that pins a behavior that the tag changes gets the new row.
3. The commit of the take goes to podcrates as a COORD issue `(to podcrates)`.

## Prove

```sh
cargo clippy --workspace --all-targets --features full -- -D warnings
sh scripts/agent/check.sh
```

## Done

2026-12-04, the take of podcrates `v0.89.0` (`8d47a4c`). Commit dd7b653:

- Each `pod-*` names `v0.89.0`. `Cargo.lock` and `fuzz/Cargo.lock` name `8d47a4c`; `pod-tls` adds `ml-kem` and
  `zeroize` to its dependencies, and no package is new. `cargo deny --locked check advisories licenses bans sources`
  passes, and `cargo about generate` writes the notices with no new license.
- `issue-sync.yml` (`uses:` and `podcrates_ref`), the checkout of `release.yml` and `scripts/install/SOURCES` name
  `8d47a4c`. `release-index.py`, `core.sh`, `core-net.sh` and `pins.py` have the same SHA-256. `adoption/podnet/`
  holds no patch.
- `scripts/test-machine-test.sh` is the file of the tag (PodUtils/podcrates@T-2274); `docs/hosted-sessions.md` names
  the commit and the new sum. `scripts/test-machine.sh` does not change.
- The build needs no change: podnet builds `pod_link::Settings`, `pod_relay::Settings` and `pod_session::Settings`
  with `..Settings::default()`, and has no exhaustive match on `DialError`, `SettingsError` or `ClientError`.
- Two tests follow the tag. `link_http::tests::a_head_up_to_sixteen_kib_is_taken_and_a_longer_one_is_not`: 16384
  bytes are taken, 16385 bytes are refused (PodUtils/podcrates@T-1965).
  `cover::script::tests::each_fault_of_the_cover_script_names_its_key` failed: the words of `pod-cover` are now "the
  `split` policy" and "the `[[record_size]]` bucket", so the line lost its key and its values. `cover::script::line`
  reads the new words; the line does not change.

The asks of COORD-166 are the work of their own entries. Checks: `cargo clippy --workspace --all-targets -- -D
warnings` and the same with `--features full` pass. `cargo test --workspace --no-fail-fast` had one failure (the cover
test above); it passes now.
