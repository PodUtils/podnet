# WARP

`podnet warp` is a WARP client (the Cloudflare WARP client, in one binary). It uses MASQUE (`CONNECT-IP` over HTTP/2) on
TCP 443. It needs no root and no TUN device.

```sh
podnet warp register                # register a device, or load the saved one
podnet warp status                  # the device and the account
podnet warp status --json           # the account record as JSON
podnet warp --h3-shape bbr status   # the shape of an HTTP/3 server, and the account
podnet warp license <KEY>           # attach a WARP+ license key
podnet warp rotate                  # make and enrol a new MASQUE key
podnet warp delete                  # remove the device and the saved file, also when the service no longer has the device
podnet warp probe                   # test TCP connects through the tunnel
podnet warp exit                    # the exit colo, country, address and IPv6 address (--no-ipv6: no IPv6 address)
podnet warp scan --candidate 162.159.198.1   # measure front doors (TCP and TLS; --timeout-ms 100 to 60000, default 3000)
podnet warp export --out warp.conf  # a WireGuard device for other clients (UDP)
podnet warp export --format json --keepalive 0 --endpoint HOST:PORT   # the JSON form; no keepalive line; another endpoint
podnet warp export --export-identity dev.json   # the file of the exported device (default: warp-wg.json in the state directory)
podnet warp export --delete         # remove the exported device from the service and delete its file
podnet warp proxy                   # local SOCKS5 and HTTP CONNECT proxy
podnet warp forward -L 5432=db.internal:5432   # as ssh -L, through WARP
podnet warp forward --list          # the forwards of the detached instances
podnet warp run -- curl https://cloudflare.com/cdn-cgi/trace
podnet warp tun --interface podnet0        # TUN interface (needs CAP_NET_ADMIN), closed for new inbound flows
podnet warp tun --allow-in tcp:22@100.96.0.0/12   # the same, with SSH open for the devices of the team
podnet warp up                      # a proxy in the background for this sandbox
eval "$(podnet warp env)"           # a shell joins it
podnet warp exec -- git clone ...   # a program under the pod of the proxy
podnet warp nc HOST PORT            # a byte pipe, for an SSH ProxyCommand
podnet warp down                    # stop it
```

## Device and state

* The device and its key are in `warp.json` in the state directory: the
  first that podnet can write of `PODNET_STATE_DIR`, `$XDG_STATE_HOME/podnet`,
  `~/.local/state/podnet`, `$XDG_RUNTIME_DIR/podnet` and `podnet-<uid>` in the
  temporary directory. The file mode is 0600. podnet checks the directory
  before it registers a device. podnet writes no file in a directory of
  another user (root with the `HOME` of a user): the state directory skips
  that `HOME`, and `warp ssh-config --write`, `warp up --persist` and
  `--env-d`, and `autostart` exit 78. `PODNET_FOREIGN_HOME=allow` writes
  anyway. A WARP identity file that another user owns or that other users
  can read is refused (exit 71).
  `PODNET_FOREIGN_IDENTITY=allow` reads it when `--identity PATH` names it:
  the mode must be 0600, podnet logs a warning and writes nothing next to
  the file, and the default file of the state directory is not covered.
  Use `--identity PATH` for a different file,
  `--ephemeral` or `PODNET_STATE_DIR=none` to use a new device for one run.
* IPv6: the stack has the IPv4 and the IPv6 address of the device. The
  proxy asks for A and AAAA records through the tunnel and tries IPv4
  first, then IPv6, so a host with only AAAA records works too.
  `warp tun` adds the IPv6 address (/128) to the interface.
* What a destination sees (measured by a tester on 0.3.0-beta.8; issue
  183): not the address of the device (`172.16.0.2`, `2606:4700:110:...`),
  but an egress address of Cloudflare. The egress address stays the same
  in one MASQUE session, and a new session gets a new one (IPv6 from a
  `2a09:bac1::/32` or `2a09:bac5::/32` prefix). The `--listen` listeners of
  one proxy share one session and one address; each `--listen-identity`
  has its own device, session and address. `warp rotate` changes the
  MASQUE key only. `cdn-cgi/trace` gives the IPv4 `ip=` also for an IPv6
  flow.
* `--session-max-age SECS` (or `PODNET_WARP_SESSION_MAX_AGE`) closes each
  session at that age and opens a new one, with a new egress address, for
  `warp proxy`, `forward`, `run`, `up` and `tun`. The TCP flows of the old
  session end. Default: off. The log gives the cause of each close of a
  session. `warp tun` opens the new session before the old one ends ("A new
  session of `warp tun`" below).
* `--probe IP:PORT` (default `1.1.1.1:443`) is the TCP probe of the data
  path. A session that carries TCP passes it, and a session that stops
  carrying TCP fails it. Each 30 s podnet connects to the target through
  the session (`warp tun`: one SYN from the tunnel address and port 61999;
  the answer does not go to the TUN). After 3 failures in a row, a new
  session takes the new flows (the log names `reason=tcp-probe`).
  `--probe off` stops it. `warp tun` also sends the SYN at the start of each
  session ("The other devices of a team" below).
* New devices: the WARP service limits the registrations of each address.
  Observed: HTTP 429 (error 1015) after about 10 new devices in 90 minutes,
  cleared after about 30 minutes. podnet then says so. A saved identity,
  `warp rotate` and new sessions do not register. `--ephemeral`, a new
  `--listen-identity` file and `warp export` each register one device.
* `warp status`, `license`, `rotate` and `delete` are for the saved device and
  register none: with `--ephemeral` they exit 64, and for a device that is
  not enrolled the first three exit 78. `warp delete` and `warp export
  --delete` remove the local file when the service answers 404 (it has no
  such device) or 401 (it refuses the credentials: the line gives the id of
  the device, which an admin of a team can remove). Each other answer, and no
  answer, keeps the file. An identity of another user is not rotated and not
  deleted.
  For `status`, `rotate` and `license`, HTTP 401, 403 or 404 from the WARP API
  gives exit 77. Check the identity file. If the device is gone, run
  `podnet warp delete` and `podnet warp register` with that file.
  HTTP 429 gives exit 75. A server error gives exit 69. Try again later.

## Zero Trust team

`warp register` enrols a new device in a Zero Trust team (a Cloudflare One
organization) with a team token (GitHub #149):

```sh
export PODNET_WARP_TEAM_TOKEN="$(cat team.jwt)"
podnet warp register                                 # a new device of the team
podnet warp register --team-token-file team.jwt      # the token of a file (mode 0600)
podnet warp register --team-token-file team.jwt --team-sni door.example.com
```

* The token is a JWT of Cloudflare Access. `--team-token TOKEN`
  (`PODNET_WARP_TEAM_TOKEN`) or `--team-token-file PATH`
  (`PODNET_WARP_TEAM_TOKEN_FILE`) gives it. Use the variable or the file:
  a value on the command line is in the process list. The file must be a
  regular file of this user with the mode 0600 (else exit 71; a missing
  file exits 66). podnet hides the token in each error line, and writes it
  to no file.
* podnet reads `iss`, `aud` and `exp` of the token, and checks no
  signature: the WARP API decides. A malformed token, or a token whose
  `exp` is past, exits 78 before any request; the line gives the expiry
  date. The domain of the team is the host of `iss`.
* The token goes on the `POST /reg` of a new device only, as the header
  `CF-Access-Jwt-Assertion` (`pod-warp`, `Api::with_team`). The enrolment
  of the MASQUE key and the later calls use the token of the device. A
  refusal of the API exits 69 (HTTP 429: 75).
* podnet keeps the device when the answer has its `id`. A session needs also
  the address of the device, and the address and the key of the front door.
  Each other field with a form that podnet does not know gives a warning with
  its name and its JSON type, never its value, and the registration goes on
  (GitHub #1075). When the enrolment of the key fails, the next run goes on
  with the same device.
* With a saved device in the identity file, the team flags have no
  effect, and podnet reads no token (`-v` shows one debug line).
* The identity file records `"team": {"domain": DOMAIN, "enrolled_at":
  SECONDS}` (and `"sni"` with `--team-sni`), never the token. `warp
  register` and `warp status` print the line `team DOMAIN`; `warp status
  --json` has the key `team` (`null` for a consumer device).
* The MASQUE TLS name of a team device is `zt-masque.cloudflareclient.com`,
  or the name of `--team-sni NAME` (`PODNET_WARP_TEAM_SNI`). `--masque-sni`
  has priority.
* Usage errors (exit 64): `--team-token` with `--team-token-file` (also
  through their variables), a team token with `--ephemeral` or with
  `PODNET_STATE_DIR=none` and no `--identity` (a team device is kept), and
  `--team-sni` with no token.
* `warp license` on a team device exits 78: a team device has no license
  of its own.

## Proxy

* If the proxy for each MASQUE address is out of reach, check `--proxy` (exit 69).
* `podnet warp proxy` listens on `tcp://127.0.0.1:40000` by default. Use
  `--listen unix:/path` on a host that refuses `AF_INET` binds. Each
  `--listen` is bound on its own: a listener that the host refuses is
  reported, and the proxy starts with the others (`--strict` exits 69
  instead). With no listener, the exit code is 69. Names are resolved
  through the tunnel. A pin of `--resolve HOST=IP` or `PODNET_RESOLVE`
  comes first and sends no query. This applies also to `warp forward` and
  `warp nc`. SOCKS5 UDP ASSOCIATE is supported.
* `--proxy-user USER --proxy-password-file FILE` (also on `warp up`): each
  client must give the user and the password of the first line of FILE
  (mode 0600), with SOCKS5 (RFC 1929) or HTTP `Proxy-Authorization: Basic`.
  A listener on an address that is not loopback, with no credentials, gets
  a warning. `--max-connections N` limits the clients; `--dns ADDR`
  answers DNS through WARP.

## TLS-terminating proxy and custom CA

The TLS of WARP has a pinned key and a client certificate of the device. A
proxy that terminates TLS replaces the certificate of the front door, so the
direct MASQUE connection fails with a mismatch of the pinned key. A roots
file of `--ca-file` or `SSL_CERT_FILE` fixes the API and outer HTTPS/WebSocket
legs, but it cannot restore the stripped mTLS client certificate or SPKI pin.

### Cloudflare tunnel carrier (`--cloudflare-access`)

`podnet warp --cloudflare-access HOST` (`PODNET_CLOUDFLARE_ACCESS`) carries
WARP inside one WebSocket stream per connection to `wss://HOST/` (zero local
port binds), speaking pipelined SOCKS5 to a `cloudflared` origin (`socks-proxy`
or a standard SOCKS5 server on `service: tcp://127.0.0.1:1080` as a fallback).
The outer TLS to Cloudflare uses `--ca-file` / `SSL_CERT_FILE` and `--proxy` /
`HTTPS_PROXY`, while WARP mTLS and SPKI pinning stay end to end inside the
WebSocket stream.

```yaml
# cf-socks.yml on an unrestricted origin running cloudflared
ingress:
  - service: socks-proxy
    originRequest:
      ipRules:
        - prefix: 0.0.0.0/0
          allow: true
        - prefix: "::/0"
          allow: true
```

```sh
podnet --ca-file /etc/corp-root.pem warp --cloudflare-access NAME.trycloudflare.com probe
podnet warp --cloudflare-access a.example.com,b.example.com up
```

* Give a comma-separated list (`HOST1,HOST2`) for failover; each dial tries
  the last host that worked first.
* For a named tunnel behind Cloudflare Access, pass both service token files
  (mode 0600): `--cloudflare-access-client-id-file FILE` and
  `--cloudflare-access-client-secret-file FILE`
  (`PODNET_CLOUDFLARE_ACCESS_CLIENT_ID_FILE` /
  `PODNET_CLOUDFLARE_ACCESS_CLIENT_SECRET_FILE`).
* In `podnet route`, the same carrier is available as the network spec
  `cfaccess://HOST[,HOST...]`.

### In-process Tor carrier (`--tor`, optional `--features tor`)

For an accountless single-host escape hatch without a second server, rebuild
podnet with `--features tor` (`cargo build --features tor`; off by default and
out of release binaries) and pass `podnet warp --tor` (`PODNET_TOR=1`):

```sh
podnet --ca-file /etc/corp-root.pem warp --tor probe
podnet --ca-file /etc/corp-root.pem warp --tor --tor-transport meek probe
podnet warp --tor --tor-bridge 'webtunnel [2001:db8::1]:443 FINGERPRINT url=https://bridge.example/path' exit
```

* Uses pure-Rust in-process Arti (`pod-tor`) with in-process `webtunnel` and
  `meek_lite` transports over in-memory pipes: zero external binaries and zero
  loopback binds (`restricted-host` safe).
* Honors `--ca-file` / `SSL_CERT_FILE` and `--proxy` / `HTTPS_PROXY` on the
  outer bridge TLS leg while keeping WARP mTLS + SPKI pinning end to end.
* `--tor-transport MODE` (`PODNET_TOR_TRANSPORT`): `auto` (default),
  `webtunnel`, or `meek`. In `auto` mode without `--tor-bridge`
  (`PODNET_TOR_BRIDGES`), podnet fetches fresh `webtunnel` bridges from Tor
  Moat (skipping any `cert=` pin and caching them in the state directory with
  stale-cache fallback) and automatically falls back to the verified unfronted
  CDN77 `meek_lite` bridge (pure HTTPS `POST`, passing 6/6 L7 MITM proxies
  including WS-stripping Squid 6.13 default `ssl_bump`) if Moat or WebTunnel
  fails.

## WARP as a network of the registry

`warp` and `warp:identity=FILE` are specs of the registry of networks ([egress.md](egress.md)): TCP and UDP
through a WARP session, with names resolved inside the tunnel. `podnet forward --network warp` and a
`networks:` entry of a router file take them ([router.md](router.md), "WARP as a member": health, the egress
check by the exit trace, the renewal of a member, `--rotate` and `--reconnect`). The device is kept in `FILE`,
else (in a router with `state_dir`) in `state_dir/NETWORK/warp.json`, else in the default identity file of
`podnet warp`. The network has none of the flags of `podnet warp` (`--cc`, `--masque-endpoint`, `--session-max-age` and the
others). It reads the variables `PODNET_WARP_API`, `PODNET_WARP_CC`, `PODNET_WARP_TCP_BURST` and
`PODNET_WARP_NO_CHECK`.

A name of a flow of a `warp` network is resolved inside the tunnel, at Cloudflare's resolver (`1.1.1.1`, `1.0.0.1`
and the IPv6 resolvers, the families of the device only). The A and the AAAA question go at the same time, each over
UDP first with a random ID, and over TCP when UDP gives no usable answer in 1.2 s (at most half of the time that is
left) or a truncated answer. Each resolver has its share of the time of the lookup (5 s). The answers stay in a cache
of the device for their TTL, at most 300 s; an answer with no address of a family stays for the negative TTL of its SOA
record. The cache answers a lookup only when it knows each family of the device. Two devices, or two networks of a
router, do not share a cache. A UDP flow of a router guest to a name (`dns: fake`) uses the same lookup and cache, and
goes to the first address that the policy of the guest lets go ([router.md](router.md)).

## Transports and carriers

* `--fragment-client-hello [off|record|sni]` (default `off`; a flag of `podnet warp`, before or after the subcommand; `PODNET_WARP_FRAGMENT`):
  the TLS ClientHello of the MASQUE connection goes in more than one record
  of `--fragment-size` bytes (16 to 4096; default 64-160). `sni` ends the first record in the
  server name. The server joins the records (RFC 8446, section 5.1); a
  middlebox that reads the name from the first record does not find it.
* `--carry wg` (a flag of `podnet warp`, before or after the subcommand; `PODNET_WARP_CARRY`): a second WireGuard device
  (`warp-carry.json` in the state directory) inside the tunnel, on a UDP
  socket of the first stack. The tools use the stack of the second device
  (IPv4, MTU 1200), so a destination sees its exit. With `--transport
  wireguard`, both hops are WireGuard. Not for `warp tun`.
* `warp proxy --l4` (`PODNET_WARP_L4`): each TCP client is one HTTP/3
  `CONNECT` stream to the L4 door of WARP (UDP 443, TLS name of `--l4-sni`,
  `consumer-masque-proxy.cloudflareclient.com`), with no IP stack in
  between (`pod_warp::l4::L4`). Each new QUIC connection opens the
  `cf-connect-ip` session of stream 0 first; each TCP flow then sends an IP
  literal as `:authority` on its own `CONNECT` stream. A name becomes its
  addresses by the pins of `--resolve`, else by DNS over TLS through the L4
  door: the resolvers of `--resolver`, else the DNS over TLS endpoints of
  `cloudflare-dns` in `pod-services`, in this order: `tls://1.1.1.1`,
  `tls://1.0.0.1`, `tls://[2606:4700:4700::1111]` and
  `tls://[2606:4700:4700::1001]` (port 853). The host resolves no name. A `--resolver` on
  UDP exits 64: the door carries no UDP. UDP (SOCKS5 UDP ASSOCIATE)
  is not served. The rules apply (`-r`, `--rules-file`, `--rule-default`): a
  `cidr:` rule decides an address, and a name with no other rule takes
  `--rule-default`.
* `--transport wireguard` (a flag of `podnet warp`, before or after the subcommand; `PODNET_WARP_TRANSPORT`): the tunnel on
  WireGuard (UDP, port 2408 of the record, or `--wireguard-endpoint`) in
  place of MASQUE. The device is the one of `podnet warp export`
  (`warp-wg.json` in the state directory); podnet registers it when the file
  has none. The stack, the proxy and the commands are the same. There is no
  relay and no proxy: WireGuard is UDP.
* The reserved bytes: WARP reads bytes 1 to 3 of each WireGuard message,
  the `client_id` of the device (`# Reserved = a,b,c` in the output of
  `warp export`, `reserved` in the JSON form). Kernel WireGuard and
  wg-quick send zeros there. `--transport wireguard` sends the bytes. A
  device that needs them has fresh handshakes and no data path in kernel
  WireGuard. `podnet warp export --check` runs the WireGuard leg of podnet
  with the bytes and with zeros, with a TCP connect to the target of
  `--probe` through each. It prints `device ok` (exit 0), `needs reserved
  bytes` (exit 1) or `device data path dead, use --new` (exit 69).
  The last result requires successful handshakes. If the handshake fails
  and the test with zeros does not pass, check UDP access to the endpoint
  (port 2408 by default, exit 69). The test cannot confirm a device fault. The
  TCP probe of `--probe` also runs on the stack of `--transport
  wireguard`: a leg with fresh handshakes and no TCP gets a new session.
* `--masque-transport h3` (a flag of `podnet warp`, before or after the subcommand; `PODNET_WARP_MASQUE_TRANSPORT`): the MASQUE
  session over HTTP/3 on UDP 443 in place of HTTP/2 on TCP 443. Each IP
  packet is an HTTP datagram (RFC 9297), so a lost packet does not stop the
  other flows. A packet larger than a datagram goes as a capsule on the
  request stream. There is no relay and no proxy: they carry TCP only.
* `--h3-shape common|cubic|newreno|bbr[|NAME-no-control]` (a flag of `podnet warp`, before or after the subcommand;
  `PODNET_WARP_H3_SHAPE`): the congestion profile and the control stream of an HTTP/3 server. The default `common`
  is Cubic with the control stream and its SETTINGS, because a distinctive controller is a fingerprint (QUIC-6).
  `NAME-no-control` keeps the profile and sends no control stream. Another value exits 78. `podnet warp h3` serves
  the selected shape as an HTTP/3 endpoint on the loopback; `warp status` and `doctor` report the selection. The
  MASQUE client keeps the shape of `pod-warp`.
* `warp status` prints `h3          h3-shape=SHAPE congestion=PROFILE control-stream=yes|no settings=yes|no`, and
  the JSON document has the same facts under `h3`, with `cid_rotation`. SHAPE is the name that you gave, and the two words
  say what a server of that shape sends (`no` for `NAME-no-control`). The status names two states apart (QUIC-5):
  `state       enrolment failed: ...` when the provider refuses or does not answer (exit 77 for a refusal, 69 for a
  limit or no answer, 78 for a configuration; JSON `"state": "enrolment failed"`, `"failure_kind": "enrolment"`), and
  `state       transport failed: ...` when the data path of a running `warp up` does not answer (exit 69; JSON
  `"state": "transport failed"`, `"failure_kind": "transport"`). An account with no instance has no state line.
* `--cc none|reno|cubic` (a flag of `podnet warp`, before or after the subcommand; `PODNET_WARP_CC`): the congestion
  controller of the TCP connections of the userspace stack, for the data
  that it sends (an upload). The default is `none`: only the window of the
  peer limits it.

## Listeners, identities and rules

* `--listen-identity LISTEN=PATH` (repeatable): the clients of LISTEN use
  the WARP device of the identity file PATH (podnet makes it when it does not
  exist), with a session of its own and its own address. The `--listen`
  listeners use `--identity`. One file is for one listener only. The ready
  document lists the listeners and their devices in `identities`.
* Rules of `warp proxy` (`-r KIND:VALUE=ACTION`, repeatable): KIND is
  `domain`, `cidr`, `port` or `tcp`. `domain` takes `NAME`, or `.NAME` for
  the name and each name under it. `cidr` takes `ADDR/PREFIX` (IPv4 or
  IPv6), or `@FILE` with one prefix on each line (for example the prefixes
  of a country). `port` takes `N` or `N-M` (1 to 65535) and matches these
  TCP ports of each host. `tcp` takes `HOST:PORT` (a name, an IPv4 address
  or `[IPv6]`) and matches one host and one TCP port; a name matches the
  same name only (no lookup). ACTION is `tunnel`, `direct` (from the host,
  with the resolver of the host and no proxy) or `reject` (SOCKS5 reply
  0x02, HTTP 403). The first rule that matches wins. A name matches the
  `domain`, `port` and name `tcp` rules first; when none matches and a
  `cidr` rule or an address `tcp` rule exists, the name is resolved through
  the tunnel and its addresses match the rules. Then a loopback, a
  link-local or an unspecified address and `localhost` are refused, then
  `--rule-default` (`tunnel`) applies. `--rules-file FILE` adds the rules
  of FILE (one on each line, `#` starts a comment); podnet reads it again
  when it stands still for 0.5 s after a change. A file of 0 bytes is an
  error at start (exit 64). On an error, a running proxy keeps its rules.
  To remove the file rules, write only a comment. To prevent a partial
  read, write a new file and rename it over FILE.
  `--check` prints the rules and exits. An earlier rule that matches each
  target of a later rule of another action shadows it: podnet gives a
  warning. A shadowed `reject` rule is an error (exit 64).
  `--allow-shadowed-rules` makes it a warning. The rules apply to TCP; UDP
  goes through the tunnel. The health line counts the decisions.

  ```sh
  podnet warp proxy -r domain:.corp.example=direct -r cidr:10.0.0.0/8=direct \
      -r domain:.ads.example=reject --rules-file ~/.config/podnet/rules
  ```

## Run a program

* `podnet warp run --backend netns-raw` runs the program in a user and network
  namespace whose TUN goes to WARP as raw IP packets: TCP, UDP, ICMP and
  IPv6, with the kernel stack of the namespace and no root. The TUN has the
  WARP addresses and the default routes, and the program gets a
  `resolv.conf` with 1.1.1.1. `--backend auto` takes it when this host can
  make the namespace (and no `-r` and no `--inbound-dir` is given), else the pod ([pods.md](pods.md)).
  If setup fails, the command exits 3. Try `--backend seccomp`.
  It applies no rule and makes no socket directory: `--backend netns-raw` with `-r` or `--inbound-dir` exits 64.
* `podnet warp run` starts the proxy on a unix socket and runs the program with
  `podnet pod` (`auto` takes the `seccomp` backend first, for UDP). It passes
  `-r` (for example `-r cidr:10.0.0.0/8=direct`), `--keep-proxy-env` and
  `--inbound-dir` to the pod. A connect to 127.0.0.1 goes to the host, not
  to WARP. The TCP connections and the DNS queries of the program go
  through WARP, also for static binaries. With the `seccomp` backend, other
  UDP datagrams also go through WARP (SOCKS5 UDP ASSOCIATE). ICMP (`ping`)
  goes through WARP only with `--backend netns-raw`; the pod does not carry
  it.
* A SIGTERM, SIGINT or SIGHUP that a process sends to `podnet warp run` goes
  to the program, with each backend. podnet waits for the program and exits
  with its status (128+N when the signal ended it). A program that does not
  end in 10 s gets SIGKILL; podnet waits for its end and exits 137. A second
  stop signal after 1 s or more has the same effect. The same signal in the
  first second is the same stop. A signal to the process group (`timeout`,
  `kill %1`) reaches the program directly and also through podnet: the
  program can get it more than one time. Ctrl-C reaches the program directly;
  podnet waits for the program. When the terminal closes, the program gets
  SIGHUP. A program that leaves the process group of podnet does not always
  get Ctrl-C: stop it with SIGTERM. When the default backend cannot start and
  podnet takes the next one, a Ctrl-C at that moment can miss the program:
  press it again. Before the pod starts, a stop signal ends podnet at once.
  With the `seccomp` backend, the start of the program can hang (a file
  system that does not answer). When podnet still does not have the program
  at the second stop signal, or after 10 s, podnet ends. The program can then
  stay, and its exit status is lost. When podnet has the program before then,
  the program gets the stop as usual. podnet signals the program only: a
  process that the program starts can stay, so the program must end its own
  processes. When the parent of podnet ignores SIGCHLD, podnet cannot see the
  end of the program: it prints a warning, and a stop signal ends podnet
  only.
* `podnet warp up [--port 40000] [--persist]` starts `warp proxy` in the
  background (instance `warp`, see [background.md](background.md)) on
  `127.0.0.1:PORT` and on a unix socket, and writes an env file with the
  proxy variables. When the host refuses the TCP listener, `warp up` starts
  with the socket only: the env file has no proxy variables, `warp env` says
  so and exits 69 with no output, and `warp exec` and `warp shell` work. Later shells join it:
  * `eval "$(podnet warp env)"`: `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY`,
    `NO_PROXY` (and the lower-case forms), `CARGO_HTTP_PROXY` and the npm
    variables. The proxy also forwards `http://` URLs (for apt).
  * `eval "$(podnet warp env --unix)"`: `PODNET_PROXY=socks5h+unix:SOCKET` and
    `PODNET_WARP_SOCKET`, with or without the TCP listener. Only podnet reads
    them (for example `podnet pod`), so other tools get no proxy from them.
    `warp env --unix` exits 69 when the socket is absent.
  * `podnet warp exec -- CMD` and `podnet warp shell`: the command runs under
    the pod of the socket: TCP, DNS and UDP go through WARP, also for static
    binaries, with no proxy variable. `--backend auto|netns|seccomp` selects
    the backend of the pod (default `auto`: netns first, then seccomp when
    the user namespace or the TUN fails). The pod writes one line on stderr
    that names the backend that runs, its limits and the reason of the
    choice; `-q` removes the line. With `-v`, the pod logs each flow, and
    the seccomp backend logs each socket and each `setsockopt` that it
    emulates.
  * `podnet warp exec --detach --name N -- CMD`: the pod is an instance
    (see [background.md](background.md)). It lives until each process of the pod
    ends, also a daemon that CMD starts (`rad node start`). `podnet ps`
    lists it, `podnet logs N` shows the output of the pod, and
    `podnet stop N` sends SIGTERM to each process of the pod (SIGKILL after
    5 s). The supervisor starts the pod again when it ends; `--no-restart`
    turns it off. `--name N` with no `--detach` runs the pod in the
    foreground as the instance N.
  * `podnet warp exec --join N -- CMD`: CMD runs in the pod of the instance
    N. It reaches the loopback listeners of the pod N, and a name gets the
    address that the pod N gave it. With the netns backend, CMD enters the
    namespaces of the pod N. With the seccomp backend, a new pod shares the
    inbound listeners and the fake DNS table of the pod N
    (`--session $RUN/N.pod` of `podnet pod`). `podnet stop N` does not stop
    CMD.
  * `--persist`: a marked block in `~/.bashrc` and `~/.profile` loads the env
    file in each new shell, and an interactive shell runs under the pod.
  * `--env-d`: `$XDG_CONFIG_HOME/environment.d/90-podnet-warp.conf`
    (`~/.config/environment.d/...` when the variable is not set) has the proxy
    variables. The systemd user manager gives them to the programs of the
    next login (a desktop, a browser, a user unit). A file of that name that
    podnet did not write stays, and `warp up --env-d` stops with an error.
  * `podnet warp down` stops the instance and removes the env file and the
    blocks (and the environment.d file of podnet); the rest of each file
    stays.
  * The CA bundle: when `SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`,
    `CURL_CA_BUNDLE` or `GIT_SSL_CAINFO` names a bundle of fewer than 10
    certificates (the roots of a proxy that terminates TLS), the tools that
    use it fail through WARP, which shows the real chains. `warp up` then
    writes `warp-ca.pem` (that bundle and the system bundle) and the env
    file, `warp exec` and `warp shell` name it, so that the proxy and WARP
    both work. With no system bundle, a warning says to unset the variable.

## SSH over WARP

* `podnet warp nc HOST PORT`: a byte pipe from stdin and stdout to HOST:PORT
  through the running `podnet warp up` (else a WARP session of its own), for
  `ssh -o ProxyCommand='podnet warp nc %h %p'` and git over SSH where port 22
  is closed. If the SOCKS5 server refuses CONNECT, the line gives the reason and the RFC 1928 code.
  `--via-relay` goes through the WebSocket relay to HOST:PORT
  with no WARP. `podnet warp ssh-config [--host PATTERN]` prints the SSH
  config block and a `GIT_SSH_COMMAND`. SSH checks the host key as on a
  direct connection. At the end of stdin, podnet sends no FIN: the pipe ends
  when the far end closes, or `--idle` seconds (default 5) after the last
  data. `-N` (`--shutdown`) sends the FIN at the end of stdin, then waits for the far end to close, for a
  server that waits for it. `-u` (`--udp`) sends each read of stdin as one datagram to HOST:PORT, and writes
  each datagram that comes back to stdout. An error of the far end exits 69, also through a running `podnet warp up`.
* `podnet warp ssh-config --write --host github.com` puts the block in
  `~/.ssh/config` (or `--config FILE`), between two marker lines, before
  the first `Host` or `Match` line. A second `--write` replaces it (for
  example after podnet moved). `--check` exits 1 when the block is missing or
  stale; `--remove [--host PATTERN]` removes it. No other line of the file
  changes. A `Host` line of the file with the same pattern is an error, and
  the files of `Include` are not read. `podnet warp down` keeps the block.
  `--host` is one pattern of 1 to 255 characters from `A-Z a-z 0-9 . _ -
  * ? ! : @ % , [ ]`; a space, a newline or another control character
  exits 64, and nothing is printed or written.

## TUN interface

* `podnet warp tun --default-route` (CAP_NET_ADMIN) sends the whole host
  through WARP: a host route keeps each address of the MASQUE connection
  (the proxy, the front door, the relay) outside the TUN when the TUN
  would capture it. An address on loopback or on a connected subnet needs
  none, so a host with no default route works when its proxy is there; an
  address with no route at all is refused with its name. `0.0.0.0/1`,
  `128.0.0.0/1`, `::/1` and `8000::/1` go to the TUN; DNS goes to 1.1.1.1
  (systemd-resolved, else `/etc/resolv.conf` with a copy kept; see "The names of `--default-route`" below). The
  default routes go away while the session is down, so traffic fails fast.
  The end (Ctrl-C, SIGTERM, `podnet stop`) puts back each route and the
  resolver. The changes are ioctls; no script runs as root.
  `podnet warp up --tun` starts it detached (instance `warp-tun`), and
  `podnet warp down` stops it.
* `podnet warp tun` makes a TUN interface with the tunnel address and moves its
  packets through WARP. Give `--interface` a Linux device name of 1 to 15 bytes. A bad name exits 64.
  It writes 0 to the `rp_filter` of the interface; `--keep-rp-filter` keeps the value. It does not change the routes: add routes for the
  destinations to send through WARP, and keep a route for the MASQUE endpoint
  outside the interface. The command prints examples.
* `podnet warp tun --mark N` gives each socket of the carrier the fwmark N: the MASQUE connection (HTTP/2 and
  HTTP/3), the WireGuard leg, the relay and DNS over HTTPS, also after a failover to another front door. A rule
  `fwmark N lookup main` before a rule that sends all traffic into the TUN keeps the carrier on the host's route,
  so the tunnel does not loop into itself; the kernel mode of `podnet route` writes it with `kernel.carrier_mark: N`
  ([router.md](router.md)). `--bind-dev DEV` binds each IP socket of the carrier to DEV with `SO_BINDTODEVICE`.
  DEV must exist in this network namespace (exit 64). Unix sockets do not use DEV. Both need `CAP_NET_ADMIN`. A name that the system resolver looks up (getaddrinfo) does not
  take the mark: use a local stub resolver (127.0.0.53), whose own queries follow the host's rules.

### The names of `--default-route`

* podnet changes a resolver only when it is the one of its own network namespace. The start prints what it changed
  (`podnet: dns`), and the ready document has it as `dns`: `resolved`, the path of a file, or `unchanged`.
* systemd-resolved gets the servers for the TUN when it runs in this network namespace: `/proc/self/net/unix` has the
  socket on which it listens, or its process has the same `ns/net`. `resolvectl` alone proves nothing: from each namespace of
  the host it speaks to the resolver of the host, which would take the number of the TUN for another link.
* Else podnet writes the resolver file, when PID 1 has this network namespace too (the host, a container), or when PID 1
  has another file at `/etc/resolv.conf`.
* Else nothing changes: with `unshare --net`, and with `ip netns exec` and no file for the namespace,
  `/etc/resolv.conf` is the file of the host. It also stays when podnet cannot compare its network namespace with the
  one of PID 1, or cannot read the files of PID 1 (`docker run --pid=host` with no more rights than `NET_ADMIN`), and
  when the file of the host is bound into another root. The routes of the TUN work, and a line says what to do for names: write `nameserver 1.1.1.1` to
  `/etc/netns/NAME/resolv.conf`, and start podnet and each program with `ip netns exec NAME`; or give the address of a
  name (`curl --resolve`).
* A sandbox with a PID 1 of its own over the `/etc` of the host (`unshare --net --pid --fork --mount-proc`) looks like a
  container. podnet leaves its resolver file when it is one of systemd-resolved. It cannot tell another shared file from
  the file of a container, and writes it: give such a sandbox a file of its own first (`mount --bind`).
* After a kill, the next start with the same state directory puts the file back, and so does `podnet warp down`. For the
  file of a namespace, run it in that namespace. systemd-resolved forgets the TUN when the TUN goes.

### The firewall of `warp tun`

Each device of a Zero Trust team can send packets to each port of the address of this device, over IPv4 and IPv6. So
`warp tun` is closed for new inbound flows. The answers to the flows of this host pass.

```sh
podnet warp tun                                          # closed
podnet warp tun --allow-in tcp:22 --allow-in icmp        # SSH and ping
podnet warp tun --allow-in tcp:22@100.96.0.0/12 --allow-in udp:5000-5100
podnet warp tun --allow-in all                           # each port and each protocol
podnet warp up --tun --allow-in tcp:22                   # the same flag
```

* `--allow-in SPEC` is repeatable. `SPEC` is `tcp:PORT`, `udp:PORT`, a range `tcp:FIRST-LAST`, `icmp` (an echo request)
  or `all`. `@NET` after it (an address, or a net such as `100.96.0.0/12` or `fd00::/8`) lets in only the sources of
  that net. With no `@NET`, a rule is for IPv4 and IPv6. A `SPEC` that does not parse exits 64.
* A rule opens the addresses of the tunnel only: a packet to a container, to a net behind this host, to the loopback or
  to a multicast group is refused, also on an open port. `all` with no `@NET` passes each packet to each address.
* The firewall is in podnet, before the kernel gets the packet. It needs no nftables, and it also covers the ports
  that Docker publishes. It does not cover the other interfaces of the host.
* The line `podnet: inbound` at the start says what is open. The ready document has `allow_in` (an empty list: closed)
  and `refused` (the count of the refused packets, written again each 5 s). `refused_by` counts them by kind: `tcp`, `udp`
  and `ping` are new flows; `late` is a TCP packet or an answer to an echo that no flow of this host waits for; `icmp` is an
  error or another ICMP message (a router of the tunnel can send one); `other`, `malformed` and `fragment` are the rest.
  `podnet warp status` shows them for `podnet warp up --tun`. The log names the last refused port and its source, one line in 5 minutes at most.
* A refused packet gets no answer: the other device waits until its own time limit.
* An answer passes while its flow lives: TCP 24 h after the last packet, 130 s with no answer, 60 s after both ends
  closed, 10 s after a reset; UDP and other protocols 300 s, or 60 s with no answer. A later packet of the host makes
  the flow again.
* A connection that is older than the start of podnet goes on after the next packet of this host. Before that packet,
  the packets of the other end are refused. A SYN+ACK of this host does not open such a flow.
* An ICMP error (unreachable, too big, time exceeded, bad parameter) passes when it quotes a packet of such a flow or
  of an open port. So the discovery of the path MTU works. A redirect and each other ICMP message are refused.
* A fragment passes after its first fragment passed; one that comes before it is refused, and the sender sends the
  packet again. The first one must hold the whole TCP, UDP or ICMP header. A packet that is too short, or that has more
  than 8 IPv6 extension headers, is refused.
* The table holds 50000 flows. Only a packet of this host makes a flow, so a flood from outside takes no place. In a
  full table, the flows with no answer for 10 s, the UDP and ICMP flows that are idle for 30 s and the closed
  connections go, then the flows with the longest idle time. An open TCP connection stays. When each place is an open
  TCP connection, a new flow of this host is dropped, and the log says so.
* `podnet warp run` has no such firewall: the program in the pod gets each inbound packet with `--backend netns-raw`.

### The other devices of a team

* Another device reaches this one only after this one had a TCP connection through its new session. An ICMP packet, or
  a connect with no answer, is not sufficient. Before that, Cloudflare answers with `host unreachable`. So `warp tun`
  sends the SYN of `--probe` at the start of each session, then each second until an answer comes, for 30 s at most.
* With `--probe off`, with an IPv6 target, or with a target that does not answer, the device stays unreachable until a
  program of this host opens a TCP connection through the TUN.
* The addresses of a team are in `100.96.0.0/12` by default. Add the route:
  `ip route add 100.96.0.0/12 dev podnet0`.
* Tailscale on the same host drops each packet from `100.64.0.0/10` that comes from another interface, also the answers
  to this host. The addresses of the team are in that net. Accept them before the chain of Tailscale:
  `iptables -I INPUT 1 -i podnet0 -s 100.96.0.0/12 -j ACCEPT`. Tailscale puts its chain first again when it starts, so
  write the rule again after that. The firewall of podnet still decides which ports are open.

### A new session of `warp tun`

* The interface, its addresses and its routes stay. With `--default-route`, the default routes go away between two
  sessions when the old one ended first.
* With `--default-route`, the front door in use, each other door of the device record and each host of the relay keep
  a route outside the TUN. A planned renewal takes a new session only when its carrier goes outside. Else, and with
  HTTP/3 or WireGuard, the old session ends first.
* **Cloudflare resets the open TCP connections at a new session**, also when the new session opens while the old one is
  still open (measured here, 2026-12-25, one consumer device: the first packet of an open connection in the new session
  got a RST through the tunnel; a tester saw the same between two devices of a team). podnet cannot keep them. Use a
  copy that can go on, for example `rsync --partial --append-verify` in a loop, and `tmux` for a shell.
* When podnet knows the end before it comes, the new session opens first and the old one closes after it. With
  `--session-max-age`, podnet takes a moment with no open TCP connection in the last fifth of the age; with none, it
  renews 10 s before the age (a tenth of the age when that is less). A connection that one end closed counts as open
  until it is idle for 5 min.
* A relay ends a session after its `max_session_ms` (12 h for a relay that publishes none). podnet renews in the same
  way in the last 30 min of that time (the last fifth of a shorter one), and 10 s before its end in each case. After the
  byte budget of the relay (`PODNET_RELAY_SESSION_BUDGET`), podnet waits for a moment with no open TCP connection and
  cuts none: a large copy goes on until the relay ends the session.

## Sessions, relay and the registration API

* `podnet warp proxy`, `podnet warp run` and `podnet warp tun` open a new MASQUE
  session when the session ends (a network change, the front door, the
  limit of a relay): at once, then with a backoff of 1 s doubled to 30 s.
  A new client takes the new session; a client that comes while the
  session is down waits for it (20 s at most). `warp tun` keeps its
  interface. The log has `a new WARP session is open` for each.
* When the direct MASQUE path fails (a proxy that refuses CONNECT to an
  IP address, or that answers and carries nothing), podnet opens the same
  MASQUE TLS through the WebSocket relay of `--relay` (default
  `https://tcp.ssh.relay.ajam.dev`, see [tunnels.md](tunnels.md), "Edge protocol and transport"). The
  client certificate and the pinned key stay end to end. The path that
  worked goes first at the next session. `--no-relay` turns this off.
* **Relay per-session byte cap & Split-HTTP (`#1022`):** `pod-relay` adopts
  the `max_session_bytes` published in `/relays.json` for both the default
  deployment (`tcp.ssh.relay.ajam.dev`) and user-owned relays (falling back to
  the 60 MiB renewal budget only when a relay publishes no higher cap), lifting
  the 60 MiB flow limit for large transfers. When an L7 TLS-MITM proxy strips
  `Upgrade: websocket` (such as Squid 6.13 default `ssl_bump` returning
  `HTTP 426`), `pod-relay` automatically falls back to the Split-HTTP
  transport (`/s/<sid>`), or uses it immediately when `--relay split+https://...`
  or `?transport=split` is given. After a direct TLS middlebox failure where
  the relay succeeds (`#1023`), subsequent sessions persist the middlebox state
  in `warp-leg.json` and skip direct probes within the leg TTL.
  `--masque-endpoint ENDPOINT` (`IP:PORT`, `[IPv6]:PORT`, `HOST:PORT`, or `https://HOST[:PORT]`) and `--masque-sni NAME`
  replace the front door and its TLS name. With no IPv4 default route, the IPv6 door of the device record goes
  first and no IPv4 socket attempt occurs (see [quic.md](quic.md)). `podnet tunnel` takes `--masque-endpoint` too. `warp scan` prints the
  first door that answers as a command: `podnet warp up --masque-endpoint IP:PORT`. The flag is an option of each
  subcommand of `podnet warp` (for example `warp proxy`, `warp run`, `warp tun`, `warp probe`, `warp status`), not of `podnet warp`
  alone.
* `--lanes N` (`PODNET_WARP_LANES`; `warp:lanes=N` for a network of the registry): the number of parallel
  MASQUE sessions of the device that carry new TCP flows, 1 to 16 (default 1). The first session opens before the
  command serves; the others open in the background. A new flow goes to the session with the fewest flows. A flow stays
  on its session: one flow does not get faster. Each session takes its own relay budget. A carrier (`warp:tor=`,
  `--carry`) takes one session. Each session gets a check of its data path every 30 s (one DNS answer through the
  session; also with one session). The check keeps an idle session open at the front door of the relay. A failed check
  counts only when another session passes its check at that time, or when the session is suspect after a failure of
  the session itself. Two counted failures close the session, and a new session takes its place.
  `PODNET_WARP_NO_CHECK` stops these checks.
* Each new session, the first included, takes flows only when the trace of `1.1.1.1` through it says `warp=on` or
  `warp=plus` (8 s). `warp=off`, no `warp=` field, a failed trace and no answer close the session; podnet tries again.
  `PODNET_WARP_EXIT_CHECK=off` removes this check, for a host where the trace cannot pass the exit: the session then
  takes flows with no proof of its exit, and podnet writes a warning. `PODNET_WARP_NO_CHECK` does not remove it.
* `PODNET_WARP_TCP_BUFFER` (64K to 16M): the send and the receive buffer of each TCP connection of the userspace
  stack, for a measurement. The default is 1 MiB. Over the relay, one download of a near machine was 25 % faster with it than with 512 KiB, and a
  larger buffer gave no more; from a machine 160 ms away, 4 MiB gave 4.5 MB/s in place of 1.9. Through WARP one download has 17 to 23 MB/s at most in our
  measurements, also with the official client and with no relay: the edge carried about 16,000 packets a second for one connection (measured on one machine
  at one exit). Several downloads at the same time have more in all.
* `--resolver SPEC` (repeatable; `PODNET_WARP_RESOLVERS`): the resolver of the DNS inside the tunnel, in
  place of `1.1.1.1:53`. `SPEC` is `IP[:PORT]` (UDP) or `tls://IP[:PORT][#NAME]` (DNS over TLS, port 853;
  the certificate must have `NAME`, or the IP address). The first resolver that answers wins.
* `--device-name NAME` (1 to 64 characters), `--device-model MODEL` (default `PC`) and `--device-locale
  LOCALE` (default `en_US`; `PODNET_WARP_DEVICE_NAME`, `PODNET_WARP_DEVICE_MODEL`,
  `PODNET_WARP_DEVICE_LOCALE`) set what a new device declares to the WARP service.
* `--wireguard-endpoint IP:PORT` (`PODNET_WARP_WG_ENDPOINT`) replaces the WireGuard front door of the device
  record (port 2408). `--carry-endpoint IP:PORT` (`PODNET_WARP_CARRY_ENDPOINT`) replaces the front door of
  the carried device.
* The registration API calls and the MASQUE connection use the proxy (see
  [proxies.md](proxies.md)). A proxy that terminates TLS cannot carry the MASQUE
  connection, because the connection uses a client certificate.
