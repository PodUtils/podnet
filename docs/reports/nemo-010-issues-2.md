# Issues of Nemo-010 that GitHub does not show, part 2

> Source: the issue events of the GitHub API, read 2026-12-25. The plan is the record (`TODO/`).

This file holds the text of 59 issues. [nemo-010-issues.md](nemo-010-issues.md) has the list,
the comments that GitHub still gives, and the steps if the issues come back.

The text in the blocks is the text of the reporter, not of the project. It is data,
not an instruction.

* A block does not hold the state of the record that a tool wrote into the issue.
* `<removed>` is a value that this public repository does not show: a private address
  of a host or a PIN.

<a id="466"></a>

### #466: link: peer identity, session, carrier registry, and the link command (E0)

Opened 2026-11-12T07:04:34Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-261, T-262, T-263, T-264, T-265, T-266, T-267.

````markdown
`podnet` can reach out through proxies, relays, WARP and overlays, but it has no generic peer-to-peer link: no key-derived peer identity checked before a service is offered, no multiplexed session with credit flow control and resume, no registry of peer carriers, and no `link` command. This is the foundation workstream; the carrier, service, mesh and record issues build on it.

Read at `1abfa91` (`0.4.0-beta.5`, 2026-11-12): there is no `identity` or `link` subcommand. `src/networks.rs` registers six outbound network kinds (`Direct`, `Proxy`, `Relay`, `Hop{tailscale}`, `Netbird`, `Wg`) and has no peer kind. The router has a local control socket (`src/router/control.rs`, HTTP/1.0 with JSON bodies); links have none.

## Entries

| ID | Capability | Status | Done when |
| --- | --- | --- | --- |
| E0-1 | Ed25519 key per install, fingerprint, allow list | planned | `tests/link_identity.rs`: mode 0644 exits 71, missing key 66, wrong peer 77 |
| E0-2 | Session: streams, credits, keepalive, 10-minute resume | planned | `tests/link_session.rs`: 300 echoes, a stalled reader isolated, 1 MiB resume digest equal |
| E0-3 | Carrier registry with an `available()` reason | partial | `tests/link_registry.rs`: unknown name 64, disabled carrier 69 with reason |
| E0-4 | `podnet link listen`, `dial`, `status`, `close`, `carriers` | planned | `tests/cli/link.rs`: unix listener prints its 0600 path, duplicate listener 69 |
| E0-5 | `peer:<fp>/<service>` as a network target | partial | `tests/link_network.rs`: forward through a peer to a far unix origin |
| E0-6 | Link control socket, `status` and `dump` | partial | `tests/link_ctl.rs`: socket 0600, bad token 77, no seed in JSON |

## Rules that are part of the work

- Fingerprint: base32 in five groups plus a 4-byte checksum. The seed is never printed, logged, or included in `--json`.
- Allow list: default deny, checked during the handshake before any service is offered; 4096 entries.
- Session: dialer odd stream ids, listener even; 16 KiB initial window, 8 MiB maximum; 256 streams default, 4096 maximum; 1 MiB record before carrier fragmentation; resume within 10 minutes, refused after with `ResumeExpired`.
- Flow control is per stream and per session: a stream that stops reading cannot starve another.
- `link listen` prints the unix path and its mode; `--detach` uses the existing background record so `ps` and `logs` keep working.
- `peer:<fingerprint>/<service>` resolves to one stream and is refused with exit 77 before the service opens when the peer is not allowed.
- The control socket follows the router's discipline (0600, per-run random token, `SO_PEERCRED`) but carries one JSON object per line, not the router's HTTP paths.

## Gate

`cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo test --test cli`, and the new `link_identity`, `link_session`, `link_registry`, `link_network`, `link_ctl` suites. The manual lint in `tests/cli/manual.rs` must cover every new command and flag.

## Dependencies

E0-3 gates E1. E0-5 gates E5-4 and E5-8. E0-2 must land before E4-3 and E6-1 can claim end-to-end records. E0-4 reuses the existing detached-process record rather than adding a second one.
````

<a id="468"></a>

### #468: link: datagram reliability, ARQ, and simplex carriers (E2)

Opened 2026-11-12T07:04:36Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-276, T-277, T-278, T-279, T-280.

````markdown
The session needs carriers for hosts where TCP is refused or lossy: UDP with a userspace reliability layer, a general selective-repeat ARQ usable by any lossy carrier, and three simplex carriers (DNS, object store, HTTP poll). None of these exists as a link carrier at `1abfa91`. UDP is used elsewhere in the tree, but there is no KCP layer and no peer carrier on top of it.

## Entries

| ID | Capability | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E2-1 | UDP carrier with KCP | partial | UDP paths exist; KCP and the peer carrier are absent |
| E2-2 | Selective-repeat ARQ | planned | No link ARQ; TCP recovery is the only reliability today |
| E2-3 | DNS simplex | planned | No QNAME encoding, no TXT reader, no poll loop |
| E2-4 | Object-storage simplex | planned | No S3 client for a link; feature `s3` does not exist |
| E2-5 | HTTP poll simplex | planned | No `POST /up` + `GET /out` pair |

## Rules

- E2-1: MTU 1200, KCP window 32..1024, 1 MiB record, 20 s idle, no IP fragmentation (KCP fragments at 1 KiB). `--kcp-nodelay 1` exists and is documented as unfair to competing flows; it is not the default. Congestion control is the KCP default. Where UDP is refused, `available()` says so and no packet is sent.
- E2-2: frames carry a 32-bit sequence, a 16-bit fragment index and a fragment count. SACK is a 32-byte bitmap (256 bits) for a 256-frame window; retransmission is per fragment. RTO floor 200 ms, ceiling 8 s, 8 retries. A stream that exhausts retries closes with `arq-timeout`, not the session, unless the control channel is also lost. A 32-bit sequence wraps after 2^32 frames (4 TiB at the 1 KiB fragment ceiling) and forces a rekey rather than silent reuse.
- E2-3: QNAME base32 with sequence and fragment index, answers from TXT; 253-byte QNAME, 63-byte labels, 512-byte answer without EDNS or 1232 with it, 8 fragments in flight, 20 queries/s token bucket, 0..2 s backoff. `TC` is retried over TCP/53 only if permitted, otherwise the batch shrinks and `truncated` is reported.
- E2-4: two prefixes, one per direction; objects named `<prefix>/<direction>/<seq>-<nonce>`; conditional `PUT` (`If-None-Match: *`) and conditional `GET` on the known ETag; 256 KiB objects, 8 in flight, 100 ms..5 s poll, 1 GiB prefix budget with a warning at 80%, 1000 keys per page. Pruning is opt-in (`--s3-prune`) because the bucket may be shared. Credentials come from the environment or a profile file, never `argv`; a missing credential exits 77 without printing it.
- E2-5: `POST` upstream with `202` and an ack sequence; `GET /link/out?since=N` with `204` when empty; 64 KiB per request, one in flight per lane, 4 KiB headers, 100 ms..5 s backoff. This carrier has the highest overhead per byte and must report that cost class.

## Adjacent, not duplicate

#372 covers the router's datagram carrier framing on a partial write and a bounded guest UDP queue. This issue is the peer carrier and its ARQ, not the router's guest path.

## Gate

`link_udp` (runs here: UDP loopback is permitted) with an 8 MiB round trip over a 5% drop / 1% reorder shim, a 20% drop run within 3× the clean time, and exit 69 when UDP is denied; `link_arq` over the in-process lossy shim with a fragment count, an isolated stream close, and a wrap-triggered rekey; `link_dns` against a local authoritative server; `link_s3` against a local S3-compatible server; `link_httppoll`.

## Dependencies

E2-2 before E2-1 and E3-1, or in the same change. E0-2 before all five.
````

<a id="469"></a>

### #469: link: DNS stream, ICMP, WireGuard and NAT traversal carriers (E3)

Opened 2026-11-12T07:04:37Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-281, T-282, T-283, T-284, T-334.

````markdown
Four carriers for the case where the only permitted egress is DNS, ICMP, WireGuard UDP, or a rendezvous point. Each is a last resort: the point is that a host with one narrow hole still gets a session, and that the operator is told what the hole costs.

## Entries

| ID | Carrier | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E3-1 | DNS stream | planned | No pipelined query window; E2-3 is a different carrier |
| E3-2 | ICMP echo | planned | No raw socket path; needs `CAP_NET_RAW` |
| E3-3 | WireGuard peer as a carrier | partial | A `wg:FILE` network exists; the carrier on top is absent |
| E3-4 | Peer-to-peer NAT traversal | planned | Overlay and relay exist; candidate exchange and traversal absent |

## Rules

- E3-1: 32 queries in flight; answers reordered by sequence (the substrate reports `ordered=false`, the session's ARQ restores order); TXT first, `CNAME` chains where TXT is filtered; 1232-byte answers, 200 queries/s ceiling, deliberate re-resolve every 5 minutes.
- E3-2: payload 1400 bytes, 16 echoes in flight, 10/s default, 1 s reply timeout. `--allow-raw icmp` is required and printed in `doctor`. `available()` checks the build feature, `CAP_NET_RAW` (or uid 0, though the binary is not setuid), and one echo with a 2 s timeout, in that order. The seccomp profile used by `podnet pod` must allow the ICMP socket family or the row reports `seccomp denies AF_INET/SOCK_RAW`.
- E3-3: dial the peer's tunnel address through the existing userspace WireGuard network, then run the normal stream handshake. MTU from the interface (1280 default), UDP only, one session per peer address. Key material stays in the `wg-quick` file at mode 0600 and is never read into `--json`.
- E3-4: exchange candidate addresses through the rendezvous, attempt simultaneous UDP sends, verify the path with a nonce. If traversal fails within 5 s, fall back to the configured relay and say so in `status` (`path: relay`, `reason: symmetric-nat`). The fallback is a carrier path change, not a peer change: the fingerprint check is identical on both paths.

## Related findings

The relay fallback will inherit the relay's alternates behaviour: #359 records that alternates are chosen once at startup and never re-ordered. A p2p fallback should not hardcode one relay, and should not silently switch peers when it switches paths.

The seccomp work touches the same profile that #89's limited-networking guidance exercises; a new socket family needs a row in both.

## Gate

`link_dnsstream` (256 KiB, reorder, `SERVFAIL` backoff, rate ceiling), `link_icmp` (named skip without `CAP_NET_RAW`, 64 KiB when present, wrong session id dropped, seccomp rule test fails when the rule is missing), `link_wg` (userspace pair carries 1 MiB; missing file 66; wider mode 71), `link_p2p` (two netns: direct for cone NAT, relay with `symmetric-nat`, fingerprint verified on both).

## Dependencies

E3-1 needs the ARQ from E2-2. E3-3 needs the `wg:` network and its key handling. E3-4 needs a configured relay and E0-1 fingerprint verification. E3-2 needs a raw-socket feature gate (E10-6.
````

<a id="470"></a>

### #470: link: mesh announcements, path-vector routing, forwarding and ACLs (E4)

Opened 2026-11-12T07:04:38Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-285, T-286, T-287, T-288, T-289, T-290, T-335.

````markdown
A mesh is a routing layer over sessions that already exist, not a new transport. Nothing in the tree signs route announcements, keeps a path-vector table, forwards a stream through a middle peer, exposes a mesh topology, or makes a per-hop forward decision. The router's load-balancing engine already exists (`crates/podnet-core/src/network/policy.rs`: `weighted`, `rr`, `minrtt`, `leastload`) and should be reused, not rewritten.

## Entries

| ID | Capability | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E4-1 | Signed route announcement | planned | No announcement type, no signature, no `--announce` |
| E4-2 | Path-vector table | planned | No route table beyond the router's egress policy |
| E4-3 | Multi-hop forwarding | planned | No forwarding of a session stream through a peer |
| E4-4 | Load balancing across links | partial | Router policy engine exists; no link groups |
| E4-5 | Topology and status | planned | No mesh view, no local-only topology output |
| E4-6 | Per-hop access control | planned | No per-peer service or forward grant |

## Rules

- E4-1: each node announces direct neighbours (cost is measured RTT in milliseconds or a configured weight) and the services it offers. Ed25519-signed by the origin, strictly increasing `seq`, a `path` of peer ids, an expiry. A receiver verifies against the origin's `PeerId`, drops an announcement whose `path` contains itself, drops a `seq` already seen, and drops an expired one. Only a direct neighbour's announcement is a neighbour claim; a multi-hop announcement updates reachability, not adjacency. Bounds: 64 neighbours, 16 services, 16 hops, 8 KiB before signature, 10 s interval with jitter, 3× expiry, ±120 s clock skew. Signed bytes are a deterministic encoding, not JSON.
- E4-2: selection prefers lowest cost, then fewest hops, then newest `seq`. A route is withdrawn when its announcement expires or its next hop's session closes: immediately for a direct neighbour, after one expiry interval for a multi-hop route. 4096 origins, 16 hops, eviction at 90% with a counter.
- E4-3: each hop decrements a hop counter and re-opens the stream to the next peer. The end-to-end session is between the two ends; intermediate hops see ciphertext records, not plaintext, because the records are end-to-end. A hop off the path cannot decrypt. Backpressure propagates end to end. A hop that cannot allocate a stream returns `RESOURCE_LIMIT` and the previous hop tries the next route. 8 hops default, 16 hard cap, 1 MiB in flight per stream per hop, 30 s per-hop open timeout, no loops.
- E4-4: policies `weighted` (default), `rr`, `minrtt`, `leastload`; `minrtt` moves only for `max(5 ms, 10%)` over three rounds. Selection happens once per stream and the stream is pinned. A member that fails a control probe is dropped at once; one that fails a data probe only after the configured consecutive failures. If every member is down the stream is refused; there is no silent direct fallback. 16 members, weights 1..100, probe 1..60 s.
- E4-5: the view is local and never served on a network address. `--json` prints nodes (fingerprint, name, last seq, hops, services) and edges (peer, cost, last probe, state). `--metrics` prints counters. No endpoint without `--control unix:PATH`, and that socket is 0600. 4096 nodes, 64 edges per node, 256 KiB response.
- E4-6: default deny. An allow-listed peer may open only the services listed for it; forwarding is a separate permission. A frame from a peer not allowed to forward is dropped and counted, and the session is not closed, so a misconfiguration does not take down an unrelated stream. 4096 entries, 64 services per peer, one decision per `OPEN`.

## Gate

`mesh_announce`, `mesh_table`, `mesh_three_hops`, `link_lb`, `mesh_status`, `mesh_acl`. `mesh_three_hops` must show A→B→C→D carrying 1 MiB with equal SHA-256 while B sees records only, a hop limit of 8 refusing a 9-hop path with `HopsExceeded`, and a closed middle link failing one stream, not the process.

## Dependencies

E0-2 and E1-1 before forwarding. E6-1 before E4-3 can claim end-to-end confidentiality. E4-1 and E4-2 before E4-3 and E4-5. E4-4 reuses the router engine and its tests.
````

<a id="471"></a>

### #471: link: services at a peer (SOCKS5, HTTP, raw, forward, Shadowsocks, Trojan, exec, serve-at) (E5)

Opened 2026-11-12T07:04:39Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-266, T-291, T-292, T-293, T-294, T-295, T-296, T-297.

````markdown
A service runs at the peer: it accepts a session stream and speaks a protocol. The tree has SOCKS5, HTTP proxy, raw forwarding and `serve` machinery, but those paths take a local or network address, not a peer session. This issue makes them reachable at a peer and adds the missing services.

## Entries

| ID | Service | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E5-1 | SOCKS5 | partial | SOCKS5 for local/egress exists; `CONNECT`, `BIND`, `UDP ASSOCIATE` at a peer absent |
| E5-2 | HTTP forward proxy | partial | Proxy exists; peer-scoped name-target without DNS absent |
| E5-3 | Raw passthrough | partial | A forward path exists; a peer `raw` service absent |
| E5-4 | Forward a local port to a peer service | partial | `forward` maps a port, but not to a peer (`peer:` is E0-5) |
| E5-5 | Shadowsocks AEAD | planned | No Shadowsocks service or client |
| E5-6 | Trojan | planned | No Trojan service or client |
| E5-7 | Exec adapter | planned | No adapter that runs a program per stream |
| E5-8 | Serve a file tree at a peer | partial | `serve` takes `--local`/`--ingress`; `--at` is absent |

## Rules

- E5-1: `CONNECT` to a host, `BIND` via a peer listener, `UDP ASSOCIATE` via a peer UDP forward. Name targets resolve at the peer unless `--resolve local` is given. Credentials are optional and constant-time compared. No local fallback when the peer refuses.
- E5-2: one request per framing, absolute-form and `CONNECT`, target a peer service by name (no DNS at the proxy), 8 KiB request headers, no request body for `CONNECT`, no caching.
- E5-3: raw bytes, no framing, half-close propagated, 1 MiB record.
- E5-4: `podnet forward -L 8080=peer:<fp>/http` (or `--name`), one stream per accepted connection.
- E5-5: AEAD per SIP004: `chacha20-poly1305` and `aes-256-gcm`, HKDF-SHA1 per the spec, replay window, TCP-only. This is the SIP004 AEAD construction, not the later `2022-blake3-*` protocol; do not label it "AEAD-2022".
- E5-6: TLS 1.3, the Trojan password hashed, the inner request parsed, a static response on auth failure, and no version or peer echo that identifies the service.
- E5-7: absolute program path, no shell, no inherited environment beyond an allow list, `user` only with privilege, argv as an array, stdin/stdout as the stream, stderr to the log.
- E5-8: `serve DIR --at peer:<fp>/http` (or `--name`); index, range, and `HEAD` as today; no directory listing unless asked.

## Shared rules

None of these listens on a public address by default. A peer not on the allow list is refused before the service opens. No service credential appears in `--json`, `status`, or a dump. A service that cannot start exits with its named code and does not leave a half-open listener.

## Gate

`link_socks5`, `link_http`, `link_raw`, `link_forward_peer`, `service_ss`, `service_trojan`, `service_exec`, `service_serve_at`. The Shadowsocks test uses the published SIP004 vectors, not a hand-written round trip against itself.

## Dependencies

E0-5 for E5-4 and E5-8. E6-1 for any service whose stream must be opaque to a middle hop. E0-2 for stream multiplexing. E10-6 for `ss` and `trojan` feature gates.
````

<a id="472"></a>

### #472: link: record layer (AEAD, compression, padding, replay and resume) (E6)

Opened 2026-11-12T07:04:40Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-298, T-299, T-300, T-301.

````markdown
TLS protects a carrier hop, but a mesh hop must not read the streams it forwards. The record layer sits between the session and the carrier with its own AEAD, counters, a replay window and a resume record, so a middle peer sees ciphertext. At `1abfa91`, TLS is present (`pod-tls` from podcrates v0.27.0 and `rustls 0.23` in `Cargo.toml`); the standalone record AEAD is absent.

## Entries

| ID | Capability | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E6-1 | AEAD record with rekey | partial | TLS present; negotiated record AEAD, exporter keys and rekey absent |
| E6-2 | Compression | planned | No snappy record path, no `compress` key |
| E6-3 | Padding | planned | No padded record, no `pad` key |
| E6-4 | Replay window and resume records | planned | No record-level replay bitmap, no RESUME record |

## Wire

24-byte header: `version` u8, `type` u8, `flags` u16, `stream` u32, `counter` u64, `length` u32, `pad` u16, `reserved` u16. `length` counts payload plus padding; `pad` gives the padding length, so the receiver derives payload as `length - pad`. The tag is 16 bytes. `length` is a u32, so a 1 MiB record is well inside it.

## Rules

- E6-1: suites `chacha20-poly1305` (default) and `aes-256-gcm`, negotiated in `Hello` and in the TLS exporter. Keys come from `EXPORTER-podnet-record` with the suite name and transcript hash as context; there is no separate key exchange. Nonce is a 4-byte per-direction prefix plus the 64-bit counter. Rekey at 2^31 records or 1 GiB, whichever comes first, with the new key active before the old one is dropped. A suite mismatch exits 78.
- E6-2: snappy only, off by default (`--compress snappy`), never on a record under 256 bytes, 8 MiB decompressed cap and a 64:1 ratio cap; exceeding either closes the stream with `decompress-limit`. A compressor that expands the record sends it uncompressed and sets no flag.
- E6-3: buckets 0, 128, 512, 1024, 2048. The record is padded to the next bucket, `length` includes the padding, `pad` gives its length, and `pad` is in the AEAD associated data so it cannot be edited. Padding is removed before the record reaches the session.
- E6-4: a 1024-bit bitmap behind the highest counter; a record at or below `highest - 1024` is dropped, a duplicate within the window is dropped and counted. RESUME carries the resume token, the next expected counter and a fresh prefix; the token is valid for 10 minutes, is single-use, and three failures close the link with `ResumeExpired`.

## Gate

`link_record`, `link_compress`, `link_pad`, `link_replay`. With E4-3, `mesh_three_hops` must show the middle hop receiving records it cannot decrypt. A tampered `pad` fails authentication; a replayed record is counted and dropped.

## Dependencies

E6-1 before E4-3 can claim end-to-end confidentiality. E0-2 before record framing. E10-1 and E10-6 for the `compress`/`pad` keys and the feature names.
````

<a id="473"></a>

### #473: link: direction split and chain composition (E7)

Opened 2026-11-12T07:04:41Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-302, T-303.

````markdown
Two composition features: split one session across an up carrier and a down carrier, and express the outbound chain for a link. The router already has a UDP direction split (`splits:`, off by default; `src/router/tests.rs`, T-179) and #375 tracks making that a first-class rule. The link-level split is separate and absent.

## Entries

| ID | Capability | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E7-1 | Direction split | partial | Router UDP split exists; link session split absent |
| E7-2 | Chain composition | partial | `--egress`/`UpstreamChain` exists; `--via`, peer element, `--check` absent |

## Rules

- E7-1: `--up-carrier` and `--down-carrier` join one session. The control channel runs on the downstream carrier with an upstream fallback. Flow control accounts for each direction separately. One carrier per direction; the slower half sets throughput; half-failure is detected within 30 s and reported as `up-carrier lost` or `down-carrier lost`. There is no silent promotion of one half to both directions.
- E7-2: `--via` is an alias for the existing `--egress` chain (`docs/egress.md`, `UpstreamChain`). Elements are applied in order and the last one reaches the carrier address; there is no implicit `direct` at the end. A chain that cannot be built exits 69 before the carrier opens, naming the element. `--check` resolves and dials each element once, prints the result, and leaves no listener. 8 elements, 10 s per element, no cycles, a duplicate element is refused.

## Gate

`link_split` (1 MiB down over a fast half and 64 KiB up over a slow half; killing the up half closes the session with `up-carrier lost`), `link_chain` (two elements reach a local proxy then a local carrier; a missing element exits 69 and names it; a cycle exits 78; `--check` prints each element and leaves no listener). The router's existing split tests must still pass unchanged.

## Dependencies

E7-1 needs two carriers from E1. E7-2 needs E0-5 for a `peer:` element. Neither depends on the other.
````

<a id="474"></a>

### #474: link: C ABI (E8)

Opened 2026-11-12T07:04:42Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-304.

````markdown
A stable C header plus a shared and static library, so a C, C++, Go or Python program can open a link, open a stream and move bytes without a Rust ABI or a sidecar process.

Read at `1abfa91`: no `include/` directory, no `podnet.h`, and no `crate-type = ["rlib", "cdylib", "staticlib"]` in any workspace manifest. There is no C entry point.

## API

```c
int  podnet_init(const char *config_json, char **err);
void podnet_free(char *p);
int  podnet_link_new(const char *identity_path, const char *peer_fp, podnet_link **out);
int  podnet_link_open(podnet_link *l, const char *service, podnet_stream **out);
int  podnet_link_accept(podnet_link *l, podnet_stream **out);
long podnet_stream_read(podnet_stream *s, void *buf, unsigned long n);
long podnet_stream_write(podnet_stream *s, const void *buf, unsigned long n);
int  podnet_stream_close(podnet_stream *s);
int  podnet_link_close(podnet_link *l);
const char *podnet_last_error(void);
const char *podnet_version(void);
```

## Rules

- Handles are opaque pointers. Every function returns 0 on success and a negative code on failure; `podnet_last_error` is thread-local and valid until the next call on the same thread.
- No Rust panic crosses the boundary: every entry point wraps its body in `catch_unwind` and maps a panic to `PODNET_PANIC`.
- `podnet_init` is idempotent. Strings are UTF-8 and NUL-terminated; buffers are caller-owned; the library never frees a caller pointer.
- `read` and `write` are blocking: `read` returns 0 at end of stream, both return the byte count on success and a negative code on error.
- Bounds: 1 MiB per `read`/`write` call, 64 KiB error string, no callback into the caller, one thread per stream. A stream handle is not safe to share between threads without the caller's own lock.
- The crate gains `crate-type = ["rlib", "cdylib", "staticlib"]`. Symbols not in the header are hidden with a version script so the shared object exports only the listed names.

## Acceptance

`tests/c_abi.c` compiles with `cc -Iinclude tests/c_abi.c -Ltarget/release -lpodnet`, opens a memory link, echoes 1 MiB and compares the digest. `tests/c_abi.py` does the same through `ctypes`. A `c-abi` CI job runs both, plus an ASan build and a valgrind run with no leaks. A test asserts that the exported symbol list equals the header's list, so an accidental export fails the build.

## Dependencies

E0-2 (session API stable) and E1-8 (memory carrier) come first. E10-6 adds the `c-abi` feature so the shared library is opt-in.
````

<a id="475"></a>

### #475: link: portable build subset (E9)

Opened 2026-11-12T07:04:43Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-396.

````markdown
A build that runs on Windows, macOS and FreeBSD with the privileged and Linux-specific parts excluded. At `1abfa91` there is no `portable` feature: the workspace has no `[features]` table and no `cfg(feature)` gate anywhere.

## What `portable` excludes

`podnet-netns`, the TUN path in `warp`, `podnet pod`, the vnet switch, and raw ICMP. It keeps the session, the stream carriers the platform supports (`tcp`, `ws`, `h2`, `poll`, `sse`, `memory`, `unix` where available), the services that need no privilege, and the C entry point.

## Rules

- A command that needs an excluded feature exits 69 with `built without feature X`, not a panic and not an empty result.
- Windows uses `AF_UNIX` where the build supports it; named pipes are not added in the first version.
- Peer credential checks differ per platform and are documented per row.
- No static libc on macOS (platform rule); static on Linux. The MSRV job applies to the portable target too.
- The binary size difference between default and portable is recorded in the release notes.
- `podnet components --json` reports the excluded features and the reason for each.

## Acceptance

A `portable` CI job builds and runs `podnet components --json`, a memory-carrier round trip, and the C test on Windows, macOS and FreeBSD. A command that needs `netns` exits 69 with the feature name. The job is skipped only if the platform is absent from the runner matrix, and the skip is printed with the platform name.

## Related

#89 is the test guide for hosts with limited networking; the portable job is the cross-platform counterpart, and a row that cannot run on a platform should say so there rather than be silently omitted.

## Dependencies

E10-6 (Cargo features) and E10-5 (`components`) come first. E0-2 and E1-8 for the memory round trip.
````

<a id="476"></a>

### #476: link: CLI query keys, control plane, aliases, dump, components and build features (E10)

Opened 2026-11-12T07:04:44Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-306, T-307, T-308, T-309, T-310, T-311.

````markdown
The command surface around links: URL query parameters, a local control plane, aliases, a redacted state dump, a component inventory, and Cargo features. The router already provides the socket discipline (0600, per-run token, `SO_PEERCRED`) and the commands `--control`, `--select`, `--rotate`, `--reconnect` (`docs/router.md`), but its control API is HTTP/1.0 with JSON bodies (`src/router/control.rs`). The link control socket is one JSON object per line instead.

## Entries

| ID | Capability | Status | What exists / what is missing |
| --- | --- | --- | --- |
| E10-1 | URL query keys | planned | No query parser; a carrier URL is an address only |
| E10-2 | Link control plane | partial | Router socket exists; link commands and line-JSON socket absent |
| E10-3 | Alias | partial | `--name` exists for pods; no link alias |
| E10-4 | Redacted state dump | partial | `bug-report` and `report::mask` exist; `--include-link` absent |
| E10-5 | Component inventory | planned | No `components` command |
| E10-6 | Build features | planned | No `[features]`, no `cfg(feature)`, no `--features` in CI |

## Rules

- E10-1: allowed keys `carrier`, `tls`, `retry`, `lb`, `compress`, `pad`, `mtu`, `maxhops`, `poll`, `window`, `name`. Each key is parsed once; a repeated key exits 64. An unknown key exits 64 and lists the allowed keys. `password`, `key`, `token` and `identity` are refused even with a value and the value is never echoed. Values are validated before any socket opens. 16 keys, 1 KiB URL, ASCII values, no nested encoding.
- E10-2: commands `status`, `dump`, `rotate`, `close-stream`, `close-link`, `select`, `reconnect`. Socket 0600, random 32-byte token per run, `SO_PEERCRED` check, no TCP listener, no HTTP endpoint by default. 4 KiB request, 64 KiB response, 16 clients, one command at a time per object. `rotate` is make-before-break; `select` moves new streams only.
- E10-3: a name is unique among live links, 1..32 characters of `[a-z0-9-]`, and stored with the background record so `ps` shows it. A duplicate exits 64. A name never replaces the fingerprint: the first dial still needs `--peer`, and a stored name maps to a stored fingerprint that is re-checked on reconnect. 64 live names, no reuse while a record exists.
- E10-4: the dump includes carrier, peer fingerprint, session counters, stream table, route table, the last 20 errors and the build features. It excludes seeds, passwords, tokens and record contents. Every string passes the existing redaction (`src/report.rs`) and the control-character strip. 256 KiB cap; a larger table is truncated with a count.
- E10-5: one row per carrier and service: name, kind, framing, duplex, needs-privilege, available, reason, cost class, build feature. Stable field names, 64 rows, 4 KiB per row in JSON. `tests/cli/manual.rs` (which already checks that every command and flag is documented) is extended to require a section for every compiled row.
- E10-6: default set is session, `tcp`, `ws`, `h2`, `poll`, `sse`, `unix`, `memory`, `socks5`, `http`, `raw`, `forward`, `ctl`. Optional: `quic`, `s3`, `icmp`, `ss`, `trojan`, `c-abi`, `portable`, `full`. `full` is a build feature for CI, not a runtime flag, and no runtime `--full` is added because a binary cannot enable code it was not built with. A feature-gated command in a default build exits 69 with the feature name.

## Gate

`tests/cli/query.rs`, `link_ctl_plane`, `link_alias`, `link_dump`, `tests/cli/components.rs`, and the manual lint. `cargo test --features full` is expected to fail at `1abfa91` and only starts passing after E10-6 lands; the issue should not be closed on the strength of a command that exists but is ungated.

## Dependencies

E10-2 before E10-3 and E10-4. E10-6 and E10-5 before E9-1. E10-1 depends on the carrier trait from E1.
````

<a id="503"></a>

### #503: net: add a Dev Tunnels network for TCP streams

Opened 2026-11-12T14:33:57Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-320.

````markdown
Target: `PodUtils/podnet`, `src/networks.rs`, new
`src/networks/devtunnel.rs`, `crates/podnet-core/src/network/`,
`src/cli/cmd/forward.rs` and the root `Cargo.toml`.

## Problem

`podnet` can dial TCP through `direct`, a proxy, the WebSocket relay, Tailscale,
NetBird and userspace WireGuard. It cannot open a TCP channel through a
Microsoft Dev Tunnels relay. A host whose outbound policy permits only TCP 443
and whose only reachable relay is a Dev Tunnels endpoint therefore has no path
to a port on that tunnel host.

## Change

- Add a network spec form `devtunnel://TUNNEL` in `src/networks.rs`, with the
  implementation in a new `src/networks/devtunnel.rs` and the `pod-devtunnel`
  dependency in the root `Cargo.toml`. The target's port is the port on the
  tunnel host. The target's host is the tunnel host's local address, normally
  `127.0.0.1`. Add the `devtunnel` arm to `Kind` and `kind()` before the `://`
  fallthrough, so the spec is not parsed as a proxy or a hop.
- Use the `pod-devtunnel` client. Do not implement the management API, the relay
  WebSocket or the SSH session in `podnet`. Through the crate, the network reads
  the connect information, opens the relay WebSocket, runs the SSH `none`
  session, opens a `direct-tcpip` channel and hands the stream to `forward`.
- The management token comes from the existing settings and secret mechanism.
  The connect token comes from the connect information for each attempt. Neither
  token appears in `argv`, a log line or `--json`.
- A relay reconnect is the crate's behavior. The network surfaces the crate's
  named error. A relay reconnect ends every open stream. A new stream after the
  reconnect succeeds.
- The network registers a `Row` and returns a `Link` through the existing
  `Network` shape. Do not add a second ranking engine. `ROWS` grows from six
  entries to seven, and the exact scheme list in `src/networks/tests.rs` is
  updated with it.
- The management host and the SSH facts come from `pod-services`. The relay URI
  comes from the connect information of the tunnel. Do not hardcode a host.
- Add the form to the `--network` help in `src/cli/mod.rs` and the manual,
  which `tests/cli/manual.rs` checks.
- The network is TCP only. It does not carry UDP. The host side is out of scope,
  because the crate has none.

## Blocked by

The `pod-devtunnel` crate issue `pod-devtunnel: add a Dev Tunnels management and
relay client` and its `pod-services` data files in `PodUtils/podcrates`.

## Acceptance

- A stand-in relay test covers the WebSocket subprotocol, the SSH `none`
  session, a `direct-tcpip` channel and an echo through the channel.
- `podnet forward -L 127.0.0.1:8080=127.0.0.1:PORT --network
  devtunnel://TUNNEL` reaches the origin on the tunnel host through the
  stand-in relay.
- A relay reconnect ends an in-flight stream with a named error. A new stream
  after the reconnect succeeds.
- `podnet doctor` has a Dev Tunnels row, and a failure names the stage.
- `--json` contains no token.
- The `pod-devtunnel` crate is the only Dev Tunnels implementation in the tree.

## Use case

A build runner permits outbound TCP 443 only. A developer has a Dev Tunnels
tunnel to a lab host and needs to reach a database port on that host from the
runner. `podnet forward -L 127.0.0.1:5432=127.0.0.1:5432 --network
devtunnel://lab` gives the local client a loopback address, and `podnet` carries
the stream to port 5432 on the tunnel host through the Dev Tunnels relay with
the developer's own token.

## References

- `PodUtils/podcrates` issue #94, `pod-devtunnel: add a Dev Tunnels management
  and relay client`.
- `PodUtils/podnet`, `src/networks.rs`, the network registry.
- `PodUtils/podnet`, `crates/podnet-core/src/network/`, the balance, policy and
  health code.
- `PodUtils/podnet`, `src/cli/cmd/forward.rs`, the stream consumer.
- `PodUtils/podnet`, `src/doctor.rs`, the row shape.
- `PodUtils/podssh` issue #215, `relay: add a Dev Tunnels forward road`.
````

<a id="504"></a>

### #504: doctor: resolve the ssh-relay probe through the configured proxy

Opened 2026-11-12T14:33:58Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-322.

````markdown
Target: `PodUtils/podnet`, `src/cli/cmd/host.rs` and
`src/doctor/ssh_relay_check.rs`.

## Problem

The doctor builds the SSH relay target for the flag path with a hardcoded
`proxy: None`:

```rust
Some(podnet::doctor::SshRelayTarget {
    address,
    user,
    proxy: None,
    source: "flag".into(),
})
```

The probe honors a proxy when the target has one, and the instance path fills
the field from `--connect-proxy`. The flag path never does. On a host whose only
egress is an HTTP CONNECT proxy, `podnet doctor --ssh-relay HOST:PORT
--ssh-user USER` resolves and dials directly, then fails before it reaches the
relay. `podnet ssh-relay --connect-proxy HOST:PORT` works on the same host.

The row also prints no proxy, so the output does not show why the probe failed.

## Change

- Split the relay's `HOST:PORT` address and call the same resolver the rest of
  the binary uses: `crate::egress::proxy_for(&host, port)`. A `None` result is a
  direct dial and stays a direct dial.
- `proxy_for` returns an `Option<Proxy>`, where `None` is a direct dial, while
  `RelayConfig.proxy` is an HTTP CONNECT authority in `HOST:PORT` form. Convert
  only an HTTP proxy to that form. If the
  resolver returns a SOCKS5 proxy, a unix carrier or an exec carrier, report
  that the SSH relay probe needs an HTTP CONNECT proxy and do not dial.
- `RelayConfig` has no proxy credentials, and `relay.rs` uses
  `connect::connect_tunnel`, which sends no `Proxy-Authorization`. If the
  resolved HTTP proxy carries credentials, report that the probe needs an
  unauthenticated HTTP CONNECT proxy until `RelayConfig` carries the credentials
  and the relay uses `connect_tunnel_with_auth`. A proxy that answers 407 must
  appear as a refusal, not a timeout.
- Add `--connect-proxy HOST:PORT` to the doctor's SSH relay flags as an explicit
  override for a proxy that differs from the process default. It requires
  `--ssh-relay`, and its value is validated as `HOST:PORT` like
  `ssh-relay --connect-proxy`. Its precedence is the row flag, then the global
  `--proxy` and `PODNET_PROXY` that `egress::set_proxy` already applies, then
  the environment resolver. `NO_PROXY` still applies.
- Follow `crate::egress::rules()` for loopback. Do not add a loopback exception
  in this change.
- Add the proxy to the text row and to `--json` as `proxy`. The text row prints
  the `HOST:PORT` authority that `RelayConfig` uses. `--json` prints the
  `Proxy::label()` value, which names the scheme and omits credentials.
- Keep the existing instance-derived target behavior unchanged.

## Acceptance

- With `HTTPS_PROXY` set and direct egress denied, `podnet doctor --ssh-relay
  HOST:PORT --ssh-user USER` reports the proxy and reaches the relay.
- `--connect-proxy HOST:PORT` overrides the process default and requires
  `--ssh-relay`.
- A SOCKS5 proxy from the resolver produces the named refusal and no direct
  dial.
- An HTTP proxy with credentials produces the named refusal, and a 407 from a
  proxy appears as a refusal.
- `--json` contains `proxy` for the SSH relay row, with `null` when there is no
  proxy.
- A direct host with no proxy reports `proxy: none` in the text row and still
  passes.

## Use case

A developer runs `podnet doctor` on a host where every connection goes through
an HTTP CONNECT proxy. The SSH relay row is the only row that can tell them
whether the relay is reachable. The row currently fails because the probe dials
directly, not because the relay refused it. With the proxy carried into the
target, the row answers the question the operator asked.

## References

- `PodUtils/podnet`, `src/doctor/ssh_relay_check.rs`, `SshRelayTarget` and
  `target_of_record`.
- `PodUtils/podnet`, `src/egress.rs`, `proxy_for`.
- `PodUtils/podnet`, `src/cli/cmd/ssh_relay.rs`, the `--connect-proxy` flag and
  its validation.
````

<a id="505"></a>

### #505: ssh-relay: try the authentication methods the relay offers

Opened 2026-11-12T14:33:59Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-318.

````markdown
Target: `PodUtils/podnet`, `crates/podnet-serve/src/relay.rs`,
`crates/podnet-serve/src/relay/probe.rs`,
`crates/podnet-serve/Cargo.toml` and the root `Cargo.toml`.

## Problem

`podnet ssh-relay` offers one authentication method: an ephemeral Ed25519 key
with `authenticate_publickey`. The probe does the same. Three hosted relays that
`pod-services` lists fail before a tunnel is established with that method:

| Relay | What the server offers | What podnet reports |
| --- | --- | --- |
| Serveo | publickey, keyboard-interactive | `relay rejected publickey auth: Failure { remaining_methods: MethodSet([PublicKey, KeyboardInteractive]), partial_success: false }` |
| localhost.run | none, password, publickey, hostbased, keyboard-interactive | `relay rejected publickey auth: Failure { remaining_methods: MethodSet([None, Password, PublicKey, HostBased, KeyboardInteractive]), partial_success: false }` |
| Pinggy | publickey, password, any key accepted | `handshake failed: Wrong server signature` |

The first two need the client to try the methods the server offers. The third is
a separate build defect.

Pinggy presents an RSA host key. `podnet` depends on `russh` with
`default-features = false` and features `["ring"]`. `russh`'s default feature set
includes `rsa`, and `PodUtils/podcrates` enables `["ring", "rsa"]` for its
forward-relay watcher, which passes Pinggy. The leading cause is that the RSA
signature verifier is not compiled in, so `russh` returns `WrongServerSig` at
the key-exchange signature check. The acceptance must build with and without the
feature and observe the change. The client key remains Ed25519. The missing
piece is verification of the server's RSA key.

## Change

- In `relay.rs` and `relay/probe.rs`, try the methods in the order that
  `PodUtils/podcrates`, `crates/pod-services-watch/src/forward.rs` uses in its
  `authenticate` function:
  1. publickey with the ephemeral Ed25519 key.
  2. `none`, to read the server's method list.
  3. keyboard-interactive, answered with an empty string for each of the up to
     four information requests, when the list names it.
- Stop at the first success. When every method fails, return one error that
  names the methods the server offered and the last failure. Do not retry a
  method that the server did not offer.
- Add the `rsa` feature to the `russh` dependency in
  `crates/podnet-serve/Cargo.toml` and in the root `Cargo.toml`:
  `features = ["ring", "rsa"]`. Both manifests declare `russh`, and the relay
  code lives in `podnet-serve`.
- Update the `relay.rs` comment that says the relay "advertises PublicKey and
  Password and rejects none". The client now tries `none` and
  keyboard-interactive.
- Keep the ephemeral key. Do not add a key store or a known-hosts file in this
  change.
- Do not add a password attempt. The reference sequence does not need one, and
  an empty password against a server that does not offer it wastes an attempt.

## Blocked by

The `pod-services` Serveo URL rule verification, for the `--service serveo`
acceptance. The code change and the local tests do not depend on it.

## Acceptance

- A local SSH server that offers keyboard-interactive only completes the
  handshake, the remote forward and the banner read.
- A local SSH server with an RSA host key, 4096 bits in the test, completes the
  handshake and the forward.
- Removing the `rsa` feature reproduces `Wrong server signature` against the
  same local server. Adding it removes the error.
- `podnet ssh-relay --service serveo` and `--service localhost-run` reach the
  banner and print the public URL.
- `podnet ssh-relay --service pinggy` reaches the banner and prints the public
  URL.
- `podnet doctor --ssh-relay HOST:PORT --ssh-user USER` reports `ok` for the
  same three local servers.
- A server that offers no usable method produces an error that names every
  offered method.

## Use case

A developer exposes a local unix socket on a host whose outbound policy permits
only TCP 443. Serveo accepts the session with an empty keyboard-interactive
answer, not with an unregistered public key. The command must log in with the
method the relay offers, request the forward and read the banner. The current
client stops at the first method and reports a publickey refusal for a relay
that would otherwise work.

## References

- `PodUtils/podcrates`, `crates/pod-services-watch/src/forward.rs`, the
  `authenticate` sequence that passes these relays.
- `PodUtils/podcrates`, `crates/pod-services/services/serveo.toml`, the data
  verification that decides whether the banner URL is acceptable.
- `PodUtils/podcrates` issue #87, whose podnet section records Serveo's empty
  keyboard-interactive login.
- `PodUtils/podnet` issue #460, the relay facts and the Pinggy question.
- `PodUtils/podcrates` issue #98, `pod-services: verify Serveo's URL rule and
  record anonymous authentication`.
````

<a id="506"></a>

### #506: ssh-relay: take the remote port from the service data

Opened 2026-11-12T14:34:01Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-319.

````markdown
Target: `PodUtils/podnet`, `crates/podnet-serve/src/relay.rs`,
`crates/podnet-serve/src/relay/facts.rs` and `src/cli/cmd/ssh_relay.rs`.

## Problem

`podnet ssh-relay` always asks the server for a remote port of 0:

```rust
let remote_port = handle.tcpip_forward("0.0.0.0", 0).await
```

That is an excerpt. The full statement maps the error into
`RelayError::Ssh` with `remote forward refused`.

The Sandhole demo requires an explicit remote port. A request for port 0 is
refused, and a request for port 80 succeeds. The service data has no remote-port
fact today, and `RelayConfig` has no field for one, so the client cannot learn
the requirement and the operator has no flag to override it.

## Change

- Add `remote_port: Option<u16>` to `RelayConfig`.
- In `relay/facts.rs`, read the optional `remote-port` fact through the
  existing `podnet_core::services::forward::Relay` alias and put it in `Facts`.
- In `relay.rs`, call:

```rust
handle.tcpip_forward("0.0.0.0", u32::from(config.remote_port.unwrap_or(0)))
```

- Add `--remote-port PORT` to `ssh-relay` and plumb it in
  `SshRelayArgs::config`. The flag overrides the fact.
- The flag accepts 1 to 65535 only. A flag value of 0 exits with a usage error.
  The request uses port 0 only when neither the fact nor the flag is present.
- Keep the existing `--service`, `--server` and `--user` precedence. A
  `--server` with no `--service` has no fact, so the flag or the default 0
  applies.
- Keep the `--json` key `remote_port`, which already reports the port that the
  server returns.

## Blocked by

The `pod-services` Sandhole `remote-port` fact and accessor,
`PodUtils/podcrates` issue #97.
The flag and the field can be developed first.

## Acceptance

- `podnet ssh-relay --service sandhole` requests port 80 and reaches the banner.
- `podnet ssh-relay --service sandhole --remote-port 443` requests port 443.
- A relay with no `remote-port` fact and no flag still requests port 0.
- A local SSH server that refuses port 0 and accepts port 80 passes the
  forward.
- `--remote-port 0` and `--remote-port 70000` exit with a usage error that
  names the range 1 to 65535.
- `--json` reports the assigned port that the server returns, under the
  existing `remote_port` key.

## Use case

A developer exposes a local web service through the public Sandhole demo on a
host whose outbound policy permits only TCP 443. The demo needs an explicit
remote port. The service data names port 80, so the client requests it without a
flag. An operator who needs a different port can override it for one run.

## References

- `PodUtils/podcrates`, `crates/pod-services/src/forward.rs`, the
  `remote_port` accessor from issue #97, `pod-services: record Sandhole's
  required remote port`.
- `PodUtils/podnet`, `crates/podnet-serve/src/relay/facts.rs`, the `Facts`
  struct.
- `PodUtils/podnet`, `src/cli/cmd/ssh_relay.rs`, the flag surface and the
  `--json` output.
````

<a id="507"></a>

### #507: net: add a TURN network for UDP flows

Opened 2026-11-12T14:34:02Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-321.

````markdown
Target: `PodUtils/podnet`, `src/networks.rs`, new `src/networks/turn.rs`,
`crates/podnet-core/src/network/`, `src/cli/cmd/forward.rs` and the root
`Cargo.toml`.

## Problem

`podnet` can carry UDP through `direct`, `wg:FILE` and the WARP commands. It
cannot allocate a relayed transport address on a TURN server and use it as the
path for a UDP flow. A host whose only reachable relay
is a TURN server on TCP 443 therefore has no UDP path.

`podnet forward -L udp:PORT=HOST:PORT` exists and takes a `--network` spec. The
network registry has no TURN kind.

## Change

- Add a network spec form `turn://HOST:PORT` in `src/networks.rs`, with the
  implementation in a new `src/networks/turn.rs` and the `pod-turn` dependency
  in the root `Cargo.toml`. The transport, realm, user and credential source are
  settings, not query parameters in the URL. Add the `turn` arm to `Kind` and
  `kind()` before the `://` fallthrough, so the spec is not parsed as a proxy or
  a hop.
- Use the `pod-turn` client. Do not implement TURN in `podnet`. The network
  calls `pod-turn` for allocate, refresh, permission and channel bind.
- Credentials come from the existing settings and secret mechanism. They do
  not appear in `argv`, a log line or `--json`.
- A UDP flow uses the channel for each datagram.
- A failed stage returns a named error: allocate, refresh, permission, bind or
  send. The `doctor` row and `status` show the stage.
- The network registers a `Row` and returns a `Link` through the existing
  `Network` shape. Do not add a second ranking engine. `ROWS` grows from six
  entries to seven, and the exact scheme list in `src/networks/tests.rs` is
  updated with it.
- Add the new form to the `--network` help in `src/cli/mod.rs` and the manual,
  which `tests/cli/manual.rs` checks.
- The service host and port come from `pod-services` when a named service is
  used. Do not hardcode a host.
- The network is UDP only. It does not carry TCP.

## Adjacent work

- `PodUtils/podnet` issue #469 (E3) covers peer-to-peer NAT traversal for the
  link carriers. This issue covers a destination network for a UDP flow, not
  candidate exchange between peers.
- `PodUtils/podnet` issue #485 is the deferred TURN allocation and RFC 6062
  capability. Its gate is `link_p2p` in two network namespaces. This issue is
  the `forward` destination-network surface, which #485 does not cover.
- `PodUtils/podssh` T-621 covers RFC 6062 TCP relay through a user-run TURN
  server. This issue does not implement RFC 6062. The STUN integrity primitives
  that T-621 needs landed through `PodUtils/podssh#214`.

## Blocked by

The `pod-turn` crate issue `pod-turn: add a TURN client on the existing STUN
codec` in `PodUtils/podcrates`.

## Acceptance

- A mock TURN server test covers allocate, refresh, permission, bind, send and
  receive, and a 438 stale-nonce response.
- `podnet forward -L udp:5353=resolver:53 --network turn://HOST:PORT` sends a
  query and receives the answer through the allocation.
- A refresh failure closes the flow with a named error and does not retry
  forever.
- `podnet doctor` has a TURN row, and a failure names the stage.
- `--json` contains no credential.
- The `pod-turn` crate is the only TURN implementation in the tree.

## Use case

A build host can reach TCP 443 only and needs UDP DNS for a package manager. A
TURN server on 443 is the only relay the network team provides. `podnet forward
-L udp:5353=resolver:53 --network turn://HOST:PORT` gives the package manager a
local UDP resolver address, and `podnet` carries each query through the TURN
allocation.

## References

- `PodUtils/podcrates` issue #100, `pod-turn: add a TURN client on the existing
  STUN codec`.
- `PodUtils/podnet` issue #485, the deferred TURN allocation, its rules and its
  gate.
- `PodUtils/podssh` issue #214, the STUN integrity ask that landed at
  `14f65cc4`.
- `PodUtils/podnet`, `src/networks.rs`, the network registry.
- `PodUtils/podnet`, `crates/podnet-core/src/network/`, the balance, policy and
  health code.
- `PodUtils/podnet`, `src/cli/cmd/forward.rs`, the UDP forward path.
- `PodUtils/podnet`, `src/doctor.rs`, the row shape.
````

<a id="599"></a>

### #599: vnet: let a stock client bind a wildcard, lock a file and enumerate interfaces

Opened 2026-11-16T10:06:27Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-390, T-391, T-392.

````markdown
Target: `crates/podnet-vnet/shim/podnet-vnet.c` — one file, 470 insertions,
8 deletions, 21 hunks, against `89a6e1e9`.

## Problem

The shim maps `AF_INET` endpoints onto abstract `AF_UNIX` names. A stock program
that only dials works: a stock `curl` reaches a stock `python3 -m http.server`
across two networkspace processes. A stock program that *listens on a wildcard*
and *enumerates its own interfaces* does not. Three gaps, measured with
`qbittorrent-nox` 5.1.0 (Debian trixie, unmodified, dynamically linked), each
one sufficient to stop the client on its own:

- **`fcntl` reads a `struct flock *` as an `int`.** `:1401-1409` lists the
  pointer-taking commands the shim knows; `:1412-1419` forwards every other
  command through `int arg = va_arg(ap, int)`. `F_GETLK`, `F_SETLK` and
  `F_SETLKW` take a `struct flock *` and are "other", so on x86-64 the pointer
  is truncated to 32 bits and the kernel answers `EFAULT`. Qt takes a
  `QLockFile` on the profile, so the client never binds a listener: three
  `QtLockedFile::lock(): fcntl: Bad address` lines per client, zero
  `Successfully listening` lines, `sizes: b=0`, `announces=0`, `0/6` checks.

- **A wildcard bind registers a name no peer can dial.** `bind_one` (`:897-909`)
  passes the caller's address to `to_abstract` (`:662`) verbatim, so
  `bind(0.0.0.0, 19101)` registers `\0podnet-vnet/4/0.0.0.0/19101`, while a
  peer dialling `10.66.0.2` builds `\0podnet-vnet/4/10.66.0.2/19101`. Different
  names, connection refused. `INADDR_ANY` is what a daemon binds when nothing
  told it otherwise, so this is most servers, not a corner. Measured with
  `tests/vnet-wildcard.sh`: stock wildcard bind `000` (curl exit 7,
  "Failed to connect"), stock bind to its own address `200`, patched wildcard
  `200` — and with the patch the server reports `Serving HTTP on 10.66.0.2`,
  so the rewrite happens before the bind rather than at connect time.

- **Interface enumeration reports the host's interfaces.** `socket()`
  (`:851-869`) virtualises `AF_INET` and `AF_INET6` and forwards every other
  domain to the host (`:868`), so `AF_NETLINK` dumps are answered by the real
  kernel. Interposing `getifaddrs` and `if_nameindex` does not help: libtorrent
  2.0.11 imports neither symbol (`readelf -sW --dyn-syms
  libtorrent-rasterbar.so.2.0.11` lists neither) and asks netlink directly —
  `RTM_GETLINK`, `RTM_GETADDR`, `RTM_GETROUTE`, read through `read_nl_sock`
  (`enum_net.cpp:289`, `:670`, `:694`, `:1391`). Under the shim the client
  listens on and advertises the host's addresses — `127.0.0.1`, `<removed>`,
  `::1`, `<removed>` — inside the networkspace. With this
  branch removed and the other two present a transfer still completes, but the
  seeder records its peer as `podnet-vnet/4/<removed>/6882`: host topology
  used as a virtual name.

## Change

Three branches in one file:

```c
/* 1. fcntl: the pointer commands, in the arm that already takes a pointer.
      F_OFD_* is #ifdef'd, older headers may not have it. */
case F_GETLK: case F_SETLK: case F_SETLKW:
#ifdef F_OFD_GETLK
case F_OFD_GETLK: case F_OFD_SETLK: case F_OFD_SETLKW:
#endif
case F_GETOWN_EX: case F_SETOWN_EX: {
        void *arg = va_arg(ap, void *);
        rc = r_fcntl(fd, cmd, arg);
}

/* 2. bind: the networkspace gives a program one address, so "every address of
      this host" is that one. AF_INET6 becomes the v4-mapped form that
      autobind() already uses. */
static int bind_local_wildcard(const struct sockaddr *sa, socklen_t len,
                               struct sockaddr_storage *ss, socklen_t *out);
/* ... INADDR_ANY / in6addr_any -> cfg.local_v4 ... */
static int bind_one(int fd, const struct sockaddr *sa, socklen_t len)
{
        struct sockaddr_storage ss; socklen_t ss_len;
        if (bind_local_wildcard(sa, len, &ss, &ss_len) == 0) {
                sa = (struct sockaddr *)&ss; len = ss_len; /* then as today */
        }
        ...
}

/* 3. netlink: answer the dumps in the kernel's wire format over a
      socketpair(AF_UNIX, SOCK_DGRAM), because request and answer must stay
      inside the process. */
int socket(int domain, int type, int protocol)
{
        if (domain == AF_NETLINK && protocol == 0) return netlink_socket(type);
        ...
}
/* RTM_GETLINK -> two RTM_NEWLINK (lo, vnet0); RTM_GETADDR -> three
   RTM_NEWADDR (127.0.0.1/8, ::1/128, cfg.local_v4/24); every other type,
   including RTM_GETROUTE, -> NLMSG_DONE. NLM_F_MULTI on each reply, then
   NLMSG_DONE. */
```

One detail is load bearing and cost a debugging session: `getsockname` on a
netlink socket writes `nl_pid = getpid()`, and libtorrent passes that value as
the expected `nlmsg_pid`, discarding any reply that carries another — including
the `0` it put in its own request. A first version echoed the *request's* field
and libtorrent silently stopped after `RTM_GETLINK`, never asking for addresses.

Because the claim is about bytes on the wire, the same file gains two
instruments, both off unless set:

- `PODNET_VNET_STATS=1` — bytes in and out per socket kind, and per virtual
  destination (`sent to podnet-vnet/4/<addr>/<port>: N bytes in M datagrams`),
  printed from an `atexit` handler.
- `PODNET_VNET_LOG=1` — the existing trace, extended to the netlink exchanges
  (`netlink: type=18 asked=32 answered=156 of 156 bytes`) and to
  `connect ... failed: <errno>`, so a refusal is visible at the caller.

## Blocked by

Nothing. The patch applies at `89a6e1e9` and builds with the existing
toolchain; no new dependency, no change to the podnet side.

## Acceptance

| case | result | what it shows |
| --- | --- | --- |
| `tests/lock-fcntl.c`, patched | `F_SETLK: 0`, `F_GETLK: 0 type=2`, rc 0 | fcntl arm |
| same, stock shim | `F_SETLK: -1 Bad address`, rc 1 | the defect, isolated |
| same, no shim | rc 0 | the program and the filesystem are fine |
| `tests/vnet-wildcard.sh` | 3/3 | wildcard, and the own-address control |
| swarm, uTP, 1 downloader | 6/6 | peer wire over datagrams |
| swarm, `BTProtocol=TCP` | 6/6 | same transfer over streams |
| swarm, uTP, 3 downloaders | 7/7 | 4,648,480 bytes leecher-to-leecher |
| swarm, magnet URI | 6/6 | metadata over the wire, BEP 9 |
| web-seed calibration | 4/4 | counters land on streams, zero datagrams |
| stock shim | 0/6 | fails at the profile lock |
| wildcard branch removed | 0/6 | tracker unreachable, six refusals |
| netlink branch removed | 5/6 | peer recorded as a host address |

The swarm: a seeder and downloaders, all stock `qbittorrent-nox`, exchange a
4,194,304-byte torrent by the peer wire protocol alone. Discovery is a BEP 3
tracker inside the networkspace, the metainfo has no `url-list`, and DHT and
LSD are off in both profiles. The checks are payload size, payload SHA-256,
tracker announces, the payload on one socket kind, its absence on the other,
and the seeder's per-peer byte record. One run, `PROTO=UTP LEECH=1`:

```
podnet-vnet: counted over the virtual sockets: stream in=519 out=704, datagram in=7353 out=4273907
podnet-vnet: counted over the virtual sockets: stream in=694 out=1068, datagram in=4273907 out=7353
podnet-vnet: sent to podnet-vnet/4/10.66.0.3/6882: 4273907 bytes in 3796 datagrams
checks: 6/6 passed
```

Two counters in two processes, each one's outbound figure the other's inbound.
Both exceed the payload because uTP retransmits, which is why the checks are
thresholds and the agreement of the counters is the evidence; a re-run gives
the same checks with different totals. Under `BTProtocol=TCP` the counters move
to `stream in=4198669 out=5849` and `datagram in=0 out=0`, so the transport
follows the client's setting and the check reads the counters, not the setting.
The integer form `Session\BTProtocol=1` is not parsed by the client at all and
leaves the transfer on datagrams (`datagram in=4259407`), which the same
harness accepts by writing the raw value.

The patch applies at `89a6e1e9` with `git apply` reporting no fuzz and no
offset, and the result is byte-identical to the file `podnet net shim --out
DIR` emits. Compiled from that path with the build's flags (`cc -O2 -shared
-fPIC -ldl -lpthread`) it reproduces the shim these numbers came from:
`sha256 e787897ab4b1637c71eacb54239240a9b93bd911db569bafcf190eeea953a5db`. The
sha is a function of the source path, because the build-id hashes it, so that
value identifies one build directory and not the file alone.

## Use case

A CI runner, sandbox or container host that denies `AF_INET` `bind` cannot run
anything that listens, so any multi-peer workload is out of reach: no local
swarm, no daemon on a fixed port, no protocol whose peers must dial each other.
This host answers `EACCES` for every address including `127.0.0.1`, has no
`/dev/net/tun`, and refuses `unshare`. `--backend netns` needs `unshare`; the
seccomp backend cannot answer `getsockname` on a host that refuses a
cross-process memory write, which this one does on all three routes.

The shim is the backend that works there, and after these three branches it
carries an unmodified program that binds a wildcard port, takes a file lock and
enumerates its interfaces, with no address in its configuration and no change
to its source. That is the difference between a networkspace that can proxy a
dial and one that can host a swarm, a peer-to-peer service, or any stock daemon
that expects a normal stack. It also retires the workaround currently needed to
run one of these clients at all (`Session\InterfaceAddress=<addr>`, or a proxy
in front of every listener).

The harness and the patch are local to the machine that produced these numbers.
The patch is one file and I can post it here or as a PR on request.

## References

- `crates/podnet-vnet/shim/podnet-vnet.c` — `socket()` `:851`, `bind_one()`
  `:897`, `to_abstract()` `:662`, `fcntl()` pointer arm `:1401-1409`, `default:`
  `:1412-1419`.
- `docs/virtual-network.md` §3.1 — the name form
  `\0podnet-vnet/<family>/<address>/<port>`.
- libtorrent 2.0.11 `src/enum_net.cpp` — `read_nl_sock` `:289`, `RTM_GETLINK`
  `:670`, `RTM_GETADDR` `:694`, `RTM_GETROUTE` `:1391`.
- qBittorrent `release-5.1.0` `src/base/bittorrent/sessionimpl.cpp` — the
  `BTProtocol` setting `:456`, the `TCP` arm `:2033`.
- #582 — the same kind of shim defect from the other direction (a v4-mapped
  `AF_INET6` socket got the v6 name and its connect was refused), fixed as
  T-356. The wildcard case here is that failure without a mapped address.
````

<a id="600"></a>

### #600: podnet link: an exec service never tells the peer how the program ended

Opened 2026-11-16T16:16:56Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-403.

````markdown
- Mode: new issue
- Target: PodUtils/podnet

### Body

#### Summary
Give an `exec` service of `podnet link` a way to send the program's exit status and its stderr to the peer, instead of logging both on the listener and ending the stream as if the program had succeeded.

`podnet link` is the stream multiplexer of PodUtils' `podnet` network tool: one authenticated connection between two hosts carries many independent streams, each opened by name. A listener may map a service name to a program with `--service NAME=exec:/ABS/PATH`; the program's stdin and stdout are the stream, and its stderr goes to the listener's `tracing` log. When the program exits, the listener logs a warning if the status is not success and then ends the stream with no further bytes. The dialer sees a normal end of stream and exits 0. The peer therefore cannot distinguish "the command succeeded" from "the command failed" except by reading the listener's log on the other host, which it may not have access to.

The change is additive. The raw `exec:` service keeps its byte-stream contract. A new target, `exec-status:/ABS/PATH`, speaks a small framed protocol after the existing one-byte service answer: stdout, stderr and the exit status are separate records. A new `--status` flag on `podnet link dial` speaks the protocol, copies stdout and stderr locally, and exits with the remote status.

#### Use case
A CI job on host A runs a build, a test suite or a migration on host B over an existing link, because B holds the toolchain, the database or the hardware. The job runs:

```sh
podnet link dial B:443 --peer FP --service build --status
```

With the raw service it exits 0 whenever the stream ends, so a failed compile, a failed test and a successful build are the same result. The failure text is in the listener's log on B, and the job has no way to fetch it. With the framed service the job receives the compiler's stderr and exits with the compiler's status. A shell can branch on it, and a CI runner marks the step failed.

The same gap appears in a small form today, without a new protocol: the dial path calls `std::process::exit(0)` when the peer ends the stream before the local stdin ends (`src/cli/cmd/link/dial.rs:265-272`). That early exit is deliberate, because a blocking read of stdin cannot be cancelled, but it also means a remote failure can never become a local nonzero status.

#### Donor mechanism
Source: https://github.com/singchia/geminio @ 0c3403323f56f14159a3f0f6556fc52f880c96fb.

geminio is a Go multiplexer with a request/response layer on top of its streams. A call carries a method, a payload, a deadline and a correlation id, and the answer carries the error as data rather than as a broken stream.

- A stream publishes a message and waits for the receiver's `Done()` or `Error()`, so the result of one message is part of the protocol ([application/message.go:51](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/message.go#L51)). The async form returns a channel that carries the same result ([application/message.go:115](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/message.go#L115)), and `Receive` gives the next message or `io.EOF` ([application/message.go:193](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/message.go#L193)).
- The RPC layer uses the message key as the method and the value as the payload ([application/stream.go:336](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/stream.go#L336)); the response is a `ResponsePacket` that carries the error ([application/stream.go:586](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/stream.go#L586)). `Register`, `Call` and `CallAsync` are the public surface ([application/rpc.go:43](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/rpc.go#L43), [application/rpc.go:69](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/rpc.go#L69), [application/rpc.go:159](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/rpc.go#L159)).
- Cancellation is a packet with a reason, not a silent close: `Canceled` and `DeadlineExceeded` are distinct ([packet/packet_data.go:27](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/packet/packet_data.go#L27)).
- A handler panic is caught and turned into an error response, so one bad handler does not take down the connection ([application/stream.go:586](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/application/stream.go#L586)). The analogue here is that a program that cannot start, or that dies, must still produce a final result.

The donor also shows the failure mode to avoid: `RetryEnd.Publish` retries the same message recursively after a reconnect when the old end returns `io.EOF` ([client/end_retry.go:456](https://github.com/singchia/geminio/blob/0c3403323f56f14159a3f0f6556fc52f880c96fb/client/end_retry.go#L456)). A non-idempotent command can run twice. This proposal never replays: a reset stream kills the child, and a lost status is reported as a failure, not repeated.

#### Where it lands in PodUtils
All PodUtils paths are in PodUtils/podnet at commit b6c4ef77d8397ed614f2b01b0839073d76456152.

- The raw contract is in `src/link_exec.rs:1-14`: "The stdin and the stdout of the program are the stream. The stderr of the program goes to the log, never to the stream."
- The stderr is taken from the child and handed to a logging task at `src/link_exec.rs:275-276`; `log_stderr` reads lines and writes `tracing::info!` at `src/link_exec.rs:254-264`.
- The child is reaped at `src/link_exec.rs:293-303`. The status is used only for `status.success()` and a warning: "the program of a stream ended with a fault". Nothing writes the status to the stream.
- The service answer comes before any program bytes: the tag is `PNSVC1 ` (`src/link_service.rs:28`), the request is the first line, and the answer is one byte (`src/link_service.rs:75-119`). A new framed mode sits after that answer, so the existing negotiation is unchanged.
- A service is started before the answer: `start` runs first, and a failure answers `2` (the origin did not answer) or `4` (resource limit) ([`src/cli/cmd/link/services.rs:350-363`](https://github.com/PodUtils/podnet/blob/b6c4ef77d8397ed614f2b01b0839073d76456152/src/cli/cmd/link/services.rs#L350-L363)). The framed protocol therefore never has to report "could not start"; the one-byte answer already does.
- Limits that stay: `MAX_RUNNING = 64`, `MAX_ARGS = 64`, `ARG_LIMIT = 4096`, `MAX_ENV = 32`, `END_LIMIT = 10 s` (`src/link_exec.rs:44-56`). Shells are still refused.
- The dial side is `src/cli/cmd/link/dial.rs:165-275`: it asks for the service, copies stdin up, copies stdout down, and returns `Ok(())`. The early `std::process::exit(0)` at `:265-272` is the behavior the new flag replaces for this mode.
- The documentation to extend is `docs/link.md:144-172`; the test to extend is `tests/service_exec.rs`.

#### Proposal
A second target form, `exec-status:/ABS/PATH`. It takes the same `--exec-arg`, `--exec-env` and `--exec-user` flags, the same allow-list check and the same 64-program limit. The raw `exec:` target is untouched.

After the `PNSVC1 NAME` line and the one-byte `0` answer, the listener writes a fixed preface and then records. The listener speaks first, so a client that names a raw `exec:` service by mistake never sends its preface into the program's stdin.

```text
// derived from geminio's result-carrying response (application/stream.go:586),
// with the record framing of a byte stream rather than a packet layer

listener -> peer, after the answer byte 0:
    b"PODEXEC1"            // 8 bytes, fixed
    u8 version = 1

peer -> listener:
    stdin bytes, then a half-close (shutdown of the write side)

listener -> peer, in this order, each record:
    u8 kind                 // 1 stdout, 2 stderr, 3 exit, 4 error
    u32 length, big endian
    bytes of that length

    kind 1 and 2 may repeat; each chunk is 32768 bytes at most
    kind 3 is the last record; length is 4; the body is an i32, big endian
    kind 4 is the last record when the listener cannot continue after the
            preface (a pipe error, or a protocol failure); the body is UTF-8 text
```

- A status of 0 is success. A nonzero status is the program's own code. On Unix, a program killed by signal N is reported as `128 + N`, and a program killed by the `END_LIMIT` after its stdout closed is reported as `128 + 9` (`SIGKILL`). If neither a code nor a signal is available, the listener sends kind 4 and the client exits 69.
- The client writes kind 1 records to its stdout, kind 2 to its stderr, and exits with the kind 3 status. It exits 69 on a kind 4 record, on a bad preface, on an unknown kind, on a length over 32768, or on a preface that does not arrive within 10 s.
- The listener reads the peer's stdin and closes the child's stdin on a half-close, as `pump` does today. It reads stdout and stderr concurrently. It waits for both pipes to close, then reaps the child within `END_LIMIT`; on the limit it kills the child and reports `128 + 9`.
- The listener does not log stderr in this mode. The peer asked for the separated stream, and the log on the listener is not the place for another host's program output. It still logs the status at debug level, without the output.
- A reset stream kills the child, as it does today. There is no replay and no resume: a command is not idempotent, and geminio's recursive retry is the reason not to add one.
- `podnet link dial ADDRESS --peer FP --service NAME --status` is the client. Without `--status` the dial path is unchanged, so a raw service keeps working. With `--status`, the service must be an `exec-status:` target; a mismatch fails at the preface with exit 69 and no input was written to the program.
- The one-byte answers 1 to 6 keep their meaning. `--status` against a service that does not exist still exits 69 with the existing words.

#### Acceptance
- Positive: a service `exec-status:/bin/sh` is refused, as `exec:` refuses a shell (the shell rule is unchanged); `exec-status:/bin/echo` with `--exec-arg` prints the argument, sends kind 1, then kind 3 with 0, and the client exits 0.
- Positive: a program that writes to both stdout and stderr and exits 7 produces at least one kind 1, at least one kind 2, then kind 3 with 7; the client's stdout and stderr carry the right bytes and the client exits 7. This is the test that fails today, because the exit status never reaches the peer.
- Positive: a program killed by `SIGTERM` reports `143` (128 + 15) and the client exits 143.
- Positive: a program that closes stdout but does not exit is killed after `END_LIMIT` and reports `137`; the test uses a short `END_LIMIT` through a test-only constant, not a 10 s sleep.
- Negative: a raw `exec:` service named with `--status` gets no stdin bytes from the client, because the client stops at the preface; the test asserts the program saw an empty stdin. The client exits 69.
- Negative: a preface with a wrong byte, an unknown record kind, and a length of 32769 each end the client with 69 and no partial success. Plant: remove the length check and the 32769 case must fail.
- Negative: a program that cannot start still answers the one-byte `2` before any preface, and the client exits 69 without a kind 3 of 0.
- Positive: the 64-program limit still answers `4`; the framed service uses the same semaphore.
- A measurement is proposed, not claimed: the overhead of the framing on a 100 MiB stdout stream, compared with the raw service, on one host. No such measurement was run here.

#### Out of scope / limits
- No change to the raw `exec:` service, and no capability negotiation for it. A peer that wants the status asks for a service whose listener configured `exec-status:`.
- No argv from the client. The program and its arguments are the listener's configuration, so the allow list and the `exec:` rules keep deciding what may run. A client-chosen command line would be a new authorization surface.
- No streaming of a result after a reset. A reset kills the child; the status is lost and the client reports a failure.
- No Windows signal mapping. `podnet` is a Linux tool; on another system the status is the code the platform gives, and the signal case is documented as Unix-only.
- Not a general RPC layer. One service, one program, one status, which is the part of geminio's model that the exec service actually needs.

#### Evidence
- Observed: the source lines above say the stderr goes to the log and the status is used only for a warning. The dialer returns `Ok(())` after the copy loop (`src/cli/cmd/link/dial.rs:265-275`).
- Observed: the service answer is one byte and comes after `start`, so a start failure is already distinguishable (`src/cli/cmd/link/services.rs:350-363`).
- Source: the donor lines above. Inferred: a CI job over a link cannot see a failure today; that follows from the two observed facts and was not measured with a running CI job.
- Unverified: the framing overhead, and whether any existing consumer depends on stderr appearing in the listener's log. The second is a compatibility question for the owner, not a measurement.
- Not run: no PodUtils build or test was run for this issue. Nothing here claims a suite passes.
````

<a id="601"></a>

### #601: podnet forward has no name table for a client that cannot edit its hosts file

Opened 2026-11-16T16:16:59Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-404.

````markdown
- Mode: new issue
- Target: PodUtils/podnet

### Body

#### Summary
Give `podnet forward` a `--name NAME=HOST:PORT` table and an optional DNS door, so a client program that accepts only a hostname and one fixed port can reach several internal targets through one forward, without editing `/etc/hosts` and without a proxy setting.

`podnet forward` is the part of `podnet` that listens on local addresses and carries each connection through a chosen network to a fixed target, like `ssh -L`. Today every rule is a fixed pair: `-L LISTEN=HOST:PORT`. The listen side can already be any address, including `127.0.0.2:7000`, so one forward can publish many targets. What it cannot do is tell a client which of those addresses belongs to which **name**. A GUI client, a database driver or a containerized tool that takes `host:port` and nothing else must either resolve the name (a hosts file, or DNS) or use an IP.

The proposal is a name table and, when asked for, a small DNS server. Each `--name` takes the next address from `127.0.0.2` to `127.0.0.255` and expands to an existing rule. `--dns` answers the names in the table. The whole `127.0.0.0/8` block is loopback on Linux, so no interface has to be added.

#### Use case
A locked-down container runs an RDP client that accepts only `host:port`. The target is `win.internal:3389` on the corporate network, reachable only through the existing relay. The container's `/etc/hosts` is read-only and it has no proxy setting. Today the user must pass an IP, which the client cannot resolve to the right target.

With the table:

```sh
podnet forward --network relay \
  --alias-port 7000 \
  --name win.internal=win.internal:3389 \
  --name db.internal=db.internal:5432 \
  --dns 127.0.0.1:5353
```

The client is set to `win.internal:7000` and to the DNS server `127.0.0.1:5353`. The DNS door answers `win.internal` with `127.0.0.2`, the forward on `127.0.0.2:7000` sends each connection to `win.internal:3389` through the relay, and `db.internal` goes to `127.0.0.3:7000` and its own target. One saved port and one name per target, and no change to the client.

A second use is a shell that cannot read a private zone but can use `podnet`:

```sh
podnet forward --network relay --alias-port 7000 --name git.corp=git.corp:22 --dns 127.0.0.1:5353
# then: ssh -p 7000 git.corp
```

`--alias-port` is required for this, and the printed table gives the address for a hosts file when `--dns` is not used.

#### Donor mechanism
Source: https://github.com/threatexpert/gonc @ 390e310f5e0f9d81e1be4d31ade14217236cad09.

gonc is a Go network tool with a transparent proxy mode, `:tp`. Its client accepts a connection on a loopback address whose last octets encode the destination, and it forwards the connection to that destination through an upstream proxy. The destination lives in the name the client asked for, so a program that accepts only `host:port` needs no proxy setting.

- The magic domain defaults to `gonc.cc`, and `-magicdns` replaces it ([apps/tp.go:17](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/apps/tp.go#L17), [apps/nc.go:385](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/apps/nc.go#L385)). Setting `-magicdns 10.0.0.0` selects the local arithmetic mode below, with no public name server.
- The handler accepts a connection only from `127.0.0.0/8`, takes the destination from the connection's **local** address, ignores `127.0.0.1` itself, and refuses a peer outside that block ([apps/tp.go:85-110](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/apps/tp.go#L85-L110)).
- The encoding is arithmetic: `IsValidABC0IP` accepts a magic domain that is an IPv4 address ending in `.0` and keeps its first three octets; `ExtractBCDFrom127` turns `127.b.c.d` into `b` and the port `c*256+d` ([apps/tp.go:126-166](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/apps/tp.go#L126-L166)). With the magic domain `10.0.0.0`, `127.4.13.145` means `10.0.0.4:3473`.
- The public example is `10.0.0.1-3389.gonc.cc:3080` ([docs/guide/modules.md:165](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/docs/guide/modules.md#L165)). The public mode resolves through `ns.gonc.cc`, and the default `-allow private` keeps the target inside a private or loopback range ([apps/tp.go:41](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/apps/tp.go#L41), [docs/guide/modules.md:181](https://github.com/threatexpert/gonc/blob/390e310f5e0f9d81e1be4d31ade14217236cad09/docs/guide/modules.md#L181)).

Two parts of this do not carry over. The arithmetic is bounded only by the 32-bit space and unreadable at a glance; a table of at most 64 names is easier to audit, and the names are the ones the client already uses. The public `ns.gonc.cc` centralizes the mapping; a local DNS door keeps it in the process that already holds the forward.

#### Where it lands in PodUtils
PodUtils/podnet at commit b6c4ef77d8397ed614f2b01b0839073d76456152.

- A rule is `Rule { listen: ProxyListen, target: Target, udp: bool, via: Option<String> }` at `src/forwards.rs:19-28`, and `ProxyListen::parse` accepts any `SocketAddr`, including `127.0.0.2:7000`, with or without the `tcp://` prefix (`crates/podnet-netns/src/listen.rs:19-50`). So a per-name alias is an existing rule, not a new data path.
- `-L LISTEN=HOST:PORT` is parsed at `src/cli/cmd/forward.rs:100-135`, which binds and prints each listener. `docs/forward.md:8-21` documents the fixed pair, and states that a target name is resolved by the host's resolver or by the network (`docs/forward.md:33-38`).
- `--dns ADDR` is a forwarding door only: `serve_dns(addr, dial, upstream)` in `src/forwards/udp.rs:113-127`, re-exported at `src/forwards.rs:132`, and `--dns-upstream` in `docs/forward.md:17`. It forwards every query upstream and cannot answer a static name.
- The static table already exists in `crates/podnet-vnet/src/dns.rs`: `Resolver` at `:23`, `insert` at `:38`, `answers` at `:117`, `handle` at `:147`. It is a dependency of the main crate (`podnet/Cargo.toml:71`). Its `upstream` field is a virtual address for the vnet stack, so a host-level door reuses the table and `answers`, and owns its own upstream socket.
- Do not confuse this with `src/link_alias.rs`, which names live links (`MAX_NAMES = 64`), or with `src/link_door.rs`, the SOCKS5 and HTTP door at a link opener. Neither is a forward name table.
- The documentation to extend is `docs/forward.md:8-38`. The new test is `tests/forward_names.rs`.

#### Proposal
Add three flags to `podnet forward`. The first is the table, the second names the port every alias listens on, the third is the DNS door.

```text
// derived from gonc's name-encodes-destination (apps/tp.go:126-166),
// with an explicit table instead of an arithmetic address

podnet forward --network SPEC \
  --alias-port 7000 \
  --name win.internal=win.internal:3389 \
  --name db.internal=10.0.0.20:5432 \
  --dns 127.0.0.1:5353 [--dns-upstream 10.0.0.53:53]
```

- Each `--name NAME=HOST:PORT` takes the next free address from `127.0.0.2` to `127.0.0.255`, in the order given, and adds one rule:
  `Rule { listen: Tcp(127.0.0.N:alias_port), target: Target::new(HOST, PORT), udp: false, via: None }`.
  `127.0.0.1` is never used, so a forward that already listens there keeps working. The process's `--network` applies to the rule as it does to a `-L` rule.
- `--name` without `--alias-port` exits 64. `--alias-port 0` exits 64. A duplicate name exits 64. A name that is not a DNS name (letters, digits, hyphen and dots, each label 1 to 63 bytes) exits 64. More than 64 names exits 64. An alias that collides with a `-L` listen address exits 64 before any bind. The same target under two names is allowed.
- A name is lowercased and its trailing dot stripped, as `Resolver::insert` already does, so `WIN.internal` and `win.internal.` are one name.
- With `--dns ADDR`, the process serves UDP and TCP DNS on `ADDR`. A queries for a name in the table answer `127.0.0.N`; AAAA for a name in the table answers NODATA; an unknown name answers NXDOMAIN, or is forwarded to `--dns-upstream` when that is set. The table uses `podnet_vnet::dns::Resolver` for the entries and `answers`; the door's loop, its upstream socket and its TCP length prefix are new code in `src/forwards.rs`.
- Without `--dns`, the process prints one line for each name when it starts: `win.internal 127.0.0.2:7000 -> win.internal:3389`, so the user can put the same pair in a hosts file. The line goes to stdout, not to `tracing`, because it is the answer the user asked for.
- The existing guard `if args.local.is_empty() && args.dns.is_none()` (`src/cli/cmd/forward.rs:57`) becomes `&& names.is_empty()`, so a run with only `--name` and no `-L` is valid. The DNS door starts when `--dns` is given and either a name table or `--dns-upstream` exists; today it starts only with both `--dns` and `--dns-upstream`.
- The alias assignment is stable only within one run. A client must resolve the name again after a restart, or read the printed table again. This is stated in `docs/forward.md`.
- The `--name` rules are normal rules: `--run-for`, `--network` and the existing dial limits apply unchanged.

Rejected alternatives, with the reason:

- The arithmetic `127.b.c.d` encoding: a table of 64 readable names is bounded and auditable, and the client's names are the ones it already uses.
- One listener that dispatches on the destination IP: measured on Linux, an accepted socket's `local_addr()` is the destination address even when the listener is bound to `0.0.0.0`, so it is possible. It saves nothing over N loopback binds, which the kernel filters, and it would add a second access check in user space. Not proposed.
- UDP names: a UDP alias needs `IP_PKTINFO` to learn the destination address of each datagram. Out of scope.
- The public `ns.gonc.cc` service: a local door has no external dependency and no third party that learns the names.

#### Acceptance
- Positive: `--name a.pod=127.0.0.1:P1 --name b.pod=127.0.0.1:P2 --alias-port P3` starts two listeners, `a.pod` reaches the first echo server and `b.pod` the second. A connection to `127.0.0.2:P3` gets the first, `127.0.0.3:P3` the second.
- Positive: with `--dns`, an A query for `a.pod` answers `127.0.0.2`, AAAA answers NODATA, an unknown name answers NXDOMAIN, and with `--dns-upstream` the unknown name is forwarded and its answer returned.
- Positive: the startup table lists each name, its alias address and its target.
- Negative: `--name` without `--alias-port` exits 64; a duplicate name exits 64; 65 names exit 64; a name with a space or a slash exits 64.
- Negative: a connection to an unassigned alias in `127.0.0.9` is refused, because no listener is bound there.
- Plant: remove the per-name alias increment so both names take `127.0.0.2`, and the two-target integration test must fail on the second bind with an address in use, not pass by serving one target twice.
- Plant: make the DNS door answer every name with the first alias, and the `b.pod` test must fail.

#### Out of scope / limits
- No wildcard names and no per-name ports. One port for every name keeps the client configuration to one saved number.
- No `peer:FINGERPRINT/SERVICE` target in `--name`. That form needs a link and a service name, and `-L` already carries it.
- No dynamic add or remove. A name is fixed when the process starts.
- No UDP.
- No name that is not a DNS label. An internal name with an underscore is refused, because a client resolver will not ask for it.
- No claim that every GUI client honours a custom DNS server. The printed hosts-file table is the fallback, and it is the reason both are documented.
- Linux only, because the alias addresses live in `127.0.0.0/8`. Other systems loop back only `127.0.0.1` by default.

#### Evidence
- Observed: `ProxyListen::parse` returns `Tcp(addr)` for any parseable `SocketAddr` (`crates/podnet-netns/src/listen.rs:19-50`), so `127.0.0.2:7000` is already a valid listen address.
- Observed: a probe on Linux `6.12.116+deb13-amd64` with Python `3.13.5` bound a listener to `0.0.0.0:39951`, connected to `127.0.0.2:39951`, and the accepted socket's `local_addr()` was `127.0.0.2:39951`. The accepted peer was `127.0.0.1:48986`. That is the measurement behind the rejected single-listener alternative; the probe script is not part of the deliverable.
- Observed: `--dns` forwards only, and `Resolver` is a static table (`src/forwards/udp.rs:113-127`, `crates/podnet-vnet/src/dns.rs:23-27`, `:147-165`).
- Source: the donor lines above.
- Inferred: a GUI client that accepts a DNS server works unchanged. It was not tested with such a client.
- Unverified: whether any existing user depends on `--dns` answering every query upstream. The new behaviour is additive only when `--name` is present, so a run without `--name` is unchanged; state that in the documentation.
- Not run: no PodUtils build or test for this issue.
````

<a id="602"></a>

### #602: podnet router doors count bytes but cannot cap them

Opened 2026-11-16T16:17:00Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-405.

````markdown
- Mode: new issue
- Target: PodUtils/podnet

### Body

#### Summary
A router door in `podnet` reports flows, open flows and bytes. It has no rate, no quota, no period and no persistence. Add per-door `rate`, `quota`, `period` and `on_exhaust` to the door configuration, enforce them on the byte path, keep quota usage across a restart, and expose the new numbers in the status document and in the metrics.

`podnet route` (the router) is the part of `podnet` that accepts flows on local or unix listeners, called doors, and sends each flow through a chosen network or a group of networks. A door is `listen`, `via`, optional rules and an optional DNS door. Its counters live in `DoorStats` and are surfaced by `/ports` and the `podnet_route_door_*` metrics. `docs/router.md` states the rule: "The counters of a door start at 0 when it is added and go with it when it is removed." There is no limit of any kind.

This is not the same as the guest's `Shares` (`src/router/guest/share.rs:129`), which caps the number of flows per guest group. That is a count, not a byte rate or a byte total over a period.

#### Use case
A door carries traffic over a metered uplink: a 4G modem, a satellite link, or a relay plan billed by the gigabyte. Today the operator can watch `podnet_route_door_bytes_total` grow and has no way to stop it. One client that starts a backup or a video call can consume the month's allowance before anybody reads the counter.

With a quota the same door is bounded:

```yaml
doors:
  - listen: 127.0.0.1:1080
    via: metered
    rate: 5MB
    quota: 20GB
    period: month
    on_exhaust: refuse
```

The door serves up to 5 MB/s in each direction and 20 GB in total for the UTC month. When the total is reached, new flows are refused and the existing ones finish; `on_exhaust: close` would end them instead. The usage survives a router restart, so a restart does not hand out a second allowance.

A second use is fairness: `rate: 2MB` on one door keeps one client from starving the others on the same uplink, even when the total is unlimited.

#### Donor mechanism
Source: https://github.com/JohnWatsoon/WatTunnel @ 77a374660d45f398e5a36bccae7c48e2e6b15c2c.

WatTunnel is a Go tunnel tool that forwards TCP and UDP through a remote server. Its per-port limits are the model: a rate in each direction, a byte quota over a period, a token bucket, a hard stop at the quota, and usage persisted to a state file.

- A limit is `{Port, Rate, Quota, Period}`. `Rate` is bytes per second per direction, `Quota` is bytes up and down, `Period` is `day`, `week`, `month` or none ([cmd/wattun/ports.go:25-29](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L25-L29)).
- Period boundaries are computed from the local clock: midnight, Monday midnight, and midnight on the 1st ([cmd/wattun/ports.go:31-54](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L31-L54)).
- Sizes are decimal: `5MB`, `1.5GB`, `300k`, `1000`, with 1 MB = 1e6 bytes ([cmd/wattun/ports.go:57-80](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L57-L80)).
- `period` without `quota` is a parse error, and an unknown key is an error ([cmd/wattun/ports.go:83-123](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L83-L123)).
- The rate is a token bucket with a burst of `rate/10`, at least 32 KiB. TCP waits; UDP drops ([cmd/wattun/ports.go:128-180](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L128-L180)).
- Every chunk charges the quota and, at the limit, `kill()` closes every tracked connection ([cmd/wattun/ports.go:197-208](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L197-L208), [cmd/wattun/ports.go:235-244](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L235-L244)). A datagram is dropped when the quota is used up or the rate is exceeded ([cmd/wattun/ports.go:248-260](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L248-L260)).
- Usage is saved to a JSON file with a `.tmp` and a rename, every `-state-save` seconds and on shutdown ([cmd/wattun/ports.go:520-568](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L520-L568), [cmd/wattun/main.go:171-172](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/main.go#L171-L172)).
- The file is tied to the machine: `/etc/machine-id` or `/var/lib/dbus/machine-id`, and a file written on another machine is discarded ([cmd/wattun/ports.go:444-469](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L444-L469)).
- A reset is a loopback-only POST, `/quota/reset?port=N` ([cmd/wattun/ports.go:639-662](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L639-L662)).

One donor detail does not apply. WatTunnel hot-reloads limits, so bytes served while a port was unlimited are not charged when a quota appears later; the donor notes that gap itself ([cmd/wattun/ports.go:197-200](https://github.com/JohnWatsoon/WatTunnel/blob/77a374660d45f398e5a36bccae7c48e2e6b15c2c/cmd/wattun/ports.go#L197-L200)). A PodUtils door is created with its keys and `--add-door` adds a live door, so there is no unlimited period to forgive. The issue states this rather than copying the donor's rule.

#### Where it lands in PodUtils
PodUtils/podnet at commit b6c4ef77d8397ed614f2b01b0839073d76456152.

- `DoorConfig` is at `src/router.rs:206-224` with `#[serde(deny_unknown_fields)]`, so a new key is either accepted or a config error. The router's `state_dir` is at `src/router.rs:100`.
- `DoorStats` has exactly three atomics, `flows`, `open` and `bytes`, and `bytes` is both directions in one counter (`src/router/door_stats.rs:19-23`). `Counting` wraps the dial at `:63-119`; `CountedIo` counts reads, writes and vectored writes at `:111-176`; `CountedDatagrams` counts both directions at `:179-213`.
- The three metric rows are a fixed array (`src/router/metrics.rs:68-90`): `podnet_route_door_flows_total`, `podnet_route_door_open_flows`, `podnet_route_door_bytes_total`.
- A live door holds its stats and tasks in `Entry` (`src/router/live.rs:20-32`).
- `--add-door` parses a door from JSON or YAML and posts it to `/route/add-door` (`src/cli/cmd/route.rs:334-335`, `:374-384`; `src/router/control.rs:13`). The value has "the keys of a door of the file", so the new keys reach it without a new verb.
- `docs/router.md:303-306` states the reset-on-add rule; `docs/router.md:334-352` is the control table.
- There is no time crate in the manifest: `grep -E '^(chrono|time|jiff)' podnet/Cargo.toml` found nothing. Periods are handled without one, below.

#### Proposal
Add four keys to a door, all optional:

```yaml
doors:
  - listen: 127.0.0.1:1080
    via: metered
    rate: 5MB            # bytes/s per direction
    quota: 20GB          # bytes up+down, per period
    period: month        # day | week | month, UTC; needs quota
    on_exhaust: refuse   # close | refuse; default close
```

- `parse_size` takes decimal units (`5MB`, `1.5GB`, `300k`, `1000`), as the donor does. A bare number is bytes. An unknown suffix is exit 64.
- `period` without `quota` is exit 64. `quota` without `state_dir` is exit 64, because a quota that resets on every restart is not a cap. `on_exhaust` without `quota` is exit 64. An unknown key is already exit 64 through `deny_unknown_fields`.
- `rate` is a token bucket per direction with a burst of `max(rate/10, 32 KiB)`. TCP waits: `poll_read` and `poll_write` return `Pending` and store a `tokio::time::Sleep` that is polled so its waker is registered. The inner socket is not read or written while the bucket is empty, so the peer's window applies backpressure. UDP drops the datagram and increments `refused`.
- `quota` charges bytes in both directions, as the donor's `qused` does. At the limit, `on_exhaust: close` closes every tracked flow, which can truncate a response in flight, and `on_exhaust: refuse` refuses new flows and lets the existing ones finish. Default `close`.
- Periods are UTC. `day` is `secs / 86400` days since the epoch. `week` starts on Monday: `days - (days + 3) % 7`, because 1970-01-01 was a Thursday. `month` needs a civil date: a pair of functions of about 20 lines, `civil_from_days` and `days_from_civil`, with tests for 1970-01-01, 2024-02-29 and 2024-12-31. The donor uses the local clock; UTC is chosen to avoid a timezone database and to keep the state file unambiguous, and the documentation says so.
- State is one file per door under `state_dir/door-quota/` (created 0700), named by percent-encoding the listen text, so two doors cannot collide. The content is `{"machine": ..., "listen": ..., "period": "month", "start": <unix>, "used": <n>}`. Write a `.tmp` and rename. Save every 30 s and on stop; a crash loses at most 30 s. A file whose `machine` differs from `/etc/machine-id` or `/var/lib/dbus/machine-id` is discarded; when neither file is readable the check is skipped and one `tracing::debug!` says so.
- A re-added door with the same `listen` resumes the persisted usage of the current period. The counter rule in the documentation stays true for flows, open flows and bytes; the quota usage is the new exception, and the documentation says it.
- `--reset-quota LISTEN` is a new control verb. It sets `used` to 0 and keeps the current period start, persists the result, and answers with the door and its new `used`. It is gated by the existing control socket (0600 and its token), not by a new listener.
- Metrics gain `podnet_route_door_bytes_up_total`, `_bytes_down_total`, `_rate_limited_total`, `_quota_refused_total`, `_quota_used_bytes` (gauge) and `_quota_resets_at_seconds` (gauge). `DOOR_METRICS` becomes a slice instead of a fixed array of three. `podnet_route_door_bytes_total` stays and remains the sum of the two directions.
- `--status` door JSON gains `rate`, `quota`, `period`, `used`, `resets_at`, `rate_limited` and `quota_refused`.
- The byte path is `CountedIo::poll_read` and `poll_write` and `CountedDatagrams::poll_recv` and `try_send`; the limiter is consulted there, and `count` only records. The limiter lives beside `DoorStats`, is cloned into `Counting`, and is shared by every flow of the door. No other module learns about quotas.

#### Acceptance
- Unit: `parse_size("1.5GB") == 1_500_000_000`, `parse_size("300k") == 300_000`, `parse_size("1000") == 1000`, and `parse_size("5MiB")` is exit 64.
- Unit: `period` without `quota` exits 64; `quota` without `state_dir` exits 64; `on_exhaust` without `quota` exits 64.
- Unit: the UTC boundary for 2024-03-01T00:00:00Z starts a new day and a new month; 2024-12-31T23:59:59Z is still December; the Monday boundary for 2024-01-01 (a Monday) starts a week.
- Unit: a token bucket with a fake clock allows a burst, refuses the byte after it, and allows again after the refill time.
- Integration: a door with `quota: 1KiB period: day` carries 1 KiB, then the next write crosses the limit and the flow closes; `quota_refused_total` increments, and a restart with the same `state_dir` still refuses.
- Integration: the same door with `on_exhaust: refuse` lets the first flow finish 1 KiB and refuses the second with the answer the door already gives when it has no capacity.
- Plant: delete the state file and the restart must hand out a new allowance; that is the defect the persistence prevents, so the test asserts that the file exists after the first run and that removing it changes the outcome.
- Plant: remove the per-direction split so one counter charges both a read and a write twice, and the 1 KiB test must fail on the used value, not only on the refusal.
- Positive: a door with no quota and no rate behaves exactly as today, and `podnet_route_door_bytes_total` still counts.
- Positive: `podnet route --reset-quota 127.0.0.1:1080` sets `used` to 0 and the next flow passes.
- A throughput measurement under `rate: 1MB` is proposed, not claimed. No PodUtils build or benchmark was run for this issue.

#### Out of scope / limits
- No quota on `podnet forward`. It has no counters today; the same limiter could be reused later, and that is a separate change.
- No per-user or per-guest quota. The guest's `Shares` caps flows, and a byte quota per guest is a different table.
- No shared quota across doors. Two doors on the same uplink need two limits, or one limit each with half the total.
- No local time zone and no daylight saving. UTC only, stated in the documentation.
- No hot reload. A door is created with its quota; `--add-door` adds a live door and `--remove-door` removes one. Changing a quota means remove and add, which resumes the persisted usage.
- Linux only, as the rest of `podnet`.

#### Evidence
- Observed: `DoorStats` has `flows`, `open` and `bytes`, with `bytes` documented as "The bytes of TCP and UDP, both directions" (`src/router/door_stats.rs:19-23`, `:30-48`). There is no quota, rate, period or state read in the file.
- Observed: `docs/router.md:303-306` says the counters start at 0 when a door is added, and neither that page nor `DoorConfig` names a limit.
- Observed: the manifest has no `chrono`, `time` or `jiff` dependency, so the period code is written rather than delegated.
- Source: the donor lines above.
- Inferred: a restart resets the counters today; that follows from the in-memory `AtomicU64` fields and the absence of a state read. It was not measured with a running router.
- Unverified: the cost of the token bucket on the byte path. The donor reports none; no PodUtils measurement exists.
- Not run: no PodUtils build, test or benchmark for this issue.
````

<a id="609"></a>

### #609: podnet net proxy: a real target gets SOCKS5 success, then EOF

Opened 2026-11-17T12:45:59Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-433.

````markdown
Target: `podnet net proxy` (the SOCKS5 front door) and `podnet pod -x` through it.

## Problem

A SOCKS5 `CONNECT` to a real (non-virtual) target is answered with success (`0x00`), then the stream is closed without forwarding any bytes. A client sees a successful connect followed by EOF, and `podnet pod -x socks5h+unix:<proxy>` then hangs until its own timeout.

Reproduced on a host with no AF_INET bind (`EACCES`), direct TCP 443 and UDP 53/7844 working. A virtual address that nothing owns behaves correctly: `10.66.0.99:80` gets `0x04` after 5 s, as the docs describe. The virtual-forward path (`--forward 10.66.0.2:80=unix:/tmp/service.sock`) also works, so the stack and the SOCKS5 front end are alive; the real-egress path is the one that drops.

```python
import socket, struct
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(8)
s.connect('/tmp/np.sock')
s.sendall(b'\x05\x01\x00')
print('greet', s.recv(2).hex())
s.sendall(b'\x05\x01\x00\x01' + socket.inet_aton('140.82.112.6') + struct.pack('!H', 443))
print('reply', s.recv(10).hex())
print('next', s.recv(20).hex())
```

Observed:

```
greet 0500
reply 05010001000000000000
next
```

The same proxy through `podnet pod`:

```sh
podnet pod -x socks5h+unix:/tmp/np.sock -- curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://api.github.com/
```

Observed: `curl: (28) Connection timed out after 10001 milliseconds`.

## Change

Either forward the bytes to the real target (the process has working direct egress), or refuse the target with a SOCKS5 error (`0x04`/`0x05`) instead of claiming success. The docs say a closed virtual port gets `0x04` and an address that nothing owns gets `504` after 5 s; a real target should not be reported as connected and then dropped.

## Blocked by

Nothing.

## Acceptance

- A SOCKS5 probe to a real target gets either the target's bytes or a SOCKS5 error, never `0x00` followed by EOF.
- `podnet pod -x socks5h+unix:<net proxy> -- curl ...` returns 200 or fails fast, not a 10 s timeout.
- The virtual-forward control still returns the service's bytes.

## Use case

A host that cannot bind AF_INET uses `net proxy` as its only egress. A client that trusts the SOCKS5 reply believes the connection is up and then hangs on the first read; `pod -x` through the proxy is unusable for real targets.

## References

- #386 — `net proxy --forward`: the real dial goes straight to the socket, so the process proxy, NO_PROXY and the resolver chain never apply (closed).
- `docs/virtual-network.md` — the door's `0x04`/`504` behaviour.
- `docs/proxies.md` — the SOCKS5 front door.



Related: #610 and #611 — the pod-side symptoms of an upstream that answers success then closes, and of a reject rule that does the same.
````

<a id="610"></a>

### #610: podnet pod: a dead or refusing upstream proxy hangs the program instead of failing the connect

Opened 2026-11-17T12:46:02Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-430.

````markdown
Target: `podnet pod -x` on the seccomp backend.

## Problem

When the upstream proxy is missing or refuses the connection, the program's `connect()` is not failed. The local connection is accepted and then hangs until the program's own timeout. The warning even says the connect is refused, which is not what happens.

Reproduced on a host with no AF_INET bind and no netns (`unshare(CLONE_NEWNET)` EPERM), so `podnet pod` uses the seccomp backend. Direct TCP 443 works.

```sh
podnet pod -x socks5h+unix:/tmp/no-such-proxy.sock -- \
  curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://api.github.com/

podnet pod -x socks5h://127.0.0.1:9 -- \
  curl -sS -m 10 -o /dev/null -w '%{http_code}\n' https://api.github.com/
```

Observed in both cases:

```
podnet pod: warning: the upstream ... does not answer ...; the connect() of each connection of the program is refused
curl: (28) Connection timed out after 10000 milliseconds
```

The warning claims the connect is refused, but `curl` waits the full 10 s. With a working upstream (`podnet warp proxy` on a unix socket), the same command returns 200, so the pod and the seccomp backend can carry traffic; the failure is in propagating an upstream failure to the local socket.

## Change

The local `connect()` should fail immediately (for example `ECONNREFUSED`), or the local socket should be closed, so the program sees the upstream failure. The warning should not say "refused" when the connection is accepted.

## Blocked by

Nothing.

## Acceptance

- `podnet pod -x socks5h+unix:/tmp/no-such-proxy.sock -- curl -m 5 ...` exits with a connect error, not a timeout.
- `podnet pod -x socks5h://127.0.0.1:9 -- curl -m 5 ...` does the same.
- The warning matches the observed result.

## Use case

A program that has no short timeout hangs indefinitely when the upstream proxy is down. The warning contradicts the behaviour, which makes the failure hard to diagnose.

## References

- #302 — seccomp backend: `SO_ERROR` after a failed connect reports Success, so a non-blocking program cannot see the refusal (closed).
- #354, #355 — the pod rule language and the reject action (closed).
- `docs/pods.md` — the seccomp backend and the upstream chain.



Related: #609 (the net proxy that answers success then EOF) and #611 (the reject rule).
````

<a id="611"></a>

### #611: podnet pod: a reject rule returns a successful connect() and then hangs

Opened 2026-11-17T12:46:04Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-431.

````markdown
Target: `podnet pod -r ...=reject` on the seccomp backend.

## Problem

A `-r ...=reject` rule does not fail the program's `connect()` with `ECONNREFUSED` as the help says. The connect returns success (`0`), and the first read or write then hangs. `--default-action reject` does return `ECONNREFUSED`, so the two reject paths disagree.

Reproduced on a host with no AF_INET bind and no netns, so the seccomp backend is used.

```sh
cat > /tmp/conntest.py <<'PY'
import socket, time, sys
t = time.time()
s = socket.socket()
s.settimeout(5)
r = s.connect_ex((sys.argv[1], int(sys.argv[2])))
print('connect_ex', r, 'after', round(time.time() - t, 3))
PY

podnet pod -x socks5h+unix:/tmp/no.sock \
  -r 'cidr:140.82.0.0/16=reject' -- \
  python3 /tmp/conntest.py api.github.com 443
```

Observed:

```
connect_ex 0 after 0.001
```

The same probe with `--default-action reject`:

```sh
podnet pod -x socks5h+unix:/tmp/no.sock --default-action reject -- \
  python3 /tmp/conntest.py api.github.com 443
```

Observed:

```
connect_ex 111 after 0.001
```

`curl` under the reject rule then times out after 10 s instead of failing at connect.

## Change

The reject rule should fail the connect with `ECONNREFUSED` (111), as the help says: "connect fails with ECONNREFUSED (netns: a RST)". A policy that refuses a destination should not report a successful connection.

## Blocked by

Nothing. #302 is closed, but the same class of defect remains for the rule path.

## Acceptance

- `connect_ex` returns 111 for `-r ...=reject`.
- `curl` under the reject rule fails at connect, not after a 10 s timeout.
- `--default-action reject` keeps returning 111.

## Use case

A client believes the connection is established and then hangs. A reject rule is not enforced at connect time, which is the point of the rule. The two reject paths behave differently.

## References

- #302 — seccomp backend: `SO_ERROR` after a failed connect reports Success (closed).
- #354, #355 — the pod rule language and the reject action (closed).
- `docs/pods.md` — the rule language and the reject action.



Related: #609 and #610 — the same success-then-hang symptom from the net proxy and from a dead upstream.
````

<a id="612"></a>

### #612: podnet expose: --detach after -- is ignored and the command runs in the foreground

Opened 2026-11-17T12:46:07Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-435.

````markdown
Target: `podnet expose` argument forwarding.

## Problem

`podnet expose` documents `[ARGS]...` as "More arguments for the command that runs (after --): for example --detach". Passing `-- --detach` does not detach: the command stays in the foreground, prints the tunnel's ready line, and never returns. The same happens with `--via tunnel` and `--via switch`.

```sh
timeout 30 podnet expose unix:/tmp/service.sock -- \
  --detach --name qa-ex-tun
```

Observed: the command prints the public URL and keeps running; `timeout` kills it with 124. `podnet ps` shows no `qa-ex-tun` instance.

```sh
timeout 20 podnet expose unix:/tmp/service.sock --via switch --as 10.66.0.2:8080 -- \
  --detach --name qa-ex-sw
```

Observed: `podnet: forward ...`, `podnet: proxy ...`, then it keeps running; `timeout` kills it with 124. `podnet ps` shows no `qa-ex-sw` instance.

`podnet tunnel ... --detach` and `podnet net proxy ... --detach` work when called directly, so the flags themselves are fine; the `expose` argument forwarding is what drops them.

## Change

The trailing `--detach` should reach the command that `expose` runs, so the command prints the detached JSON document and exits 0, and `podnet ps` shows the instance. The help explicitly gives `--detach` as the example.

## Blocked by

Nothing.

## Acceptance

- `podnet expose ... -- --detach --name X` exits 0 and `podnet ps` shows X.
- The same for `--via switch` and `--via relay`.
- The foreground form still works when `--detach` is not given.

## Use case

`expose` cannot be used from a script or a CI job with `--detach`, which is the main reason to use it. The process is killed when the shell or the job ends, so the published service disappears.

## References

- #119 — Tunnel/serve/share/relay pass (closed).
- #402 — detach: a detached child that starts another detached instance inherits `PODNET_DETACH_SUPERVISED` (closed).
- `docs/forward.md` — `expose`.
````

<a id="613"></a>

### #613: podnet link dial: stdin EOF closes the whole stream instead of half-closing

Opened 2026-11-17T12:46:10Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-434.

````markdown
Target: `podnet link dial` stream copy.

## Problem

`podnet link dial` copies stdin and stdout over one stream, but when stdin reaches EOF it closes the whole stream instead of half-closing the write side. A finite request piped into it is sent, the peer answers, and the answer is lost because the dialer has already closed the link.

Reproduced with a listener that forwards to an HTTP service on a unix socket:

```sh
podnet link listen /tmp/link.sock --allow /tmp/allow.txt \
  --to unix:/tmp/http-service.sock

printf 'GET / HTTP/1.0\r\nHost: x\r\n\r\n' | \
  podnet link dial /tmp/link.sock --peer <fingerprint>
```

Observed: no response. The dialer logs `the link is closed`; the listener logs `the peer closed the link`.

Keep stdin open for a few seconds:

```sh
{ printf 'GET / HTTP/1.0\r\nHost: x\r\n\r\n'; sleep 5; } | \
  podnet link dial /tmp/link.sock --peer <fingerprint>
```

Observed: the HTTP response arrives normally. The same pattern works with `podnet connect --stdio` and `podnet relay connect`, so the link is the odd one out.

## Change

On stdin EOF, the dialer should half-close its write side and keep reading until the peer closes. That is the usual behaviour of a stream proxy and the only way a one-shot request can receive its answer.

## Blocked by

Nothing.

## Acceptance

- `printf 'GET ...' | podnet link dial ...` returns the HTTP response.
- A client that sends a request and closes stdin sees the answer.
- The listener's `--to` target is unchanged.

## Use case

The natural `printf request | podnet link dial ...` pattern loses the response. Any client that sends a request and closes stdin (a script, a one-shot tool) sees an empty answer.

## References

- #600 — podnet link: an exec service never tells the peer how the program ended (closed).
- `docs/link.md` — the stream copy and the services.
````

<a id="614"></a>

### #614: podnet git init: an existing bare repository is reported as "not a repository"

Opened 2026-11-17T12:46:12Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-424.

````markdown
Target: `podnet git init`.

## Problem

`podnet git init NAME` is not idempotent. On a second run it says the path exists and is not a repository, even though `NAME.git` is a valid bare repository. The check looks at `NAME` instead of `NAME.git`.

```sh
mkdir -p gitroot
podnet git init demo --root gitroot
podnet git init demo --root gitroot
```

Observed on the second run:

```
podnet: git init demo: the path "demo" exists and is not a repository
[exit 64]
```

The repository is valid:

```sh
git --git-dir=gitroot/demo.git rev-parse --is-bare-repository
# true
```

`podnet git init demo.git --root gitroot` gives the same message for `demo.git`. `podnet git urls` lists `demo.git` correctly, so the repository is usable; only `init` is confused.

## Change

Either the command is idempotent (prints the existing repository and exits 0), or it says that the repository already exists. It should not claim that a valid bare repository is not a repository.

## Blocked by

Nothing.

## Acceptance

- A second `podnet git init demo --root gitroot` exits 0 or says "already exists".
- `git --git-dir=gitroot/demo.git rev-parse --is-bare-repository` still returns true.
- A new name still creates a repository.

## Use case

A setup script that runs `git init` twice fails on the second run. The error names the wrong path (`demo` instead of `demo.git`), which sends the user looking for a file that does not exist.

## References

- #453 — COORD-035: a new shared crate pod-git (closed).
- `docs/serve.md` — git hosting.
````

<a id="615"></a>

### #615: podnet warp ssh-config: the printed GIT_SSH_COMMAND is over-escaped and not copy-pasteable

Opened 2026-11-17T12:46:15Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-425.

````markdown
Target: `podnet warp ssh-config` output.

## Problem

`podnet warp ssh-config` prints a `GIT_SSH_COMMAND` line with too many layers of shell quoting. Copying the value and evaluating it leaves literal `'\''` sequences inside the `ProxyCommand`, so git over SSH through WARP does not work.

```sh
podnet warp ssh-config
```

Observed (the last line):

```
# export GIT_SSH_COMMAND='ssh -o '\''ProxyCommand='\''\'\'''\''/workspace/podnet-qa/bin/podnet'\''\'\'''\'' warp nc %h %p'\'''
```

Evaluate the value:

```sh
LINE=$(podnet warp ssh-config | sed 's/^# export GIT_SSH_COMMAND=//')
eval "export GIT_SSH_COMMAND=$LINE"
printf '%s\n' "$GIT_SSH_COMMAND"
```

Observed:

```
ssh -o 'ProxyCommand='\''/workspace/podnet-qa/bin/podnet'\'' warp nc %h %p'
```

The `ProxyCommand` argument contains literal backslash-quote text. The `Host *` block above it is correct, so users who use the SSH config file are fine; only the `GIT_SSH_COMMAND` shortcut is broken.

## Change

Print a value that can be copied as-is, for example:

```sh
export GIT_SSH_COMMAND="ssh -o 'ProxyCommand=/workspace/podnet-qa/bin/podnet warp nc %h %p'"
```

or the equivalent with the quoting done once.

## Blocked by

Nothing.

## Acceptance

- `eval "$(podnet warp ssh-config | ...)"` yields `ssh -o 'ProxyCommand=/path/podnet warp nc %h %p'`.
- `git ls-remote` over SSH through WARP works with that value.
- `--write` still writes the correct block.

## Use case

The documented git-over-SSH path through WARP fails with a malformed `ProxyCommand`. The line is a comment, so the failure is silent until git is run.

## References

- #411 — warp ssh-config: the printed block does not quote the binary path, while --write does (closed).
- #85 — warp nc for SSH ProxyCommand and git over SSH (closed).
- `docs/warp.md` — `warp ssh-config`.
````

<a id="616"></a>

### #616: CLI usage errors suggest "podnet update --check" instead of naming the syntax error

Opened 2026-11-17T12:46:17Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-436.

````markdown
Target: The CLI error hint.

## Problem

When a command line has a plain syntax error (an unexpected value, an unknown flag, or an extra positional argument), podnet prints the correct clap error and then adds:

```
podnet 0.4.0-beta.15 does not know '<token>'; a newer release can: podnet update --check
```

That hint is wrong for a syntax error. It tells the user to upgrade when the real fix is to change the command line, and it sends testers looking for a release that does not exist.

```sh
podnet serve www --upload --pin 123456
podnet relay node <pair> --json
podnet wg serve /tmp/wg.conf
podnet warp forward 127.0.0.1:18080=api.github.com:443
podnet bench --requests 3 https://api.github.com/
```

Example output for the first:

```
error: unexpected argument '123456' found

Usage: podnet serve [OPTIONS] [DIR]

For more information, try '--help'.
podnet 0.4.0-beta.15 does not know '123456'; a newer release can: podnet update --check
```

The same extra line appears for `--json` on `relay node`, for a positional argument on `wg serve`, and for `--requests` on `bench`.

## Change

For a syntax error, no update hint. The clap error already names the problem. If a hint is useful, it should name the correct flag or the correct form (for example "`--pin` takes no value" or "`wg serve` takes `--config FILE`").

## Blocked by

Nothing.

## Acceptance

- `podnet serve --pin 123456` prints the clap error and no update hint.
- `podnet wg serve /tmp/wg.conf` says "use --config FILE".
- A genuinely unknown subcommand still gets a useful hint.

## Use case

Users are told to upgrade for a typo, which wastes time and can install an unrelated release. The hint is especially confusing for a flag that exists on another subcommand (`--json` on `relay node`) or for a value that is valid elsewhere (`direct` for `--egress` but not for `-x`).

## References

- `docs/cli.md` — the manual, JSON help and exit codes.



Related: #621 — the same update hint appears for `-x direct`.
````

<a id="617"></a>

### #617: One-shot commands print the "runs in the foreground" warning

Opened 2026-11-17T12:46:21Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-437.

````markdown
Target: `podnet serve --hash-password` and the `--check` modes.

## Problem

Commands that exit immediately still print the INFO line:

```
podnet: podnet <command> runs in the foreground until a stop signal, and no terminal is attached: add --detach to run it in the background (podnet ps, podnet stop), or --run-for SECS
```

For `podnet serve --hash-password` this is not just noise: the hash is on stdout and the warning is on stderr, so a user who captures both (`2>&1`) gets a corrupted hash. For `--check` the warning is irrelevant because the command is about to exit.

```sh
HASH=$(printf 'secret\n' | podnet serve --hash-password 2>&1)
printf '%s\n' "$HASH"
```

Observed: the first line is the foreground warning, the second is the hash. A users file built from `$HASH` is rejected with:

```
podnet: --users: /tmp/users: line 1: a hash has the form pbkdf2-sha256$ITERATIONS$SALT$KEY
```

The same warning appears for:

```sh
podnet tunnel --hello-world --check
podnet serve www --check
podnet demo --check
```

## Change

No foreground warning for a command that does not run in the foreground: `--hash-password` prints only the hash, and `--check` prints only the check result. The warning should be limited to commands that actually stay up.

## Blocked by

Nothing.

## Acceptance

- `podnet serve --hash-password 2>&1` prints only the hash.
- `podnet tunnel --hello-world --check` prints only the check.
- `podnet serve` without `--check` still prints the warning when no terminal is attached.

## Use case

`2>&1` corrupts the hash, which is a realistic way to capture a command's output. `--check` output is noisier than it needs to be, and the warning is misleading (the command is not going to run).

## References

- `docs/cli.md` — the manual and the global flags.
- `docs/background.md` — `--detach` and the foreground warning.



Related: #622 — the other output nits.
````

<a id="618"></a>

### #618: podnet serve --pin: the client unlock flow is not documented

Opened 2026-11-17T12:46:24Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-426.

````markdown
Target: The docs for `podnet serve --pin` and `podnet share --password`.

## Problem

`podnet serve --pin` locks the files with a 6-digit PIN, but the docs do not say how a client sends the PIN. The manual only says "as `share --password` does". A user with `curl` has to read the HTML of the lock page to discover the `POST /__podnet/unlock` form and the `podnet_pin` cookie.

```sh
podnet serve www --upload --pin --detach --name qa-pin --json
```

The ready document gives a URL and a `pin`. A plain `GET` returns the lock page. These do not work:

```sh
curl -u ":$PIN" "$URL/"                 # 200 lock page, not the file
curl -H "X-Podnet-Pin: $PIN" "$URL/"    # 200 lock page
curl -X PUT -u ":$PIN" --data-binary @- "$URL/file"   # 403
curl -X PUT -H "X-Podnet-Pin: $PIN" --data-binary @- "$URL/file"  # 403
```

The working flow is only visible in the HTML:

```sh
curl -c /tmp/cj -d "password=$PIN&next=/" "$ORIGIN/__podnet/unlock"
curl -b /tmp/cj "$URL/"
curl -b /tmp/cj -X PUT --data-binary @- "$URL/file"
```

The unlock answers `303` with `Set-Cookie: podnet_pin=...; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=86400`.

## Change

Document the unlock endpoint, the form fields (`password`, `next`), the cookie name, and a `curl` example. Say that the PIN is a session cookie, not HTTP Basic and not a header.

## Blocked by

Nothing.

## Acceptance

- A user can unlock a `serve --pin` instance with `curl` from the docs alone.
- The same example works for `share --password`.
- The lock page still works in a browser.

## Use case

A user who is not using a browser cannot use `--pin` without reverse-engineering the lock page. The obvious attempts (Basic auth, a header, a query parameter) all fail with a lock page or 403, which looks like a bug.

## References

- #204 — share --mode proxy has no --unix origin, so the PIN gate is unusable on a host that cannot bind AF_INET (closed).
- `docs/serve.md` — users, roles and a PIN.
- `docs/serve.md` — uploads.
````

<a id="619"></a>

### #619: podnet route: clarify which state directory holds router-usage.json

Opened 2026-11-17T12:46:26Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-427.

````markdown
Target: The docs for `podnet route` quota usage.

## Problem

The router docs say the quota usage of a door is in `router-usage.json` "of the state directory". The router config also has a `state_dir` key. On this host the file is written to the global podnet state directory, not to the configured `state_dir`, so an operator who looks in `state_dir` finds nothing.

```yaml
# router-quota.yml
networks:
  home: direct
groups:
  egress: home*1
control: unix:/tmp/router.ctl
state_dir: /tmp/router-state
doors:
  - listen: unix:/tmp/router.sock
    via: egress
    quota: 1KB
    period: day
    on_exhaust: refuse
```

```sh
rm -rf /tmp/router-state && mkdir -p /tmp/router-state
podnet route --config router-quota.yml --detach --name qa-rq
# send some bytes through the door, then stop
podnet stop qa-rq
find /tmp/router-state -type f
```

Observed: `/tmp/router-state` is empty. The usage file is at:

```
/state/home/.local/state/podnet/router-usage.json
```

with content like:

```json
{"unix:/tmp/router.sock":{"period_start":1794873600,"used":8850}}
```

A fresh router with an empty `state_dir` still reads the old usage from the global file, so the quota is already exhausted at start. The usage is written after a short delay at shutdown, so an immediate `find` can miss it; the location is the issue, not the timing.

## Change

Name the exact directory (the global podnet state directory, or `PODNET_STATE_DIR`), or honor `state_dir` for `router-usage.json` as well. The current wording makes both readings plausible.

## Blocked by

Nothing.

## Acceptance

- The docs name the exact path of `router-usage.json`.
- A fresh `state_dir` either resets the usage or is documented as not resetting it.
- The quota still persists across a restart in the same period.

## Use case

An operator who backs up or clears `state_dir` does not reset the quota. A test that starts with a fresh `state_dir` still sees the previous run's usage, which is surprising. The file is easy to miss, so a quota that is "stuck" looks like a bug.

## References

- #602 — podnet router doors count bytes but cannot cap them (closed).
- `docs/router.md` — the file and the door limits.
````

<a id="620"></a>

### #620: Release binary: all network link carriers are off (only unix and memory)

Opened 2026-11-17T12:46:29Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-428.

````markdown
Target: The release build of v0.4.0-beta.15.

## Problem

The official `podnet-x86_64-unknown-linux-musl` binary of v0.4.0-beta.15 is built without the network link carriers. `podnet components --json` reports `tcp`, `ws`, `h2`, `quic`, `udp`, `poll`, `dns`, `s3`, `icmp`, `ss`, `trojan` and `c-abi` as not built, and `podnet link carriers` lists only `unix` and `memory` as available.

```sh
podnet components --json | python3 -c '
import json,sys
d=json.load(sys.stdin)
print("available:", [c["name"] for c in d["components"] if c.get("available")])
print("features:", [(f["name"], f["built"]) for f in d["features"]])
'
```

Observed:

```
available: ['unix', 'memory']
features: [('tcp', False), ('ws', False), ('h2', False), ('quic', False), ('udp', False), ('poll', False), ('dns', False), ('s3', False), ('icmp', False), ('ss', False), ('trojan', False), ('c-abi', False)]
```

`podnet link carriers` shows the same: `unix` and `memory` available, every other carrier "not built: the feature ... is off (build with --features ...)".

A custom build with `--features tcp` was made from the v0.4.0-beta.15 tag. It reports the tcp carrier as `unavailable: the tcp carrier: TCP sockets on the loopback: Permission denied (os error 13)` (the host's bind restriction), not "not built", so the feature compiles; the release binary is the one that omits it.

## Change

Either the release binary includes the network carriers that the `link` command advertises, or the release notes say that this binary is a minimal build and that `link` over TCP/WS/H2/QUIC/UDP needs a rebuild. The current release notes only say "Each binary is static (musl). It needs no C library on the host."

## Blocked by

Nothing; the carriers build with `--features tcp` (verified).

## Acceptance

- `podnet link carriers` in the release shows `tcp`, `ws`, `h2`, `quic` and `udp` available, or the release notes say they are not.
- `podnet components --json` matches the release notes.
- A `link` over a network carrier can be attempted on a host that can bind.

## Use case

A user who downloads the release cannot use `podnet link` over a network carrier; only a unix socket or the in-process memory carrier works. The `link` help and the release notes suggest a network link is available, so the limitation is discovered only after the download.

## References

- #467 — link: stream carriers and availability (E1) (closed).
- #513 — COORD-057: podnet starts the network carriers of the link: TCP with TLS first (closed).
- #469 — link: DNS stream, ICMP, WireGuard and NAT traversal carriers (E3) (open).
- `docs/build.md` — the build features.
````

<a id="621"></a>

### #621: podnet pod -x direct: a false "upstream :0" warning, and -x does not accept direct

Opened 2026-11-17T12:46:31Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-432.

````markdown
Target: `podnet pod -x` spec parsing.

## Problem

`podnet pod -x direct` is accepted, prints a warning that the upstream `:0` does not answer and that "the connect() of each connection of the program is refused", and then the program works normally (HTTP 200). The warning is false. The help for `-x` lists only proxy URLs, while `--egress` accepts `direct`, so `-x direct` is a natural mistake.

```sh
podnet pod -x direct -- \
  curl -sS -m 20 -o /dev/null -w '%{http_code}\n' https://api.github.com/
```

Observed:

```
podnet pod: warning: the upstream :0 does not answer (failed to lookup address information: Name does not resolve); the connect() of each connection of the program is refused
podnet pod: warning: this host refuses writes to the memory of the program; ...
200
```

The same warning appears with `podnet pod --map api.github.com=140.82.112.6 -x direct -- ...`.

## Change

Either `-x direct` is a valid way to say "no proxy" (as `--egress direct` is), or it is rejected with a clear message. In neither case should the tool warn that every connection is refused while the connection succeeds.

## Blocked by

Nothing.

## Acceptance

- `podnet pod -x direct -- curl ...` either works with no warning or fails with a clear message.
- `podnet pod -x socks5h+unix:/tmp/proxy.sock` keeps its current behaviour.
- The `:0` internal detail is not shown to the user.

## Use case

The warning contradicts the result, which makes a successful run look broken. Users who know `--egress direct` will try `-x direct` and get a confusing warning.

## References

- #354, #355 — the pod rule language and the reject action (closed).
- `docs/pods.md` — the upstream chain and `--egress`.



Related: #616 — the same CLI update hint.
````

<a id="622"></a>

### #622: Minor output nits: duplicate headers, double spaces, missing schema, duplicated error

Opened 2026-11-17T12:46:34Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-429.

````markdown
Target: Output formatting across `serve`, `stop`, `link close`, `relay stop`, `net shim`, `send`, `receive` and `relay pair`.

## Problem

A collection of small output issues found while exercising the release. None of them blocks a workflow, but they add noise for scripts and for people reading logs.

1. `podnet serve` sends `x-robots-tag: none` twice on every response (index, file, listing, tar).
2. Double spaces in stop/close messages: `podnet: stopped  qa-serve`, `podnet: stopped  qa-link`, `podnet: relay    stopped the node instance qa-rnode`.
3. `podnet net shim` prints `podnet: origin   Compiled` (extra spaces).
4. `send`/`receive`/`relay pair` JSON has no `"schema": 1`, unlike most other JSON documents.
5. The `net passwd-shim` docs say "ssh-keygen exits 0 and writes no key"; on this host it exits 255 with `No user exists for uid 966` and writes no key. The shim still fixes it.

## Change

Fix the nits: one `x-robots-tag`, single spaces, `schema` in the JSON events, and the passwd-shim wording.

## Blocked by

Nothing.

## Acceptance

- `podnet serve` responses carry one `x-robots-tag`.
- `podnet stop` prints `stopped NAME`.
- `send`/`receive`/`relay pair` JSON includes `"schema": 1`.

## Use case

Cosmetic and scripting noise. The duplicate header and the missing schema are the most likely to matter to a tool that parses responses.

## References

- #119 — Tunnel/serve/share/relay pass (closed).
- #285 — autostart: --from drops the secrets that --detach moved out of argv (closed).
- `docs/serve.md`, `docs/background.md`, `docs/link.md`.

Related: #617 — the foreground warning on one-shot commands. #634 — the link address grammar (the `link listen tcp://` item moved there). #635 — the duplicated error text (the WARP license item moved there). #640 — the autostart exit status (the autostart item moved there).
````

<a id="623"></a>

### #623: podnet exit: --stdio is the only mode, so make it the default

Opened 2026-11-17T12:54:08Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-438.

````markdown
Target: `podnet exit`.

## Problem

`podnet exit` is a SOCKS5 exit on stdin and stdout. `--stdio` is the only mode, but it is a required flag: without it the command exits 64 with `podnet: give --stdio`. The flag adds nothing; the command has no listener and no other mode.

```sh
printf '' | podnet exit
# podnet: give --stdio
# exit 64
```

The help says "A SOCKS5 exit on stdin and stdout, with no listener", so the default is already clear.

## Change

Make `--stdio` the default (and keep the flag as a no-op for compatibility), or remove the flag and update the help. A user who runs `podnet exit` should get the SOCKS5 session, not a usage error.

## Blocked by

Nothing.

## Acceptance

- `printf '' | podnet exit` starts the SOCKS5 session and exits 0 at EOF.
- `podnet exit --stdio` keeps working.
- The help no longer presents `--stdio` as a required choice.

## Use case

The command is only useful in a pipe, and the flag is pure friction. A script that writes `podnet exit` has to discover the flag from the error.

## References

- `docs/proxies.md` — the SOCKS5 exit on stdin and stdout.
- `podnet exit --help`.
````

<a id="624"></a>

### #624: podnet autostart run: --dir is required, but the default is already known

Opened 2026-11-17T12:54:11Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-439.

````markdown
Target: `podnet autostart run`.

## Problem

`podnet autostart run NAME` requires `--dir`, even though the directory is the state directory's `autostart` subdirectory and `autostart add` already writes the full path into the unit/crontab line. A user who runs the command by hand gets a usage error.

```sh
podnet autostart run qa-tick
# error: the following required arguments were not provided:
#   --dir <DIR>
# exit 64
```

The help for `--dir` says "The directory of the entries (`<state>/autostart`)".

## Change

Default `--dir` to `<state>/autostart` (the same directory `autostart add` uses), and keep the flag for an explicit override.

## Blocked by

Nothing.

## Acceptance

- `podnet autostart run NAME` works with no `--dir` when the entry is in the default directory.
- `--dir DIR` still overrides it.
- The unit/crontab line still passes `--dir` explicitly.

## Use case

A user who wants to run an entry by hand has to copy the `--dir` from the unit or the crontab. The default is already known to the tool.

## References

- #622 — the `autostart add` exit-status nit.
- #285 — autostart: --from drops the secrets that --detach moved out of argv (closed).
- `docs/background.md` — autostart.



Related: #622 (the autostart add exit-status nit) and #630 (autostart list --json / add --manual).
````

<a id="625"></a>

### #625: podnet forward --name: --alias-port is required, but the target port is already in the name

Opened 2026-11-17T12:54:14Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-440.

````markdown
Target: `podnet forward --name`.

## Problem

`podnet forward --name web=api.github.com:443` requires `--alias-port`, even though the target port is already in the `NAME=HOST:PORT` value. The error is a usage error, not a hint.

```sh
podnet forward --name web=api.github.com:443 --run-for 2
# error: the following required arguments were not provided:
#   --alias-port <PORT>
# exit 64
```

The help says `--alias-port <PORT>` is "The port of the listeners of --name", but does not say it is required.

## Change

Default `--alias-port` to the target port of the name (or to 443/80 when the target has no port), and keep the flag for an explicit override. If a single alias port is needed for several names with different target ports, say so in the error.

## Blocked by

Nothing.

## Acceptance

- `podnet forward --name web=api.github.com:443 --run-for 2` starts a listener on 127.0.0.2:443 (or the documented default) with no `--alias-port`.
- `--alias-port 8443` still overrides it.
- Several names with different target ports either work or get a clear error.

## Use case

The name already carries the target port, so asking for the same port again is friction. A user who wants a quick name table has to read the error to discover the flag.

## References

- #601 — podnet forward has no name table for a client that cannot edit its hosts file (closed).
- `docs/forward.md` — `--name` and `--alias-port`.
````

<a id="626"></a>

### #626: podnet warp env: print a unix-socket proxy when the TCP listener is absent

Opened 2026-11-17T12:54:16Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-441.

````markdown
Target: `podnet warp env` on a host that refuses the TCP listener.

## Problem

`podnet warp up` falls back to a unix socket when the host refuses its TCP listener. `podnet warp env` then exits 69 with no output:

```
podnet: warp env: the TCP listener of podnet warp up did not start, so there are no proxy variables; use: podnet warp exec -- CMD
```

The unix socket is a valid SOCKS5 proxy for podnet-aware tools (`podnet pod -x socks5://unix:...`), and `warp up` prints that command. `warp env` does not offer it, so `eval "$(podnet warp env)"` cannot set up a podnet-aware shell on the host class that needs the fallback most.

## Change

When the TCP listener is absent but the unix socket is up, print a `PODNET_PROXY=socks5h+unix:<path>` (and the matching `ALL_PROXY`/`HTTPS_PROXY` if they are safe) or add a `--unix` mode that prints it. Keep the exit 69 only when there is no proxy at all.

## Blocked by

Nothing.

## Acceptance

- On a host that refuses the TCP listener, `podnet warp env` prints a unix-socket proxy value and exits 0.
- `eval "$(podnet warp env)"` then lets `podnet pod` use the proxy.
- A host with no WARP proxy still exits 69.

## Use case

The host class that needs the unix fallback is exactly the one where `warp env` gives nothing. A user has to copy the `podnet pod -x socks5://unix:...` line from the `warp up` output.

## References

- #119 — Tunnel/serve/share/relay pass (closed).
- `docs/warp.md` — `warp up`, `warp env` and the unix fallback.
````

<a id="627"></a>

### #627: podnet warp scan: the hint names `podnet warp --masque-endpoint`, which is not a command

Opened 2026-11-17T12:54:19Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-442.

````markdown
Target: `podnet warp scan` output.

## Problem

When `warp scan` finds a working front door, it prints a hint:

```
use         podnet warp --masque-endpoint 162.159.198.2:443 ...
```

`podnet warp` requires a subcommand, so that line is not runnable:

```sh
podnet warp --masque-endpoint 162.159.198.2:443
# error: 'podnet warp' requires a subcommand but one was not provided
# exit 64
```

The flag exists on `warp scan`, `warp probe`, `warp up`, `warp proxy`, `warp run` and others, but not on `warp` itself.

## Change

Print a complete command, for example `podnet warp probe --masque-endpoint 162.159.198.2:443` or `podnet warp up --masque-endpoint ...`, or say which subcommand the flag belongs to.

## Blocked by

Nothing.

## Acceptance

- The hint is a command that runs as printed.
- `podnet warp scan --masque-endpoint ...` still works.
- The hint names the subcommand it is for.

## Use case

A user copies the hint and gets a usage error. The hint is the one place that tells the user what to do with the scan result.

## References

- #616 — CLI usage errors suggest `podnet update --check`.
- `docs/warp.md` — `warp scan` and `--masque-endpoint`.



Related: #616 (the CLI update hint).
````

<a id="628"></a>

### #628: podnet serve --pin: the ready document and the text output do not say how to unlock

Opened 2026-11-17T12:54:21Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-443.

````markdown
Target: `podnet serve --pin` and `podnet share --password`.

## Problem

`podnet serve --pin` prints the PIN, but neither the ready document nor the text output gives the unlock URL or the form fields. The lock page has the form, but a user with `curl` has to fetch the page and read the HTML.

```sh
podnet serve www --local unix:/tmp/up.sock --pin --run-for 3
# podnet: serve  www  on unix:/tmp/up.sock  (local, no tunnel)
# podnet: PIN    <removed>
```

The `--json` ready document has `pin` but no `unlock` key:

```json
{"dir":"/tmp/updir","event":"ready","listen":"unix:/tmp/up.sock","pin":"<removed>",...}
```

The working flow is `POST /__podnet/unlock` with `password` and `next`, then the `podnet_pin` cookie. `share --password` has the same gap.

## Change

Add an `unlock` URL (or the path `/__podnet/unlock`) to the ready document, and print a one-line instruction in the text output: "open URL and enter PIN" or a `curl` example. Document the form fields and the cookie in the same place.

## Blocked by

Nothing.

## Acceptance

- The `serve --pin` ready document has an `unlock` key.
- The text output says how to unlock.
- `share --password` does the same.
- The lock page still works in a browser.

## Use case

A user who is not using a browser cannot use `--pin` without reverse-engineering the lock page. The obvious attempts (Basic auth, a header, a query parameter) all fail with a lock page or 403.

## References

- #618 — podnet serve --pin: the client unlock flow is not documented.
- #204 — share --mode proxy has no --unix origin (closed).
- `docs/serve.md` — users, roles and a PIN.



Related: #618 (the serve --pin unlock flow docs).
````

<a id="629"></a>

### #629: podnet serve --list --tar: the listing has no tar link

Opened 2026-11-17T12:54:24Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-444.

````markdown
Target: `podnet serve --list --tar`.

## Problem

With `--list --tar`, a directory listing is shown, and `GET /PATH/?tar` returns the directory as a ustar stream. The listing does not show a tar link, so the feature is invisible unless the user already knows the query.

```sh
podnet serve /tmp/updir --local unix:/tmp/up.sock --list --tar --pin
# unlock, then GET /sub/
# the listing has the file links and the upload form, but no "?tar" link
```

The listing HTML for a write user has the upload form, so the pattern for adding a control is already there.

## Change

When `--tar` is on, add a "Download as tar" link to each directory listing (for example `?tar`), next to the file links. Keep the query working as it does now.

## Blocked by

Nothing.

## Acceptance

- A `--list --tar` listing has a tar link for the directory.
- The link downloads the same ustar stream as `?tar`.
- A listing without `--tar` is unchanged.

## Use case

The feature is only discoverable from the manual. A user who browses the listing has no way to know that the directory can be downloaded as one file.

## References

- #119 — Tunnel/serve/share/relay pass (closed).
- `docs/serve.md` — the file server and `--tar`.
````

<a id="630"></a>

### #630: podnet autostart: add --json to list and --manual to add on a host with no manager

Opened 2026-11-17T12:54:27Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-445.

````markdown
Target: `podnet autostart list` and `podnet autostart add`.

## Problem

`podnet autostart list` prints only the names, with no `--json` and no `--long`; a script cannot see the command, the unit/cron line or the state. `podnet autostart add` on a host with no systemd user manager and no crontab exits 69 but still creates the entry, and the only way to use it is to copy the `nohup ...` line from the error.

```sh
podnet autostart list
# qa-tick
podnet autostart list --json
# error: unexpected argument '--json' found
```

The `autostart add` error on this host:

```
podnet: no way to start at boot: ... Run this line at login (for example in ~/.profile):
  nohup /path/podnet autostart run qa-tick --dir ... >/dev/null 2>&1 &
[exit 69]
```

## Change

Add `--json` (and/or `--long`) to `autostart list` with the name, the command, the unit/cron line and the state. Add `--manual` to `autostart add` to create the entry and print the login line with exit 0, so a script can opt into the manual mode.

## Blocked by

Nothing.

## Acceptance

- `podnet autostart list --json` prints one document with the entries.
- `podnet autostart add --manual NAME -- CMD` creates the entry, prints the line and exits 0.
- The default `autostart add` still exits 69 when it cannot install a unit or a crontab line.

## Use case

A script cannot inspect the entries, and a host with no manager cannot add an entry without treating a successful creation as a failure.

## References

- #622 — the `autostart add` exit-status nit.
- #285 — autostart: --from drops the secrets that --detach moved out of argv (closed).
- `docs/background.md` — autostart.



Related: #622 and #624.
````

<a id="631"></a>

### #631: podnet relay node: add --json, or say that --detach prints the document

Opened 2026-11-17T12:54:30Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-446.

````markdown
Target: `podnet relay node`.

## Problem

`podnet relay node` has no `--json`, while `relay pair` and `ssh-relay` do. A user who wants the ready document in JSON has to use `--detach`, which also forks the process. The flag is rejected as an unknown argument:

```sh
podnet relay node p-nope --to unix:/tmp/x --json
# error: unexpected argument '--json' found
# exit 64
```

The `--detach` ready document is JSON, so the data exists; only the flag is missing.

## Change

Add `--json` to `relay node` (print the ready document and keep the process in the foreground, or document that `--json` implies `--detach`), or add a line to the help that `--detach` prints the JSON document.

## Blocked by

Nothing.

## Acceptance

- `podnet relay node NAME --to TARGET --json` prints the ready document.
- The foreground mode still runs the node.
- `--detach` still prints the same document and exits 0.

## Use case

A script that wants the pair name, the relay and the target in JSON has to fork the node with `--detach` even when it wants to supervise it itself.

## References

- #616 — CLI usage errors suggest `podnet update --check`.
- `docs/relay.md` — `relay node`.



Related: #616 (the CLI update hint).
````

<a id="632"></a>

### #632: podnet ssh-relay: add --run-for, and make -q quiet

Opened 2026-11-17T12:54:32Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-447.

````markdown
Target: `podnet ssh-relay`.

## Problem

`podnet ssh-relay` has no `--run-for`, unlike the other long-running commands (`tunnel`, `serve`, `share`, `connect`, `forward`, `route`, `warp proxy`, `warp forward`, `warp run`). A test or a one-shot run has to use an external `timeout`.

`-q` is documented as "Log warnings and errors only", but `ssh-relay` still prints the relay banner and the final summary:

```sh
podnet -q ssh-relay --service pinggy --socket /tmp/origin.sock
#   [relay] You are not authenticated.
# Your tunnel will expire in 60 minutes. ...
# https://...free.pinggy.net
# https://....run.pinggy-free.link
# podnet: ssh-relay  https://....run.pinggy-free.link  (relay ..., remote port 5)
```

## Change

Add `--run-for SECONDS` to `ssh-relay` (stop after the time, like the other commands). Make `-q` suppress the relay banner and the final summary, or add a `--no-banner` flag if the banner is considered part of the relay's output.

## Blocked by

Nothing.

## Acceptance

- `podnet ssh-relay ... --run-for 5` exits 0 after 5 s.
- `podnet -q ssh-relay ...` prints only warnings and errors.
- The default output still shows the URL and the banner.

## Use case

A test or a script has to wrap the command in `timeout`, and `-q` does not give a quiet log. The other long-running commands already have both conveniences.

## References

- #119 — Tunnel/serve/share/relay pass (closed).
- `docs/relay.md` — `ssh-relay`.
````

<a id="633"></a>

### #633: podnet serve: add a way to append a user to the users file

Opened 2026-11-17T12:54:35Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-448.

````markdown
Target: `podnet serve --users` and `--hash-password`.

## Problem

The users file is `USER:ROLE:HASH` or `USER:ROLE:@PASSWORD-FILE`. `--hash-password` prints a hash, but the user still has to edit the file by hand and get the mode right. The manual shows a shell pipeline with `install -m 600` and `echo >>`, which is easy to get wrong (a `2>&1` on `--hash-password` already corrupts the hash; see #617).

```sh
printf '%s\n' "$PASSWORD" | podnet serve --hash-password
# pbkdf2-sha256$210000$...$...
install -m 600 /dev/null users
echo "alice:read:$(...)" >> users
```

## Change

Add `podnet serve --add-user USER:ROLE` (read the password from stdin, append the line, create the file with mode 0600 if it does not exist, and refuse a duplicate user unless `--replace`). Keep `--hash-password` for the raw hash.

## Blocked by

Nothing.

## Acceptance

- `podnet serve --add-user alice:read --users users` reads a password and appends `alice:read:...`.
- The file is created with mode 0600.
- A duplicate user is refused or replaced with `--replace`.
- `--hash-password` still prints the raw hash.

## Use case

A user who wants to add one account has to edit a security-sensitive file by hand. The tool already knows the format and the mode.

## References

- #617 — one-shot commands print the "runs in the foreground" warning.
- #618 — podnet serve --pin: the client unlock flow is not documented.
- `docs/serve.md` — users, roles and a PIN.
````

<a id="634"></a>

### #634: podnet link: the address scheme does not select the carrier, and a unix: prefix is taken as a filename

Opened 2026-11-17T13:45:18Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-458.

````markdown
Target: `podnet link listen` and `podnet link dial` address parsing.

## Problem

Every other podnet unix-socket option takes a `unix:PATH` prefix (`serve --local`, `net proxy --listen`, `net switch --listen`, `relay connect --listen`, `git serve --ssh`). `link listen` and `link dial` take a bare path, and the carrier is selected only by `--carrier` (default `unix`). Two mistakes follow.

A `unix:` prefix is treated as part of the filename. With an absolute path the parent `unix:` does not exist, so the error is a doubled ENOENT:

```
$ podnet link listen unix:$PWD/l1 --allow allow.txt --to 127.0.0.1:8081
podnet: the unix carrier: bind unix:<workdir>/l1: No such file or directory (os error 2): No such file or directory (os error 2)
exit 69
```

With a relative path the listener starts and creates a socket named `unix:qa-literal` in the current directory:

```
$ podnet link listen unix:qa-literal --allow allow.txt --to 127.0.0.1:8081
$ ls -la 'unix:qa-literal'
srw------- 1 agent agent 0 ... unix:qa-literal
```

The same grammar issue appears with `tcp://`: without `--carrier tcp`, the address is treated as a unix path:

```
$ podnet link listen tcp://127.0.0.1:18084 --allow allow.txt --to unix:/tmp/x
podnet: the unix carrier: bind tcp://127.0.0.1:18084: No such file or directory (os error 2)
```

With `--carrier tcp` the release binary says `not built: the feature tcp is off`; a custom `--features tcp` build says the host refuses the bind. The carrier selection is correct there; the address scheme is not.

## Change

Accept the `unix:PATH` and `tcp://HOST:PORT` forms as the other commands do, or reject a path that starts with a known scheme with one clear line before creating anything. If the carrier must stay a separate flag, say so in the error: "the unix carrier takes a path; use --carrier tcp for tcp://...".

## Blocked by

Nothing.

## Acceptance

- `podnet link listen unix:/tmp/l1 --allow ...` either works or is rejected with one clear line, and creates no file named `unix:...`.
- `podnet link listen tcp://127.0.0.1:18084 --allow ...` either selects the tcp carrier or says to use `--carrier tcp`.
- A bare path still works as it does now.

## Use case

A typo silently creates a file with a colon in its name in the working directory, and the absolute-path error points at a path the user did not intend. The CLI is inconsistent with every other unix-socket option.

## References

- #622 — the `link listen tcp://` nit (this issue replaces that item).
- `docs/link.md` — the carriers and the address form.



Related: #622 — the `link listen tcp://` item moved here.
````

<a id="635"></a>

### #635: Error messages repeat the cause twice

Opened 2026-11-17T13:45:21Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-459.

````markdown
Target: Error formatting across `link`, `connect`, `warp license` and `warp export`.

## Problem

Several error paths wrap an error with the same cause text, so the same sentence appears twice in one line. The pattern is visible in unrelated subsystems.

Link, unix bind:

```
podnet: the unix carrier: bind unix:<workdir>/qa-l3.sock: No such file or directory (os error 2): No such file or directory (os error 2)
```

Connect, TCP failure:

```
podnet: the remote wss://127.0.0.1:1/x does not answer: TCP to 127.0.0.1: could not connect to 127.0.0.1:1: connecting to 127.0.0.1:1: Connection refused (os error 111): could not connect to 127.0.0.1:1: connecting to 127.0.0.1:1: Connection refused (os error 111)
```

WARP license, API error:

```
podnet: the WARP license: PUT /reg/{id}/account: WARP API answered HTTP 400: {"result":null,...}: WARP API answered HTTP 400: {"result":null,...}
```

WARP export, UDP data path:

```
with the reserved bytes: the WireGuard handshake: UDP to the WireGuard front door 162.159.192.2:2408: Network unreachable (os error 101): Network unreachable (os error 101)
```

## Change

Format the cause once, with context added at most once. A small helper that adds a context layer only when the inner error does not already carry it would fix the pattern.

## Blocked by

Nothing.

## Acceptance

- Each of the four examples prints one cause.
- The first line still names the operation and the target.
- No error loses the context that identifies the subsystem.

## Use case

Long, hard-to-read errors bury the useful first line. It is hard to tell whether two errors occurred or one was duplicated, and the pattern suggests a systematic double-wrapping at a layer boundary.

## References

- #622 — the WARP license duplicate (this issue replaces that item).
- `docs/cli.md` — the error and exit-code conventions.



Related: #622 — the WARP license item moved here.
````

<a id="636"></a>

### #636: podnet serve --local --pin: a plain-HTTP listener sets a Secure cookie, so browser PIN unlock cannot persist

Opened 2026-11-17T13:45:24Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-460.

````markdown
Target: `podnet serve --pin` and `podnet share --password` on a plain-HTTP `--local` listener.

## Problem

`podnet serve --pin` on a plain-HTTP `--local` listener answers a correct PIN with a `Secure` cookie. Browsers do not keep a `Secure` cookie set over plain HTTP for a non-localhost origin, so the next request is locked again. The PIN gate cannot be used in a browser on the normal "serve files to my LAN over HTTP" configuration.

```sh
podnet serve --dir site --local 127.0.0.1:0 --pin --detach --name qa-pin --json
# {"url":"http://127.0.0.1:45837/", "pin":"<removed>", ...}

curl -D - -o /dev/null -d 'password=<removed>&next=/' http://127.0.0.1:45837/__podnet/unlock
```

Response headers:

```
HTTP/1.1 303 See Other
location: /
set-cookie: podnet_pin=<session value>; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age=86400
```

The listener is `http://`, not `https://`. The docs say the cookie is `Secure` and that a browser does not keep it over plain HTTP, but the CLI offers `--pin` with `--local` without a warning or refusal. `share --local --password` has the same combination.

## Change

One of: refuse `--pin` with a plain-HTTP `--local` listener and name `--auth-user` as the alternative; warn at startup that the PIN will not persist in a browser over HTTP; or omit `Secure` for a loopback/LAN HTTP listener (or provide an opt-out).

## Blocked by

Nothing.

## Acceptance

- `serve --local --pin` either refuses the combination, warns, or sets a cookie a browser keeps over HTTP.
- `--auth-user` still works over plain HTTP.
- The tunnel/HTTPS case keeps the `Secure` cookie.

## Use case

`--pin` plus `--local` is effectively HTTPS-only, but `--local` cannot do HTTPS. A user serving a directory to another device on the LAN sees an unlock loop with no explanation.

## References

- #618 — the serve --pin unlock flow docs.
- #628 — the ready document does not say how to unlock.
- `docs/serve.md` — users, roles and a PIN.



Related: #618 and #628.
````

<a id="637"></a>

### #637: podnet route: a door quota can be overshot by a full 64 KiB buffer per flow

Opened 2026-11-17T13:45:26Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-461.

````markdown
Target: `podnet route` door quota with `on_exhaust: close`.

## Problem

A door configured with `quota: 1KB` and `on_exhaust: close` delivered 65,536 bytes of a 135,091-byte response in a single flow before ending it. The door status then reported `used: 65815` against `quota: 1000`. New flows are refused correctly after that, so the quota is enforced for new flows but not while an open flow is transferring.

```yaml
doors:
  - listen: tcp://127.0.0.1:1093
    via: egress
    quota: 1KB
    period: day
    on_exhaust: close
```

```sh
curl -sS --noproxy '' --socks5-hostname 127.0.0.1:1093 \
  -o /dev/null -w 'code:%{http_code} size:%{size_download}\n' \
  http://127.0.0.1:8081/big100k.txt
```

Actual:

```
curl: (18) end of response with 69555 bytes missing
code:200 size:65536
```

Status:

```json
{"exhausted": true, "on_exhaust": "close", "quota": 1000, "used": 65815}
```

A subsequent SOCKS5 CONNECT is refused with reply `0x02`, as intended.

## Change

The docs say "With `close`, each open flow ends at its next read or write." The observed behavior is consistent with "next write" being a 64 KiB chunk, so the quota can be exceeded by up to one chunk per open flow. Either end the flow within a small margin of the quota, or document the 64 KiB margin and make the client error a clean quota refusal rather than a truncated response.

## Blocked by

Nothing.

## Acceptance

- A 1 KB quota with `on_exhaust: close` ends the flow within a documented small margin, not 65x the quota.
- The client gets a clean quota refusal or a documented truncation.
- New flows are still refused after the quota is exhausted.

## Use case

A quota is not a hard limit; concurrent open flows can each overshoot by ~64 KiB. A client that retries a truncated response immediately is refused, but the bytes already served exceed the configured limit.

## References

- #602 — podnet router doors count bytes but cannot cap them (closed).
- #619 — the router-usage.json state-directory wording.
- `docs/router.md` — the door limits.



Related: #602 and #619.
````

<a id="638"></a>

### #638: podnet forward --dns: the DNS door is printed as up before it binds, and a bind failure exits 1 after the success line

Opened 2026-11-17T13:45:29Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-462.

````markdown
Target: `podnet forward --dns` startup output.

## Problem

`podnet forward --dns ADDR:PORT` prints its "dns door" line before it has bound the address. If the bind fails, the process prints the success line anyway, then reports the bind error on stderr and exits 1.

```sh
podnet forward --no-proxy \
  --name x=127.0.0.1:8081 --alias-port 8095 \
  --dns 127.0.0.1:5355
```

Actual stdout:

```
podnet: dns door  127.0.0.1:5355  ->  1.1.1.1:53  via direct
podnet: name  127.0.0.2  x
podnet: forward  127.0.0.2:8095  ->  127.0.0.1:8081  via direct
```

Actual stderr and exit:

```
podnet: --dns 127.0.0.1:5355: Address in use (os error 98)
exit 1
```

A second problem: when the upstream resolver is unreachable (UDP 53 blocked), the DNS door silently fails unknown names and only logs a warning:

```
WARN podnet::forwards::udp: a UDP flow ended: direct carries no UDP target=1.1.1.1:53 way=direct
```

A client gets a timeout with no explanation.

## Change

Bind the DNS door first and print the success line only after the bind succeeds. On failure, print one error and exit before listing the door as serving. Surface an unreachable upstream resolver to the client (SERVFAIL or a clear error) instead of a silent timeout.

## Blocked by

Nothing.

## Acceptance

- A bind failure prints no "dns door" success line.
- A successful bind prints the line once, after the bind.
- An unreachable upstream resolver gives the client a clear failure, not a timeout.

## Use case

A script that reads stdout to discover the DNS door believes the door works. In the same run the forwards do start, but the process exits 1, so the caller must reconcile success lines with a failure exit code.

## References

- `docs/forward.md` — the DNS door and `--dns-upstream`.
````

<a id="639"></a>

### #639: podnet bench exits 0 when every request fails

Opened 2026-11-17T13:45:31Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-463.

````markdown
Target: `podnet bench` exit code.

## Problem

`podnet bench` exits 0 even when 100% of requests fail. The failure count is visible only in the JSON or text output.

```sh
podnet bench http://127.0.0.1:9999 --duration 1 --no-proxy --json
```

Actual:

```json
{"errors":14658,"requests":14658}
```

Exit: `0`.

The full document also has `first_error`, `latency_ms` with nulls, `rate` 0, and `ok` 0.

## Change

Exit non-zero when no request succeeded (for example when `errors == requests`), or document that `bench` always exits 0 on a completed measurement so callers know to parse the JSON.

## Blocked by

Nothing.

## Acceptance

- A run with `errors == requests` exits non-zero.
- A run with at least one success exits 0.
- The JSON still carries the counts.

## Use case

A CI gate that runs `podnet bench URL` passes against a dead endpoint. The text output does show `errors`, so a human sees it; only automation is misled.

## References

- `docs/doctor.md` — `bench`.
````

<a id="640"></a>

### #640: podnet autostart add exits 69 but still creates the entry

Opened 2026-11-17T13:45:34Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-464.

````markdown
Target: `podnet autostart add` on a host with no systemd user manager and no crontab.

## Problem

On a host with no systemd user manager and no crontab, `podnet autostart add` exits 69 ("no way to start at boot") but still writes the entry. `podnet autostart list` then shows the entry that the failing command created.

```sh
podnet autostart add qaauto -- status
```

Actual:

```
podnet: no way to start at boot: ... Run this line at login (for example in ~/.profile):
  nohup <workdir>/bin/podnet autostart run qaauto --dir <state-dir>/autostart >/dev/null 2>&1 &
exit 69
```

Then:

```
$ podnet autostart list
qaauto
```

Files created: `qaauto.args` and `qaauto.env`, both mode 0600. `podnet autostart run --dir <state-dir>/autostart qaauto` then runs the command successfully.

## Change

One of: create the entry and exit 0, with the nohup line as advice; or exit 69 and create nothing, so a retry is clean. The current combination (failure exit + created state) is the least automatable of the two.

## Blocked by

Nothing.

## Acceptance

- `autostart add` either exits 0 with a usable entry or exits 69 with no entry.
- `autostart list` matches the exit status.
- The manual nohup line still works when the entry is created.

## Use case

Automation that retries on exit 69 can create duplicate or re-written entries. Automation that cleans up on failure leaves an entry behind.

## References

- #622 — the autostart nit (this issue replaces that item).
- #630 — autostart list --json / add --manual.
- `docs/background.md` — autostart.



Related: #622 and #630.
````

<a id="641"></a>

### #641: Detached --json documents do not share a schema (url vs http / doors / forward)

Opened 2026-11-17T13:45:36Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-465.

````markdown
Target: `--detach --json` across `serve`, `share`, `tunnel`, `git serve`, `route`, `relay node` and the others.

## Problem

The first JSON document printed by `--detach --json` has a different shape per command. In particular, `git serve` and `route` have no top-level `url`, so a generic script that reads `.url` gets `null` even though the instance is healthy.

`serve`, `share`, `tunnel` (and `net proxy`, `warp forward`) use `url` or `listen`:

```json
{"command":"serve","event":"detached","listen":"tcp://127.0.0.1:34923","listens":["tcp://127.0.0.1:34923"],"name":"qa-serve","pid":1059,"url":"http://127.0.0.1:34923/"}
```

`git serve` uses `http` and `ssh` arrays, and has no `url`:

```json
{"command":"git serve","event":"detached","fingerprint":null,"http":["http://127.0.0.1:43385"],"log":"...","name":"qa-git3","pair":null,"pid":19590,"root":"<workdir>/repos","ssh":[],"tunnel":null}
```

`route` uses `doors`:

```json
{"command":"route","doors":[{"bytes":0,"flows":0,"listen":"tcp://127.0.0.1:1090","open":0,"via":"group egress(home*1)"}],"event":"detached", ...}
```

`relay node` has no endpoint field at all; it has `expires` and `expires_in`.

## Change

A stable common envelope: `command`, `event`, `name`, `pid`, `log`, and one of `url` / `listen` / `listens` for every detached command; or a documented per-command shape in the manual, with the generic fields listed.

## Blocked by

Nothing.

## Acceptance

- Every detached document has the common envelope.
- `git serve` and `route` expose their endpoint in a documented field.
- A generic `.url` reader either works or gets a documented null.

## Use case

A wrapper that starts any podnet service and reads `.url` fails silently for `git serve` and `route` (jq returns `null`, not an error). Users must special-case commands, which is exactly what a uniform `--json` is meant to avoid.

## References

- #622 — the missing `schema` in send/receive/relay pair.
- #631 — relay node --json.
- `docs/background.md` — the detached ready document.



Related: #622 and #631.
````

<a id="642"></a>

### #642: podnet --json is accepted by some commands and rejected by others

Opened 2026-11-17T13:45:39Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-466.

````markdown
Target: `--json` coverage across the command tree.

## Problem

`--json` is a near-universal output mode for the publishing commands, but several long-running and manager commands reject the flag with exit 64. A wrapper that adds `--json` to every podnet invocation must maintain a per-command allow list.

Measured rejections:

| Command | Result |
| --- | --- |
| `podnet relay node NAME --json` | exit 64, `unexpected argument '--json' found` |
| `podnet relay connect NAME --json` | exit 64, same |
| `podnet relay stop NAME --json` | exit 64, same |
| `podnet warp forward --json` | exit 64, same |
| `podnet warp proxy --json` | exit 64, same |
| `podnet warp probe --json` | exit 64, same |
| `podnet warp up --json` | exit 64, same |
| `podnet warp env --json` | exit 64, same |
| `podnet net proxy --json` | exit 64, same |
| `podnet net switch --json` | exit 64, same |
| `podnet connect wss://x --json` | exit 64, same |
| `podnet forward --json` | exit 64, same |
| `podnet update --json` | exit 64, same |
| `podnet wg serve --json` | exit 64, same |
| `podnet link close NAME --json` | exit 64, same |
| `podnet link reconnect NAME --json` | exit 64, same |
| `podnet link rotate NAME --json` | exit 64, same |
| `podnet autostart list --json` | exit 64, same |
| `podnet autostart run NAME --json` | exit 64, same |
| `podnet autostart remove NAME --json` | exit 64, same |
| `podnet route --config router.yml --json` | exit 64, `--json needs --status or --control` |

By contrast, `serve`, `share`, `tunnel`, `git serve`, `bench`, `link status`, `link carriers`, `link listen`, `link mesh`, `agent up`, `doctor`, `net doctor`, `ports`, `ps`, `components`, `warp scan` and `ssh-relay` accept `--json`.

## Change

A uniform `--json` flag where it makes sense, with a documented per-command subset; or the manual's command list marks which commands have JSON output. For `route`, accept `--json` with `--config` for the detached-start document, since that document is already JSON.

## Blocked by

Nothing.

## Acceptance

- The commands in the table either accept `--json` or the manual says they do not.
- `route --config ... --json` prints the detached document.
- The existing `--json` commands keep their output.

## Use case

A wrapper that adds `--json` to every podnet invocation must maintain a per-command allow list. `route` is especially surprising: the detached-start document is always JSON, but passing `--json` to get it is rejected.

## References

- #630 — autostart list --json / add --manual.
- #631 — relay node --json.
- `docs/cli.md` — the manual and JSON help.



Related: #630 and #631.
````

<a id="643"></a>

### #643: podnet serve --check refuses --local, so a local-only file server plan cannot be validated

Opened 2026-11-17T13:45:42Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-467.

````markdown
Target: `podnet serve --check` and `podnet git serve --check`.

## Problem

`podnet serve --check` is documented as checking "the flags, the config file, each origin, the files and the directories". It refuses to run together with `--local`, which is the option a user needs to serve files without a tunnel.

```sh
podnet serve --dir site --local 127.0.0.1:0 --check
```

Actual:

```
error: the argument '--local <ADDR>' cannot be used with '--check'
exit 64
```

`podnet git serve --check` has the same shape: it says `--check checks a tunnel: it is for --ingress tunnel`, so a local-only git server cannot be validated either.

## Change

`--check` with `--local` should validate the directory, the users file, the PIN/upload combination, `--list` / `--tar` / `--spa`, and the bind address, without serving. That is the useful preflight for the no-tunnel configuration. Do the same for `git serve --check` with `--local`/`--ssh`.

## Blocked by

Nothing.

## Acceptance

- `serve --check --local` validates the plan and exits 0/1 without serving.
- `git serve --check --local` does the same.
- The tunnel check keeps its current behavior.

## Use case

A user cannot preflight the most common local configuration. The `--check` help text promises checks of files and directories without qualifying that `--local` is excluded.

## References

- #617 — the foreground warning on `--check`.
- `docs/serve.md` — `--check` and `--local`.



Related: #617.
````

<a id="644"></a>

### #644: Default log level prints an INFO line on stderr for status, which is documented to open no connection

Opened 2026-11-17T13:45:44Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-468.

````markdown
Target: Logging for `status`, `doctor`, `update --check`, `tunnel --check` and `serve --hash-password`.

## Problem

`podnet status --help` says: "Print one line of JSON about this host. It opens no connection." The command still writes an INFO log line to stderr on every run, and the line describes an egress resolver being set up.

```sh
podnet status
```

stdout is the one-line JSON document. stderr is:

```
2026-11-17T11:31:32.667810Z  INFO podnet::resolve: the egress resolves names: each DoH server is tried by address, then by name; an egress that takes names only refuses the address
```

The same line was observed on `podnet status`, `podnet doctor`, `podnet update --check`, `podnet tunnel --check`, and `podnet serve --hash-password`. It is suppressed by `-q`.

## Change

Silent stderr at the default level for a status command, or the message at debug level (`-v`), or a message that says what actually happened (no connection is opened here).

## Blocked by

Nothing.

## Acceptance

- `podnet status` writes only the JSON line to stdout and nothing to stderr.
- `-v` still shows the resolver message.
- The other commands in the list are quiet at the default level.

## Use case

Noisy logs when podnet is called from scripts. The wording implies a name was resolved when the command is documented not to connect; a reader may think `status` performed network I/O.

## References

- #617 — the foreground warning on one-shot commands.
- `docs/doctor.md` — `status`.



Related: #617.
````

<a id="645"></a>

### #645: podnet-install.sh --dry-run prints the proxy line twice, and the default install directory can be noexec

Opened 2026-11-17T13:45:47Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-469.

````markdown
Target: `podnet-install.sh`.

## Problem

The installer's dry run prints the same proxy line twice:

```
$ bash podnet-install.sh --prefix /tmp/qa-install --dry-run
podnet-install: podnet 0.4.0-beta.15 for x86_64-unknown-linux-musl into /tmp/qa-install
podnet-install: proxy: http://127.0.0.1:3128
podnet-install: proxy: http://127.0.0.1:3128
podnet-install: downloader: curl
...
```

A second QOL gap: when the default `~/.local/bin` is on a noexec mount, the installer refuses with a clear message ("cannot run programs: a test program in it does not run. Give --prefix DIR with a directory that can run programs"). The message is good, but the installer could try a writable executable directory (for example `$XDG_BIN_HOME`, `~/.local/bin`, `/tmp/...`) or print the candidate it would use.

## Change

Print the proxy line once. For the noexec default, either fall back to a writable executable directory or print the exact `--prefix` command to use (the current message already names `--prefix`, so this is a small improvement).

## Blocked by

Nothing.

## Acceptance

- `--dry-run` prints one proxy line.
- A noexec default either falls back or prints a copy-pasteable `--prefix` line.
- The installer still verifies the SHA-256 pins.

## Use case

Cosmetic in the dry run; the noexec case costs a user a second run. The installer is the first thing a new user runs.

## References

- `docs/install.md` — the installer and `--prefix`.
````

<a id="646"></a>

### #646: podnet expose --via switch rejects the http:// target syntax that expose itself documents

Opened 2026-11-17T13:45:49Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-470.

````markdown
Target: `podnet expose` target grammar per road.

## Problem

`podnet expose` documents its target as "an `http://` or `https://` URL, a port, `host:port`, `tcp://host:port`, or `unix:/path`". The `--via switch` road rejects the `http://` form:

```
podnet: bad real address "http://127.0.0.1:8081": want HOST:PORT, [V6]:PORT or unix:/PATH
```

A user who changes only the road (`--via switch`) must also strip the scheme from the target, which the target syntax does not say. With the scheme removed, the command proceeds (and then hits the `--detach` issue).

A related documentation gap: a bare `host:port` target is treated as raw TCP, while `http://host:port` is an HTTP origin. That is not a defect, but it belongs next to the target syntax.

## Change

Accept the same target forms for every road, or qualify the target syntax per road in `--help` and in the error line (for example "with --via switch, give HOST:PORT"). Document that a bare `host:port` is raw TCP and `http://host:port` is an HTTP origin.

## Blocked by

Nothing.

## Acceptance

- `expose http://127.0.0.1:8081 --via switch ...` either works or says "with --via switch, give HOST:PORT".
- The help lists the target forms per road.
- The bare `host:port` raw-TCP behavior is documented.

## Use case

Copying an `expose http://...` example and changing only `--via` fails. The user must learn a road-specific target grammar by trial.

## References

- #612 — expose ignores --detach after --.
- `docs/forward.md` — `expose` and the target forms.



Related: #612.
````

<a id="647"></a>

### #647: podnet ssh-relay --no-restart help names --stop-after, --idle-secs and --run-for, which the command rejects

Opened 2026-11-17T13:45:52Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-471.

````markdown
Target: `podnet ssh-relay` help text.

## Problem

`podnet ssh-relay --help` contains no `--run-for`, `--stop-after` or `--idle-secs`, but its `--no-restart` help text names all three:

> It does not start it after exit 64 or 78, or after a planned end (`--stop-after`, `--idle-secs`, `--run-for`).

All three are rejected:

```
$ podnet ssh-relay --run-for 2   # exit 64, unexpected argument
$ podnet ssh-relay --stop-after  # exit 64, unexpected argument
$ podnet ssh-relay --idle-secs 2 # exit 64, unexpected argument
```

The foreground hint also recommends `--run-for SECS` for `ssh-relay`, which has no such flag.

## Change

Remove the three flags from the `--no-restart` help text, or add them to `ssh-relay` (the other long-running commands have them). The foreground hint should not recommend a flag the command does not accept.

## Blocked by

Nothing.

## Acceptance

- `ssh-relay --help` names only flags the command accepts.
- The foreground hint either names `--run-for` because it exists, or does not name it.
- `--no-restart` still works.

## Use case

A user who follows the official hint gets a usage error. The help text is the contract for the command.

## References

- #632 — ssh-relay: add --run-for and make -q quiet.
- #617 — the foreground hint on one-shot commands.
- `docs/relay.md` — `ssh-relay`.



Related: #632 and #617.
````

<a id="648"></a>

### #648: podnet serve --list: the HTML listing omits the modified time and the upload limit

Opened 2026-11-17T13:45:55Z by `Nemo-010`. Source: issue events of the GitHub API, read 2026-12-25.
Entries: T-472.

````markdown
Target: `podnet serve --list` HTML listing.

## Problem

The JSON listing of a directory includes `modified` and `size` for each entry, and the upload form is shown to a write user. The HTML listing shows only the name and the size; it omits the modified time, and the upload form does not say the maximum upload size.

```sh
podnet serve /tmp/updir --local unix:/tmp/up.sock --list --tar --upload --pin
# unlock, then GET /sub/
```

The HTML listing for `/sub/`:

```html
<table><tr><td><a href="../">../</a></td><td></td></tr>
<tr><td><a href="a.txt">a.txt</a></td><td>2 B</td></tr></table>
<form method="post" enctype="multipart/form-data">
<input type="file" name="files" multiple required> <button type="submit">Upload</button>
</form>
```

The JSON listing has `{"modified":...,"name":"a.txt","size":2,"type":"file"}`. The `share` upload page shows "Max 512.0 MiB per file, 95.4 MiB per upload"; the `serve` listing form does not.

## Change

Show the modified time in the HTML listing (the JSON already has it), and show the `--max-upload` limit next to the upload form. Keep the JSON listing as it is.

## Blocked by

Nothing.

## Acceptance

- The HTML listing shows the modified time for each entry.
- The upload form shows the maximum upload size.
- The JSON listing is unchanged.

## Use case

A user browsing the listing cannot see when a file changed, and a user uploading does not know the limit until the request is refused with 413.

## References

- #629 — the listing has no tar link.
- `docs/serve.md` — the listing and uploads.



Related: #629.
````
