# Proxies, DNS and TLS roots

This page gives how podnet reaches the network from a host with a proxy: the proxy URL forms, the order of
the proxy sources, the DNS chain and the TLS roots. `--egress` is the same choice as a network spec
([egress.md](egress.md)).

## Proxies and DNS

Each connection of podnet (the quick-tunnel API, DNS over HTTPS, the HTTP/2
edge leg, the WARP API, MASQUE, the fetch of the public URL) takes the same
proxy:

```sh
podnet --proxy socks5h://127.0.0.1:1080 tunnel --url http://127.0.0.1:8080
PODNET_PROXY="$PROXY_URL" podnet demo --exit-on-verify    # PROXY_URL: http://[USER:PASSWORD@]HOST:PORT
HTTPS_PROXY=https://proxy.example:443 podnet --ca-file /etc/corp-root.pem warp register
NO_PROXY=127.0.0.1,.internal podnet warp register
podnet --no-proxy tunnel --url http://127.0.0.1:8080
```

* The order: `--proxy` (or `PODNET_PROXY`), then `HTTPS_PROXY`,
  `https_proxy`, `ALL_PROXY`, `all_proxy`. A variable that is empty or does
  not parse is skipped. `--no-proxy` uses none.
* Percent-encode `/ ? # @ :` in the user and the password of a proxy URL
  (for example `%2F` for `/`). `podnet pod -x` decodes them the same way
  (T-677).
* `http://` uses `CONNECT`. `socks5://` resolves the name on this host;
  `socks5h://` gives the name to the proxy. podnet refuses `socks4://`.
* `https://[USER:PASSWORD@]HOST[:PORT]` (port 443 by default) is a proxy
  over TLS (T-614): podnet opens TLS to the proxy, checks its certificate
  for HOST with the roots of podnet (`--ca-file`, `SSL_CERT_FILE`, "TLS
  roots" below), and sends `CONNECT` on HTTP/1.1 inside the TLS. The user
  and the password go inside the TLS alone. A proxy whose certificate the
  roots do not sign ends the stream with one line: `could not reach the
  proxy HOST:PORT: TLS: ...`. `https://` is on TCP alone: `https+unix:`
  and `https+exec:` are refused. The SSH relay (`podnet ssh-relay`,
  `podnet doctor --ssh-relay`) takes it too. `podnet pod -x https://...`
  and `HTTPS_PROXY=https://...` as the upstream of a pod take it too
  (T-643), with the roots of `podnet pod --ca-file FILE`
  ([pods.md](pods.md), "Upstreams"). The network `https://HOST[:PORT]`
  of `podnet forward --network` and of a router file is another road: it
  offers HTTP/2, and its credentials come from a file
  ([networks.md](networks.md), "A proxy over TLS"). It checks the
  certificate of the proxy with the same roots. A router whose guests go
  out through a proxy that refuses an IP literal: see
  [router.md](router.md), "Behind a proxy".
* A proxy on a unix socket: `socks5h+unix:/PATH` (also
  `socks5h://unix:/PATH`), or `http+unix:/PATH`. The path has no user, no
  password and no host: podnet refuses `socks5h+unix://USER:PASS@HOST` and
  a path with `@` with exit 64, and passes over such a variable with a
  warning (T-349).
* A proxy at the stdin and the stdout of a command, when the only way out
  is a byte channel (issue 129): `--proxy 'http+exec:ssh gw nc 127.0.0.1
  3128'`. Each connection starts the command once, with `sh -c`, as the
  `ProxyCommand` of SSH; its stderr is the stderr of podnet. Only `--proxy`
  and `PODNET_PROXY` take `+exec:`: a variable of another tool does not start
  a program. QUIC legs need UDP and do not use it.
* Without `--proxy` and `--no-proxy`, podnet reads `HTTPS_PROXY`,
  `https_proxy`, `ALL_PROXY` and `all_proxy`. `NO_PROXY` names the targets
  that do not use the proxy.
* When no proxy variable is set, podnet takes the proxy of the first tool
  config that names one: `~/.gitconfig` and `~/.config/git/config`
  (`http.proxy`), `~/.npmrc` (`https-proxy`, else `proxy`),
  `~/.config/pip/pip.conf` and `~/.pip/pip.conf` (`proxy`),
  `/etc/gitconfig`, `/etc/pip.conf`, and `/etc/environment`. The log names
  the file. `--no-proxy` turns it off.
* With a proxy, `--protocol auto` does not try QUIC on UDP 7844 (no proxy
  carries UDP), and podnet prints one line that says so. `--protocol quic`
  keeps QUIC, with a warning.
* With a user and a password, podnet sends Basic. A proxy that answers 407
  with a Digest challenge (RFC 7616: MD5, MD5-sess, SHA-256,
  SHA-256-sess, `qop=auth`) gets the Digest answer on a new connection.
  Another 407 gets a message with the schemes that the proxy asks for. No
  NTLM.

A direct connection resolves the name with this chain: a pin of
`--resolve HOST=IP` or `PODNET_RESOLVE`, the system resolver, then DNS over
HTTPS by IP address at Cloudflare (1.1.1.1, 1.0.0.1) and Google (8.8.8.8,
8.8.4.4). It tries each address of the name, and starts the next attempt
250 ms after the one before. Behind a proxy that resolves names, each DoH
server is tried by its address, then by its name. `-v` shows a line for
this setting; the default level does not.

## TLS roots

podnet checks the certificate of each TLS server that it connects to. Behind a
proxy that inspects TLS, give the root of the proxy:

```sh
SSL_CERT_FILE=/etc/corp-root.pem podnet tunnel --url http://127.0.0.1:8080
podnet --ca-file /etc/corp-root.pem warp register
```

For WARP behind a proxy that terminates TLS, use the Cloudflare Workers VPC
relay: the TLS of WARP stays end to end inside a WebSocket to a Cloudflare
Worker, and the Worker reaches the WARP front door through a Workers VPC
network binding. It needs a Cloudflare account only and no second host;
`contrib/cloudflare-vpc-relay/` has the Worker and its deploy script, and
[warp.md](warp.md) gives the steps. `--ca-file` or `SSL_CERT_FILE` trusts the
custom CA of the proxy for the outer WebSocket of the relay.

`--tor` (`PODNET_TOR=1` or `PODNET_TOR=true`) carries each connection through
a managed Tor client whose WebTunnel bridges from Moat (else the built-in
`meek_lite` bridge) survive the TLS of the proxy, and the TLS of WARP stays
end to end inside the Tor tunnel. No account and no second host are needed;
Tor is a public third-party network with slower circuits. `--cloudflare-access
HOST` remains as an optional Cloudflare tunnel with a `socks-proxy` origin.
[warp.md](warp.md) gives the flags, the fallbacks and the origin configuration
of `--cloudflare-access`.

`--ca-file` and `SSL_CERT_FILE` replace the other roots. Without them, podnet
trusts `podnet-ca.pem` beside the binary, the first system bundle that it can
read (for example `/etc/ssl/certs/ca-certificates.crt`), and the Mozilla
roots compiled into podnet. `podnet status` shows the roots in `tls_roots`. See
`SECURITY.md`. A file of `--ca-file` that podnet cannot use (missing,
unreadable, or with no certificate) stops each command before any work, with
exit 78 and one line that names the file and the cause. A file of
`SSL_CERT_FILE` that podnet cannot use gives the same line and exit 78 in each
command that opens a TLS connection. A command that opens none does not read
the file.

With `--tor`, a file of `--ca-file` or `SSL_CERT_FILE` **adds** the custom CA
to the default roots instead of replacing them: the bridge, Moat, the Tor
Expert Bundle and the WARP API have certificates of the public WebPKI, and a
proxy that terminates TLS has the certificate of the custom CA. Thus a file
with only the corporate root works with `--tor`. The file must be a regular
file of at most 16 MiB with usable PEM roots; a file that is missing,
unreadable, empty or unusable exits 78. `podnet-ca.pem` beside the binary is
not read with `--tor`.

## Encrypted ClientHello (ECH)

TLS Encrypted ClientHello (RFC 9849) is off by default, so wire bytes stay
unchanged until you turn it on.

* `--ech VALUE` (or `PODNET_ECH`) sets the ECH mode: `off` (default), `auto`
  or `on`, `strict`, or a base64 `ECHConfigList`.
* With `auto` or `on`, podnet reads the target's `HTTPS` DNS record (RFC 9460
  type 65) over DNS over HTTPS, seals the ClientHello with pure-Rust HPKE
  (RFC 9180), retries once if the server returns retry configs, and falls back
  to a plain ClientHello when no config is published or the server refuses it.
* With `strict`, podnet never sends a plain ClientHello; the connection fails
  when no sealed handshake succeeds.
* With a base64 `ECHConfigList`, podnet validates the list and caches it for
  the target hops (`PODNET_ECH_HOPS`, comma list of `api`, `edge`, `masque`,
  or `all`) and an optional `PODNET_ECH_FRONT` host name.
* `--ech-grease` (or `PODNET_ECH_GREASE=1`) sends a GREASE ECH extension in
  TLS 1.3 ClientHellos when no `ECHConfigList` applies.
* When `--ech` or `--ech-grease` is active, `podnet doctor` probes the `ech=`
  parameter of each hop's `HTTPS` record and reports `public_name`,
  `max_name_length`, and whether the inner host name fits.

## Front doors

A front door is a listener that speaks SOCKS5 and HTTP CONNECT. The listener detects the protocol from the
first byte. These commands run the same door (`crates/podnet-netns/src/door.rs`, T-061):

| Command | The way of a flow |
| --- | --- |
| `podnet pod --serve LISTEN -x UPSTREAM` | The chain of `-x`, or the chain that a `-r` rule chooses. |
| `podnet net proxy` | The virtual network of the stack of the command (`--map`, `--forward`, `--switch`). |
| `podnet net tailscale` | `tailscaled`, through its LocalAPI. |
| `podnet route` | A network or a group of the router ([router.md](router.md)). |

`podnet warp proxy` is the door of `pod-warp`. The door of podnet carries the network `warp` in `podnet route`
([router.md](router.md), "WARP as a member").

The door has these rules for each client:

* The client has 30 s to send its first byte and its request. A client that is too slow gets SOCKS5 `0x04`
  or HTTP 504, and the door closes the connection.
* The door serves 1024 live clients at one time. It closes a client that comes over the cap.
* The door waits at most 30 s for the connection to the far end. `net tailscale` waits 10 s and `net proxy`
  waits 5 s.
* The failure of a dial gives the reply by the type of its cause (RFC 1928), not by the words of its text.
  An HTTP answer has a short text body.

  | Cause | SOCKS5 | HTTP |
  | --- | --- | --- |
  | A refusal of a rule or of a policy | `0x02` (not allowed) | 403 |
  | An upstream proxy refused with a code | the code of the upstream | 502 |
  | The far end refused the connection | `0x05` (connection refused) | 502 |
  | The network is unreachable | `0x03` (network unreachable) | 502 |
  | The host is unreachable, or the name has no address | `0x04` (host unreachable) | 502 |
  | A time limit | `0x04` (host unreachable) | 504 |
  | Any other failure | `0x01` (general failure) | 502 |
* A request with port 0 takes the port of `--port` (`net proxy` and `net tailscale`).
* `pod --serve`, `net proxy` and `net tailscale` take SOCKS5 and CONNECT only. A plain `http://` request
  gets 405. `net proxy` and `net tailscale` end a flow after 300 s.
* BIND gets SOCKS5 `0x07` (command not supported). UDP ASSOCIATE goes through the first upstream for
  `pod --serve`, and gets `0x07` for `net proxy` and `net tailscale`.

### Early reply

`podnet pod --serve LISTEN -x UPSTREAM --early-reply` answers a client before the dial. It is off by
default. Use it on an upstream of high latency (a satellite or a cellular link), where the time to the first
byte of a new connection is three round trips: the TCP connect, the method reply and the reply of the
request.

With the option, the door does this for a SOCKS5 CONNECT and an HTTP CONNECT:

1. The door checks the target against the rules of `-r`. A target that a rule refuses gets its real answer
   (SOCKS5 `0x02`, HTTP 403) with no early reply.
2. The door answers success (SOCKS5 `0x00` with the bound address `0.0.0.0:0`, HTTP 200). The client sends
   its first bytes at once.
3. The door dials and holds the bytes of the client in the meantime. It holds at most 64 KiB. When the hold
   is full, the door stops to read, and the TCP window of the client closes. A client that ends its side
   before the dial is done has its end sent to the upstream after the held bytes.
4. For a SOCKS5 upstream without a user, the door sends the greeting and the request in one write. For
   the last hop, it writes the held bytes behind the request and reads the two replies later. A hop in
   front of the last hop sends the greeting and the request in one write and reads both replies. A hop with
   a user and a password runs the serial handshake, because the method reply must come before the next bytes.
   An HTTP upstream runs its serial handshake. The door still answers the client early, and holds the
   bytes of the client until the upstream says yes.
5. The wait for the replies has the same 30 s limit as the dial.

What the client sees when the flow fails after the early reply:

| The failure | Without the option | With the option |
| --- | --- | --- |
| The upstream refuses (a reply code other than `0x00`) | SOCKS5 `0x01` and HTTP 502 | The client has the success reply. The connection then closes with no byte. |
| The connect to the upstream fails, or the wait for it ends | The failure reply by its class: SOCKS5 `0x01` or `0x04`, HTTP 502 | The same closed connection |

The client cannot get a SOCKS5 error code or an HTTP status after the early reply: the reply that said
success is sent already. A client that reads `connection reset` or an empty answer cannot tell a refused
target from a closed server. The cost is this loss of the diagnosis. A program that reads the reply code to
choose its next step (a fallback to another route) must not use the option.

The flow log (`--flow-log FILE`) records the loss. An upstream that refuses a flow gives a line
`{"event":"refused","flow":N,"proto":"tcp","target":"HOST:PORT","code":C}`, with or without the option. `-v`
prints the same text.

The option does not apply to UDP, to `podssh -D` (an SSH channel cannot carry data before its open is
confirmed), to TLS early data, to `net proxy`, to `net tailscale`, to `podnet route` and to
`podnet warp proxy`.

## Exit on stdio

`podnet exit` serves one SOCKS5 session on stdin and stdout. It has no listener. Stdio is its only mode, so the
flag `--stdio` is optional. Use it as the far end of
a byte channel (`ssh HOST podnet exit --stdio`, an `exec:` road): the machine of the far end is the exit. The
server side is the door of `podnet pod --serve` (`crates/podnet-netns/src/door.rs`). The run ends when the
client closes stdin. When the client closes stdin before it sends a byte, the exit status is 0.

The way out is the way of the process: `--proxy`, `--no-proxy`, `--egress` and the proxy variables, as for
the other commands. The log goes to stderr; stdout carries the session only.

* CONNECT: the stream is the session. The client sends the greeting and the request, and gets the reply. The
  bytes of the flow follow on the same stream.
* UDP ASSOCIATE (command 3) gets the reply `0x07`: its UDP socket would be on the exit, and the client
  cannot reach it through a pipe.
* UDP in the stream (command `0x83` of `pod-proxy`): the datagrams travel as frames on the same stream.
* BIND gets the reply `0x07`.
* UDP leaves from the exit host (an IPv4 socket of the system) when the process has no proxy. With a proxy
  (`--proxy`, or a proxy variable) the command `0x83` gets the reply `0x07`: a SOCKS5 or HTTP proxy
  of the process carries no UDP here.

### UDP in the stream

The client does this on the stream, after the greeting (`05 01 00`, method reply `05 00`):

1. The client sends the request `05 83 00 01 00 00 00 00 00 00`: version 5, command `0x83`, reserved 0,
   address type 1, address 0.0.0.0, port 0. The address and the port are ignored.
2. The exit answers `05 00 00 01 00 00 00 00 00 00` (10 bytes: success, address 0.0.0.0, port 0). A reply code
   other than 0 (`0x07`: no datagrams or the command is not known, `0x02`: refused by a policy) ends
   the stream.
3. From now on, each datagram in each direction is one frame. A frame is a length of 2 bytes (big endian, 0 to
   65535), then that many bytes: a SOCKS5 UDP datagram of RFC 1928, section 7. The datagram is RSV (2 bytes,
   `00 00`), FRAG (1 byte, `00`), the address type (`01` IPv4, `03` a name with a length byte, `04` IPv6),
   the address, the port (2 bytes, big endian), then the payload. A frame may be split over many writes
   and many frames may be in one write: the reader counts bytes.
4. The client frame has the destination. A name resolves on the exit host. The exit sends the payload from one
   UDP socket of the exit host. An answer comes back as a frame whose address is the source of the answer.

Limits and drops:

* A datagram with FRAG other than 0 is dropped. A datagram that does not parse is dropped.
* The exit relays an answer only from an address that the client sent to. The exit keeps at most 1024 such
  addresses; a datagram to a new address above this is dropped.
* An answer that does not fit in a frame (the datagram with its header is more than 65535 bytes) is dropped.
* The association ends when the client closes the stream, or after 300 s with no datagram in either direction.
* One session is one association: open a new `podnet exit --stdio` for another client. A session does not
  carry CONNECT after the command `0x83`.

`pod-proxy` (`pod_proxy::socks5::udp`) has the same frames: `open_in_stream`, `write_frame`, `read_frame`,
`wrap`.
