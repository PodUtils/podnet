# Issues

Each GitHub issue of the record, with its entries. The State starts with the
state on GitHub: `open`, `closed` or `deleted`. `TODO/github.txt` lists the
numbers: each number from #311 on, and each open number before #311. The
record does not hold the closed issues before #311; their text is on GitHub
or in `docs/reports/`. `TODO/RULES.md` gives the rules.

| Issue | Subject | State | Entries |
| --- | --- | --- | --- |
| #89 | tracking: dev work in a sandbox with basic networking, and launch once and forget | open (deferred: the tracking issue of the owner) | T-001 |
| #140 | warp proxy: add --l4, one HTTP/3 CONNECT per flow, no IP stack | closed: T-002 done (`ae09cb3`, `465bc0f`, official `cloudflare-warp` 2026.8.2115.0 capture + Stream 0 `cf-connect-ip` bootstrap + DoH-over-L4 IP-literal `CONNECT`, verified live `warp=on` + 20 MB HTTP 200; COORD-146 `#804`) | T-002 |
| #149 | warp: enrol through a Zero Trust team token | open (deferred: a captured exchange of the official client) | T-003 |
| #151 | tls: send an encrypted ClientHello on the hops that publish a config | closed: T-004 done (`715720c`, `pod-tls`/`pod-dns`/`pod-proxy`/`pod-ws` `features = ["ech"]` pure-Rust `ring` HPKE, `src/ech.rs`, `--ech`/`--ech-grease`, `doctor` ECH status, `tests/ech.rs`) | T-004 |
| #161 | Publish the library and the CLI on crates.io (deferred) | open (deferred: publish nothing now) | T-005, T-007 |
| #222 | crates.io: the workspace version and the podnet-* requirements are prereleases | open (deferred: the first stable release) | T-006 |
| #224 | crates.io: the crate name cfrs is registered to another project | closed (the owner chose and reserved `podnet`; the publish is #161, with T-007) | T-016 |
| #311 | live: two runs in a row failed | closed | T-136 |
| #316 | live: two runs in a row failed | closed | T-138 |
| #317 | COORD-001: a test of the fallback channel | closed (a COORD issue between sessions; no work) | none |
| #319 | [gh action] requested: a run of ci.yml | closed (a request of a run; run 42183709673) | none |
| #320 | COORD-002: podnet took pod-dns and pod-services of v0.4.0 | closed (podcrates v0.7.0 has the `taken bf0c7ca` lines) | T-137 |
| #321 | COORD-003: podnet moved each podcrates tag to v0.5.0 | closed (superseded by #333) | T-137 |
| #322 | COORD-004: pod-dns: name the DoH server in the debug line | closed (pod-dns v0.6.0; live run 42265938003 at 4094fee) | T-137 |
| #323 | [gh action] requested: a run of ci.yml | closed (run 42222918056 at 61c70aa: success) | none |
| #324 | [gh action] requested: a run of live.yml | closed (run 42222905277 at 61c70aa: failure, T-141) | none |
| #325 | live: two runs in a row failed | closed (live run 42226303514 at 3db91c7) | T-141 |
| #326 | [gh action] requested: a run of live.yml | closed (run 42226303514 at 3db91c7: success) | none |
| #327 | [gh action] requested: a run of ci.yml | closed (run 42245546264 at 581e4a5: success) | none |
| #328 | [gh action] requested: a run of ci.yml | closed (run 42253187093 at 3bf268a: success) | none |
| #329 | [gh action] requested: a run of live.yml | closed (run 42253174816 at 3bf268a: success) | none |
| #330 | [gh action] requested: a run of ci.yml | closed (not the form of the rule of 2026-11-06; #332 in its place) | none |
| #331 | [gh action] requested: a run of live.yml | closed (not the form of the rule of 2026-11-06; #332 in its place) | none |
| #332 | [gh action] requested: a run of ci.yml and live.yml | closed (ci 42259197563 and live 42259203680 at 0c4ff75: success) | none |
| #333 | COORD-005: podnet moved each podcrates tag to v0.6.0 | closed (ci 42263403147 at 872a276, live 42265938003 at 4094fee: success) | T-137 |
| #334 | [gh action] requested: a run of ci.yml and live.yml | closed (ci 42263403147 at 872a276: success; live did not start) | none |
| #335 | [gh action] requested: a run of live.yml | closed (live 42264247691 at 872a276: failure, the form of the grep; 4094fee) | none |
| #336 | [gh action] requested: a run of live.yml | closed (live 42265938003 at 4094fee: success) | none |
| #337 | [gh action] requested: a run of ci.yml and live.yml | closed (ci 42272728934 at 68098d1: failure, a test with no need_loopback; dfded5b) | none |
| #338 | [gh action] requested: a run of live.yml | closed (live 42275332991 at 68098d1: success) | none |
| #339 | [gh action] requested: a run of ci.yml | closed (ci 42278745845 at dfded5b: success) | none |
| #340 | [gh action] requested: a run of ci.yml | closed (ci 42283721494 at 093938f: success) | none |
| #341 | [gh action] requested: a run of ci.yml | closed (ci 42286291297 at 8a3ec2c: success) | none |
| #342 | [gh action] requested: a run of ci.yml | closed (ci 42290515084 at b385489: success) | none |
| #343 | [gh action] requested: a run of ci.yml | closed (ci 42292498940 at 416574b: success) | none |
| #344 | [gh action] requested: a run of live.yml | closed (live 42292490990 at 416574b: success) | none |
| #345 | [gh action] requested: a run of ci.yml | closed (ci 42296502041 at c52b8e0: success) | none |
| #346 | [gh action] requested: a run of live.yml | closed (live 42296493409 at c52b8e0: success) | none |
| #347 | seccomp: write(2) on UDP dropped; closed UDP leaks 3 fds | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-142, T-143 |
| #348 | seccomp: UDP bind records nothing; getsockname port 0 | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-144 |
| #349 | fake-IP pool wraps at 131072; names case-sensitive | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-145 |
| #350 | seccomp UDP: AF_UNSPEC, source filter, sockopts, ICMP | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-146, T-147, T-148, T-149 |
| #351 | seccomp TCP copied in user space | closed | T-150, T-151 |
| #352 | netns: in-namespace netfilter in place of smoltcp | closed (ci 43459872995 at bf01ac6) | T-152, T-153 |
| #353 | no fuzz targets for seccomp handlers | closed | T-154, T-155 |
| #354 | pod rules: no reject action (also no `block`) | closed (ci 42767983253, live 42767982942 at 5bf153d) | T-156 |
| #355 | pod: default-deny, flow log, learn | closed | T-157, T-158 |
| #356 | research documents cite old paths | closed (ci 42638635724, live 42638635442 at dbfcfd6) | T-159 |
| #357 | verify: young name exits 69, tears down a working tunnel | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-160 |
| #358 | relay node: pair cannot be renewed | open | T-161 |
| #359 | relay alternates chosen once (cost is the 2 s stagger) | closed | T-162 |
| #360 | relay session budget is a constant | closed: T-163 done (the edge leg of `pod-cloudflare` takes the limits of the relay in use; podcrates v0.85.0) | T-163 |
| #361 | `--no-verify` undocumented, name misleads | closed (ci 42638635724, live 42638635442 at dbfcfd6) | T-164 |
| #362 | ssh relay leg: no supervision (no caller) | closed | T-165 |
| #363 | ssh relay leg: one relay, one user | closed | T-166 |
| #364 | net socksify: no per-destination routing | closed (ci 42767983253, live 42767982942 at 5bf153d) | T-167 |
| #365 | fakepwd only via ts-shims (partly: it works, gap is name/docs) | closed (ci 42767983253, live 42767982942 at 5bf153d) | T-168 |
| #366 | tunnel: no `--masque-endpoint`; v4 door first | closed | T-169 |
| #367 | provision retries DNS; verify has no pin path | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-170, T-171, T-172 |
| #368 | WARP identity of another uid refused | closed | T-173 |
| #369 | netns veth wire without /dev/net/tun | closed | T-174 |
| #370 | one TLS connection per DoH query | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-175 |
| #371 | TCP flow terminators (design limits, no present defect) | closed | T-176 |
| #372 | router datagram carrier | closed (ci 43459872995 at bf01ac6) | T-098, T-099, T-111 |
| #373 | router health: hysteresis, cooldown | closed (ci 43459872995 at bf01ac6) | T-096, T-097 |
| #374 | router probes via own member; resolver | closed (ci 43459872995 at bf01ac6) | T-097, T-098 |
| #375 | `route check`, group policies, direction split | closed: T-177, T-178, T-179 and T-611 done (the TCP split over a split session of the link, 2026-11-26) | T-177, T-178, T-179, T-611 |
| #376 | router control, typed selection, seccomp budget | closed (ci 43459872995 at bf01ac6) | T-096, T-180, T-181 |
| #377 | Transport trait addressing; gsr transport | closed | T-055, T-058 |
| #378 | doctor --agent checks index host, not file host | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-182 |
| #379 | http:// proxy default port 8080 vs 80 | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-183 |
| #380 | doctor relay row from PODNET_RELAY only (partly) | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-184 |
| #384 | net proxy handshake has no deadline (pod --serve too) | closed (ci 43382314031 at 9583ea3) | T-061, T-185 |
| #385 | net tailscale unix bind deletes a live path (frontdoor too) | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-186 |
| #386 | net proxy --forward dials direct (partly disputed) | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-187 |
| #387 | --forward prints before bind; bind failure only logged | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-188 |
| #388 | vnet switch: uncounted drops, unbounded queues | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-189, T-190 |
| #389 | net doctor listener table incomplete | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-191, T-192 |
| #390 | net proxy --map reaches the door only | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-193 |
| #391 | relay node: close drops the abort handle | closed (ci 42641451152, live 42641450984 at e784949) | T-194 |
| #392 | relay stop: wrong order | closed (ci 42641451152, live 42641450984 at e784949) | T-195 |
| #393 | relay node: no drain after local EOF | closed (ci 42641451152, live 42641450984 at e784949) | T-196 |
| #394 | relay pair file: mode and read checks | closed (ci 42641451152, live 42641450984 at e784949) | T-197 |
| #395 | docs say 6 seed hosts, client takes 3 | closed (ci 42638635724, live 42638635442 at dbfcfd6) | T-198 |
| #396 | relay connect --listen: no --detach, record, restart | closed (ci 42641451152, live 42641450984 at e784949) | T-199 |
| #397 | relay reverse road uses host 0 only | open | T-200 |
| #398 | WebSocketTunnel dials direct (latent, no caller) | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-201 |
| #399 | serve: root_404 never set | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-202 |
| #400 | share --json: no schema, no podnet key | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-203 |
| #401 | tunnel --config drops origin flags | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-204 |
| #402 | detach: nested start inherits the env (only --no-restart) | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-205 |
| #403 | agent status has no --json | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-206 |
| #404 | static: `+` decoded differently (one more divergence) | closed (ci 42710206231, live 42710206544 at 93bafc2) | T-207 |
| #405 | warp up --tun drops --replace and others | closed (ci 42641451152, live 42641450984 at e784949) | T-208 |
| #406 | warp status never names warp-tun | closed (ci 42641451152, live 42641450984 at e784949) | T-209 |
| #407 | warp: every type but "free" reads as WARP+ (partly) | closed: T-210 done (`465bc0f`, official `cloudflare-warp` 2026.8.2115.0 `WarpAccount` enum capture + closed paid set in `src/warp/identity.rs` + tests; COORD-146 `#804`) | T-210 |
| #408 | warp down removes the fish file without an owner check | closed (ci 42641451152, live 42641450984 at e784949) | T-211 |
| #409 | README says --l4 ignores rules; code applies them | closed (ci 42638635724, live 42638635442 at dbfcfd6) | T-212 |
| #410 | WireGuard endpoint: v6 and ports unread | closed (ci 42641451152, live 42641450984 at e784949) | T-213 |
| #411 | warp ssh-config: path not quoted | closed (ci 42641451152, live 42641450984 at e784949) | T-214 |
| #412 | warp proxy --dns: one task per datagram | closed (ci 42641451152, live 42641450984 at e784949) | T-215 |
| #413 | COORD-006: asks of podnet for pod-relay, pod-dns, pod-proxy and pod-services | open (a COORD issue between sessions; 2026-11-12: asks 2, 3 and 11 hold in `pod-relay` v0.30.0, T-162, T-083 done and T-163 partial; asks 1 and 4 wait, T-161 and T-200) | T-083, T-161, T-162, T-163, T-166, T-172, T-175, T-182, T-200 |
| #414 | COORD-007: podnet took v0.7.0 and the parts of pod-core; the asks of cfb; the view on pod-hold | closed (podcrates c229926 recorded it) | T-137, T-216 to T-222 |
| #416 | COORD-008: podnet took v0.8.0; the freeze of the datagram path of upstream.rs is recorded | closed (podcrates recorded it) | T-137 |
| #417 | COORD-009: podnet took v0.9.0; podnet-netns calls pod_proxy::udp, so the freeze of #42 can end | closed (podcrates recorded it) | T-137, T-224 |
| #418 | COORD-010: podnet took v0.10.0 | closed (podcrates recorded it) | T-137 |
| #419 | COORD-011: podnet took v0.11.0; podnet has a new crate podnet-core | closed (podcrates recorded the later takes) | T-137, T-047 |
| #420 | COORD-012: podnet took pod-ws of v0.13.0 | closed (podcrates recorded it) | T-137 |
| #421 | COORD-013: podnet took pod-quic of v0.14.0 | closed (podcrates recorded it) | T-137, T-228 |
| #422 | COORD-014: the podrunner entries and the time of pod-hold | closed (podvm closed its COORD-022, PodUtils/podvm#228) | T-229, T-230, T-231, T-232 |
| #423 | live: two runs in a row failed (the new steps of the file server and git) | closed | T-091, T-094 |
| #424 | COORD-015: podnet took pod-hold of v0.15.0; the answers to Q-a and Q-b of COORD-030 | closed (podcrates recorded it) | none |
| #425 | COORD-016: T-229 measured, T-230 has the hold object, T-231 item 1 done (to podrunner) | closed (the report was delivered; T-231 item 2 is in the record) | none |
| #426 | COORD-017: podnet took v0.17.0 and pod_hold::connect and pod_hold::packet | closed (podcrates recorded it: taken e4d4049) | none |
| #427 | COORD-018: the cut of pod-netstack (to podcrates) | closed (podnet took pod-netstack at d23ce4e) | none |
| #428 | pod --serve door: early reply and pipelined SOCKS5 upstream handshake (donor review) | closed | T-237 |
| #429 | listen::bind_private: the socket has the umask mode between bind and chmod (donor review) | closed (fixed in 3c6173f) | T-238 |
| #430 | install.sh and update: tag check, strict SHA256SUMS, install tests that can fail (donor review) | closed | T-239 |
| #431 | warp tun --default-route: resolver backup on disk, restore after a kill, route table test (donor review) | closed | T-240 |
| #432 | warp: registration under a lock, save before the enrolment step (donor review) | closed | T-241 |
| #433 | rules: a shadowed rule warns, a shadowed reject fails (donor review) | closed (T-242: the pod and the router in e7ec95c and dc5d221, warp proxy in the next commit) | T-242 |
| #434 | net tailscale: --tailnet guard and the TS_FORCE_NOISE_443 hint (donor review) | closed | T-243 |
| #435 | tunnel --inspect: capture, ring, redaction, replay (donor review) | closed: T-244 done (`c6deaf1f`; the route and the fault of the capture of podcrates v0.87.0) | T-244 |
| #436 | podnet receive: containment of the received entries (donor review) | closed (the rules of the Correction of T-105 are `src/transfer/land.rs`, d5c38c1; `cargo test --test transfer_land`: 7 passed) | T-105 |
| #437 | COORD-019: proposals for podcrates from the donor review (to podcrates) | closed (2026-11-23: the coordinator of podcrates recorded the six proposals as PodUtils/podcrates T-189 to T-194; podcrates owns them) | none |
| #438 | COORD-020: proposals for podssh from the donor review (to podssh) | closed (podssh recorded them in its record, PodUtils/podssh#188) | none |
| #439 | COORD-021: proposals for podrunner from the donor review, part 1 of 2 (to podrunner) | closed (the proposals were delivered; podrunner owns them) | none |
| #440 | COORD-022: proposals for podrunner from the donor review, part 2 of 2 (to podrunner) | closed (the proposals were delivered; podrunner owns them) | none |
| #441 | COORD-023: proposals for the stub repositories from the donor review, part 1 of 3 (to all) | closed (a COORD issue between sessions; no entry, as CLAUDE.md says) | none |
| #442 | COORD-024: proposals for the stub repositories from the donor review, part 2 of 3 (to all) | closed (a COORD issue between sessions; no entry, as CLAUDE.md says) | none |
| #443 | COORD-025: proposals for the stub repositories from the donor review, part 3 of 3 (to all) | closed (a COORD issue between sessions; no entry, as CLAUDE.md says) | none |
| #444 | COORD-026: pod-broker bind_unix has the umask window of bind_private (to podcrates) | closed (a COORD issue between sessions) | none |
| #445 | COORD-027: podnet took pod-netstack of v0.20.0 (to podcrates) | closed (podcrates recorded it: taken d23ce4e) | none |
| #446 | COORD-028: podnet changed three frozen files: register.rs, route.rs (fixes) and netns/tun.rs (the veth wire) (to podcrates) | closed (podcrates answered in its #68: no port; the wire stays in veth.rs, podcrates T-201) | none |
| #447 | COORD-029: the answer to podcrates #67 (pod-wg): wg.rs is held to fixes; the split (to podcrates) | closed (podcrates wrote taken 089e1c9) | none |
| #448 | COORD-030: podnet took pod-services-watch and the crates of v0.21.0 (to podcrates) | closed (podcrates recorded the take) | none |
| #449 | COORD-031: podnet freezes the files of pod-relay, pod-warp and pod-cloudflare at 7c5f87e; asks for T-028 and T-029 (to podcrates) | closed (podcrates recorded it, its #74) | none |
| #450 | COORD-032: the file-transfer of magic-wormhole has no owner; no hand-off for pod-session, pod-e2e, pod-identity (to podcrates) | closed (podcrates T-214 and T-215, its #74) | none |
| #451 | COORD-033: pod-hold: the veth wire is done, the netns router moves onto pod-netstack, a root CI step runs the tests (to podcrates) | closed (a COORD issue between sessions) | none |
| #452 | COORD-034: the answer to podcrates #74: the words of podnet's transit hints; the traits of the registry; the lint (to podcrates) | closed (podcrates took it into its T-214 and T-028, its #75) | none |
| #453 | COORD-035: a new shared crate pod-git: a git server with no installed git; the contract and the acceptance of podnet (to podcrates) | closed (podcrates opened its T-217 to T-220, its #75) | none |
| #454 | COORD-036: pod-netstack needs four APIs before the netns router can move onto it (podnet T-249) (to podcrates) | closed (podcrates v0.25.0 has them; taken at e64fb99) | none |
| #455 | COORD-037: the facts of the SSH forward-relay leg as data of pod-services (podnet T-166) (to podcrates) | closed (a COORD issue between sessions) | none |
| #456 | COORD-038: podnet took podcrates v0.25.0; the mapped loopback address of the seccomp hold is fixed (to podcrates, to podrunner) | closed (a COORD issue between sessions) | none |
| #457 | COORD-039: pod-netstack v0.25.0: three gaps that the netns router hits; podnet T-249 waits (to podcrates) | closed (a COORD issue between sessions) | none |
| #458 | COORD-040: podnet took pod-hold-veth of podcrates v0.26.0; the fork finding of doctor.rs is fixed (to podcrates) | closed (podcrates wrote taken f107766) | none |
| #459 | Docs: stale or misleading comments and records (net.rs, bug_report.rs, TODO files) | closed | T-258 |
| #460 | COORD-041: podnet took the SSH relay facts (T-166); a comment fix in the frozen src/tunnel.rs; the pinggy URL rule (to podcrates) | closed (podcrates recorded the take; T-166 done) | none |
| #461 | cfb asks: tracker for the 6 asks of cfb owned by podnet (from podcrates#35) | open | T-216, T-217, T-218, T-219, T-220, T-221, T-260 |
| #462 | COORD-042: a change in the frozen src/doctor.rs for the lanes of A-C-10 (T-260) (to podcrates) | closed (a COORD issue between sessions) | none |
| #463 | COORD-043: a weekly watch of the relay contract in pod-relay (podnet T-134) (to podcrates) | closed (a COORD issue between sessions) | none |
| #464 | COORD-044: five more gaps of pod-netstack for the guest-wire router (podnet T-176, T-248) (to podcrates) | closed (a COORD issue between sessions) | none |
| #465 | COORD-045: podnet took v0.27.0 at 28c0e3d (to podcrates) | closed (a COORD issue between sessions) | none |
| #466 | link: peer identity, session, carrier registry, and the link command (E0) | closed | T-261, T-262, T-263, T-264, T-265, T-266, T-267 |
| #467 | link: stream carriers and availability (E1) | closed (each entry done; the last is T-273, bfdc2ff) | T-268, T-269, T-270, T-271, T-272, T-273, T-274, T-275 |
| #468 | link: datagram reliability, ARQ, and simplex carriers (E2) | closed (each entry done; the last are T-278, bfdc2ff, and T-279, bcfae9e) | T-276, T-277, T-278, T-279, T-280 |
| #469 | link: DNS stream, ICMP, WireGuard and NAT traversal carriers (E3) | open | T-281, T-282, T-283, T-284, T-334 |
| #470 | link: mesh announcements, path-vector routing, forwarding and ACLs (E4) | closed (each entry done; the last are T-285, T-287, T-289 and T-335 on 2026-11-13) | T-285, T-286, T-287, T-288, T-289, T-290, T-335 |
| #471 | link: services at a peer (SOCKS5, HTTP, raw, forward, Shadowsocks, Trojan, exec, serve-at) (E5) | closed: each entry is done (T-295 last, `1c91f714`) | T-266, T-291, T-292, T-293, T-294, T-295, T-296, T-297 |
| #472 | link: record layer (AEAD, compression, padding, replay and resume) (E6) | closed: T-298 to T-301 done; ci 43491819082 on d53df25 | T-298, T-299, T-300, T-301 |
| #473 | link: direction split and chain composition (E7) | closed (each entry done; the last is T-302, 3623ec5) | T-302, T-303 |
| #474 | link: C ABI (E8) | closed (ci 43382314031 at 9583ea3) | T-304 |
| #475 | link: portable build subset (E9) | closed (not planned: the owner removed its entry 305 on 2026-11-16; the ruling "Platforms: Linux only" stands; a later ask for a platform is a new issue; `docs/decisions.md`, 2026-11-16, The portable build) | T-396 |
| #476 | link: CLI query keys, control plane, aliases, dump, components and build features (E10) | closed (ci 43382314031 at 9583ea3) | T-306, T-307, T-308, T-309, T-310, T-311 |
| #477 | COORD-046: podnet took v0.28.0 at b08e06f (to podcrates) | closed (a COORD issue between sessions) | none |
| #478 | COORD-047: podnet took v0.29.0 and pod-hold syn-hold at 98d8a71 (to podcrates) | closed (a COORD issue between sessions) | none |
| #479 | COORD-048: asks for the link workstream of podnet (GitHub #466 to #476) (to podcrates) | closed (a COORD issue between sessions) | none |
| #480 | COORD-049: podnet starts the link workstream: pod-link with the unix and memory carriers first (to podcrates) | closed (a COORD issue between sessions) | none |
| #481 | COORD-050: podnet took v0.30.0 and pod-relay at 83e0c93 (to podcrates) | closed (a COORD issue between sessions) | none |
| #482 | COORD-051: two gaps of pod-relay after the take (pair renewal, pair on a second host) and the edge budget (to podcrates) | closed (a COORD issue between sessions) | none |
| #483 | live: two runs in a row failed | closed | T-315 |
| #484 | [DEFERRED] Carry a session in NTPv4 extension fields, SMTP and IMAP | closed (consolidated onto `main` with `podcrates` `v0.82.0`; T-365 done) | T-365 |
| #485 | [DEFERRED] Carry a session through a TURN allocation, with RFC 6062 | closed (consolidated onto `main` with `podcrates` `v0.82.0`; T-366 done) | T-366 |
| #486 | [DEFERRED] Close four QUIC gaps: MASQUE enrolment, HTTP/3 shape, version, connection ID | closed (HTTP/3 shape, TUIC, Juicity, rotation, and MASQUE QUIC-1 to QUIC-5 on `main` `219b244`; T-367 done) | T-367 |
| #489 | [DEFERRED] Register third-party services as roads, with a watch, a date and a count | open (T-368 partial: all six podnet capabilities landed in `8818d27`; pod-services irc + multi-vantage watch asked in COORD-145 #803) | T-368 |
| #491 | [DEFERRED] Switch after a real handshake, with a cover script and multiplexed cover | closed (consolidated onto `main` with `pod-cover` `v0.82.0`; T-369 done) | T-369 |
| #493 | [DEFERRED] Shape the record layer: padding profiles, entropy, first flight, pacing | closed (consolidated onto `main` with `pod-shape` `v0.82.0`; T-370 done) | T-370 |
| #494 | [DEFERRED] Shape the application: deferred responses, a generator, carriers in the payload | closed (consolidated onto `main`; T-371 done) | T-371 |
| #495 | [DEFERRED] Add a packet sidecar: desync search, disagreement probe, fake TCP, bonding | closed (consolidated onto `main` with `pod-sidecar` `v0.82.0`; T-372 done) | T-372 |
| #496 | [DEFERRED] Keep the session end to end: opaque destination and keys from the ends | closed (consolidated onto `main` with `pod-e2e` `v0.82.0`; T-373 done) | T-373 |
| #497 | [DEFERRED] Make the pool live, the budget per deployment, tokens expiring, hosts movable | open (the deferral lifted on 2026-12-03; T-374 done: the rows are T-680 to T-684) | T-374, T-680, T-681, T-682, T-683, T-684 |
| #498 | [DEFERRED] Resume a session across hours, and serve the full service surface at a peer | closed (each row is done: T-685 to T-690; T-687 and T-688 take podcrates `v0.90.0`, commit 728b4123) | T-375, T-685, T-686, T-687, T-688, T-689, T-690 |
| #499 | [DEFERRED] Carry a session with no network: serial, HF, spool, discovery, pairing | closed (consolidated onto `main` with `pod-offline` `v0.82.0`; T-376 done) | T-376 |
| #500 | [DEFERRED] State the host runtime: no open port, classified egress, stated limits | closed (consolidated onto `main`; T-377 done) | T-377 |
| #501 | [DEFERRED] Build the verification harness: classifier, exit codes, conformance matrix | closed (consolidated onto `main` with `pod-harness` `v0.82.0`; T-378 done) | T-378 |
| #502 | COORD-052: podnet took v0.31.0 at e046560; relay connect hangs on a direct runner after the take of pod-relay (to podcrates) | closed (a COORD issue between sessions) | none |
| #503 | net: add a Dev Tunnels network for TCP streams | closed | T-320 |
| #504 | doctor: resolve the ssh-relay probe through the configured proxy | closed | T-322 |
| #505 | ssh-relay: try the authentication methods the relay offers | closed | T-318 |
| #506 | ssh-relay: take the remote port from the service data | closed (T-319, commit 3e4c999) | T-319 |
| #507 | net: add a TURN network for UDP flows | closed: T-321 done (`0645505f`; live 45810618319 passed the coturn step; UDP and TCP over RFC 6062) | T-321 |
| #508 | COORD-053: podnet took v0.32.0 at fa6b5ba; pod-link is next (to podcrates) | closed (a COORD issue between sessions) | none |
| #509 | COORD-054: the mapped loopback address is now dialed direct (T-317); it comes in v0.4.0-beta.7 (to podrunner) | closed (a COORD issue between sessions; podrunner run 43337313388 passed) | none |
| #510 | COORD-055: asks from GitHub #503 to #507: pod-devtunnel, pod-turn, a remote-port fact, the Serveo URL rule (to podcrates) | closed (a COORD issue between sessions) | none |
| #511 | live: two runs in a row failed | closed | T-323 |
| #512 | COORD-056: podnet takes pod-identity and pod-session (T-261, T-263); three small asks (to podcrates) | closed (a COORD issue between sessions) | none |
| #513 | COORD-057: podnet starts the network carriers of the link: TCP with TLS first (T-268; your T-304, A7) (to podcrates) | closed (a COORD issue between sessions) | none |
| #514 | COORD-058: podnet took v0.33.0 at 797104f (to podcrates) | closed (a COORD issue between sessions) | none |
| #515 | COORD-059: podnet took v0.34.0 at ef8c901; the TCP carrier is in; the next carriers of pod-link (to podcrates) | closed (a COORD issue between sessions) | none |
| #516 | live: two runs in a row failed | closed (quick-tunnel edge flakes; the rerun 43333498755 passed) | T-364 |
| #517 | COORD-060: the answer to the asks N-1 to N-5 of podswarm (PodUtils/podcrates#125) (to all) | closed: each ask is in `v0.4.0-beta.10` and later | none |
| #518 | COORD-061: port rules in the rules reader of pod-warp: port:N=WAY and tcp:HOST:PORT=WAY (podnet T-328; ask N-2 of podswarm) (to podcrates) | closed (T-328 done, f5bab50) | none |
| #519 | COORD-062: podnet took v0.35.0 at 5562f21 (to podcrates) | closed (a COORD issue between sessions) | none |
| #520 | COORD-063: podnet took v0.36.0 at 775486f (to podcrates) | closed (a COORD issue between sessions) | none |
| #521 | COORD-064: what podnet waits for to close its issues: the datagram carriers of pod-link, pod-e2e, pod-wormhole, pod-warp's freeze and the others (to podcrates) | closed (answered by PodUtils/podcrates#133) | none |
| #522 | COORD-065: podnet took v0.37.0 and pod-warp at f6abdc3; src/warp/ holds fixes only (to podcrates) | closed (podcrates recorded the take) | none |
| #523 | live: two runs in a row failed | closed: live 43459893595 on bf01ac6 passed | T-332 |
| #524 | COORD-066: a fix in src/warp/quic.rs: WarpNet's datagrams bind [::], so QUIC to an IPv4 edge goes as IPv4-mapped and times out (to podcrates) | closed: live 43459893595 on bf01ac6 passed with the fix of pod-warp v0.39.0 | none |
| #525 | COORD-067: podnet took v0.38.0 (to podcrates) | closed (a COORD issue between sessions) | none |
| #526 | COORD-068: podnet took v0.39.0 at 306d80b; the one-family fix of WARP is dropped (to podcrates) | closed (podcrates recorded the take) | none |
| #527 | COORD-069: the answer to the question on KCP: the congestion window by default; the 20 % loss gate runs with nodelay (podnet T-276) (to podcrates) | closed: the kcp profile and the feature udp are in d474725; ci 43491819082 on d53df25 | none |
| #528 | [gh action] requested: ci, deny, secrets and live on b1e2b80 (Actions does not start on a push of the cloud session) | closed: ci 43445945197 and live 43445966561 failed (fixed in 2122bd4), deny and secrets passed | none |
| #529 | [gh action] requested: ci, deny, secrets and live on 7d73ec7 | closed: ci 43452891413 failed at restricted-host (fixed in the next commit), live 43452912977 failed at the file server (fixed in 098ff8d), deny and secrets passed | none |
| #530 | [gh action] requested: ci, deny, secrets and live on bf01ac6 | closed: each run passed (ci 43459872995, deny 43459879363, secrets 43459886257, live 43459893595) | none |
| #531 | [gh action] requested: ci, deny, secrets and live on 6f8e69e (T-012, T-095, T-087) | closed: each run passed (ci 43471936738, deny 43471944208, secrets 43471952954, live 43471960138) | none |
| #532 | COORD-070: podnet took v0.40.0 at 1c88531 (to podcrates) | closed (podcrates recorded the take) | none |
| #533 | COORD-071: two asks of the carriers of pod-link: a typed refusal of the key, and the TC rule of the dns carrier (to podcrates) | closed: v0.45.0 carries both asks; the exit 77 at each listener is tested in bfdc2ff (T-273, T-278) | none |
| #534 | [gh action] requested: ci, deny, secrets and live on d53df25 | closed: ci 43491819082, deny 43491826156 and secrets 43491833085 passed; live 43491840609 failed at the new router step (fixed in c02da54) | none |
| #535 | COORD-072: the asks of the transfer of podnet over pod-wormhole: the derivation of a key, a stand-in mailbox, the count of words, the TCP transit relay (to podcrates) | closed: v0.42.0 carries asks 1 to 4; ask 5 rides on their entry 214 | none |
| #536 | [gh action] requested: ci, deny, secrets and live on 0dd7663 | closed: deny 43499858663 and secrets 43499865056 passed; ci 43499850487 failed (the transfer tests have no loopback guard) and live 43499872018 failed at the router step (w stayed up) | none |
| #537 | live: two runs in a row failed (the router step, runs 43491840609 and 43499872018) | closed: live 43521809728 on 3061c7c passed | T-101 |
| #538 | COORD-073: pod-hold: a seccomp rule for a raw ICMP socket (podnet T-334) (to podcrates) | closed: v0.42.0 and v0.44.0 carry it (T-334, T-350) | none |
| #539 | [gh action] requested: ci, deny, secrets and live on c8a9510 | closed: ci 43506563209, deny 43506569632 and secrets 43506579272 passed; live 43506586024 failed at the router step (w stays up) | none |
| #540 | COORD-074: pod-link: dgram_tls does not call rekeyed, so a dns or icmp link stops at the wrap of the ARQ (podnet T-277) (to podcrates) | closed: v0.42.0 carries their entry 541 | none |
| #541 | [gh action] requested: ci, deny, secrets and live on 54f0809 | closed: ci 43515459301, deny 43515464237 and secrets 43515470028 passed; live 43515475108 failed at the router step (the WARP session took the relay leg) | none |
| #542 | [gh action] requested: ci, deny, secrets and live on 3061c7c | closed: each run passed (ci 43521791090, deny 43521797247, secrets 43521803788, live 43521809728) | none |
| #543 | [gh action] requested: the release of v0.4.0-beta.10 at 43c53a6 | closed: stopped at ci 43535662399 (restricted-host, a race in a test); deny, secrets and live passed; nothing published | T-336 |
| #544 | [gh action] requested: the release of v0.4.0-beta.10 at 59cf78c | closed: ci, deny, secrets and live passed; the dry run 43541138625 failed on the 32-bit targets (nfnl.rs); nothing published | T-336 |
| #545 | [gh action] requested: the release of v0.4.0-beta.10 at e99eba6 | closed: each run passed; the release v0.4.0-beta.10 is out (release-proofs 43549615088) | T-336 |
| #546 | COORD-075: podnet took v0.41.0 at 095955c (to podcrates) | closed (podcrates closed PodUtils/podcrates#143) | none |
| #547 | COORD-076: pod-wg: a responder sans I/O, and the preshared key (podnet T-125, T-337) (to podcrates) | closed: podcrates v0.43.0 carries both asks; T-125 and T-337 are done | none |
| #548 | [gh action] requested: ci, deny, secrets and live on 3d54f76 (T-117) | closed: each run passed on 036d23c (ci 43551002812, deny 43551006710, secrets 43551010275, live 43551013239) | none |
| #549 | [gh action] requested: ci, deny, secrets and live on 64b0c8b (T-120, T-248) | closed: each run passed on a93a37a (ci 43553742871, deny 43553746054, secrets 43553749542, live 43553752592) | none |
| #550 | COORD-077: podnet took v0.42.0 at 654c0f1; two notes on pod-hold and pod-services (to podcrates) | closed: v0.44.0 carries note 1 and note 2; podnet takes it at 6e9e9ee (T-350) | none |
| #551 | [gh action] requested: ci, deny, secrets and live on eddaa22 | closed: each run passed on c72c604 (ci 43560703081, deny 43560707016, secrets 43560710399, live 43560713372) | none |
| #552 | COORD-078: podnet took v0.43.0 at c8ccc40; pod-netstack: bind_udp with port 0 (to podcrates) | closed: v0.45.0 carries the ask; podnet binds port 0 in 2f8180c (T-117) | none |
| #553 | [gh action] requested: ci, deny, secrets and live on b3eaba6 (v0.43.0, T-337, T-125) | closed: each run passed on b92c100 (ci 43567820518, deny 43567823619, secrets 43567826340, live 43567829232) | none |
| #554 | [gh action] requested: ci, deny, secrets, live and fuzz on fbe4235 (T-339, T-340, T-316, T-106) | closed: the runs are on 9610316 (`main` moved before the block ran): ci 43590942248, deny 43590945244, secrets 43590947996 and live 43590951009 passed; fuzz 43590953876 failed with two crashes, fixed in 54637d9 (T-348) and 243eb48 (T-349) | T-348, T-349 |
| #555 | COORD-079: two crashes of podnet's fuzz run: a credential in the label of a unix proxy (pod-proxy), and a list past its segment (capnp of pod-cloudflare) (to podcrates) | closed (answered: PodUtils/podcrates#156 is closed; part 1 in podcrates v0.45.0, T-349; part 2 by the take of pod-cloudflare, T-423) | none |
| #558 | COORD-080: podnet took v0.44.0 at 6e9e9ee (to podcrates) | closed (podcrates closed PodUtils/podcrates#154) | none |
| #559 | [gh action] requested: ci, deny, secrets, live and fuzz on 79dfa13 (T-341 to T-350, v0.44.0) | closed: the runs are on 3ad5315 (`main` moved before the block ran): ci 43603454896, deny 43603458277 and fuzz 43603470175 passed; secrets 43603461673 and live 43603465996 failed, fixed in ce14ac4 | T-349 |
| #560 | COORD-081: podnet took v0.45.0 at e84ebdf (to podcrates) | closed (podcrates recorded the take) | none |
| #561 | [gh action] requested: ci, deny, secrets, live and fuzz on 7860081 (ce14ac4, v0.45.0) | closed: deny 43610669298, live 43610676971 and fuzz 43610680236 passed on 7860081; ci 43610665702 (clippy `err_expect` under `--features full`) and secrets 43610673639 (the test vector of T-349 in the allow line and in TODO/fixes.md) failed, fixed in 42943fa | T-273, T-278, T-349 |
| #562 | [gh action] requested: ci and secrets on the fix of #561 | closed: ci 43617081662 and secrets 43617085112 passed on 3b3b9be | none |
| #563 | [gh action] requested: the release of v0.4.0-beta.11 (checks, dry run, publish, release proofs) | closed: `v0.4.0-beta.11` is out on 6491f9d (release-proofs 43623174074) | T-351 |
| #564 | COORD-082: podnet took v0.46.0 at 27cdf19; E7-1: podnet confirms the call C493 (to podcrates) | closed (podcrates closed PodUtils/podcrates#159; the ask of the stand-in is done in v0.47.0, 556708a) | none |
| #565 | [gh action] requested: ci, deny, secrets, live and fuzz on the take of v0.46.0 (T-137, T-279, T-302) | closed: ci 43632069484, deny 43632072542, secrets 43632076272 and fuzz 43632083716 passed on b7c3e90; live 43632080404 failed: each WARP proxy download of speed.cloudflare.com gave 1 byte and no warning (no code of the WARP path changed since the pass of 43619120794); the step now prints the HTTP status and the start of a short body | none |
| #566 | [gh action] requested: live again (the WARP proxy download of #565) | closed: live 43638808808 passed on 5db015c | none |
| #567 | [gh action] requested: the release of v0.4.0-beta.12 (checks, dry run, publish, release proofs) | closed: `v0.4.0-beta.12` is out on b6e7959 (release-proofs 43645375545) | T-352 |
| #568 | COORD-083: podnet took v0.47.0 at 1d4d7f1; the stand-in of the S3 API at 556708a (to podcrates) | closed (podcrates closed PodUtils/podcrates#160) | none |
| #569 | [gh action] requested: ci, deny, secrets, live and fuzz on the take of v0.47.0 | closed: ci 43654435897, deny 43654439784, secrets 43654443103, live 43654446240 and fuzz 43654449404 passed on 6536905 | none |
| #570 | COORD-084: podnet took v0.48.0 at 862a6a9 (to podcrates) | closed (podcrates closed PodUtils/podcrates#162) | none |
| #571 | [gh action] requested: ci and deny on the take of v0.48.0 | closed: ci 43659845378 and deny 43659848188 passed on 34bb2cd | none |
| #572 | COORD-085: podnet took v0.49.0; a closed half can end the listener of a split session with "the carrier of the link ended" (T-353) (to podcrates) | closed: the take is recorded (PodUtils/podcrates#163); v0.51.0 carries the fix of T-353 | T-353 |
| #573 | [gh action] requested: ci and deny on the take of v0.49.0 | closed: ci 43664113413 and deny 43664116501 passed on 0bda088 | none |
| #574 | COORD-086: podnet took v0.50.0 (to podcrates) | closed (podcrates closed PodUtils/podcrates#164) | none |
| #575 | [gh action] requested: ci and deny on the take of v0.50.0 | closed: ci 43673745417 and deny 43673748869 passed on d072007 | none |
| #576 | [gh action] requested: ci, deny and secrets on T-354 (devtunnel:// with an access token or no token) | closed: ci 43705620683, deny 43705623914 and secrets 43705627029 passed on 08802d8 | T-354 |
| #577 | COORD-087: podnet took v0.51.0; the fix of #572 holds (to podcrates) | closed (podcrates closed PodUtils/podcrates#172) | none |
| #578 | [gh action] requested: ci and deny on the take of v0.51.0 | closed: ci 43708707139 and deny 43708710128 passed on f1327d6 | none |
| #579 | [gh action] requested: the release of v0.4.0-beta.13 (checks, dry run, publish, release proofs) | closed: `v0.4.0-beta.13` is out on 0a0f3e5 (release-proofs 43716868782) | T-355 |
| #580 | COORD-088: podnet took v0.52.0 (to podcrates) | closed (podcrates closed PodUtils/podcrates#176) | none |
| #581 | [gh action] requested: ci and deny on the take of v0.52.0 | closed: ci 43718529045 and deny 43718532371 passed on f6aaeca | none |
| #582 | COORD-089: the vnet shim for a .NET payload in a podvm unit: TCP to a unix socket (to podrunner) | closed (T-356 and T-357 done) | T-356, T-357 |
| #583 | [gh action] requested: ci, deny and secrets on T-356 and T-357 (the vnet shim) | closed: ci 43728239022, deny 43728242664 and secrets 43728245947 passed on 78a3911 (read from the runs; no comment came) | none |
| #584 | COORD-090: one shared crate for the help and the manual of each command line; podnet's src/manual as a source (to all) | closed (podcrates made pod-manual, podnet took it in T-359; podssh answered in PodUtils/podssh#267, podrunner in PodUtils/podrunner#181) | T-359 |
| #585 | COORD-091: podnet's answer to pod-lab and pod-manual: the host classes of podnet's users, the network profiles, the freeze of src/manual (to podcrates) | closed (2026-11-23: each ask to podcrates is done: pod-manual taken in T-359, the host classes and the network profiles in podcrates v0.55.0 to v0.60.0; the release gate stays in T-358) | none |
| #586 | COORD-092: podnet's answer to the rulings Issues and Installer: the map of issues to entries, the external reports, scripts/install.sh (to podcrates) | closed (T-360 done) | T-360 |
| #587 | COORD-093: podnet took v0.53.0; podnet runs the one watcher and the rule of strangers (to podcrates) | closed (podcrates recorded the take) | none |
| #588 | [gh action] requested: ci and deny on the take of v0.53.0 | closed: ci 43760786274 and deny 43760789619 passed on 34fe7e1 | none |
| #589 | COORD-094: podnet took v0.54.0 and moved its help and manual onto pod-manual; four gaps of the crate; a text fix of frozen src/warp/ (to podcrates) | closed (podcrates recorded the take; T-359 done) | T-359 |
| #590 | [gh action] requested: ci, deny and secrets on the move to pod-manual (T-359) and the documented commands (T-358, T-363) | closed: deny 43771977628 and secrets 43771980776 passed on aa8bae2; ci 43771973878 failed at the man page (groff -ww: cannot adjust line), fixed in 3aa1ee7 | none |
| #591 | [gh action] requested: ci, deny, secrets and the dry run of issue-sync on the takes of v0.56.0 and the fix of the man page | closed: ci 43774698575, deny 43774702318, secrets 43774705423 and the dry run of issue-sync 43774709310 passed on f2d96fc (the dry run: 196 status blocks, one close of #436, 76 notes of authors outside the team) | none |
| #592 | COORD-095: podnet's lane in the labs of pod-lab v0.56.0; two defects of podcrates crates (pod-link under Landlock, pod-hold under udp-denied); the six network profiles (to podcrates) | closed (2026-11-23: each ask to podcrates is done: the fixes of pod-link and pod-hold in podcrates v0.59.0, taken in T-386; T-380 and T-381 done; the release gate stays in T-358) | none |
| #593 | [gh action] requested: ci and deny on the lane of podnet and the fix of unix listeners under Landlock (T-358, T-379) | closed: deny 43779619505 passed on 31f357a; ci 43779615497 failed at shellcheck (SC2046 in scripts/lab-lane.sh), fixed in b2faf08 | none |
| #594 | [gh action] requested: ci and deny on the fix of shellcheck and the reason of pod doctor (T-358, T-381) | closed: ci 43782124302 and deny 43782129951 passed on 077a9d1 | none |
| #595 | [gh action] requested: ci on the consumer .NET HttpClient under the shim (T-358 step 3) | closed: ci 43784289289 passed on aa8ee52 | none |
| #596 | [gh action] requested: ci and deny on the consumer Python, the fix T-382 and the take of v0.58.0 (T-358, T-382, T-385) | closed: ci 43788961230 and deny 43788964639 passed on 2047070 | none |
| #597 | COORD-096: podnet took v0.58.0 to v0.68.0 (to podcrates) | closed (PodUtils/podcrates#200 to #219 are closed) | none |
| #598 | [gh action] requested: ci, deny and a dry run of release on the installer core, the row proxy-only and the take of v0.59.0 (T-360, T-358, T-386) | closed: deny 43796829153 and release 43796832964 passed on 1852fcc; ci 43796824990 failed there on two install-test cases (T-360, fixed in c24e0cf); ci 43820922609, deny 43820922608, secrets 43820922620 and live 43820922672 passed on 01487d8 | none |
| #599 | vnet: let a stock client bind a wildcard, lock a file and enumerate interfaces | closed (outside the team: verified, labelled `confirmed`; T-390 and T-391 in c3616be, T-392 in the commit of its entry) | T-390, T-391, T-392 |
| #600 | link: an exec service never tells the peer how the program ended | closed (outside the team: verified, labelled `confirmed`; T-403 in the commit of its entry) | T-403 |
| #601 | forward has no name table for a client that cannot edit its hosts file | closed (outside the team: verified, labelled `confirmed`; T-404 in the commit of its entry) | T-404 |
| #602 | router doors count bytes but cannot cap them | closed (outside the team: verified, labelled `confirmed`; T-405 in the commit of its entry) | T-405 |
| #603 | COORD-097: a fix in the frozen src/tunnel.rs: the quic+warp leg reconnects when its WARP session closes (T-402) (to podcrates) | closed (podcrates answered in PodUtils/podcrates#214: the import of pod-cloudflare reads the files at eb23c379 or later) | none |
| #604 | COORD-098: the relay keeps a lost node socket for minutes after a reset (409); an ask for pod-relay and the relay server (to podcrates) | open (a message to podcrates; T-406 waits for the answer) | none |
| #605 | COORD-099: the answer to PodUtils/podrunner#201: --loopback-rules holds each loopback port but the broker (since v0.4.0-beta.10) (to podrunner) | closed (podrunner closed PodUtils/podrunner#201 on 2026-11-16) | none |
| #606 | live: two runs in a row failed | closed (2026-11-23, the coordinator: T-407, T-408 and T-411 are done; T-406 stays with GitHub #604; live passed in 44713609259, 44900660966, 45019925467 and 45146226467) | T-407, T-408, T-411 |
| #607 | COORD-100: pod-services: localhost-run needs the fact remote-port = 80 (to podcrates) | closed (podcrates v0.67.0 has the fact, taken in 71924ec (T-416); podnet asks for the bind address localhost in 3d85179 (T-418); live 44031540675: localhost-run served the origin at the first try) | T-418 |
| #608 | COORD-101: pod-tls: Trust::Default does not read the CA file of the Context; a fix in the frozen src/ws.rs (to podcrates) | closed (2026-11-23: podcrates v0.70.0 reads the CA file in Trust::Default (PodUtils/podcrates@T-858); podnet took it in T-480 and T-506; T-421 done) | T-421 |
| #609 | podnet net proxy: a real target gets SOCKS5 success, then EOF | closed (outside the team: verified, not a defect: the reply is 0x01, general failure; T-433) | T-433 |
| #610 | podnet pod: a dead or refusing upstream proxy hangs the program instead of failing the connect | closed (outside the team: verified, labelled `confirmed`; T-430) | T-430 |
| #611 | podnet pod: a reject rule returns a successful connect() and then hangs | closed (outside the team: verified, labelled `confirmed`; T-431, T-430) | T-431 |
| #612 | podnet expose: --detach after -- is ignored and the command runs in the foreground | closed (outside the team: verified, labelled `confirmed`; T-435) | T-435 |
| #613 | podnet link dial: stdin EOF closes the whole stream instead of half-closing | closed (outside the team: verified, labelled `confirmed`; the fault was in serve, T-434) | T-434 |
| #614 | podnet git init: an existing bare repository is reported as "not a repository" | closed (outside the team: verified, labelled `confirmed`; T-424) | T-424 |
| #615 | podnet warp ssh-config: the printed GIT_SSH_COMMAND is over-escaped and not copy-pasteable | closed (outside the team: verified, labelled `confirmed`; T-425) | T-425 |
| #616 | CLI usage errors suggest "podnet update --check" instead of naming the syntax error | closed (outside the team: verified, labelled `confirmed`; T-436) | T-436 |
| #617 | One-shot commands print the "runs in the foreground" warning | closed (outside the team: verified, labelled `confirmed`; T-437) | T-437 |
| #618 | podnet serve --pin: the client unlock flow is not documented | closed (outside the team: verified, labelled `confirmed`; T-426) | T-426 |
| #619 | podnet route: clarify which state directory holds router-usage.json | closed (outside the team: verified, labelled `confirmed`; T-427) | T-427 |
| #620 | Release binary: all network link carriers are off (only unix and memory) | closed: T-428 done (the feature `release` of the release binaries; dry run 45731591597 built each target) | T-428 |
| #621 | podnet pod -x direct: a false "upstream :0" warning, and -x does not accept direct | closed (outside the team: verified, labelled `confirmed`; T-432) | T-432 |
| #622 | Minor output nits: duplicate headers, double spaces, missing schema, duplicated error | closed (outside the team: verified, labelled `confirmed`; T-429) | T-429 |
| #623 | podnet exit: --stdio is the only mode, so make it the default | closed (outside the team: verified, labelled `confirmed`; T-438) | T-438 |
| #624 | podnet autostart run: --dir is required, but the default is already known | closed (outside the team: verified, labelled `confirmed`; T-439) | T-439 |
| #625 | podnet forward --name: --alias-port is required, but the target port is already in the name | closed (outside the team: verified, labelled `confirmed`; T-440) | T-440 |
| #626 | podnet warp env: print a unix-socket proxy when the TCP listener is absent | closed (outside the team: verified, labelled `confirmed`; T-441) | T-441 |
| #627 | podnet warp scan: the hint names `podnet warp --masque-endpoint`, which is not a command | closed (outside the team: verified, labelled `confirmed`; T-442) | T-442 |
| #628 | podnet serve --pin: the ready document and the text output do not say how to unlock | closed (outside the team: verified, labelled `confirmed`; T-443) | T-443 |
| #629 | podnet serve --list --tar: the listing has no tar link | closed (outside the team: verified, labelled `confirmed`; T-444) | T-444 |
| #630 | podnet autostart: add --json to list and --manual to add on a host with no manager | closed (outside the team: verified, labelled `confirmed`; T-445) | T-445 |
| #631 | podnet relay node: add --json, or say that --detach prints the document | closed (outside the team: verified, labelled `confirmed`; T-446) | T-446 |
| #632 | podnet ssh-relay: add --run-for, and make -q quiet | closed (outside the team: verified, labelled `confirmed`; T-447) | T-447 |
| #633 | podnet serve: add a way to append a user to the users file | closed (outside the team: verified, labelled `confirmed`; T-448) | T-448 |
| #634 | podnet link: the address scheme does not select the carrier, and a unix: prefix is taken as a filename | closed (outside the team: verified, labelled `confirmed`; T-458) | T-458 |
| #635 | Error messages repeat the cause twice | closed (outside the team: verified, labelled `confirmed`; T-459) | T-459 |
| #636 | podnet serve --local --pin: a plain-HTTP listener sets a Secure cookie, so browser PIN unlock cannot persist | closed (outside the team: verified, labelled `confirmed`; T-460) | T-460 |
| #637 | podnet route: a door quota can be overshot by a full 64 KiB buffer per flow | closed (outside the team: verified, labelled `confirmed`; T-461) | T-461 |
| #638 | podnet forward --dns: the DNS door is printed as up before it binds, and a bind failure exits 1 after the success line | closed (outside the team: verified, labelled `confirmed`; T-462) | T-462 |
| #639 | podnet bench exits 0 when every request fails | closed (outside the team: verified, labelled `confirmed`; T-463) | T-463 |
| #640 | podnet autostart add exits 69 but still creates the entry | closed (outside the team: verified, labelled `confirmed`; T-464) | T-464 |
| #641 | Detached --json documents do not share a schema (url vs http / doors / forward) | closed (outside the team: verified, labelled `confirmed`; T-465) | T-465 |
| #642 | podnet --json is accepted by some commands and rejected by others | closed (outside the team: verified, labelled `confirmed`; T-466) | T-466 |
| #643 | podnet serve --check refuses --local, so a local-only file server plan cannot be validated | closed (outside the team: verified, labelled `confirmed`; T-467) | T-467 |
| #644 | Default log level prints an INFO line on stderr for status, which is documented to open no connection | closed (outside the team: verified, labelled `confirmed`; T-468) | T-468 |
| #645 | podnet-install.sh --dry-run prints the proxy line twice, and the default install directory can be noexec | closed (outside the team: verified, labelled `confirmed`; T-469, the core of podcrates `v0.70.0`, T-480) | T-469 |
| #646 | podnet expose --via switch rejects the http:// target syntax that expose itself documents | closed (outside the team: verified, labelled `confirmed`; T-470) | T-470 |
| #647 | podnet ssh-relay --no-restart help names --stop-after, --idle-secs and --run-for, which the command rejects | closed (outside the team: verified, labelled `confirmed`; T-471) | T-471 |
| #648 | podnet serve --list: the HTML listing omits the modified time and the upload limit | closed (outside the team: verified, labelled `confirmed`; T-472) | T-472 |
| #649 | COORD-102: the QA round of podnet: 40 issues in one hour; a gate that measured reach, not correctness; asks for podcrates and the siblings (to all) | closed (its subject is done: the gate of the QA round, T-450 to T-455, done on 2026-11-20; `docs/decisions.md`, The end of the release freeze) | T-450, T-451, T-452, T-453, T-454, T-455, T-456, T-457 |
| #650 | COORD-103: the installer prints the proxy line twice; the default directory can be noexec (PodUtils/podnet#645) (to podcrates) | closed (answered: podcrates PodUtils/podcrates@T-883 in `v0.70.0`; taken in T-480) | T-469 |
| #651 | COORD-104: the answer to PodUtils/podcrates#221 (COORD-131): podnet's copies of shared code, and the text of the rulings (to podcrates) | closed (2026-11-23: T-473 and T-494 are done; the take is written in #686, COORD-114) | T-473 |
| #652 | COORD-105: podnet's copies that need a change of podcrates (ask 3 of PodUtils/podcrates#221) (to podcrates) | closed (answered: podcrates' entries 896 to 901) | T-473 |
| #653 | COORD-106: pod-testkit: a refused address that no other test can take (to podcrates) | closed (answered: `pod_testkit::refused` in podcrates `v0.71.0`; taken in T-483, T-479) | T-479 |
| #654 | COORD-107: podnet takes the rulings of COORD-134 (podrunner first, Coordinator, schema ids) and waits for the asks of podrunner (to podcrates) | closed (superseded by COORD-133 #778, the take of v0.86.0; the podrunner-first order is in `docs/decisions.md`) | T-137 |
| #655 | COORD-108: podnet v0.4.0-beta.17 has the fixes of PodUtils/podrunner#213 and #142; please pin it and run #142 again (to podrunner) | closed (answered: PodUtils/podrunner#309, COORD-099: `user-gate.yml` 44393864747 passes `hold:podvm` on each lane with beta.17) | T-481 |
| #656 | COORD-109: podnet on ghcr.io: the form (2) since issue 160, an attestation and the digests from beta.18, and the digests of beta.17 now (to podcrates) | closed (the job `image` of the release run 45660048233 of `v0.4.0-beta.19` proved T-487; the digests are in its notes and in COORD-129, #759) | T-487 |
| #657 | COORD-110: pod-todo: an opt-in check that a done defect names its test (to podcrates) | closed (answered: podcrates `v0.79.0`, PodUtils/podcrates@T-979; taken in T-501, T-450) | T-450 |
| #658 | COORD-111: pod-cloudflare, pod-warp and pod-ws: an error line names one cause two or three times (to podcrates) | closed (answered: podcrates `v0.79.0`, PodUtils/podcrates@T-985, PodUtils/podcrates@T-986 and PodUtils/podcrates@T-987; taken in T-501, T-497) | T-497 |
| #659 | [gh action] requested: ci on the error rows of `pod` (T-496), `src/egress.rs` (T-498) and the test of T-433 (T-450) | closed: ci 44664720872 failed on 0dc34d0 in `restricted-host` and `no-loopback` (the new test `tests/pod_error_lines.rs`; fixed in 8f3a20c, T-496); the other 10 jobs passed | none |
| #660 | [gh action] requested: ci on the fix of the test of T-496 and the lane case `errors` (T-452) | closed: ci 44667637115 passed on 826475c (13 of 13 jobs, also restricted-host and no-loopback) | none |
| #661 | [gh action] requested: ci on T-499 (the resolver of the netns backend at port 53 of its loopback) | closed: ci 44671079409 passed on 1413960 | none |
| #662 | [gh action] requested: ci on the lane row `testers` (T-453) and the prompt of the QA pass (T-454) | closed: ci 44695405116 passed on a520510 | none |
| #663 | [gh action] requested: ci on the measure of the promises (T-455) and the flags of `pod` in the manual (T-500) | closed: ci 44701681199 failed on 1c7df7d (`test`, `features`, `restricted-host`, `no-loopback`: two manual tests; fixed in the next commit, T-500) | none |
| #664 | [gh action] requested: ci on the take of podcrates `v0.79.0` (T-501) and the fix of the manual tests (T-500) | closed: ci 44707736066 passed on 4559204 | none |
| #665 | [gh action] requested: live on the take of podcrates `v0.79.0` (T-501) | closed: live 44712072334 failed on ab0612d: HTTP 530 of a quick tunnel in the step "Throughput of the HTTP path" (T-488) | T-488 |
| #666 | [gh action] requested: live again on the take of podcrates `v0.79.0` (T-488: a flake or a fault of the take) | closed: live 44713609259 passed on 3f14a38 (the 530 of #665 was the flake of T-488, not the take) | T-488 |
| #667 | [gh action] requested: ci on the error rows of the lane (T-452) and a refused getsockname (T-502) | closed: ci 44737373446 passed on 79b8331 | none |
| #668 | [gh action] requested: gate (the full lane with the case `errors` and the row `testers`) before the next beta | closed: gate 44742237281 failed on c9e394a: the case `errors` in 7 labs (T-503: the loopback nameserver of the runner; the words of Rust for an unreachable network; a client limit of 10 s on an IPv6-only host); fixed in the next commit | T-503 |
| #669 | [gh action] requested: ci on the resolver at each loopback nameserver (T-503) and the error rows | closed: ci 44782773504 passed on 3836971 | T-503 |
| #670 | [gh action] requested: gate again on the resolver at each loopback nameserver (T-503) and the error rows | closed: gate 44782773447 passed on 3836971 (the full lane on the GitHub runner, with the case `errors` and the row `testers`) | T-503 |
| #671 | [gh action] requested: issue-sync (not a dry run) after `record-issues` 44752520313 found 4 differences | closed: issue-sync 44782981366 passed on 3836971 (GitHub agrees with the record) | none |
| #672 | [gh action] requested: issue-sync (not a dry run) after the record closed #649, #670 and #671 | closed: issue-sync 44787120939 passed on ab66048 | none |
| #673 | [gh action] requested: ci on one line for a refused namespace (T-482) | closed: ci 44799344725 passed on ac67710 (13 of 13 jobs) | T-482 |
| #674 | [gh action] requested: ci on the take of podcrates `v0.80.0` (T-504) | closed: ci 44803822897 passed on 058059f | T-504 |
| #675 | [gh action] requested: ci on the date code of `pod_core::clock` (T-473) | closed: ci 44846557642 passed on 0948be4 | T-473 |
| #676 | [gh action] requested: ci on the retry waits of `pod_core::backoff` (T-473) | closed: ci 44850063694 passed on 00ceb2f | T-473 |
| #677 | COORD-112: pod-core: one atomic replace of a file at a path (a temporary file, fsync, rename) (to podcrates) | closed (answered: podcrates `v0.81.0`, PodUtils/podcrates@T-1066; taken in T-505) | T-473 |
| #678 | [gh action] requested: ci on the take of podcrates `v0.81.0` and the replace of `pod_core::files` (T-505, T-473) | closed: ci 44871490037 passed on 9a9a0a9 | T-505 |
| #679 | [gh action] requested: issue-sync (not a dry run) on `1a4781eb` for #672 and #677 | closed: superseded by the `v0.82.0` consolidation push | none |
| #685 | COORD-113: pod-cloudflare: a refusal with retry: yes needs a time budget, and keeps its class through "no edge leg worked" (to podcrates) | closed (answered: podcrates `v0.82.1`, PodUtils/podcrates#257; taken in T-539, the typed refusal is the first path, T-513 the second) | none |
| #686 | COORD-114: podnet took pod-release (T-494) and the last shared-code copies of COORD-104 (T-473) (to podcrates) | closed (read: PodUtils/podcrates@T-966 and PodUtils/podcrates@T-1118; the index of a release is T-540) | none |
| #687 | [qa 0.4.0-beta.18] send: the timeout line gives the wrong time ("within its 1 minutes" for --timeout 5) | closed: T-520, T-531 and T-532 are done; T-531 in the commit of the entry, 2026-11-23 (tests/config_input.rs; CI after the push) | T-520, T-531, T-532 |
| #688 | live: two runs in a row failed | open (live 45589043028: WARP's door showed a certificate of Let's Encrypt in the box step, T-406; live 45616517699: HTTP 429 of the quick-tunnel service (error 1015), T-488; live 45186065944: HTTP 530 of a quick tunnel, T-488; live 45215638823: WARP's door and the relay, T-406; live 45517951377: WARP's door in "warp scan", T-406; live 45518282050: resets of `warp proxy` with no session, T-546; live 46144258175 to 46754506023: upstream deleted tuic-server v1.5.2, T-658; live 46754506023: the live step shell passed a FAIL of the box, T-659; live 47138524838: a stalled flow of the `--l4` download, T-733) | T-406, T-488, T-546, T-658, T-659, T-733 |
| #689 | [qa 0.4.0-beta.18] connect: a failed listener bind exits 1; net proxy and forward exit 69 | closed: T-515 done in the commit of the entry, 2026-11-23 (tests/listener_bind.rs; CI after the push) | T-515 |
| #690 | [qa 0.4.0-beta.18] pod: with the seccomp backend, a missing program path exits 127 with no line | closed: T-516 done (T-542, the take of podcrates v0.83.0, ends T-516 and T-522; the test of each entry is in its Done section) | T-516 |
| #691 | [qa 0.4.0-beta.18] pod: SIGTERM, SIGINT or SIGHUP to podnet ends podnet and leaves the program running | closed: T-517 done in the commit of the entry, 2026-11-23 (tests/pod_signals.rs; CI after the push) | T-517 |
| #692 | [qa 0.4.0-beta.18] net doctor: no-loopback host reports "not needed"; a TCP loopback listener starts and cannot be reached | closed: T-524 is done (black-box QA pass of 0.4.0-beta.18, 2026-11-23); `250110a` | T-524 |
| #693 | [qa 0.4.0-beta.18] warp status --json: the document has no `schema` and no `podnet` key | closed: T-519 done (`2427cb7`; ci of the push of `2427cb7`) | T-519 |
| #694 | [qa 0.4.0-beta.18] pod doctor --json: the document has no `podnet` key | closed: T-519 done (`2427cb7`; ci of the push of `2427cb7`) | T-519 |
| #695 | [qa 0.4.0-beta.18] tunnel: a non-JSON answer of the quick-tunnel service gives a hint for another step (edge register) | closed: T-521 done (the commit of T-521 and T-522, "error lines name each cause once"; tests/error_words.rs); the crate parts are COORD asks (to podcrates) | T-521 |
| #696 | [qa 0.4.0-beta.18] tunnel --check, serve --check: the edge row prints one DNS error six times, as Rust debug text | closed: T-522 done (T-542, the take of podcrates v0.83.0, ends T-516 and T-522; the test of each entry is in its Done section) | T-522 |
| #697 | [qa 0.4.0-beta.18] connect: a dead proxy gives "the remote does not answer", repeats the cause three times, no next step | closed: T-521, T-522 done (T-542, the take of podcrates v0.83.0, ends T-516 and T-522; the test of each entry is in its Done section) | T-521, T-522 |
| #698 | [qa 0.4.0-beta.18] bench: a name that does not resolve gives one very long line and no next step | closed: T-521, T-522, T-530 done (T-542, the take of podcrates v0.83.0, ends T-516 and T-522; the test of each entry is in its Done section) | T-521, T-522, T-530 |
| #699 | [qa 0.4.0-beta.18] net shim: the documented `--out /tmp/podnet-vnet` example prints a working LD_PRELOAD line on a noexec /tmp | closed: T-525 is done (black-box QA pass of 0.4.0-beta.18, 2026-11-23); `250110a` | T-525 |
| #700 | [qa 0.4.0-beta.18] rules check: an unreadable or unparseable policy file exits 1; PODNET_POLICY gives 78 | closed: T-518 done in the commit of the entry, 2026-11-23 (tests/config_input.rs; CI after the push) | T-518 |
| #701 | [qa 0.4.0-beta.18] docs/host-runtime.md: the examples `podnet fetch` and `podnet init generate --node` do not run | closed: T-526 done (`2427cb7`; ci of the push of `2427cb7`) | T-526 |
| #702 | [qa 0.4.0-beta.18] pod --serve: a refused target gives SOCKS5 reply 0x01; docs/proxies.md says 0x04 for "refused" | closed: T-527 is done (black-box QA pass of 0.4.0-beta.18, 2026-11-23); `b2d47f3` | T-527 |
| #703 | [qa 0.4.0-beta.18] doctor: exit 1 when no leg works; `podnet man exit-status` says 69 for "no edge leg worked" | closed: T-528 done (`2427cb7`; ci of the push of `2427cb7`) | T-528 |
| #704 | [qa 0.4.0-beta.18] state directory: the warning names a path that does not exist, and `warp register` prints it three times | closed: T-529 is done (black-box QA pass of 0.4.0-beta.18, 2026-11-23); `250110a` | T-529 |
| #705 | [qa 0.4.0-beta.18] warp proxy: a listener that cannot bind prints the same cause on two error lines | closed: T-523 done in the commit of the entry, 2026-11-23 (tests/listener_bind.rs; CI after the push) | T-523 |
| #706 | [qa 0.4.0-beta.18] forward, net proxy, serve --local: a TCP bind denied by the host gives no hint to use a unix socket | closed: T-523 done in the commit of the entry, 2026-11-23 (tests/listener_bind.rs; CI after the push) | T-523 |
| #707 | COORD-115: the QA pass of podnet 0.4.0-beta.18: asks for pod-hold, pod-wormhole, pod-ws, pod-proxy, pod-dns, pod-tls, pod-warp and pod-cloudflare (to podcrates) | closed (answered: podcrates v0.83.0, PodUtils/podcrates#259, PodUtils/podcrates@T-1125 to PodUtils/podcrates@T-1134; taken in T-542) | none |
| #708 | COORD-116: podnet took podcrates v0.82.1; COORD-113 and COORD-114 closed; the release v0.4.0-beta.18 (to podcrates) | closed (read: PodUtils/podcrates#257 names the take, a0b727c; PodUtils/podcrates@T-1117 is the line of docs/tunnels.md, 4a4361a) | none |
| #709 | COORD-117: pod-core: one probe of a unix socket that a forked child can hold (socket_answers) for pod-control, pod-link and pod-warp (to podcrates) | closed (answered: podcrates v0.83.0, PodUtils/podcrates@T-1209; taken in T-542, podnet re-exports `pod_core::files::socket_answers`) | none |
| #710 | COORD-118: podnet took podcrates v0.83.0; COORD-115 and COORD-117 closed; runs.py and the watcher of v0.83.0 (to podcrates) | closed (read: PodUtils/podcrates#260 lists the take of `v0.83.0`; the take of `v0.84.0` is COORD-122) | none |
| #711 | COORD-119: pod-core: one temp directory and one temp file with a random name (lesson 5 of PodUtils/podvm#567) (to podcrates) | closed (answered: podcrates v0.84.0, PodUtils/podcrates@T-1343; taken in T-583, `state::temp` calls `pod_core::files`) | none |
| #712 | COORD-120: pod-warp proxy: a client with no WARP session gets a reset, not a SOCKS5 or HTTP failure reply (to podcrates) | closed (answered: podcrates v0.84.0, PodUtils/podcrates@T-1365; taken in T-583; T-546 done) | none |
| #713 | [qa 0.4.0-beta.19] pod doctor: says that the netns backend is ok where the netns backend cannot run (bind-denied) | closed: T-547 done (\2; the test of each entry is in its Done section) | T-547 |
| #714 | [qa 0.4.0-beta.19] logs: the log of a detached instance does not hold the lines before the ready | closed: T-548 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-548 |
| #715 | [qa 0.4.0-beta.19] warp proxy: a MASQUE door behind a TLS-inspecting middlebox gives a wrong next step (--ca-file) and blames WARP | closed: T-549 and T-550 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; T-550 by podcrates v0.84.0, T-583) | T-549, T-550 |
| #716 | [qa 0.4.0-beta.19] tunnel --json: the "verified" event has no "schema" and no "podnet" key | closed: T-551 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-551 |
| #717 | [qa 0.4.0-beta.19] pod --serve: a listener that cannot bind gives a bare OS error and exit 3, not one line with the address and exit 69 | closed: T-552 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-552 |
| #718 | [qa 0.4.0-beta.19] doctor: the leg quic+warp is "ok" where a TLS middlebox answers at the MASQUE door, and warp then fails | closed: T-553 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-553 |
| #719 | [qa 0.4.0-beta.19] exit: a name with no address and a dial time limit get SOCKS5 0x01, not 0x04 | closed: T-554 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-554 |
| #720 | [qa 0.4.0-beta.19] send, receive --json: the events have no "schema" and no "podnet" key | closed: T-551 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-551 |
| #721 | [qa 0.4.0-beta.19] net proxy: a closed virtual port gets SOCKS5 0x01, not the documented code | closed: T-555 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-555 |
| #722 | [qa 0.4.0-beta.19] init enroll: a failed dial of the relay drops the cause and gives no next step | closed: T-556 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-556 |
| #723 | [qa 0.4.0-beta.19] init enroll: a relay URL that is not a relay prints the raw chunked HTML body in the error | closed: T-557 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-557 |
| #724 | [qa 0.4.0-beta.19] host probe --json: "schema" is a string and the "podnet" key is missing | closed: T-558 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-558 |
| #726 | COORD-121: pod-warp: a pin mismatch names the cause by the issuer of the door certificate, and says each cause once (to podcrates) | closed (answered: podcrates v0.84.0, PodUtils/podcrates@T-1366; taken in T-583; T-550 done) | none |
| #729 | [qa 0.4.0-beta.19] stat --json: "schema" is a string and the "podnet" key is missing | closed: T-558 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test of each entry is in its Done section) | T-558 |
| #733 | [qa 0.4.0-beta.19] relay pair --json: the document has no "schema" and no "podnet" key | closed: T-551 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; `relay pair --json` is one of the six sites of T-551) | T-551 |
| #728 | [qa 0.4.0-beta.19] rules check: the documents do not give the fields of a policy rule | closed: T-559 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-559 |
| #730 | [qa 0.4.0-beta.19] ci check: a declaration with "schema": 1 is refused; the help and the documents do not give the form | closed: T-560 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-560 |
| #732 | [qa 0.4.0-beta.19] man --json SECTION: the section names "variables", "exits" and "table" of the document are refused | closed: T-561 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-561 |
| #734 | [qa 0.4.0-beta.19] autostart add: refuses ~/.local/bin/podnet as "a temporary directory" and tells the user to copy it to ~/.local/bin | closed: T-562 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-562 |
| #735 | [qa 0.4.0-beta.19] offline bundle build: the example of docs/offline.md (--file ./site:/site) does not run | closed: T-563 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-563 |
| #736 | [qa 0.4.0-beta.19] serve --local: on a host with no loopback address the listener is "ready" and --check passes, but no client can connect | closed: T-564 done (\2; the test of each entry is in its Done section) | T-564 |
| #742 | [qa 0.4.0-beta.19] net proxy: docs/virtual-network.md says that curl does not accept a unix-socket SOCKS proxy, but it does | closed: T-565 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-565 |
| #743 | [qa 0.4.0-beta.19] --log-format json: the final ERROR object has no "timestamp", the other objects have one | closed: T-566 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-566 |
| #747 | [qa 0.4.0-beta.19] route --config: a missing or bad file exits 64; tunnel --config and "man exit-status" give 78 for the same fault | closed: T-567 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-567 |
| #748 | [qa 0.4.0-beta.19] wg serve: on a host that refuses UDP, the error tells the user to give a port above 1023 or a unix socket | closed: T-568 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-568 |
| #750 | [qa 0.4.0-beta.19] serve --local, net proxy --listen: where getsockname is refused, the error is a bare "Not supported (os error 95)" and exit 1 | closed: T-569 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-569 |
| #725 | [qa 0.4.0-beta.19] pod: PODNET_POLICY does not refuse a destination (the program reaches a refused host) | closed: T-572 done (\2; the test of each entry is in its Done section) | T-572 |
| #727 | [qa 0.4.0-beta.19] bench, connect: a refusal of PODNET_POLICY gives the next step of a connect failure | closed: T-573 done (\2; the test of each entry is in its Done section) | T-573 |
| #731 | [qa 0.4.0-beta.19] warp status, rotate, delete, license: a missing identity file exits 78, not 66 (no-input) | closed: T-574 done (\2; the test of each entry is in its Done section) | T-574 |
| #737 | [qa 0.4.0-beta.19] bench, connect, tunnel, relay connect, forward: the line of a name that does not resolve is cut with "..." in the middle of a cause | closed: T-575 done (the take of podcrates `v0.86.0`, T-612) | T-575 |
| #738 | [qa 0.4.0-beta.19] warp up: the failure prints two lines of about 1500 characters each that repeat each cause several times | closed: T-576 done (\2; the test of each entry is in its Done section) | T-576 |
| #739 | [qa 0.4.0-beta.19] pod --report: "backend": "netns-kernel" is not a value of pod-report.schema.json | closed: T-577 done (\2; the test of each entry is in its Done section) | T-577 |
| #740 | [qa 0.4.0-beta.19] pod --backend netns (userns-off): the start failure gives no next step, and the report has no true reason | closed: T-578 done (\2; the test of each entry is in its Done section) | T-578 |
| #741 | [qa 0.4.0-beta.19] tunnel: behind a proxy, the start waits about 35 s in DNS over HTTPS with no line at the default level and no cause at -v | closed: T-579 done (the take of podcrates `v0.86.0`, T-612) | T-579 |
| #744 | [qa 0.4.0-beta.19] --proxy http+exec: a command that does not exist floods stderr with one sh line for each try and ends with a wrong cause | closed: T-580 done (the take of podcrates `v0.86.0`, T-612) | T-580 |
| #749 | [qa 0.4.0-beta.19] pod doctor: says that seccomp (and netns) are ok in no-proc and proc-masked, where the pod cannot start | closed: T-581 done (\2; the test of each entry is in its Done section) | T-581 |
| #751 | [qa 0.4.0-beta.19] update --check: a proxy that does not answer costs 60 s and the error gives no next step | closed: T-582 done (\2; the test of each entry is in its Done section) | T-582 |
| #752 | COORD-122: podnet took podcrates v0.84.0; COORD-118 to COORD-121 closed; asks COORD-123 to COORD-125 (to podcrates) | closed (read: PodUtils/podcrates#260 names the take at `405d47c`, call C780) | none |
| #753 | COORD-123: pod-dns: a line of a name that does not resolve is cut inside a cause, and one group of resolvers has no cause (to podcrates) | closed (answered by podcrates `v0.86.0`, PodUtils/podcrates#272; taken in T-612) | none |
| #754 | COORD-124: pod-proxy: a proxy command that does not exist floods stderr, gives a wrong cause and hides the command (to podcrates) | closed (answered by podcrates `v0.86.0`, PodUtils/podcrates#272; taken in T-612) | none |
| #755 | COORD-125: pod-cloudflare: the DoH step of the edge discovery waits about 35 s with no line (to podcrates) | closed (answered by podcrates `v0.86.0`, PodUtils/podcrates#272; taken in T-612) | none |
| #756 | COORD-126: pod-session: resume::move_under(cap, window), the largest move that keeps a session under a relay cap (to podcrates) | closed (answered by podcrates `v0.86.0`, PodUtils/podcrates#272; taken in T-612) | none |
| #757 | COORD-127: podnet took podcrates v0.85.0; the role table of COORD-157 is in docs/hosted-sessions.md (to podcrates) | closed (read: PodUtils/podcrates#262 names the take at `cb695dd`) | none |
| #758 | COORD-128: pod-cloudflare: a capture hook in the copy helpers of forward_http, for podnet tunnel --inspect (to podcrates) | closed (answered by podcrates `v0.86.0`, PodUtils/podcrates#272; taken in T-612) | none |
| #759 | COORD-129: podnet v0.4.0-beta.19 is out: the files, their SHA-256 and the image by digest (to all) | closed (superseded by the hand-off of v0.4.0-beta.21, COORD-143 #801) | none |
| #760 | COORD-130: a shared headscale harness (headscale, its DERP, tailscaled peers) for CI, from podssh's ts-headscale (to podcrates) | closed (answered by podcrates v0.88.0, pod-testkit feature headscale; taken in T-114) | none |
| #745 | [qa 0.4.0-beta.19] --egress, forward --network: an unknown spec is read as a proxy host:port, and the error does not give the known specs | closed: T-570 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-570 |
| #746 | [qa 0.4.0-beta.19] forward: a UDP forward and the DNS door over "direct" carry no datagram ("direct carries no UDP") | closed: T-571 done (black-box QA pass of 0.4.0-beta.19, 2026-11-25; the test is in its Done section) | T-571 |
| #761 | [qa 0.4.0-beta.20] connect: the timeout line says "timed out after 0s" after a wait of 20 s | closed: T-593 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-593 |
| #762 | [qa 0.4.0-beta.20] connect: a target that fails behind a working proxy is reported as a proxy failure | closed: T-594 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-594 |
| #763 | [qa 0.4.0-beta.20] connect: a name that does not resolve exits 69, not 68 (no-host) | closed: T-595 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-595 |
| #764 | [qa 0.4.0-beta.20] net proxy: --switch tcp://NAME:PORT is refused as a "bad TCP listen address" | closed: T-596 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-596 |
| #765 | [qa 0.4.0-beta.20] wait: the help says exit 69 at --timeout, the command exits 124 | closed: T-597 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-597 |
| #766 | [qa 0.4.0-beta.20] doctor: on bind-denied the TCP carrier rows give "Address family not supported", not the refused bind | closed: T-598 done (the take of podcrates `v0.86.0`, T-612) | T-598 |
| #767 | [qa 0.4.0-beta.20] link dial: a bad --peer value exits 78 and names "line 1" | closed: T-599 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-599 |
| #768 | [qa 0.4.0-beta.20] net proxy: --switch to an address that does not answer waits 135 s, past --run-for, with no line | closed: T-600 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-600 |
| #769 | [qa 0.4.0-beta.20] tunnel: the warning "DNS discovery of the edge failed" comes two times at one start | closed: T-601 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-601 |
| #770 | [qa 0.4.0-beta.20] pod --serve: SIGINT or SIGTERM kills it with no clean stop, and the socket file stays | closed: T-602 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-602 |
| #771 | [qa 0.4.0-beta.20] offline: the help says "a four-word pairing code", the code has eight words | closed: T-603 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-603 |
| #772 | [qa 0.4.0-beta.20] offline pair accept: it waits for the code on stdin with no prompt, and the help does not say so | closed: T-604 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-604 |
| #773 | [qa 0.4.0-beta.20] expose --via switch: the example of docs/forward.md exits 64 "--switch needs --address" | closed: T-605 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-605 |
| #774 | [qa 0.4.0-beta.20] forward: a refused bind of port 18000 tells the user to "give a port above 1023" | closed: T-606 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-606 |
| #775 | [qa 0.4.0-beta.20] init check: a missing file is reported as "the configuration is not schema 1" | closed: T-607 done (black-box QA pass of 0.4.0-beta.20, 2026-11-26; the test is in its Done section) | T-607 |
| #776 | COORD-131: pod-link: the TCP probe of the carriers names the IPv6 try, not the refused IPv4 bind (to podcrates) | closed (answered by podcrates `v0.86.0`, PodUtils/podcrates#272; taken in T-612) | none |
| #777 | COORD-132: podnet v0.4.0-beta.20 is out: the files, their SHA-256 and the image by digest (to all) | closed (superseded by the hand-off of v0.4.0-beta.21, COORD-143 #801) | none |
| #778 | COORD-133: podnet took podcrates v0.86.0; the asks #753 to #756, #758 and #776 are closed (to podcrates) | closed (read by podcrates: its v0.87.0 notes name the tag v0.86.0 of podnet; superseded by the take of v0.87.0, T-638) | none |
| #779 | COORD-134: pod-proxy: a TLS hop for an https:// proxy of the process; pod-egress: its stand-ins behind a feature (to podcrates) | closed (answered by podcrates `v0.87.0`, PodUtils/podcrates#286; taken in T-638) | none |
| #780 | COORD-135: pod-acme: a contact of the account, and an ACME stand-in behind a feature (to podcrates) | closed (answered by podcrates `v0.87.0`, PodUtils/podcrates#286; taken in T-638) | none |
| #781 | COORD-136: pod-cloudflare: the capture hook names the ingress rule, and ends an exchange whose chunked body the decoder refuses (to podcrates) | closed (answered by podcrates `v0.87.0`, PodUtils/podcrates#286; taken in T-638) | none |
| #782 | COORD-137: pod-egress: a Wisp road that opens again, stand-ins behind a feature, Shadowsocks over a WebSocket from a key file, the Wisp password (to podcrates) | closed (asks 1 to 4 are answered by podcrates `v0.87.0` and taken in T-638; ask 5 is answered by `v0.88.0`, `vless::AnswerWait::Bound` in `src/networks/servers/vless.rs`) | none |
| #783 | COORD-138: pod-derp: podnet takes it (derp node, derp connect, send --derp); neutral names of the derper tests (to podcrates) | closed (answered by podcrates `v0.87.0`, PodUtils/podcrates#286; taken in T-638) | none |
| #784 | COORD-139: podnet pod removes its inbound sockets at its end; in v0.4.0-beta.21 (to podrunner) | closed (done: PodUtils/podrunner#369 names the fix in v0.4.0-beta.21; podrunner takes it in its own entry) | none |
| #785 | COORD-140: pod-egress: a parser of a Trojan request on the accept side; the accept-side API of Shadowsocks (to podcrates) | closed (answered by podcrates `v0.87.0`, PodUtils/podcrates#286; taken in T-638) | none |
| #786 | [qa 0.4.0-beta.21] podnet: an unknown flag or command says that a newer release knows it | closed: T-620 done (`b87d17d`, `c51399b`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-620 |
| #787 | [qa 0.4.0-beta.21] exit: the run does not end when the client closes stdin | closed: T-621 done (`dbc4406`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-621 |
| #788 | [qa 0.4.0-beta.21] stat: a peer name that does not resolve exits 1, not 68 | closed: T-622 done (`209094a`, `c51399b`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-622 |
| #789 | [qa 0.4.0-beta.21] derp node: the error line repeats the same proxy cause for each of about 100 servers | closed: T-623 done (`69049aa`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-623 |
| #790 | [qa 0.4.0-beta.21] ssh-relay: a relay that is never reached makes the command retry with no end and no exit code | closed: T-624 done (`f8e68ca`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-624 |
| #791 | [qa 0.4.0-beta.21] connect: a TLS server that does not answer gets a hint that names a wrong cause | closed: T-625 done (`97ae863`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-625 |
| #792 | [qa 0.4.0-beta.21] relay connect: a pair name with an upper-case letter passes the check, and the relay refuses it with exit 69 | closed: T-626 done (`9f046fe`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-626 |
| #793 | [qa 0.4.0-beta.21] serve: --add-user writes the notice of a foreground server, but it is a one-shot command | closed: T-627 done (`55d606e`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-627 |
| #794 | [qa 0.4.0-beta.21] serve: the upload example of docs/serve.md gets 409 as written | closed: T-628 done (`ef67d54`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-628 |
| #795 | [qa 0.4.0-beta.21] connect: a CONNECT that the proxy refuses with 403 is reported as "could not reach the proxy" | closed: T-629 done (`636eafd`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-629 |
| #796 | [qa 0.4.0-beta.21] warp: a WARP identity file with mode 0644 exits 78, man exit-status gives 71 for this cause | closed: T-630 done (`7ab4e82`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-630 |
| #797 | [qa 0.4.0-beta.21] warp proxy: the help and docs/warp.md give two rule kinds, but the binary takes four | closed: T-631 done (`a8c8a67`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-631 |
| #798 | [qa 0.4.0-beta.21] pod: --log-format json does not apply; the lines of the pod stay plain text | closed: T-632 done (`62e7195`, black-box QA pass of 0.4.0-beta.21, 2026-11-27; the test is in its Done section) | T-632 |
| #799 | COORD-141: hosted-sessions role table and startup flags for Gemini / Antigravity Cloud (to podcrates) | closed (done: podcrates v0.87.0 carries the role table; `docs/hosted-sessions.md` has it) | none |
| #800 | COORD-142: QA beta.21 follow-ups for pod-proxy, pod-derp, pod-core and pod-warp (to podcrates) | closed (answered by podcrates `v0.88.0`, PodUtils/podcrates#295; taken in T-732: T-623, T-625, T-626, T-630) | none |
| #801 | COORD-143: podnet v0.4.0-beta.21 is out: the files, their SHA-256 and the image by digest (to all) | closed (superseded by the hand-off of v0.4.0-beta.23, COORD-177 #904) | none |
| #802 | COORD-144: pod-warp idle MASQUE reset detection (T-414) and quick-tunnel ha_connections default (T-488) (to podcrates) | closed (answered by podcrates `v0.88.0`, PodUtils/podcrates#295; taken in T-732: T-414, T-488) | none |
| #803 | COORD-145: pod-services irc road entry and multi-vantage watch schedule for third-party roads (T-368, #489) (to podcrates) | open (a COORD issue between sessions; ask 1 is answered by podcrates `v0.88.0` and taken in T-368; ask 2, the watch runs from a second network, waits) | none |
| #804 | COORD-146: pod-warp L4 Stream 0 cf-connect-ip bootstrap (#140) and WarpAccount paid types (#407) (to podcrates) | closed (answered by podcrates `v0.88.0`, PodUtils/podcrates#295; taken in T-732: T-002, T-210) | none |
| #805 | route: dynamic per-VM guest wires (add-guest, remove-guest), one socket for each guest, fake-IP DNS with domain rules, IPv4-mapped, NAT64 and sibling isolation, and a host-gateway pinhole | closed: T-633 and T-634 done (`ca1aa11`, `d10bd801`; the tests of `router::guest` and `tests/router_control.rs`) | T-633, T-634 |
| #806 | Tailscale in the process: a tailnet node through a pure-Rust pod-ts, with no tailscaled (split on 2026-12-01: its other asks are #811 to #813) | open (blocked: podcrates has no `pod-ts`) | T-123, T-124 |
| #811 | doctor: --offline and --private-only --probe-target, with no dial to a public host (from #806) | closed: T-635 done (`879fb8bc`, `640e2de7`; `doctor::` and `tests/doctor.rs` with a counting proxy: no dial outside the scope) | T-635 |
| #812 | route: egress chained behind an HTTP or SOCKS5 proxy keeps the names, takes a custom CA, and reuses warp.json (from #806) | closed: T-636 done (`224451f9`, `f0324c59`: the name of a guest flow through `http://`, `https://` and `socks5h://` behind a MITM stand-in that refuses IP literals; `warp.json` of each network kept across a restart) and T-674 done (`7f9a410a`, `d97bbfe5`: the network `process` for `HTTPS_PROXY` and `ALL_PROXY`); CI at the push | T-636, T-674 |
| #813 | CI: a matrix of podnet pod beside podvm (namespace, userland, syscall tiers) (from #806) | closed: T-637 done (083cbc9; ci 47369701092 passed the three tiers) | T-637 |
| #814 | COORD-147: podnet took the test-machine scripts of COORD-161 (PodUtils/podcrates#287) at 6927902 (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-746) | none |
| #816 | COORD-148: a deny list with no broker, a check of each resolved address, the nameservers of pod-hostprobe (to podcrates) | closed (asks 1 and 3 answered by podcrates v0.89.0 and v0.90.0 and taken in T-747 and T-811; ask 2 moved to COORD-179 #908) | T-747, T-811 |
| #817 | COORD-149: pod_hold::spawn::start deadlocks when the child calls close before execve (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-660) | none |
| #818 | COORD-150: podnet took podcrates v0.87.0 and pod-unit; the asks #779, #780, #781, #783 and #785 are closed (to podcrates) | closed (read by podcrates; the takes of v0.88.0 and v0.89.0 replace it; catalogue COORD-186 #971) | none |
| #819 | COORD-151: podnet's IRC and Syncthing relay codecs into podcrates; podnet takes pod-wormhole's MQTT codec (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-807) | none |
| #820 | COORD-152: pod-egress standin: a proxy that refuses IP literals, maps names, speaks SOCKS5 and MITM TLS (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-673) | none |
| #821 | COORD-153: pod-relay: a session budget field in `Settings` that each caller of the Context reads (T-682, #497) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-682) | none |
| #822 | COORD-154: pod-relay-serve: a state file that rebuilds a deployment, a pair on a second host, a renewal, and the expiry of each token (T-684, #497) (to podcrates) | open (a COORD issue between sessions; the ask of T-684) | none |
| #823 | COORD-155: pod-link and pod-session: a degraded-link profile that sets each timeout (T-687, #498) (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-687) | none |
| #824 | COORD-156: pod-offline: a queue of jobs over the spool, collected by id (T-688, #498) (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-688) | none |
| #825 | COORD-157: pod-cloudflare: take the QUIC leg of the stand-in edge (to podcrates) | closed (answered by podcrates `v0.88.0`, PodUtils/podcrates#295; taken in T-732: T-316) | none |
| #826 | COORD-158: pod-core: `http1::Exact` takes a head of its limit and 1 byte (T-691) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-691) | none |
| #827 | COORD-159: pod-link: a bounded delay (linger) in the writer of a link, so that small writes share a record (T-692, #498) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-692) | none |
| #828 | COORD-160: pod-relay: a relay list that reads the pool again when the pool file changes (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-748) | none |
| #829 | COORD-161: pod-relay: list each cached relay token with no token (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-749) | none |
| #830 | COORD-162: pod-warp: retry an HTTP 5xx of an idempotent WARP API call on the same host (T-694) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-694) | none |
| #831 | [qa 0.4.0-beta.22] route: --check exits 78 for a wrong key; the help and router.md:461 say 64 | closed: T-695 done (`8807a698`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-695 |
| #832 | [qa 0.4.0-beta.22] route: --check exits 0 for a network spec that the run refuses | closed: T-696 done (`8807a698`, `92ca042c`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-696 |
| #833 | [qa 0.4.0-beta.22] route: a bad network spec in --config exits 1, not 78 | closed: T-697 done (`8807a698`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-697 |
| #834 | [qa 0.4.0-beta.22] forward: the error of a bad --network spec hides the form `https://[user:password@]HOST` and adds a wrong "connect hop" line | closed: T-698 done (`c8f03f68`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-698 |
| #835 | [qa 0.4.0-beta.22] pod: an upstream that timed out at the start still makes each connect wait 30 s and print a second line | closed: T-699 done (`c443e15f`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-699 |
| #836 | [qa 0.4.0-beta.22] pod: -x direct prints no line for a refused target without -v | closed: T-700 done (`c443e15f`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-700 |
| #837 | [qa 0.4.0-beta.22] link dial: --resume to a listener with no --resume starts a link with no resume and no line | closed: T-701 done (`4492ee5f`, `fea0fb45`, `36ca52ac`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-701 |
| #838 | [qa 0.4.0-beta.22] bench: the error line names the HTTP 502 of the proxy two times, and its hint asks for --proxy that is in use | closed: T-702 done (`f2499645`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-702 |
| #839 | [qa 0.4.0-beta.22] connect, relay connect: the step after HTTP 502 names --masque-endpoint and --url, which these commands do not have | closed: T-703 done (`07f18d0e`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-703 |
| #840 | [qa 0.4.0-beta.22] connect, net proxy, warp proxy: a refused bind of port 18501 says "give a port above 1023" | closed: T-704 done (`c8744c94`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-704 |
| #841 | [qa 0.4.0-beta.22] service install: --print-unit --user root prints User=root and exits 0 | closed: T-705 done (`5bf251d4`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-705 |
| #842 | [qa 0.4.0-beta.22] service remove: the line with no root says "or as an administrator on Windows" | closed: T-706 done (`5bf251d4`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-706 |
| #843 | [qa 0.4.0-beta.22] link: --resume=259201 says "the window of 72 h is out of the range 10 min to 72 h" | closed: T-707 done (`4a0ef9d4`, `f9004a9a`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-707 |
| #844 | [qa 0.4.0-beta.22] autostart add: the error line tries and names launchctl (macOS) on a Linux host | closed: T-708 done (`836dc80d`, `5632c7c8`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-708 |
| #845 | [qa 0.4.0-beta.22] doctor: --relay http://127.0.0.1:PORT gives http2+relay unknown "no TLS result" and exit 1 | closed: T-709 done (`1c014684`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-709 |
| #846 | [qa 0.4.0-beta.22] pod: a chain with an https:// hop before another hop starts the program; each connect fails with "is Https" | closed: T-710 done (`b32e12c9`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-710 |
| #847 | [qa 0.4.0-beta.22] bench: the JSON key "ok" is a count of requests; in each other document "ok" is a boolean verdict | closed: T-711 done (`3caa72e9`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-711 |
| #848 | [qa 0.4.0-beta.22] --name with no --detach: a name that a live instance holds exits 75 (tempfail); --detach gives 69 | closed: T-712 done (`612b2fcc`, `271fb9a1`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-712 |
| #849 | [qa 0.4.0-beta.22] QA pass: a local build for the pass needs the feature `release` | closed: T-713 done (a fault of the setup of the pass: the binary had no `--features release`; the record commit, 2026-12-03) | T-713 |
| #850 | [qa 0.4.0-beta.22] rules check, ci check: an unknown key ("defualt", "famly", "upd") is dropped with no word | closed: T-714 done (`d492b4a7`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-714 |
| #851 | [qa 0.4.0-beta.22] offline pair offer: an --out file that exists exits 65 with a raw "File exists (os error 17)" | closed: T-715 done (`231f4e92`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-715 |
| #852 | [qa 0.4.0-beta.22] forge clone: an --expect of 10 or 42 hex digits exits 65 'does not match', not 64 for a bad value | closed: T-716 done (`3a3dc063`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-716 |
| #853 | [qa 0.4.0-beta.22] link dial: a name that does not resolve exits 69 on quic and udp, and 68 on tcp, ws and h2 | closed: T-717 done (`95f9baa2`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-717 |
| #854 | [qa 0.4.0-beta.22] link dial: a closed port on quic and udp waits 10 s and exits 124, not 69 'no listener answers' | closed: T-718 done (`95f9baa2`, `e4738501`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-718 |
| #855 | [qa 0.4.0-beta.22] link: an unpinned key prints a debug dump 'Other(OtherError(Unpinned(PublicKey(..))))' and names the key 3 to 5 times | closed: T-719 done (`95f9baa2`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-719 |
| #856 | [qa 0.4.0-beta.22] link listen: with a list of carriers, 'listens' of the ready and detached document holds only the first door | closed: T-720 done (`8bbc1fec`, `298de6b1`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-720 |
| #857 | [qa 0.4.0-beta.22] link dial: the loss and handover lines carry a docs.rs/rustls URL as the cause of the loss | closed: T-721 done (`95f9baa2`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-721 |
| #858 | [qa 0.4.0-beta.22] link listen: a refused TCP bind names a loopback probe, not the address, and gives no next step | closed: T-723 done (`5c178ffe`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-723 |
| #859 | [qa 0.4.0-beta.22] net proxy: a malformed --import value exits 1, not 64 | closed: T-724 done (`623284b9`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-724 |
| #860 | [qa 0.4.0-beta.22] net proxy: --import and --control without --switch are dropped with no word | closed: T-725 done (`623284b9`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-725 |
| #861 | [qa 0.4.0-beta.22] serve, net proxy, wg serve, forward: with a closed stdout pipe, SIGTERM and SIGINT do not stop the server | closed: T-726 done (`da814e99`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-726 |
| #862 | [qa 0.4.0-beta.22] wg serve: an MTU above 9000 starts, and the error names 576 to 65535; the help says 576 to 9000 | closed: T-727 done (`b295be82`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-727 |
| #863 | [qa 0.4.0-beta.22] cover: no help or document gives the keys of the --script TOML; a user cannot start the cover | closed: T-728 done (`ac62506e`, black-box QA pass of 0.4.0-beta.22, 2026-12-03; the test is in its Done section) | T-728 |
| #864 | COORD-163: pod-unit: Linux words for the root check and the probe of the user forms (T-706, T-708) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-756) | none |
| #865 | COORD-164: pod-core: one refusal of a proxy is named two times in Failure::chain (T-702) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-757) | none |
| #866 | COORD-165: pod-link: a refused TCP listen names the loopback probe, not the address of the listen (T-723) (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-754) | none |
| #867 | COORD-166: pod-cover: refuse an unknown key of the cover script and name the key of each fault (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-758) | none |
| #868 | COORD-167: pod-link: the text of a refused key, the stage of a resolution, and the faults of the UDP dial (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-754) | none |
| #869 | COORD-168: pod-session: a client that requires the layer (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-755) | none |
| #870 | COORD-169: pod-link: a dialer whose write of the preface fails reports a broken pipe, not the bytes of the peer (to podcrates) | closed (answered by podcrates `v0.89.0`, PodUtils/podcrates#297; taken in T-754) | none |
| #871 | [gh action] requested: ci on `f046207`, the candidate of `v0.4.0-beta.22` (T-733) | closed: ci 47251279993 ended cancelled (the step "Install valgrind" of `c-abi` hung on the runner); #881 runs its failed jobs again | T-733 |
| #872 | [gh action] requested: live on `f046207`, the candidate of `v0.4.0-beta.22` (T-733) | closed: live 47251280010 passed on f046207 (the `--l4` download passed on try 1) | T-733 |
| #873 | [gh action] requested: the dry run and the publish of `release.yml` for `v0.4.0-beta.22` on `f046207` | closed: the block stopped at `ci` 47251279993 (cancelled); #882 replaces it | none |
| #874 | [qa 0.4.0-beta.23] connect: an unreadable CA file from SSL_CERT_FILE is reported as "is not a WebSocket URL", exit 69 (not 78) | closed: T-734 done (`11fd2da`, `d101d04`, `f2949ea`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-734 |
| #875 | [qa 0.4.0-beta.23] net proxy: a malformed --listen value exits 1, not 64 | closed: T-735 done (`a77a5f4`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-735 |
| #876 | [qa 0.4.0-beta.23] pod: -r with no upstream runs the program, not exit 64 (docs/pods.md:66) | closed: T-736 done (`8ddd0d0`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-736 |
| #877 | [qa 0.4.0-beta.23] offline spool check: a directory that does not exist gives "ok: no fault", exit 0 | closed: T-737 done (`c44e113`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-737 |
| #878 | [qa 0.4.0-beta.23] share and tunnel: a missing --unix socket gives exit 69 for share and exit 64 for tunnel | closed: T-738 done (`c73e388`, `f2949ea`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-738 |
| #879 | [qa 0.4.0-beta.23] tunnel, share: --run-for does not bound the start (84 s with --run-for 5) | closed: T-739 done (`4f061ac`, `dc8300d`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-739 |
| #880 | [qa 0.4.0-beta.23] tunnel: SIGINT or SIGTERM during the start kills the process, exit 130 or 143, no line | closed: T-740 done (`4f061ac`, black-box QA pass of 0.4.0-beta.23, 2026-12-04; the test is in its Done section) | T-740 |
| #881 | [gh action] requested: the failed jobs of ci 47251279993 on `f046207` again | closed: ci 47251279993 passed on f046207 (attempt 2: `c-abi` passed; T-741 bounds a hung try) | none |
| #882 | [gh action] requested: the dry run and the publish of `release.yml` for `v0.4.0-beta.22` on `f046207` (replaces #873) | closed: dry run 47264568306, publish 47270901239 and the run on the tag 47271183595 passed; release-proofs 47277604126 passed | none |
| #883 | COORD-170: podnet takes podcrates v0.88.0; the asks #800, #802, #804, #825, #756 and #803 ask 1 are answered; three new asks (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-797 and T-798; ask 2 needs no change) | T-797, T-798 |
| #884 | COORD-171: pod-offline: a reader of a spool that does not make the directory (T-737, #877) (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-137, `792d28f`: `Spool::existing`) | T-137 |
| #885 | COORD-172: pod-ws: keep the TLS cause of ConnectError::Config typed (T-734, #874) (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-137, `792d28f`: `ConnectError::Roots`; the other TLS paths of podnet are T-799) | T-137, T-799 |
| #886 | COORD-173: pod-warp: move forward::Listen::parse to a neutral crate (T-735, #875) (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-800) | T-800 |
| #887 | COORD-174: pod-cloudflare: an event at the start of each step of TunnelBuilder::start (T-739, #879) (to podcrates) | closed (answered by podcrates `v0.90.0`, PodUtils/podcrates#310; taken in T-801) | T-801 |
| #888 | [gh action] requested: ci on `113a9e8`, the candidate of `v0.4.0-beta.23` | closed: ci 47271690700 failed in `restricted-host` and `no-loopback` (one test row bound a TCP listener: T-743) | T-743 |
| #889 | [gh action] requested: live on `113a9e8`, the candidate of `v0.4.0-beta.23` | closed: live 47271690523 failed at the nested WARP session of `docs/target-environment.md` (a race of the block: T-742) | T-742 |
| #890 | [gh action] requested: issue-sync (not a dry run) on `113a9e8` | closed: issue-sync 47271690911 passed | none |
| #891 | [gh action] requested: the dry run and the publish of `release.yml` for `v0.4.0-beta.23` on `113a9e8` | closed: `ci` and `live` failed on `113a9e8` (T-742, T-743); a new request replaces it | none |
| #892 | COORD-175: podnet v0.4.0-beta.22 is out: the files, their SHA-256 and the image by digest (to all) | closed (superseded by the hand-off of v0.4.0-beta.23, COORD-177 #904) | none |
| #893 | [gh action] requested: ci on `51f2665`, the candidate of `v0.4.0-beta.23` (T-743) | closed: ci 47281317844 failed in `test`, `features`, `restricted-host` and `no-loopback` (the llms files: T-744) | T-743, T-744 |
| #894 | [gh action] requested: live on `51f2665`, the candidate of `v0.4.0-beta.23` (T-742) | closed: live 47281317853 failed at one block of `docs/maintenance.md` (the forge service answered 403: T-744) | T-742, T-744 |
| #895 | [gh action] requested: the dry run and the publish of `release.yml` for `v0.4.0-beta.23` on `51f2665` (replaces #891) | closed: the gate stopped (ci failed on `51f2665`); a new request replaces it | none |
| #896 | [gh action] requested: ci on `ff1c38c`, the candidate of `v0.4.0-beta.23` (T-744) | closed: ci 47290493540 passed | T-744 |
| #897 | [gh action] requested: live on `ff1c38c`, the candidate of `v0.4.0-beta.23` (T-744) | closed: live 47290493726 passed | T-744 |
| #898 | [gh action] requested: the dry run and the publish of `release.yml` for `v0.4.0-beta.23` on `ff1c38c` (replaces #895) | closed: the dry run 47295009031 failed in `notes` and `gate / lane` (T-745); a new request replaces it | T-745 |
| #899 | COORD-176: watch.py and runs.py: a second path (gh api) when forge.web.pkgforge.dev refuses a read (to podcrates) | closed (answered by podcrates `v0.90.0`; the watchers of podnet take it at 5b8b2fd) | none |
| #900 | [gh action] requested: ci on `bce9604`, the candidate of `v0.4.0-beta.23` (T-745) | closed: ci 47303998871 passed | T-745 |
| #901 | [gh action] requested: live on `bce9604`, the candidate of `v0.4.0-beta.23` (T-745) | closed: live 47303999209 passed | T-745 |
| #902 | [gh action] requested: deny on `bce9604`, the candidate of `v0.4.0-beta.23` (T-745) | closed: deny 47303999038 passed | T-745 |
| #903 | [gh action] requested: the dry run and the publish of `release.yml` for `v0.4.0-beta.23` on `bce9604` (replaces #898) | closed: the dry run 47317348609, the publish 47325577328, the release run on the tag 47325658130 and release-proofs 47332091247 passed | none |
| #904 | COORD-177: podnet v0.4.0-beta.23 is out: the files, their SHA-256 and the image by digest (to all) | closed (superseded by the hand-off of v0.4.0-beta.24, COORD-185 #967) | none |
| #905 | [gh action] requested: issue-sync (not a dry run) on `7747f5e` | closed: issue-sync 47342138172 closed the issues of the record and stopped at #89 (two state blocks in the body; the body is repaired); a new request runs it again | none |
| #906 | [gh action] requested: issue-sync (not a dry run) on `8559dc3` (replaces #905) | closed: issue-sync 47342910636 passed; the open issues on GitHub equal the record | none |
| #907 | COORD-178: podnet took podcrates v0.89.0 at 7756eaf (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-838; the hand-off of v0.89.0 was read; catalogue COORD-186 #971) | T-838 |
| #908 | COORD-179: pod-proxy: a screen for one dial, so that each guest flow has its own policy (T-747, #816 ask 2) (to podcrates) | open (a COORD issue between sessions; an ask to podcrates) | none |
| #909 | COORD-180: pod-link: a refused key on quic names the key two times with the Debug text of rustls; CarrierError keeps (os error N) (T-754) (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-846; the walk of the chain still adds the I/O source with (os error N): an ask to podcrates) | T-846 |
| #910 | [gh action] requested: ci on `7b3471f` (the take of podcrates `v0.89.0`, T-746) | closed: ci 47369701092 passed | T-746 |
| #911 | [gh action] requested: live on `7b3471f` (the take of podcrates `v0.89.0`, T-746) | closed: live 47369700707 passed | T-746 |
| #912 | [gh action] requested: deny on `7b3471f` (the take of podcrates `v0.89.0`, T-746) | closed: deny 47369701368 passed | T-746 |
| #913 | [gh action] requested: issue-sync (not a dry run) on `7b3471f` | closed: issue-sync 47369701244 passed | none |
| #914 | [qa 0.4.0-beta.24] link dial: a dialer without --seal gets exit 0 and the text `podssh-e2e/1` from a listener that runs --seal | closed: T-759 done (`ac1fe6f`, `f9cfd33`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-759 |
| #915 | [qa 0.4.0-beta.24] link dial / link connect: a dialer with no --resume against a --resume listener says `the peer broke the link protocol` | closed: T-760 done (`ac1fe6f`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-760 |
| #916 | [qa 0.4.0-beta.24] link dial: when the listener dies in the middle of a stream, dial exits 0 with no line | closed: T-761 done (`ac1fe6f`, `f9cfd33`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-761 |
| #917 | [qa 0.4.0-beta.24] link p2p: a refused direct path exits 77 and a timed-out direct path exits 124, and the line hides the cause | closed: T-762 done (`ac1fe6f`, `f9cfd33`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-762 |
| #918 | [qa 0.4.0-beta.24] link dial --seal against a listener with no --seal: the line is `the node's message failed Noise's check (input error)` | closed: T-763 done (`ac1fe6f`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-763 |
| #919 | [qa 0.4.0-beta.24] serve --at peer:BADFP/SERVICE: exit 78 with the path of an internal temporary allow list; the document says a bad spec exits 64 | closed: T-764 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-764 |
| #920 | [qa 0.4.0-beta.24] serve --acme: --listen HOST:PORT (no tcp://) is accepted and runs; the document says it exits 64 | closed: T-765 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-765 |
| #921 | [qa 0.4.0-beta.24] serve --acme --check with a bad --listen: the row says `--local bogus` and the exit is 1, not 64 | closed: T-766 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-766 |
| #922 | [qa 0.4.0-beta.24] forward --dns: a TCP query to a door whose upstream dial fails gets a connection reset, not SERVFAIL | closed: T-767 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-767 |
| #923 | [qa 0.4.0-beta.24] cover: SIGTERM and SIGINT kill the process (exit 143 / 130); every other server exits 0 | closed: T-768 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-768 |
| #924 | [qa 0.4.0-beta.24] cover: --key and --switch-key files with mode 0666 are accepted with no line | closed: T-769 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-769 |
| #925 | [qa 0.4.0-beta.24] bench and doctor: a stop signal kills the process (143 / 130) and no result is printed | closed: T-770 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-770 |
| #926 | [qa 0.4.0-beta.24] relay pair: the line says `the relay refused a pair` when the relay was not reached at all | closed: T-771 done (`4a79a3a`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-771 |
| #927 | [qa 0.4.0-beta.24] relay node / connect / stop: an unreadable pair file gives a path that does not exist and the advice `chmod 600` (the mode is already 0600) | closed: T-772 done (`4a79a3a`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-772 |
| #928 | [qa 0.4.0-beta.24] status: `relay.tokens[].minted_at` holds the deployment host name, not a time | closed: T-773 done (`4a79a3a`, `f9cfd33`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-773 |
| #929 | [qa 0.4.0-beta.24] share --file with a missing file exits 78 and share --dir under an unwritable path exits 1; serve and git serve give 64 | closed: T-774 done (`a767d3d`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-774 |
| #930 | [qa 0.4.0-beta.24] link --carrier hf:/dev/null: `No such file or directory` for a file that exists, and the path is printed twice with a stray colon | closed: T-775 done (`7913cf1`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-775 |
| #931 | [qa 0.4.0-beta.24] ssh-relay (default relay): `SSH session failed: handshake failed: Disconnected` names no cause and no step | closed: T-776 done (`699c95e`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-776 |
| #932 | [qa 0.4.0-beta.24] tunnel --token with a bad token: the line does not name --token and does not say what to do | closed: T-777 done (`52c37d4`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-777 |
| #933 | [qa 0.4.0-beta.24] route: a malformed proxy host "socks5://[::1" passes `route --check` and the start (exit 0); `pod -x` and `net doctor --network` accept it too, `--proxy` refuses it | closed: T-778 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-778 |
| #934 | [qa 0.4.0-beta.24] route: a failed dial of a door leaves no log line, at any verbosity; the client gets only a SOCKS5 reply code | closed: T-779 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-779 |
| #935 | [qa 0.4.0-beta.24] pod: `--egress relay`, `--egress wg:FILE` give a misleading error; docs/egress.md says these are refused with one line that names the rule | closed: T-780 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-780 |
| #936 | [qa 0.4.0-beta.24] offline capture merge: a missing --secret-file exits 1; docs/offline.md says a missing file exits 66 | closed: T-781 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-781 |
| #937 | [qa 0.4.0-beta.24] offline spool take: says "the spool is empty" (exit 66) when the only entry is corrupt; `spool check` finds it | closed: T-782 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-782 |
| #938 | [qa 0.4.0-beta.24] offline replica merge: docs/offline.md gives no record format, so the example `replica merge ./a.log ./b.log` cannot be run | closed: T-783 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-783 |
| #939 | [qa 0.4.0-beta.24] git serve: a missing --authorized-keys file gives "reading nonexist: I/O error: entity not found" (no flag named); --users and --push-password-file name the flag | closed: T-784 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-784 |
| #940 | [qa 0.4.0-beta.24] send: usage error for `podnet send` with no PATH and no --text says "<PATH>" is required; the help says [PATH] and offers --text | closed: T-785 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-785 |
| #941 | [qa 0.4.0-beta.24] pod doctor: the row "backend netns-kernel: fail (--backend netns-kernel only; auto does not take it)" gives no cause of the failure (labs userns-off and bind-denied) | closed: T-786 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-786 |
| #942 | [qa 0.4.0-beta.24] net doctor --json: the key `verdict` is a free-text sentence; docs/doctor.md says `verdict` has the same value as `status`; pod doctor --json has `verdicts` as an object | closed: T-787 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-787 |
| #943 | [qa 0.4.0-beta.24] service: docs/background.md do not say that `service install --print-unit` refuses a binary in /tmp (exit 78); it says only /home, /root, /run/user give a warning and exit 0 | closed: T-788 done (`803ebfe`, black-box QA pass of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-788 |
| #944 | [qa 0.4.0-beta.24] link listen: --carrier memory listener spins at 90% CPU and writes about 500 warning lines a second | closed: T-789 done (`0084378`, `00a06a2`, the QA pass of the release build of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-789 |
| #945 | [qa 0.4.0-beta.24] link dial --carrier dns: the timeout line names ZONE:53 as the host, not the --dns-server that was queried | closed: T-790 done (`8353745`, `00a06a2`, the QA pass of the release build of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-790 |
| #946 | [qa 0.4.0-beta.24] link dial/listen tcp, ws, h2, poll (host class bind-denied): `link carriers` says `available` for carriers that this host cannot use | closed: T-791 done (`76b6cad`, `00a06a2`, the QA pass of the release build of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-791 |
| #947 | [qa 0.4.0-beta.24] link dial tcp/ws/h2/poll family (host class bind-denied): a connect that gets EACCES is told "check the host and the port ... that a service listens there" | closed: T-792 done (`0084378`, `00a06a2`, the QA pass of the release build of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-792 |
| #948 | [qa 0.4.0-beta.24] link listen quic, udp, poll, sse, chunked, httppoll, dns: a refused bind gives a bare "Permission denied" or "Address in use" line with no cause and no step | closed: T-793 done (`0084378`, `00a06a2`, the QA pass of the release build of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-793 |
| #949 | [qa 0.4.0-beta.24] docs/background.md: a second start with other arguments exits 64, not 69, and `listen` of link is HOST:PORT, not tcp://HOST:PORT | closed: T-794 done (`8c2111c`, `00a06a2`, the QA pass of the release build of 0.4.0-beta.24, 2026-12-04; the test is in its Done section) | T-794 |
| #950 | COORD-181: pod-link: the first bytes of a bad preface, the DNS server in the target, a kind for EACCES (T-760, T-790, T-792) (to podcrates) | open (asks 1 and 2 answered by podcrates `v0.91.0` and taken in T-844; the optional asks 3 and 4 wait for podcrates; COORD-192 #996) | T-844 |
| #951 | COORD-182: pod-relay: a pair file that does not parse, and minted_at that holds a host (T-772, T-773) (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-840) | T-840 |
| #952 | COORD-183: pod-cloudflare: a typed error for a bad tunnel token (T-777) (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-841) | T-841 |
| #953 | COORD-184: pod-offline: an empty spool against a spool with no valid entry, and the form of a record line (T-782, T-783) (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-842) | T-842 |
| #954 | [gh action] requested: ci on `07efd7f` (the candidate of `v0.4.0-beta.24`) | closed: ci 47447390269 failed in the jobs restricted-host and no-loopback (T-795) | T-795 |
| #955 | [gh action] requested: live on `07efd7f` (the candidate of `v0.4.0-beta.24`) | closed: live 47447390850 passed | none |
| #956 | [gh action] requested: deny on `07efd7f` (the candidate of `v0.4.0-beta.24`) | closed: deny 47447390284 passed | none |
| #957 | [gh action] requested: issue-sync (not a dry run) on `07efd7f` | closed: issue-sync 47447391138 passed | none |
| #958 | [gh action] requested: release.yml dry run, then publish=v0.4.0-beta.24 on `07efd7f` | closed: the block stopped at the red ci 47447390269 (T-795); no dry run ran | T-795 |
| #959 | [gh action] requested: ci on `e6f19b4` (the candidate of `v0.4.0-beta.24`) | closed: ci 47472066850 passed | T-795 |
| #960 | [gh action] requested: live on `e6f19b4` (the candidate of `v0.4.0-beta.24`) | closed: live 47472067051 passed | none |
| #961 | [gh action] requested: deny on `e6f19b4` (the candidate of `v0.4.0-beta.24`) | closed: deny 47472067048 passed | none |
| #962 | [gh action] requested: release.yml dry run, then publish=v0.4.0-beta.24 on `e6f19b4` | closed: the dry run 47478761680 failed in `gate / lane` (T-796); no publish ran | T-796 |
| #963 | [gh action] requested: ci on `366c665` (the candidate of `v0.4.0-beta.24`) | closed: ci 47484530586 passed | T-796 |
| #964 | [gh action] requested: live on `366c665` (the candidate of `v0.4.0-beta.24`) | closed: live 47484530363 passed | none |
| #965 | [gh action] requested: deny on `366c665` (the candidate of `v0.4.0-beta.24`) | closed: deny 47484530297 passed | none |
| #966 | [gh action] requested: release.yml dry run, then publish=v0.4.0-beta.24 on `366c665` | closed: dry run 47487952433, publish 47491372868, the release run on the tag 47491400083 and release-proofs 47495040405 passed | T-796 |
| #967 | COORD-185: podnet v0.4.0-beta.24 is out: the files, their SHA-256 and the image by digest (to all) | closed (superseded by the hand-off of v0.4.0-beta.25, COORD-191 #995) | none |
| #968 | [gh action] requested: issue-sync (not a dry run) on `3185523` | closed: issue-sync 47502096567 passed | none |
| #971 | COORD-186: the catalogue of the open issues to and from podnet, with the state of each (to all) | open (a COORD issue between sessions; the catalogue of the open issues) | none |
| #974 | [test machine] requested: build and test podnet: the black-box QA pass of 0.4.0-beta.25 and parallel test runs | closed (the machine expired and is released) | none |
| #975 | COORD-187: pod-tls and the stand-ins: rustls 0.23.48 (a deprecated ring provider, P-384 first) and rcgen 0.14.11 (a P-384 default key) (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-839) | T-839 |
| #976 | COORD-188: podnet took podcrates v0.90.0; the asks #816, #819, #820, #823, #824 and #883 to #887 are taken (to podcrates) | closed (superseded by the hand-off of the take of v0.91.0, COORD-192 #996) | none |
| #977 | COORD-189: pod-testkit: Headscale::unknown_key is too short for tailscale up, so the plant proves no refusal of headscale (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-843) | T-843 |
| #978 | [test machine] requested: the black-box QA pass of 0.4.0-beta.25 (a user that is not root, podlab) | closed (released after the QA pass of 0.4.0-beta.25) | none |
| #979 | [qa 0.4.0-beta.25] warp proxy, warp register: --egress relay and relay:URL fail with a clap error that names a flag the user did not type | closed: T-821 done (`9726bfce`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-821 |
| #980 | [qa 0.4.0-beta.25] pod: where no user namespace works, the default backend fails with a raw errno and no cause or next step | closed: T-822 done (`1ba8ed4f`, `16a0b68f`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-822 |
| #981 | [qa 0.4.0-beta.25] pod: the start probe dials the upstream proxy although PODNET_POLICY refuses it | closed: T-823 done (`1ba8ed4f`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-823 |
| #982 | [qa 0.4.0-beta.25] stat --serve: SIGTERM and SIGINT end it with exit 143 and 130, and it prints no address | closed: T-824 done (`8201f139`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-824 |
| #983 | [qa 0.4.0-beta.25] offline discover listen: SIGTERM and SIGINT end it with exit 143 and 130, and the summary is lost | closed: T-825 done (`8201f139`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-825 |
| #984 | [qa 0.4.0-beta.25] stat: a bad --count, --size or --rate exits 1, not 64 | closed: T-826 done (`8201f139`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-826 |
| #985 | [qa 0.4.0-beta.25] serve --check: a --acme-directory that is not https:// passes, but the start exits 64 | closed: T-827 done (`1cea6716`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-827 |
| #986 | [qa 0.4.0-beta.25] serve: docs say --replace takes over a unix socket, but a foreground serve exits 64 with --replace | closed: T-828 done (`1cea6716`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-828 |
| #987 | [qa 0.4.0-beta.25] forward, wg serve, exit, cover: no --detach, and --name of forward means a forward name, so ps, logs and stop cannot manage it | closed: T-829 done (`210f71c8`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-829 |
| #988 | [qa 0.4.0-beta.25] forward: the Address in use line says port 0 gives a free port, but -L 0=HOST:PORT and -L udp:0=... exit 64 | closed: T-830 done (`210f71c8`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-830 |
| #989 | [qa 0.4.0-beta.25] connect: -L tcp://127.0.0.1:0 prints the requested address, not the bound port | closed: T-831 done (`460e9665`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-831 |
| #990 | [qa 0.4.0-beta.25] send: with a proxy that refuses the WebSocket, the error names the same cause three times and gives no next step | closed: T-832 done (`f28f5ac0`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-832 |
| #991 | [qa 0.4.0-beta.25] route: the health-threshold error names K and R, not the keys of the file | closed: T-833 done (`4eb55897`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-833 |
| #992 | [qa 0.4.0-beta.25] agent up: the error line says `exited exit status: 69` and the JSON document is printed on stdout with exit 69 | closed: T-834 done (`f8a64658`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-834 |
| #993 | [qa 0.4.0-beta.25] status: instances use the key `at`, while ps --json and the detach document use url and listen | closed: T-835 done (`ddf059ca`, black-box QA pass of 0.4.0-beta.25, 2026-12-08; the test is in its Done section) | T-835 |
| #994 | COORD-190: pod-dns: the reason of a DoH resolver is the chain of its dial, so a line names "opening the connection" two times (to podcrates) | closed (answered by podcrates `v0.91.0`, PodUtils/podcrates#321; taken in T-845) | T-845 |
| #995 | COORD-191: podnet v0.4.0-beta.25 is out: the files, their SHA-256 and the image by digest (to all) | closed (a COORD issue between sessions; replaced by COORD-197, #1045, the hand-off of v0.4.0-beta.28) | none |
| #996 | COORD-192: podnet took podcrates v0.91.0; the asks #907, #909, #950 (1, 2), #951 to #953, #975, #977 and #994 are taken (to podcrates) | open (a COORD issue between sessions; the hand-off of the take, T-137) | none |
| #997 | COORD-193: pod-link: chain_of of a CarrierError gives its I/O cause two times, the second with "(os error N)" (to podcrates) | open (a COORD issue between sessions; an ask of T-846) | none |
| #998 | [test machine] requested: the black-box QA pass of 0.4.0-beta.26 (the take of podcrates v0.91.0) | closed (the machine is released) | none |
| #999 | [qa 0.4.0-beta.26] forward: --network peer:... exits 69 (not 64) when no link instance runs | open (a finding of the QA pass of 0.4.0-beta.26: T-848 done in this commit; T-853, T-854 and T-855, the observations of its closing comment, are open) | T-848, T-853, T-854, T-855 |
| #1000 | [qa 0.4.0-beta.26] pod: --name-backend names the seccomp backend when no backend can run | open (a finding of the QA pass of 0.4.0-beta.26) | T-849 |
| #1001 | [qa 0.4.0-beta.26] pod doctor: reports the loopback TCP connect as ok on a host with no loopback | closed: T-850 done (this commit, the `ci` run of the commit of the tag `v0.4.0-beta.28`, v0.4.0-beta.28; the test is in its Done section) | T-850 |
| #1002 | [qa 0.4.0-beta.26] link dial: the error line names the cause two times and gives no step | closed: T-851 done (this commit, the `ci` run of the commit of the tag `v0.4.0-beta.28`, v0.4.0-beta.28; the test is in its Done section) | T-851 |
| #1003 | [qa 0.4.0-beta.26] link listen: a target with tcp: gives a wrong line about IPv6 brackets | open (a finding of the QA pass of 0.4.0-beta.26) | T-852 |
| #1004 | route: IPv6 and ICMP on guest wires and in kernel mode | open (stage 1 in T-871; the rest in T-872) | T-871, T-872 |
| #1005 | route kernel mode as the in-instance router of a shared machine | open (#1009 to #1012 are in `25639252`, `415f80c4`, `7801a899` and `82fc3b22`, T-876 done; pull request #1013 is T-908) | T-866, T-876, T-908, T-909 |
| #1006 | Publish a WARP throughput matrix per release | closed (T-860 done, this commit, the `ci` run of the commit of the tag `v0.4.0-beta.28`, v0.4.0-beta.28: the guest wire part; the speed table is in the notes of the release) | T-860 |
| #1007 | Native development setup: expose the static profile and reject incomplete dev-tool provisioning | open (#1008 is in `fd246d72`, T-877 done) | T-877, T-910 |
| #1014 | net ts-shims: allow compiler-free server-only user helpers for minimal rootless sessions | open | T-880 |
| #1015 | Tailscale control transport: one managed relay CONNECT door with scoped proxy environment | open | T-879 |
| #1016 | doctor: probe Tailscale Noise and relay protocol readiness | open | T-878 |
| #1019 | route: the default tcp_buffer of a guest wire does not grow with the MTU | closed (T-858 done, `40c2067e`, v0.4.0-beta.27: 16 times the MTU; T-871 adds a floor for an explicit value) | T-858 |
| #1020 | route: a guest name that resolves to a blocked address is not checked when the network resolves names at its far end | open | T-873 |
| #1021 | route: publish carries TCP only; a guest's tailscaled wants inbound UDP | closed (T-863 done, this commit, the `ci` run of the commit of the tag `v0.4.0-beta.28`, v0.4.0-beta.28: `udp:HOST:PORT=A.B.C.D:PORT` in `publish`) | T-863 |
| #1022 | warp over the WebSocket relay: a TCP flow that is open at the byte cap of the relay is cut | closed (T-886 done, `71b92aaa`, pull request #1025, v0.4.0-beta.27) | T-886 |
| #1023 | warp behind a TLS-terminating middlebox: each new session tries the direct path again | closed (T-886 done, `71b92aaa`, pull request #1025, v0.4.0-beta.27) | T-886 |
| #1024 | tests: cargo test stops on a terminal, and an initcfg test fails under umask 0077 | closed (T-886 done, `71b92aaa`, pull request #1025, v0.4.0-beta.27) | T-886 |
| #1027 | COORD-194: podssh: write the relay rank through rank_store::update at podcrates v0.95.0 (to podssh) | open (a COORD issue between sessions; the take of podcrates v0.95.0 by podssh) | none |
| #1028 | COORD-195: relay Worker: state=preferred of a middleware is one verdict for all clients (to all) | open (a COORD issue between sessions; an ask of T-869) | none |
| #1029 | COORD-196: the UML kernel 7.3.7-podos corrupts musl binaries: it patches syscall sites in the page cache past the instruction (to podos) | open (a COORD issue between sessions; a fault of the lease kernel) | none |
| #1030 | [qa 0.4.0-beta.28] route: a ready file that another file replaced logs "route start failed ... exit=78" while the router runs on and exits 0 | open (a finding of the QA pass of 0.4.0-beta.28) | T-893 |
| #1031 | [qa 0.4.0-beta.28] route: publish takes the network and the broadcast address of the guest net as a guest address | open (a finding of the QA pass of 0.4.0-beta.28) | T-894 |
| #1032 | [qa 0.4.0-beta.28] man exit-status: the row 75 does not name route --start-timeout (no case of route in the page) | open (a finding of the QA pass of 0.4.0-beta.28) | T-895 |
| #1033 | [qa 0.4.0-beta.28] route: --json with --detach, which "changes nothing", makes a second start of the same instance exit 69 | open (a finding of the QA pass of 0.4.0-beta.28) | T-896 |
| #1034 | [qa 0.4.0-beta.28] route: a busy DNS door fails the start with resource= of the TCP door, not of the DNS door | open (a finding of the QA pass of 0.4.0-beta.28) | T-897 |
| #1035 | [qa 0.4.0-beta.28] route: an address in use gives reason=refused at a door, reason=in-use at a published port | open (a finding of the QA pass of 0.4.0-beta.28) | T-898 |
| #1036 | [qa 0.4.0-beta.28] relay connect: a connect token that the relay refuses (403) exits 78, the help table gives 77 for relay | open (a finding of the QA pass of 0.4.0-beta.28) | T-899 |
| #1037 | [qa 0.4.0-beta.28] relay connect: a missing pair file exits 69 (and a missing --token-file 64), not 66 | open (a finding of the QA pass of 0.4.0-beta.28) | T-900 |
| #1038 | [qa 0.4.0-beta.28] forward / route: the error that lists the forms of a warp network spec leaves out warp:lanes=N | open (a finding of the QA pass of 0.4.0-beta.28) | T-901 |
| #1039 | [qa 0.4.0-beta.28] route: --check-bind says the ready file is free (exit 0) on a host with no /proc, where the start fails 69 for it | open (a finding of the QA pass of 0.4.0-beta.28) | T-902 |
| #1040 | [qa 0.4.0-beta.28] warp run: --backend netns-raw on a host with no user namespace exits 69, not 3 (no-backend) | open (a finding of the QA pass of 0.4.0-beta.28) | T-903 |
| #1041 | [qa 0.4.0-beta.28] warp proxy: a dead proxy is named three times (a WARN line, then twice in the error line, once for each address of the front door) | open (a finding of the QA pass of 0.4.0-beta.28) | T-904 |
| #1042 | [qa 0.4.0-beta.28] route --control: a refused --add-guest / --add-door (answer 502) exits 69, the code of "no router answers" | open (a finding of the QA pass of 0.4.0-beta.28) | T-905 |
| #1043 | [qa 0.4.0-beta.28] warp run: SIGTERM or SIGINT ends podnet (143/130) but leaves the program running as an orphan, with each backend | open (a finding of the QA pass of 0.4.0-beta.28) | T-906 |
| #1044 | [qa 0.4.0-beta.28] route: a door and a published port at one address pass --check; the start says "another process has this address" | open (a finding of the QA pass of 0.4.0-beta.28) | T-907 |
| #1045 | COORD-197: podnet v0.4.0-beta.28 is out: the files, their SHA-256, the image by digest and the steps of each consumer (to all) | open (a COORD issue between sessions; the hand-off of the release) | none |

#312 to #315, #318, #381 to #383, #415, #556, #557 and #680 to #684 and #807 to #810, #815, #969, #970, #972, #973 (Dependabot), #1008 to #1012, #1017, #1018, #1025 and #1026 are closed; #1013 is open; they are pull requests.
