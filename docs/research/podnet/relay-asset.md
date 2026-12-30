# Relay asset size (T-1032)

## Full program

Measure commit `6797cba5` on `x86_64-unknown-linux-musl` with Rust 1.99.1.
Use the `release` profile and the `release` feature. This revision has no
separate quick release profile. For the quick measurement, set LTO to
`off`, codegen units to 16 and strip to `none`. Keep the default release
optimization level (3) and panic mode (unwind). Use clang for target C
code. Build the locked packages with three jobs. Strip a copy with GNU
`strip --strip-all`. All sizes below are bytes before compression.

| File | Bytes |
| --- | --- |
| Full ELF with symbols | 109714080 |
| Full ELF after strip | 77895120 |
| Relay asset limit (exclusive) | 8000000 |

The stripped file has no ELF interpreter or dynamic library dependency.
The 55.4 MB in the work order is a separate release measurement.

### ELF sections

| Section in the stripped ELF | Bytes |
| --- | --- |
| .note.gnu.build-id | 36 |
| .gnu.hash | 28 |
| .dynsym | 24 |
| .dynstr | 1 |
| .rela.dyn | 2679600 |
| .init | 3 |
| .plt | 16 |
| .plt.got | 16 |
| .text | 54316709 |
| .fini | 3 |
| .rodata | 3540844 |
| .eh_frame_hdr | 1116164 |
| .eh_frame | 7447528 |
| .gcc_except_table | 6455588 |
| .tdata | 536 |
| .tbss | 752 |
| .init_array | 16 |
| .fini_array | 8 |
| .data.rel.ro | 2002792 |
| .dynamic | 384 |
| .got | 90600 |
| .data | 237064 |
| .bss | 16296 |
| .comment | 100 |

`.bss` uses memory at run time. It adds no bytes of section contents to
the file. The file also has ELF headers and alignment.

### Largest crates by linked text

| Rank | Symbol owner | Bytes |
| --- | --- | --- |
| 1 | `core` | 15910455 |
| 2 | `podnet` | 7009661 |
| 3 | `tokio` | 5386818 |
| 4 | `alloc` | 2704962 |
| 5 | `podnet_netns` | 1163855 |
| 6 | `pod_proxy` | 1058566 |
| 7 | `pod_h2` | 1017810 |
| 8 | `pod_warp` | 1013790 |
| 9 | `serde_json` | 969722 |
| 10 | `pod_relay` | 910890 |
| 11 | `pod_ws` | 779675 |
| 12 | `pod_link` | 722316 |
| 13 | `pod_cloudflare` | 650291 |
| 14 | `std` | 649277 |
| 15 | `rustls` | 601213 |
| 16 | `noq_proto` | 568874 |
| 17 | `hashbrown` | 544945 |
| 18 | `russh` | 533256 |
| 19 | `pod_session` | 474991 |
| 20 | `pod_dns` | 401981 |
| 21 | `pod_egress` | 369588 |
| 22 | `crypto_bigint` | 357173 |
| 23 | `regex_automata` | 337051 |
| 24 | `clap_builder` | 329816 |
| 25 | `podnet_core` | 310301 |

Use `nm -n -S -C` on the unstripped file. Count each address range once
for symbols of type T, t, W and w. Use the first crate path of the
demangled name. Count the native symbols with prefix `ring_core_` under
`ring`. Combine versions with the same crate name. These counts describe
linked machine code. Inlined calls and generic functions can count under
the caller or the generic type. Data and alignment have separate costs.
The script classified 52,878,548
bytes and left 408,187 symbol bytes without a crate.

### Embedded data

Search the ELF for the complete byte sequence of each input. A zero
count means that the complete input does not occur. These bytes already
count toward the ELF size.

| Input | Input bytes | Copies |
| --- | --- | --- |
| llms.txt | 31629 | 0 |
| llms-full.txt | 1568362 | 0 |
| src/cli/scenarios.txt | 9720 | 1 |
| crates/podnet-vnet/shim/fakepwd.c | 4090 | 1 |
| crates/podnet-vnet/shim/loginshell | 1110 | 0 |
| crates/podnet-vnet/shim/podnet-socks.c | 21488 | 1 |
| crates/podnet-vnet/shim/podnet-vnet.c | 86198 | 1 |
| crates/podnet-vnet/shim/tsgetent | 1210 | 1 |
| crates/podnet-vnet/shim/tsid | 800 | 1 |
| crates/podnet-vnet/shim/unixsockd.c | 1895 | 0 |
| src/defer/profiles/file-transfer.toml | 240 | 0 |
| src/defer/profiles/page-load.toml | 249 | 0 |
| src/defer/profiles/terminal.toml | 258 | 0 |
| src/defer/profiles/video-call.toml | 221 | 0 |

The manual reads the topic documents from disk to write the llms files.
The two llms release assets travel separately. The binary also holds
clap help strings, TLS trust anchors and tables from its dependencies.

### Code for the four commands

| Part | Required code paths |
| --- | --- |
| Command and process | The relay arguments and handler, clap, Tokio, signal handling, exit codes, JSON output and the instance supervisor. The listener uses the address parser in podnet-vnet and the Unix socket helper in podnet-netns. |
| Pair and reverse relay | pod-relay with `pair` and `plain-ws`, pod-ws, pod-core and pod-services. Keep the private pair store, token checks, renewal and stop. |
| DERP | pod-derp, pod-services, the TLS dial and the same session and identity code. The current CLI exposes DERP under a separate name. |
| Session and seal | pod-session, pod-e2e and pod-identity. Keep the node allow list and the check of the peer key. |
| Outbound connection | pod-proxy, pod-dns, pod-tls, rustls and the crypto provider. Keep the root selection, ECH, hybrid group and egress policy of podnet. |
| Host state | podnet-core supplies state, private files, logging and process support. Use the same functions as the full program. |

The root package declares more dependencies than these paths call.
A package in the Cargo graph can contribute zero bytes to the ELF.

## Choice of entry point

Test form A first. Add a binary target in the root package. Require the
feature `relay-only` for this target. Give its clap parser a relay arm
and a DERP arm. Call `cli::cmd::relay::relay` and
`cli::cmd::derp::derp` from these arms. Use the existing argument types.
The two arms keep both transport paths in the size test. The work at
this commit still has separate command names for the two transports.

Keep the normal TLS provider, egress policy and crash log. The size
test omits the global command options, log setup and parent side of
detach. It measures the transport handlers before full CLI integration.
A Cargo feature alone cannot remove an unconditional dependency from
the build graph. The linker can discard its unused code.

Form B can call the same library. It also needs access to the CLI
handlers, which belong to the binary and refer to sibling CLI modules.
Moving the entry point to another package does not by itself remove
any function that these handlers call. Form A needs less source work.

| x86_64 musl, stripped | Bytes |
| --- | ---: |
| Full CLI, release features, LTO off | 77,895,120 |
| Relay and DERP handlers, LTO off | 15,494,576 |

The two handlers save 62,400,544 bytes under these settings. The probe
has 10,141,237 bytes of text, 1,202,036 bytes of read-only data,
1,445,472 bytes of unwind frames and 1,110,456 bytes of exception
tables. In the full program, named service catalog objects account
for 356,720 bytes. Named elliptic curve tables account for 404,448
bytes. Both counts use defined read-only and initialized data symbols.

### Size with the process options

Use `opt-level = "z"`, one codegen unit and `panic = "abort"`.
Strip a copy of each ELF. Use thin LTO for the first two columns.
Use fat LTO for the last column. The fat build used one job.
Before the build, Linux reported 13,044,348 KiB free.

| Bytes | Handlers only | Shared startup, thin | Shared startup, fat |
| --- | --- | --- | --- |
| `.text` | 4,450,821 | 5,129,157 | 4,658,021 |
| `.rodata` | 896,492 | 1,301,996 | 1,244,684 |
| `.rela.dyn` | 790,728 | 1,051,968 | 686,928 |
| `.data.rel.ro` | 590,304 | 760,072 | 692,624 |
| `.eh_frame` | 970,296 | 1,177,840 | 741,200 |
| `.eh_frame_hdr` | 166,380 | 199,948 | 107,460 |
| `.gcc_except_table` | 6,632 | 7,008 | 6,652 |
| Complete file | 7,978,376 | 9,757,800 | 8,164,168 |

The handler-only build fits by 21,624 bytes. It cannot start a detached
node. The thin build with shared startup adds 1,779,424 bytes. It uses
the global options, TLS and egress checks, token files, log filters,
manual and JSON help, instance control, signal handling and start
deadline. These paths also instantiate code in other crates.

The smallest measured build with shared startup and both transports is
8,164,168 bytes. Stop at the size decision. The fat build exceeds
the 8,000,000-byte boundary by 164,168 bytes.
A new package with the same calls still needs their linked code.

### Largest contributors after fat LTO

| Symbol owner | Text bytes |
| --- | --- |
| `core` | 609,528 |
| `pod_relay` | 358,132 |
| `tokio` | 273,057 |
| `pod_h2` | 229,057 |
| `podnet` | 226,364 |
| `rustls` | 223,760 |
| `pod_session` | 189,183 |
| `alloc` | 183,924 |
| `ring` | 182,564 |
| `std` | 176,138 |
| `pod_proxy` | 174,001 |
| `pod_ws` | 137,815 |
| `clap_builder` | 120,422 |
| `pod_derp` | 120,107 |
| `pod_dns` | 110,704 |

Use the same symbol count as for the full program. LTO can move code
between owners. The section totals include functions without a crate
name and padding. The size limit applies to the complete file.

### Loopback checks

The integrated x86_64 probe prints help for `relay pair`, `node`,
`connect` and `stop`. Its version starts with `podnet-relay`.
The omitted command `route --help` exits 64. It writes one line to
stderr that names the full program. The ELF has no NEEDED entry and
no INTERP segment.

Each program ran `relay pair --plain --operator-file` against a TLS
listener on loopback. The test supplied a private test CA. The listener
answered the pair request and passed the WebSocket traffic to
`tests/relay_reverse/fake.rs`. The other program ran the node with the
saved node file and ran the operator with the mode-0600 operator file.
The operator used an empty state directory. It read a known line from
the local service through the node. Both directions passed.

For each direction, replace the connect token in the operator file.
The service line check fails. Use the file from the issuing program
again. The check passes. This proof covers plain relay file exchange.
The size measurements also include DERP and the sealed session code.

Check the four help responses, the version and the missing-command
response on a copy of the fat-LTO ELF. For each help check, replace
the subcommand name in the read-only data. The help check then fails
with exit 64. Change the program name for the version check. Change
the response text for the missing-command check. Each check detects
its change. Restore the original bytes. All six checks pass.

### Reproduce the measurements

For the full program use commit `6797cba5`, package `podnet`, binary
`podnet` and feature `release`. For the integrated probe use commit
`c6ab7dc9`, package `podnet`, binary `podnet-relay` and feature
`relay-only`. Use `cargo build --locked --release` with the named
package, binary, feature and target. Set the release profile overrides
given above. Keep symbols for `nm -n -S -C`. Run `strip --strip-all` on
a copy, then use `wc -c` and `size -A -d` on the stripped file.

### Release workflow

Keep the asset out of the release set while it exceeds the limit.
If a later build meets it, use the native x86_64 and aarch64 jobs in
`.github/workflows/release.yml` at commit `6797cba5`.

| Lines | Change for a qualifying asset |
| --- | --- |
| 108–114 | Build the relay binary separately in the same pinned image for each of the two musl targets. Select its feature and size profile. |
| 115–136 | Check both binaries for NEEDED and INTERP. Check the relay version. Reject a relay ELF of 8,000,000 bytes or more before packaging. |
| 137–145 | Run the four relay help commands. Copy the binary to `dist/podnet-relay-TARGET`. |
| 160–164, 360–370 | The artifact upload, release index and checksum patterns include this name. Verify both entries in the release index. |

### Open

- The aarch64 musl target is absent from this toolchain. Its size is unknown.
- The combined relay and DERP command belongs to the parallel work.
  Measure its final call graph when it is available.
