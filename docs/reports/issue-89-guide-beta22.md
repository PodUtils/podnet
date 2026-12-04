<!-- The refreshed body of GitHub #89 (T-001), for v0.4.0-beta.22. Post it (PATCH the body of #89) after the publish of v0.4.0-beta.22. -->

This issue is the guide for a new tester. Each part gives the commands to run, the result to expect, and what to report. Run the newest prerelease (`podnet --version` shows it; refreshed for `v0.4.0-beta.22`). The old tracking list of this issue is at the end: each item of it is done.

**The target host:** a container or a VM with no root or no `CAP_NET_ADMIN`, often with only an HTTPS proxy (`HTTPS_PROXY`) or only TCP 80 and 443, no UDP and no IPv6. podnet also works on an open host. `docs/target-environment.md` lists the host conditions that podnet handles.

---

## 0. Install and check the binary

```sh
s=$(curl -fsSL https://raw.githubusercontent.com/PodUtils/podnet/main/scripts/install.sh) && sh -c "$s"
podnet --version
podnet update --check      # the newest release, with no change
```

`install.sh` and `podnet update` check `SHA256SUMS` and its cosign signature before they write the binary. To check a download by hand, read "Check a download" in the release notes (`docs/releases/`).

**Expect:** one static binary (`podnet`), no other files. **Report:** the output of `install.sh` when it fails.

## 1. What can this host do?

```sh
podnet doctor                  # the path to the Cloudflare edge: each leg, its verdict
podnet doctor --json --quick   # the same as JSON (schema 1, docs/protocol.md section 9), in 15 s from the launch
podnet doctor --agent          # git over HTTPS and SSH, package registries, DNS, IPv6: direct, through the proxy, through WARP
podnet pod doctor              # what the pod backends (netns, seccomp) can do here
podnet net doctor              # the userspace network: tailscaled, the NetBird listener
podnet link carriers           # each link carrier in this build and whether this host can use it
podnet status                  # one line of JSON
```

**Expect:** each check has the verdict `ok`, `warn`, `fail` or `unknown`, with a reason. Nothing needs root. **Report:** `podnet doctor --json` and `podnet pod doctor --json` with each issue.

## 2. One command for a sandbox

```sh
podnet agent up --expose 8080   # test the host, start WARP when needed, a public URL for port 8080
podnet agent status
podnet agent down               # stop each part and put back each change
```

**Expect:** one JSON document with what started and the commands to use. `agent down` leaves the host as it was.

## 3. Reach the internet through WARP (no root)

```sh
podnet warp up                    # a detached proxy on 127.0.0.1:40000 and a unix socket
eval "$(podnet warp env)"         # this shell uses it (HTTPS_PROXY and the others)
curl -sS https://1.1.1.1/cdn-cgi/trace | grep warp=   # expect warp=on
podnet warp exec -- curl -sS https://example.com      # a program in the pod: TCP, DNS and UDP through WARP, also a static binary
podnet warp shell                 # a shell in the pod
podnet warp up --persist          # each new shell joins (a marked block in ~/.bashrc and ~/.profile)
podnet warp nc github.com 22      # a byte pipe for SSH: podnet warp ssh-config --write
podnet warp exit                  # the data center, the country and the address that a server sees
podnet warp down                  # stop, and remove the env file and the shell block
```

When MASQUE on TCP 443 is blocked, WARP goes through the WebSocket relay by itself (`--no-relay` turns that off). **Expect:** `warp=on`; `podnet ps` shows the proxy. **Report:** `podnet warp up -v` stderr when it does not get ready.

## 4. Publish a local service

```sh
podnet tunnel --url http://localhost:8080          # a quick tunnel: a public https://*.trycloudflare.com URL
podnet tunnel --url http://localhost:8080 --auth-user me --auth-password-file pw   # HTTP Basic auth (pw: mode 0600)
podnet tunnel --url http://localhost:8080 --inspect            # keep recent exchanges in memory (mode 0600 unix socket)
podnet tunnel inspect list                                     # inspect, show, replay or clear exchanges
podnet expose 8080 --via tunnel                    # the same in one word; --via relay or --via switch
podnet serve ./dir --list --upload --users users.txt           # file server: listing, ranges, PUT uploads, users and roles
podnet serve ./dir --acme example.com --listen tcp://0.0.0.0:443  # direct HTTPS with TLS-ALPN-01 ACME certificate
podnet share --file ./notes.txt                    # a share with a PIN (also --dir, --port)
podnet git init demo --root ./repos && podnet git serve --root ./repos   # git over HTTPS (and SSH with --authorized-keys)
podnet ssh-relay --service pinggy --socket /tmp/origin.sock    # publish a unix-socket origin through a public SSH relay
```

**Expect:** a URL that answers from another network in a few seconds (podnet checks it itself before it prints "verified"). **Report:** the leg (quic, http2, relay) and the location from the ready line.

## 5. Inbound access with no public address (relay, DERP and file transfer)

```sh
podnet relay pair                              # a pair: a name and a connect token (lasts 72 h)
podnet relay node NAME --to 127.0.0.1:22 --detach
# on the operator host:
ssh -o ProxyCommand='podnet relay connect NAME' user@host
podnet serve ./dir --ingress relay --pair NAME --detach    # the file server through the relay
podnet git serve --root ./repos --ingress relay --pair NAME --detach

# Meet at a DERP server with no account (sealed end to end, session resumes):
podnet derp node --to 127.0.0.1:22                         # prints a derp:... ticket
ssh -o ProxyCommand='podnet derp connect derp:...' user@host

# One-shot sealed file or text transfer (magic-wormhole compatible, plus relay/DERP/piping):
podnet send ./archive.tar.gz                               # prints a wormhole code
podnet receive --out ./incoming --yes                      # type or pipe the code on stdin
```

**Expect:** `--detach` returns when the node is connected (a client does not get "node offline"). **Report:** the stderr of the node with `-v`.

## 6. Peer links and carriers (`podnet link`)

```sh
podnet link status --create                                # show or create the Ed25519 key of this install
podnet link carriers                                       # list every carrier and whether this host can run it
podnet link listen --allow allow.txt /tmp/link.sock        # listen on a unix socket (or --carrier tcp/ws/h2/quic/...)
podnet link dial /tmp/link.sock                            # dial the listener and open streams (or link connect for stdin/stdout)
podnet link status                                         # live links, streams and counters
podnet link close NAME                                     # graceful GOAWAY close
```

A session that resumes over a list of carriers (`docs/link.md`, "A list of carriers"):

```sh
podnet link listen 203.0.113.7:443 --carrier tcp,ws --address ws=203.0.113.7:8443 --resume=12h --allow allowed.txt --to 127.0.0.1:22
podnet link dial FINGERPRINT@203.0.113.7:443 --carrier tcp,ws --address ws=FINGERPRINT@wss://203.0.113.7:8443/link --resume=12h --allow servers.txt
```

**Expect:** after a loss, the session resumes on the cheapest carrier that answers, inside the window. A list without `--resume` exits 64. `--carrier serial:PATH,BAUD` is one carrier, not a list.

Platform and restricted-host limits (checked by CI jobs `restricted-host` where `bind(AF_INET)` fails with `EACCES`, and `no-loopback` where `lo` is down):

| Carrier | Needs on this host | `restricted-host` (`bind(AF_INET)` refused) | `no-loopback` (`lo` down) |
| --- | --- | --- | --- |
| `unix`, `memory`, `serial`, `hf` | Filesystem / PTY / serial device only | Works | Works |
| `tcp`, `ws`, `h2`, `quic`, `udp`, `poll`, `sse`, `chunked`, `httppoll`, `dns`, `s3`, `ntp`, `smtp`, `imap` | Feature enabled (on in release binaries); listener needs `bind(AF_INET)` | Dial works; IP listener refused | Dial works on routed IP; loopback unavailable |
| `icmp` | `CAP_NET_RAW` and `--allow-raw icmp` | Refused without `CAP_NET_RAW` | Refused without `CAP_NET_RAW` |

## 7. Run in the background, and start at boot

```sh
podnet tunnel --url http://localhost:8080 --detach --name web
podnet ps                 # each instance: name, pid, ready document, restarts
podnet logs -f web
podnet wait web           # the ready document
podnet stop web
podnet autostart add web -- tunnel --url http://localhost:8080   # a systemd user unit, else a crontab line; no root
podnet autostart list
podnet service install web --print-unit -- tunnel --url http://127.0.0.1:8080   # the hardened system unit; no root, no write
sudo podnet service install web -- tunnel --url http://127.0.0.1:8080          # a system unit (DynamicUser, a private file for the token)
podnet service status web --json
sudo podnet service remove web
```

**Expect:** a detached instance restarts after a crash; a new quick-tunnel URL is recorded in `podnet ps`. `service install` with no root exits 77, a host with no systemd exits 69, a binary under `/home`, `/root` or `/run/user` exits 78 (copy it to `/usr/local/bin`); `--print-unit` gives a warning for such a binary. The unit holds no secret (`docs/background.md`).

## 8. Send one program through a proxy (pods) and stdio exit

```sh
podnet pod -x socks5h://127.0.0.1:1080 -- curl -sS https://example.com
podnet pod --egress http://proxy:3128 --egress socks5h://hop:1080 -- CMD   # a chain of hops
podnet pod -x socks5h://127.0.0.1:1080 -r 'domain:.internal=direct' -r 'domain:.ads.example=reject' -- CMD   # rules
podnet pod -x https://proxy.example:443 -- CMD             # an HTTP proxy over TLS (--ca-file for a private CA)
ssh host podnet exit --stdio                               # one SOCKS5 exit on stdin/stdout, no listener (works with socks5h+exec:)
```

The pod uses the netns backend (a user and network namespace, a TUN or, with no `/dev/net/tun`, a veth pair), else seccomp. **Expect:** `podnet pod -v` names the backend and its reason. A shadowed `reject` rule stops with exit 64 (`--allow-shadowed-rules` lets it pass). An `https://` upstream never sends the `CONNECT` in cleartext; a `%` in its user or password is written `%25`.

## 9. A router of networks and groups

```yaml
# router.yaml
networks:
  home: direct
  proxy: socks5h://127.0.0.1:1080
groups:
  egress: home*2, proxy*1
policies:
  egress: rr                 # weighted (default), rr, minrtt, leastload, protect
health:
  target: 1.1.1.1:443
  interval: 10
control: unix:/tmp/r.ctl
doors:
  - listen: 127.0.0.1:1081   # SOCKS5 and HTTP CONNECT
    via: egress
    rules: ./r.rules         # optional: domain: and cidr: rules to a network, a group or reject
    dns: 127.0.0.1:5353      # optional DNS door
    dns_upstream: 1.1.1.1:53
```

```sh
podnet route --config router.yaml --check                         # read the file only
podnet route --config router.yaml --check --to example.com:443    # which rule, way and member take this target (no dial)
podnet route --config router.yaml --detach --name r1
podnet route --status unix:/tmp/r.ctl                             # health, round-trip time, flows of each member
podnet route --config router.yaml --export mwan-json              # with a kernel section: the WANs in the JSON of the mwan director
```

With root, the key `kernel` writes policy routing (a table and an fwmark rule for each WAN, a weighted multipath route, masquerade, MSS clamp, a kill switch). **Expect:** a group with no healthy member refuses a flow (the kill switch); it does not go direct. A guest (`guests:`, `docs/router.md`) gets the default blocks (private nets, loopback, link-local and metadata, the other guests); `default_blocks: false` opens the private nets. A name of a guest flow that resolves to a blocked address gets a RST, also through `direct`. `--add-guest` and `--remove-guest` change the guests at run time.

## 10. Forwards, egress roads, bench and overlays

```sh
podnet forward -L 8443=example.com:443 --network socks5h://127.0.0.1:1080
podnet forward -L udp:5353=1.1.1.1:53 --network direct
# Other --network specs: wg:FILE, https://... (H2/H3 CONNECT), wstunnel:..., vless://..., ss://..., wisp:..., turn://..., tailscale:/PATH, netbird:[PORT]
podnet bench https://example.com --duration 10 --json        # requests, errors, rate, p50/p95/p99
podnet net tailscale --tailnet NAME                           # a door into a tailnet; refuses another tailnet
podnet pod --egress netbird:1080 -- CMD                       # NetBird in netstack mode (TCP, IP addresses only; on proxy-only hosts run netbird up -F inside podnet pod -x http://PROXY)
```

## 11. The manual

```sh
podnet man                    # the full manual
podnet tunnel --help --json   # the manual of one command as JSON
```

`llms.txt` and `llms-full.txt` (in the repository and in each release) are the manual and the documents as plain text.

---

## What to report

Open an issue with: the command, `podnet --version`, the stderr with `-v`, `podnet doctor --json` and `podnet pod doctor --json`, and what the host allows (proxy only? UDP? IPv6? root?). The logs mask tunnel hosts; check that you paste no token or password.

## Not tested by the project (needs an account or licence)

Zero Trust enrolment (`warp register` with a team token), a WARP+ licence, `warp proxy --l4`, and `podnet bench` against a named Cloudflare tunnel. Reports from testers with such accounts help most.

---

## The old tracking list (each item is done)

Launch once and forget: #70 (detach with a ready document), #71 (instances), #72 (ps, stop, logs -f, wait), #73 (supervisor), #74 (output and autostart). Network: #75 (warp reconnect), #76 (MASQUE through the relay), #80 (pod loopback, UDP, warp run flags), #78 (later shells), #77 (warp up and down with root), #79 (netns raw IP with no root), #81 (IPv6), #82 (doctor --agent, warp check, bench), #85 (warp nc), #86 (CA bundle inside WARP), #83 (proxy detection, Digest auth), #84 (pod UDP with no AF_INET bind), #88 (relay reverse mode), #87 (agent up).

The decisions of 2026-11-01 stand: MASQUE through the relay is an automatic fallback (`--no-relay`); later shells use `warp env`, `--persist`, `warp exec` and `warp shell`; detached instances restart by default; tests of network paths run on GitHub runners (`live.yml`).

<!-- pod-todo:state -->
### The state in the record

This issue is open: work of an entry is not done. Kind: a report or a request of a user.

| Entry | Status | Title | Tag |
| --- | --- | --- | --- |
| T-001 | blocked | Tracking: dev work in a sandbox with basic networking, and launch once and forget (GitHub #89) | none |

A tool writes this block from the work record of this repository (`TODO/issues.md`). Do not edit it: change the record.
Date of the record: 2026-11-27.
<!-- /pod-todo:state -->

