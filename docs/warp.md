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
podnet warp delete                  # remove the device and the saved file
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
podnet warp tun --interface podnet0        # TUN interface (needs CAP_NET_ADMIN)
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
  session.
* `--probe IP:PORT` (default `1.1.1.1:443`) is the TCP probe of the data
  path. A session that carries TCP passes it, and a session that stops
  carrying TCP fails it. Each 30 s podnet connects to the target through
  the session (`warp tun`: one SYN from the tunnel address and port 61999;
  the answer does not go to the TUN). After 3 failures in a row, a new
  session takes the new flows (the log names `reason=tcp-probe`).
  `--probe off` stops it.
* New devices: the WARP service limits the registrations of each address.
  Observed: HTTP 429 (error 1015) after about 10 new devices in 90 minutes,
  cleared after about 30 minutes. podnet then says so. A saved identity,
  `warp rotate` and new sessions do not register. `--ephemeral`, a new
  `--listen-identity` file and `warp export` each register one device.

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
* With a saved device in the identity file, the team flags have no
  effect, and podnet reads no token (`-v` shows one debug line).
* The identity file records `"team": {"domain": DOMAIN, "enrolled_at":
  SECONDS}` (and `"sni"` with `--team-sni`), never the token. `warp
  register` and `warp status` print the line `team DOMAIN`; `warp status
  --json` has the key `team` (`null` for a consumer device).
* The MASQUE TLS name of a team device is `zt-masque.DOMAIN`, or the name
  of `--team-sni NAME` (`PODNET_WARP_TEAM_SNI`). `--masque-sni` has
  priority. The name `zt-masque.DOMAIN` comes from the issue; no capture of
  a team session measured it.
* Usage errors (exit 64): `--team-token` with `--team-token-file` (also
  through their variables), a team token with `--ephemeral` or with
  `PODNET_STATE_DIR=none` and no `--identity` (a team device is kept), and
  `--team-sni` with no token.
* `warp license` on a team device exits 78: a team device has no license
  of its own.

## Proxy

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
file of `--ca-file` or `SSL_CERT_FILE` fixes the API and the TLS to the
proxy, but it does not change the pinned key or the client certificate.

### Cloudflare Workers VPC relay

A Cloudflare Worker with a Workers VPC network binding carries the TLS of
WARP between the host and the MASQUE front door. The Worker runs on
Cloudflare; it needs no second host.

1. Podnet opens a WebSocket to
   `wss://WORKER.workers.dev/connect/162.159.198.2/443` with the header
   `X-Relay-Token`. The proxy of the host terminates the outer TLS of this
   WebSocket. `--ca-file` or `SSL_CERT_FILE` trusts the custom CA of the
   proxy for this hop.
2. The Worker opens TCP to that front door through the VPC network binding
   `cf1:network` (`EGRESS.connect()`). The connection does not use the
   egress of the host.
3. The TLS of WARP, its pinned key and its client certificate stay end to
   end between the host and the front door.

The relay needs a Cloudflare account with a Workers plan and a Zero Trust
organization with the Gateway proxy enabled. Workers VPC is free during its
open beta on the Free and Paid plans. The Worker uses no Durable Objects,
KV or other storage. It accepts only the IPv4 MASQUE front doors in
`162.159.192.0/18` on port 443; it is a WARP relay, not an open proxy.

`contrib/cloudflare-vpc-relay/worker.mjs` is the Worker.
`contrib/cloudflare-vpc-relay/deploy.py` deploys it through the Cloudflare
API and enables its `workers.dev` hostname. The API token needs the account
permissions `Workers Scripts Write` and `Connectivity Directory Admin`.
The script writes the relay token to a file (mode 0600) and prints neither
token.

```sh
export CLOUDFLARE_ACCOUNT_ID=ACCOUNT_ID
export CLOUDFLARE_API_TOKEN=...
python3 contrib/cloudflare-vpc-relay/deploy.py deploy podnet-warp-relay \
  --relay-token-out ~/.config/podnet/cloudflare-warp-relay.token
export PODNET_RELAY=https://podnet-warp-relay.WORKERS_SUBDOMAIN.workers.dev
export PODNET_RELAY_TOKEN="$(cat ~/.config/podnet/cloudflare-warp-relay.token)"
podnet --ca-file /etc/corp-root.pem warp --ephemeral exit
```

* `PODNET_RELAY_TOKEN` goes only in the `X-Relay-Token` header; no log or
  error line has it. `PODNET_RELAY` also takes a comma list of Worker URLs;
  a connection tries the host that last worked first, then the others.
* A deployed Worker takes the relay token that `--relay-token-out` already
  has, so a second deploy does not change the token of a client.
* Delete the Worker with
  `python3 contrib/cloudflare-vpc-relay/deploy.py delete podnet-warp-relay`.
* Each WARP session through the relay is one WebSocket request. Messages
  in the WebSocket do not count as requests; CPU time is charged for each
  invocation. In a lab run on 2026-12-19 through a TLS-terminating proxy
  (20 MiB and 100 MiB transfers, Cloudflare Workers Observability), the
  Worker used about 20 to 23 ms of CPU for each MiB sent to the host and
  about 8.5 ms for each MiB received from it. On the Workers Paid plan, the
  included 30 million CPU-ms per month cover about 1.2 TiB of relayed
  traffic. Each million CPU-ms after that costs $0.02 (about $0.46 per
  TiB). On the Workers Free plan, the 10 ms CPU limit for each invocation
  stops an active session.
* A `podnet` command other than `warp` can also read `PODNET_RELAY`. The
  Worker refuses targets other than the WARP front doors, so give the
  relay variables only to `warp` commands, or use the defaults for other
  commands.

### Tor bridge

`--tor` (`PODNET_TOR=1` or `PODNET_TOR=true`) carries each TCP connection of
podnet through the Tor network. It needs no account and no second host:

1. Podnet downloads the official Tor Expert Bundle 16.0.4 from
   `dist.torproject.org` into the state directory (`tor/16.0.4`) when it is
   missing, checks its pinned SHA-256, and extracts `tor` and `lyrebird`.
   `--tor-dir DIR` or `PODNET_TOR_DIR=DIR` gives an existing extracted
   bundle or its inner `tor` directory.
2. Podnet tries the bridge lines in this order, with one Tor start for each
   set that it has not tried:
   * the cached lines of `tor/bridges.json`, when they are 24 hours old or
     younger (a fresh cache needs no request);
   * the same cache when it is older, before any request to Moat, so a
     blocked Moat does not delay a cache that still works;
   * `webtunnel` lines from the Moat API of the Tor Project through the
     proxy of the host. The lines go in `tor/bridges.json` only after they
     bootstrap Tor;
   * the built-in `meek_lite` bridge of Tor Browser.
   `--tor-bridge LINE` (repeat it for more lines) gives the bridge lines in
   place of this order, with no fallback. `webtunnel`, `meek_lite` and the
   obfs4 family are supported. Each start has 50 s for `Bootstrapped 100%`;
   all waits of one automatic start share a 225 s budget. `warp up` with
   `--tor` waits up to 300 s for ready when `--ready-timeout` is not given
   (the default without `--tor` is 90 s).
3. Podnet starts `tor` in its own process group with a private torrc: the
   bridge lines, `lyrebird` as the pluggable transport, the host proxy as
   `HTTPSProxy` or `Socks5Proxy`, and a Unix socket as `SocksPort` in a
   private runtime directory (removed at exit, also by a stop signal during
   the start). The child gets `SSL_CERT_FILE` with the custom CA and the
   first system bundle, and `LD_LIBRARY_PATH` with the bundle libraries
   first. Tor sets a parent-death signal, so Tor exits when podnet dies.
4. When Tor logs `Bootstrapped 100%`, the Unix socket is the way out of
   podnet. Each connection then speaks SOCKS5 (`socks5h`) to Tor.

The TLS to a bridge can end at the intercepting proxy of the host: WebTunnel
speaks HTTPS and a WebSocket, and `meek_lite` speaks HTTPS requests. The Tor
protocol inside them stays end to end to the bridge, and the TLS of WARP,
its pinned key and its client certificate stay end to end to Cloudflare
inside the Tor tunnel. Podnet binds no TCP listener for the bridge; its
only listener is the Unix socket. The pluggable transport `lyrebird` is a
separate process of Tor and opens loopback TCP listener(s) of its own, so a
host that forbids every `AF_INET` bind (no loopback) needs this feature to
be tested there first.

```sh
export SSL_CERT_FILE=/etc/corp-root.pem
podnet --tor warp --no-relay probe
podnet --tor warp --ephemeral --no-relay exit
podnet --tor warp proxy --listen tcp://127.0.0.1:1080
podnet --ca-file /etc/corp-root.pem --tor warp --no-relay probe
```

* With `--tor`, `--ca-file` and `SSL_CERT_FILE` **add** the custom CA to the
  default roots (the public WebPKI roots and the system bundle) instead of
  replacing them: the bridge, Moat, the Tor Expert Bundle and the WARP API
  have public certificates, while a proxy that terminates TLS has the
  certificate of the custom CA. Thus a file with only the corporate root
  works. The file must be a regular file of at most 16 MiB with usable PEM
  roots; a file that is missing, unreadable, empty or unusable exits 78.
  Without `--tor`, a CA file still replaces the default roots as
  [proxies.md](proxies.md) says.
* The upstream proxy comes from `--proxy` or the proxy variables. It must be
  `http://` (CONNECT, with optional Basic credentials) or `socks5://` /
  `socks5h://`. A proxy variable with no scheme is `http://`, as for podnet's
  other connections; `--proxy` needs a scheme. Tor cannot carry TLS to its own
  proxy, so an `https://` proxy, a Unix socket and a command are configuration
  errors (exit 78).
  Credentials with `@ / # ? %`, whitespace, a control character or a colon
  in the user are refused (exit 78): Tor passes them in `TOR_PT_PROXY`
  without escaping them.
* The Tor data directory is `tor/data` in the state directory (mode 0700,
  owned by this user; a symbolic link or a file is refused). On the test
  host (8 cores), a start with cached consensus and one WebTunnel bridge
  bootstrapped in about 2 s and a start with a fresh data directory in about
  12 s; the first start also downloads and extracts the bundle. When
  another Tor process holds that directory, podnet starts with a private
  directory for the process.
* Moat gives no lines, or a bridge fails: the next fallback of the list
  above runs. If the host proxy blocks or rewrites the WebTunnel hosts,
  give a `meek_lite` line with `--tor-bridge`; if it blocks `meek_lite`,
  give a `webtunnel` line. A custom line alone has no fallback.
* The fallbacks stay accountless: the Tor Expert Bundle, Moat and its
  bridges are public services of the Tor Project. No Cloudflare account,
  Cloudflare login or operator host is needed. Tor is a third-party public
  network: it carries the bytes, it is slower than direct WARP, and its
  circuits limit throughput (measured about 1.1 MB/s in the lab on the test
  host).
* `podnet warp up` and `warp tun --detach` give the detached process the same
  `--tor`, `--tor-bridge`, `--tor-dir` and `--ca-file` flags, and an explicit
  `--proxy` in `PODNET_PROXY`.
* `--tor` and `--cloudflare-access` give two ways out and cannot be used
  together (exit 64). `--tor-bridge` and `--tor-dir` need `--tor` (exit 64).
* The WARP session still needs no `--relay` path: give `--no-relay` so that
  the WARP client never falls back to the WebSocket relay of another host.
* TCP only through Tor: UDP is not carried through a proxy, and a `NO_PROXY`
  rule can still send a matching target directly. Tor adds latency and the
  speed of its circuits; a start with cached consensus was faster than a
  fresh data directory on the test host (about 2 s against about 12 s).

### Cloudflare tunnel

`--cloudflare-access HOST` (`PODNET_CLOUDFLARE_ACCESS`) carries each
connection of podnet in a Cloudflare tunnel:

1. Each outbound connection of podnet is one WebSocket stream to
   `wss://HOST/`, as `cloudflared access tcp --hostname HOST --url URL`.
2. Podnet checks the TLS to Cloudflare with the roots of `--ca-file`,
   `SSL_CERT_FILE` or the system bundle. A proxy of the host can terminate
   that TLS.
3. Podnet speaks SOCKS5 to the origin `socks-proxy` on that stream. The
   origin opens the connection to the destination.
4. The TLS of WARP, its pinned key and its client certificate stay end to
   end inside the WebSocket stream.

Podnet binds no local port or socket for this bridge, so it works on a host
that refuses a TCP bind.

The origin is a host with an unrestricted network, and it runs the official
`cloudflared` with a `socks-proxy` ingress rule:

```yaml
# cf-socks.yml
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
cloudflared tunnel --config cf-socks.yml --no-autoupdate --url http://127.0.0.1:9
# prints https://NAME.trycloudflare.com
```

The origin may use any standard SOCKS5 server in place of the built-in
`socks-proxy` service. Set `service: tcp://127.0.0.1:1080` in the ingress
rule and run a SOCKS5 server on that address. Podnet speaks standard SOCKS5
to the origin, so this is a fallback when a later `cloudflared` changes or
removes `socks-proxy`.

On the host that terminates TLS:

```sh
export SSL_CERT_FILE=/etc/corp-root.pem
podnet --cloudflare-access NAME.trycloudflare.com warp --no-relay probe
podnet --cloudflare-access NAME.trycloudflare.com warp --ephemeral --no-relay exit
podnet --cloudflare-access NAME.trycloudflare.com warp proxy --listen tcp://127.0.0.1:1080
```

* `--proxy` or the proxy variables carry the TLS to Cloudflare. They do not
  carry the connection inside the tunnel. `--no-proxy` connects to Cloudflare
  directly, and a transparent proxy can still terminate that TLS when the
  roots trust its certificate.
* `--no-relay` keeps the WARP client from the WebSocket relay of another
  host when the direct MASQUE path fails.
* A quick tunnel has no authentication: each client that knows HOST can use
  the origin `socks-proxy`. Use it for tests. For a named tunnel behind
  Cloudflare Access, give the two files of a service token:
  `--cloudflare-access-client-id-file FILE` and
  `--cloudflare-access-client-secret-file FILE` (one value in each file,
  mode 0600). The variables `PODNET_CLOUDFLARE_ACCESS_CLIENT_ID_FILE` and
  `PODNET_CLOUDFLARE_ACCESS_CLIENT_SECRET_FILE` give the same values.
* `NO_PROXY` applies to the destinations of the process. Podnet still sends
  each destination that the list does not name through the tunnel.
* `--cloudflare-access HOST1,HOST2` gives backup tunnels. Each connection
  tries the host that last worked first, then the others in the list. A
  failed host or a Cloudflare Access refusal moves the next connection to
  the next host.
* `podnet warp up` and `warp tun --detach` give the detached process the same
  `--cloudflare-access` flags, the file of `--ca-file`, and an explicit
  `--proxy` in `PODNET_PROXY`.
* The origin needs access to the WARP API (`api.cloudflareclient.com`) and
  to the MASQUE front doors on TCP 443. For the lowest latency, run the
  origin in the same region as the client and the WARP front door: each
  stream takes the Cloudflare path of HOST to the origin and back.

## WARP as a network of the registry

`warp` and `warp:identity=FILE` are specs of the registry of networks ([egress.md](egress.md)): TCP and UDP
through a WARP session, with names resolved inside the tunnel. `podnet forward --network warp` and a
`networks:` entry of a router file take them ([router.md](router.md), "WARP as a member": health, the egress
check by the exit trace, the renewal of a member, `--rotate` and `--reconnect`). The device is kept in `FILE`,
else (in a router with `state_dir`) in `state_dir/NETWORK/warp.json`, else in the default identity file of
`podnet warp`. The network has none of the flags of `podnet warp` (`--cc`, `--masque-endpoint`, `--session-max-age` and the
others). It reads the variables `PODNET_WARP_API`, `PODNET_WARP_CC`, `PODNET_WARP_TCP_BURST` and
`PODNET_WARP_NO_CHECK`.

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
  bytes` (exit 1) or `device data path dead, use --new` (exit 69). The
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
  the JSON document has the same facts under `h3`, with `cid_rotation`. The status names two states apart (QUIC-5):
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
  when it changes and keeps the rules before when it has an error.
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
  make the namespace (and no `-r` rule is given), else the pod ([pods.md](pods.md)).
* `podnet warp run` starts the proxy on a unix socket and runs the program with
  `podnet pod` (`auto` takes the `seccomp` backend first, for UDP). It passes
  `-r` (for example `-r cidr:10.0.0.0/8=direct`), `--keep-proxy-env` and
  `--inbound-dir` to the pod. A connect to 127.0.0.1 goes to the host, not
  to WARP. The TCP connections and the DNS queries of the program go
  through WARP, also for static binaries. With the `seccomp` backend, other
  UDP datagrams also go through WARP (SOCKS5 UDP ASSOCIATE). ICMP (`ping`)
  goes through WARP only with `--backend netns-raw`; the pod does not carry
  it.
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
  is closed. `--via-relay` goes through the WebSocket relay to HOST:PORT
  with no WARP. `podnet warp ssh-config [--host PATTERN]` prints the SSH
  config block and a `GIT_SSH_COMMAND`. SSH checks the host key as on a
  direct connection. At the end of stdin, podnet sends no FIN: the pipe ends
  when the far end closes, or `--idle` seconds (default 5) after the last
  data. `-N` (`--shutdown`) sends the FIN at the end of stdin, then waits for the far end to close, for a
  server that waits for it. `-u` (`--udp`) sends each read of stdin as one datagram to HOST:PORT, and writes
  each datagram that comes back to stdout. An error of the far end exits 69.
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
  (`resolvectl` on the TUN, else `/etc/resolv.conf` with a copy kept). The
  default routes go away while the session is down, so traffic fails fast.
  The end (Ctrl-C, SIGTERM, `podnet stop`) puts back each route and the
  resolver. The changes are ioctls; no script runs as root.
  `podnet warp up --tun` starts it detached (instance `warp-tun`), and
  `podnet warp down` stops it.
* `podnet warp tun` makes a TUN interface with the tunnel address and moves its
  packets through WARP. It writes 0 to the `rp_filter` of the interface; `--keep-rp-filter` keeps the value. It does not change the routes: add routes for the
  destinations to send through WARP, and keep a route for the MASQUE endpoint
  outside the interface. The command prints examples.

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
  `--masque-endpoint ENDPOINT` (`IP:PORT`, `[IPv6]:PORT`, `HOST:PORT`, or `https://HOST[:PORT]`) and `--masque-sni NAME`
  replace the front door and its TLS name. With no IPv4 default route, the IPv6 door of the device record goes
  first and no IPv4 socket attempt occurs (see [quic.md](quic.md)). `podnet tunnel` takes `--masque-endpoint` too. `warp scan` prints the
  first door that answers as a command: `podnet warp up --masque-endpoint IP:PORT`. The flag is an option of each
  subcommand of `podnet warp` (for example `warp proxy`, `warp run`, `warp tun`, `warp probe`, `warp status`), not of `podnet warp`
  alone.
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
