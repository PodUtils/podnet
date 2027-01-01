# Router: `podnet route`

`podnet route --config FILE` runs a router from a YAML file or a JSON object. The router has networks, groups of
networks, health probes, policies and doors. A door is a SOCKS5 and HTTP CONNECT listener. A guest wire lets a guest use the router as its gateway. Each flow
that comes to a door goes out through the network or the group that the door names. The kernel mode
writes policy routing for WANs, with no `ip` program.

The router needs no root, no TUN device and no namespace, except the kernel mode, which needs
`CAP_NET_ADMIN`. A guest wire (below) needs a unix socket, or a TUN device that exists.

```sh
podnet route --config router.yml                        # run in the foreground
podnet route --config router.yml --detach --name edge   # run in the background
podnet route --config router.yml --check                # read the file and bring up nothing
podnet route --config router.yml --check-bind           # also try each endpoint; start nothing
podnet route --config router.yml --ready-file /run/r/ready.json --start-timeout 70
podnet route --config router.yml --check --to example.com:443   # a dry run for one target
podnet route --status unix:/run/r.ctl                   # the state of a running router
podnet route --status unix:/run/r.ctl --json
podnet route --status unix:/run/r.ctl --metrics         # the rows of the metrics (Prometheus text)
podnet route --control unix:/run/r.ctl --events         # one JSON line for each change of a way
podnet route --control unix:/run/r.ctl --select egress=proxy    # pin a group to one member
podnet route --control unix:/run/r.ctl --select egress=auto     # give the choice back to the policy
podnet route --control unix:/run/r.ctl --rotate proxy           # a new identity of a network
podnet route --control unix:/run/r.ctl --reconnect proxy        # a new link, the same identity
podnet route --control unix:/run/r.ctl --interval 5             # seconds between two probes
podnet route --control unix:/run/r.ctl --add-door '{"listen":"tcp://127.0.0.1:0","via":"egress"}'
podnet route --control unix:/run/r.ctl --remove-door tcp://127.0.0.1:1081
podnet route --control unix:/run/r.ctl --add-network lab=socks5h://127.0.0.1:1090
podnet route --control unix:/run/r.ctl --remove-network lab
podnet route --control unix:/run/r.ctl --add-guest '{"wire":"unix:/run/b2.sock","name":"b2","net":"10.66.0.0/24","via":"egress"}'
podnet route --control unix:/run/r.ctl --remove-guest b2
podnet route --control unix:/run/r.ctl --set-guest b1 via=warp fallback=reject   # change a guest that runs
podnet route --control unix:/run/r.ctl --reload         # the changes of the file
podnet route --config router.yml --export mwan-json     # the WANs of the kernel section as JSON
```

## The file

```yaml
networks:                 # NAME: SPEC (see egress.md)
  home: direct
  proxy: socks5h://127.0.0.1:1080
groups:                   # NAME: MEMBER*WEIGHT, MEMBER*WEIGHT, ...
  egress: home*2, proxy*1
policies:                 # optional, NAME: POLICY of a group
  egress: minrtt
splits:                   # optional, NAME: up=MEMBER down=MEMBER [tcp=FINGERPRINT@UP|DOWN] of a group
  egress: up=home down=proxy
probe: auto               # optional: auto (the default) or off; see "Groups, health and policies"
health:                   # the probe of the members of each group
  target: 1.1.1.1:443
  interval: 10
  down_after: 4
  up_after: 3
  cooldown: 30
  timeout: 5
  window: 8
  egress:                 # optional: the egress check of a network (see below)
    proxy: 203.0.113.9:7=198.51.100.4
resolvers:                # optional: NETWORK: HOST:PORT, a DNS server at the far end of the network
  proxy: 10.0.0.53:53
optional:                 # optional: NETWORK: FALLBACK, a network that can fail; see "Optional networks"
  proxy: home             # a network, a group or `reject` (no fallback)
start:                    # optional: NETWORK: now (the default) or on-demand; see "Start at the first flow"
  proxy: now
dial_timeout:             # optional: NETWORK: TIME, the time that a dial over the network can take (1s to 30s)
  proxy: 8s
control: unix:/run/r.ctl  # optional: the socket of `route --status` and `--control`
state_dir: /var/lib/r     # optional: DIR/NETWORK holds the identity of a network; see also "The rules of a user"
doors:
  - listen: unix:/run/r.sock    # HOST:PORT, tcp://HOST:PORT or unix:/PATH
    via: egress                 # a network or a group of the file
    user_rules: /home/u/r.rules # optional: the rules of the user, before `rules`
    rules: /etc/r.rules         # optional: rules that go before `via`
    allow_shadowed_rules: false
    dns: 127.0.0.1:5353         # optional: a DNS door over the same way
    dns_upstream: 10.0.0.53:53  # the resolver at the far end (needed with dns)
    dial_timeout: 20s           # optional: the time that a dial of the door can take (1s to 30s)
    fallback: allow             # optional: allow or reject; see "No fallback"
```

* If the first character after white space is `{`, the router reads a JSON object with the same keys and checks.
  Otherwise the file uses the YAML reader of podnet (block mappings and sequences, comments; no flow collections
  except `[]` and `{}`). A file that is missing or cannot be read, an unknown key, a bad value and a network spec
  that the start refuses exit 78 (a configuration fault, with or without `--check`), and the error names the path of
  the key (`doors[2].via`) or the line. For a wrong value type or an unknown key, the error gives the key and line.
  For a missing key in YAML, it gives the line of the parent. The check comes before a network comes up and before a door opens.
* Give each door and published listener its own address and port for each protocol. DNS uses TCP and UDP.
  Port 0 lets the host select a port. The check rejects a conflict with exit 78.
* A name is letters, digits, `-` and `_`. A group and a network cannot have the same name.
* `networks` maps a name to a network spec (see [egress.md](egress.md)): `direct`, a proxy URL, `relay`,
  `tailscale:/PATH`, `netbird:[PORT]`, `wg:FILE`, `turn://HOST[:PORT]` (UDP, and TCP over RFC 6062; the account of each network in its own variables,
  [networks.md](networks.md)), `cfaccess://HOST[,HOST...]`, `unix:/PATH` or a chain
  `TOP over BELOW` (`wg:/etc/wg0.conf over warp`). A `tailscale:/PATH` network is a member of a group
  and the `via` of a door, as each other network. When `tailscaled` is not `Running` at the start, the
  router prints one warning and goes on: each dial through that network fails until the daemon is logged
  in. The workflow `ts-headscale.yml` runs a router with a tailnet network and a group of
  it against real `tailscaled` nodes ([networks.md](networks.md)).
* `groups` maps a name to a list of members. A member is a network name with an optional weight
  (`home*2`). The default weight is 1.
* The file needs one door or more, unless it has a `guests` entry or a `kernel` section. A file with `kernel` needs no door.
* A flow takes one member and never moves to another. A group balances flows, not the bytes of one flow: one
  flow never uses the bandwidth of two members (no bonding).

## Doors

* A door accepts SOCKS5 (CONNECT and UDP ASSOCIATE) and HTTP CONNECT.
* A door has at most 1024 clients at one time. Silence does not end a flow. When the client closed its side and the far
  side took each of its bytes, the door looks at the socket each 10 s: a client that closed for good frees its place (a
  unix socket within 10 s; a TCP socket 1 to 3 min after the close, by a TCP keepalive after 45 s of silence, or 15 min
  after the last packet of a client that is gone). The far side can still have bytes on their way to it, so the door
  keeps that connection open with no place of a client: until the far side ends or sends 1 MiB, 15 min at most, and
  256 of them for each door. A far side that takes the bytes slowly keeps the place until it took them. A client that
  closed only its write side keeps its flow for hours. A client or a target that resets its connection did not send all:
  the other side gets each byte that came, and then a reset, not a clean end. The client has 60 s to read them. The
  target gets a reset through `direct`, `process` with no proxy, WARP and `wg:`. When all places are taken,
  a silent flow ends for a new client, as at the limit of a guest ("Guest wires"): 60 s of silence for a half-closed
  flow, 15 min for each other one. Else the door turns the client away. `--status` counts both (`ended_for_new`,
  `turned_away`), and the log gets one line in a minute with the counts.
* UDP ASSOCIATE (RFC 1928) carries the datagrams of a client over the datagrams of the network or the
  group of the door. The door answers with a UDP socket on its own address (the address of `listen`;
  the loopback address for a `unix:` door). The first datagram fixes the source of the client; a datagram
  of another source and a fragment are dropped. An answer goes back only from an address that the client
  sent to. The association ends when the client closes the control connection, or after 300 s with no
  datagram. The datagrams of a network take an address, so a name in a datagram is resolved first: the
  way that the rules give for the name does it, as for a CONNECT (`warp`, a `wg:FILE` with a `DNS` line, a network with an
  entry in `resolvers`). When it gives no address, the datagram is dropped, and no other resolver gets the name. A way with
  no resolver for UDP (`direct`, `turn://`, `process` with no proxy, a `wg:FILE` with no `DNS`) leaves the name to the
  resolver of this host. But with `fallback: reject`, and with a way that can end in `reject` (`optional`, also as a member
  of a group or by a rule), this host gets no name: the datagram is dropped. An association asks a way for a name again after
  60 s. The reply is 0x07 (command not supported) when the network carries no UDP (a SOCKS5 or
  HTTP proxy), and 0x02 (not allowed) when the group has no member that takes flows. The bytes count
  for the member that carries the socket. The rules of the door choose the way by the target of a CONNECT only:
  a UDP association goes over `via`. A rule with `reject` holds for each datagram: the door drops it.
* A door reads the host of a request (SOCKS5, CONNECT, an `http://` URL, a datagram) before the rules. An address that
  the client gives as a name (`10.1.2.3`, `10.1.2.3.`, `::ffff:10.1.2.3`) is that address, so `cidr:10.0.0.0/8=reject`
  holds for it. An IPv6 address that carries an IPv4 address (mapped, compatible, NAT64, 6to4) gets the `reject` of
  that IPv4 address too. A host that a proxy, a resolver or a URL reader can read in another way is refused (SOCKS5
  0x02, HTTP 403): `10.1`, `0x0a010203`, `167838211` and `0177.0.0.1` (the last label is a number), a name that is not
  ASCII (give its `xn--` form), a zone (`fe80::1%eth0`), `%2e`, a space or a control character. `--check --to` reads a
  target in the same way.
* A rule that names an address in another spelling (`tcp:10.1:443=reject`, `domain:127.1=reject`, `domain:[10.1.2.3]=a`)
  would never match, so podnet refuses it: a start and `--check` exit 78 with the line and the right rule (`write
  tcp:10.0.0.1:443`), and a file that changes to it keeps the rules before it. A bad `user_rules` file is not used. A
  `domain:` rule with a plain address (`domain:10.1.2.3`) is a rule of this address.
* The rules choose the way of a name by the name: a `cidr:` rule that names a way does not match a name. A `reject` of
  addresses (`cidr:NET=reject`, `tcp:IP:PORT=reject`) holds for a name too, at a door and for a guest, when podnet sees the
  address: podnet resolves the name, leaves each refused address out, and dials the other ones only. A name
  with no address left gets the refusal. A name can have an IPv6 address too, and a rule of an IPv4 net does not hold for
  it: on most hosts `localhost` is 127.0.0.1 and ::1. podnet sees the address through
  `direct`, `socks5://`, `turn://`, `warp`, `relay` (for a guest), `wg:FILE` with a `DNS` line, `process` with no proxy for the target, and
  a network with an entry of `resolvers`. Through a proxy or a road that resolves the name at its far end it does not ("A
  name that only the far end resolves" below).
* A connect to `0.0.0.0` or `::` reaches the loopback of this host too. To close the loopback at a door, write four rules. To
  close the private nets, write `cidr:fc00::/7=reject` beside those of IPv4. A guest needs none of them: its blocks have
  these nets.

  ```text
  cidr:127.0.0.0/8=reject
  cidr:::1/128=reject
  cidr:0.0.0.0/8=reject
  cidr:::/128=reject
  ```

* The first rule that matches decides, with the name and its address known. A rule of the name before the `reject` lets
  the name go, also to a refused address:

  ```text
  domain:.corp.example=vpn
  cidr:10.0.0.0/8=reject
  ```

  `git.corp.example` at 10.1.2.3 goes to `vpn`. `other.example` at 10.1.2.3, and a name whose rule stands after the
  `reject`, are refused. Who controls the DNS of the domain in such a rule picks the address: name only a domain of your
  own. For a guest, the blocks and the nets of other guests hold in each case.
* `via` names the network or the group for a target that no rule matches.
* A dial of a door that fails gives the client its SOCKS5 reply code, and gives the log one warning line
  with the door, the way, the target and the cause (`door tcp://127.0.0.1:1080 via home: ...`). A door
  writes at most one such line each second; the next line gives the count of the lines that it held back.
* `rules` is a rules file. A rule is `domain:NAME=WAY`, `domain:.NAME=WAY` (the name and each name under
  it), `cidr:NET=WAY` or `cidr:@FILE=WAY` (one prefix on each line of FILE), `port:N=WAY` or `port:N-M=WAY`
  (these ports of each host), or `tcp:HOST:PORT=WAY` (one host and one port: a name, an IPv4 address or
  `[IPv6]`; `tcp:127.0.0.1:5432=home` sends a CONNECT to that port of the loopback to `home`, and a CONNECT
  to another loopback port does not match). A rule of a port matches a TCP connection only; a UDP flow
  or association has no port for the rules. `WAY` is a network or a
  group of the router, or `reject` (or `block`). The first rule that matches wins. `#` starts a comment. A UTF-8 byte order mark at the
  start of the file is no fault.
  podnet reads the file again when it changes. A change counts when the file stood still for 0.5 s ("The rules of a
  user" below has the looks). Until then, the rules before it stay in force, also while a program empties the file and
  writes it again. A file of 0 bytes is an error. To remove the rules, write only a comment. To change the
  file, write a new file beside it and rename it over the old one (`mv rules.new rules`): the router then never sees a
  part of it. `COMMAND > rules` empties the file before COMMAND starts: when COMMAND needs more than 0.5 s, a short file can come into force until it ends. A rule that an earlier rule shadows gives a warning; a
  shadowed `reject` rule is an error, and the file does not load unless the door has
  `allow_shadowed_rules: true`. The file must be good at the start (exit 78). A bad file later keeps the rules before
  it, and so does a file that is deleted; `layers` of the status has the `error`. podnet compares the time of change, the size, the inode and the time
  of the inode, so a change that keeps the time counts too. It does not look at the FILE of `cidr:@FILE`: touch the
  rules file after FILE is whole.
* `user_rules` is a rules file of the user, before `rules` ("The rules of a user" below).
* `dns` and `dns_upstream` start a DNS door (UDP and TCP) on `dns`. It sends each query over the same
  way as the door, to the resolver `dns_upstream` at the far end of the way. The router names no resolver
  of its own, so give both keys or none.
* `resolvers` gives a network a DNS server at the far end of the network: `NETWORK: HOST:PORT`. A name
  that a flow brings to a member of that network resolves there, with DNS over TCP (RFC 7766) over the
  dial of the member, and never with the resolver of this host. A, then AAAA, are asked over one
  connection; IPv4 addresses go first, and the flow tries up to 8 addresses. A name that the network
  cannot resolve is an error: there is no fallback to the host. A network whose far end resolves names
  (a `socks5h://` proxy) gets the name as it is, and needs no entry. `relay` gets the name of a flow of a door as
  it is when it has no entry; with an entry, it gets the addresses that the entry gives. A flow that has an address
  needs no query.

## The time of a dial

A dial that gets no answer ends after 30 s. A proxy that takes the connection and stays silent costs that time for each
flow. The key `dial_timeout` makes it shorter:

```yaml
networks:
  out: http://proxy.corp.example:3128
dial_timeout:             # NETWORK: TIME
  out: 8s
guests:
  - wire: unix:/run/g.sock
    net: 10.66.0.0/24
    via: out
    dial_timeout: 20s     # also a key of a door
```

* The value is a time with its unit (`8s`), or a count of seconds (`8`), from 1 s to 30 s. Another value, and a NETWORK
  that is not a network of the file, exit 78 with the key.
* The key of a guest or a door is for the whole dial of a flow, with the lookup of its name and with a fallback. The key
  of a network is for the part of the dial that goes over this network. When both are there, the smaller one ends the
  dial.
* At that time the guest gets a RST, and the client of a door gets the reply of a dial with no answer. A UDP flow has the
  same limit for the open of its socket: it gets no error, and keeps its place for 5 s.
* An optional network with a key: a dial that ran into it does not say who is silent, the network or the target. So the
  dial waits for the next check of the network, some seconds at most. When the network gives no answer to it, the flow
  takes the fallback, in what is left of the time of the guest or the door. When the network answers, the dial fails:
  the target is silent, and no dial to it goes over the fallback. With `reject`, the dial fails at the key. To give the
  fallback its turn, make the key of the network smaller than the one of the guest.
* A flow of a group takes one member, also when the dial of this member fails. The probe of the group takes a silent
  member down for the next flows. The connect of the probe has the key of the member too, when it is smaller than
  `health.timeout`. The checks of an optional network do not have it.
* A network of `--add-network` has no key. `--status --json` gives the limit of each guest in seconds
  (`dial_timeout`).

## Optional networks

A network of the file must come up before the router is ready, and one that does not come up ends the start (69).
A start whose WARP side shows another key tries again first ([route-lifecycle.md](route-lifecycle.md)).
When an optional network fails, the router names the fallback and gives the cause once.
The key `optional` names a network that can fail, with its fallback:

```yaml
networks:
  out: process
  warp: warp
optional:
  warp: out               # NETWORK: FALLBACK
state_dir: /var/lib/r     # keeps the device of `warp`
guests:
  - wire: unix-eth:/run/vm/net.sock
    net: 192.168.127.0/24
    via: warp             # new flows take warp while it is up, else out
```

* The fallback is a network, a group or `reject` (each flow is refused, as a rule with `reject` does). The file exits
  78 and names the key when NETWORK is not a network of the file, when the fallback is not known, when a network is
  its own fallback, when the fallback leads back to the network (through a group or another optional network), and
  when one of the two dials a peer (`peer:FINGERPRINT/SERVICE`) and the other one a destination.
* The start does not wait for an optional network, also when it never answers. The other networks come up at the same
  time, and the start waits for each of them. A fault of the spec, or of a file that the spec names, that shows
  before the network waits for something still ends the start with 78. Each later failure is a failed try.
* The router tries the network again in the background. The wait after a failure grows from 1 s; it is 10 s to 15 s at
  most in the first 10 min of an outage, then 15 s to 45 s. When a try has no end after 10 s to 15 s, a new one starts
  beside it (3 at the same time at most), and the first link counts. A try ends after 120 s. Each try reads the same
  state directory, and a registration has no second try beside it, so WARP registers one device.
* `via`, a rule and a group name the network, not the fallback. When the network is up, new flows take it with no
  restart. A TCP flow that is open on the fallback goes on there. A UDP flow of a guest moves: its socket on the
  fallback ends, and its next datagram opens a socket on the network. The guest keeps its addresses; the far end sees
  a new source. A UDP association of a door stays on the fallback.
* The router checks the network with the echo endpoint of `health.egress` when the file has one for it,
  else with the check of the network itself (WARP: the trace of 1.1.1.1), else with a TCP connect to
  `health.target`. With no `health` section, the connect goes to `cloudflare.com:443`. For a network that is no
  proxy, that connect counts only after it passed once. `probe: off` stops the connect. A `peer:` network has no check.
* A proxy network (`http://`, `https://`, `socks5h://`, `socks5://`) has no session that opens. It is up only after the
  proxy gave an answer to this connect; until then its state is `starting`, and each new flow takes the fallback, also
  the first one (a proxy that lives answers in the time of one connect). With `health.egress`, the first connect goes to
  the echo endpoint. `process` is such a network when the process has a proxy for the target of the connect (`--proxy`,
  `HTTPS_PROXY`, `ALL_PROXY`, a tool file, and `NO_PROXY`). While it is `down`, each new flow takes the fallback, also
  one to a target of `NO_PROXY`.
  * `up`: a connection, and a refusal of the target by a 4xx (SOCKS5: not allowed), because the rules of a proxy can
    let only some nets go. A 400 and a 404 count as alive too: a web server that is no proxy can give them.
  * `down`, with the reason in `--status`: no connection to the proxy, its name does not resolve, no answer in 5 s, a
    close with no answer, an answer that is not of a proxy (also 405, 501 and each 3xx: it takes no `CONNECT`), a 503,
    and a 407. With a wrong login each flow would fail, so correct the login in the file: the router sends it again
    with each try, and a proxy can lock an account for that.
  * Another answer (502, 504, 408, 429, another SOCKS5 error) can come from the target: the proxy is up. A time limit is
    no answer, also the one of a DNS query with `resolvers`. With a `health`
    section these answers count as misses at once, else only after a check passed. The first connect is such a check.
  * A private proxy that does not reach `cloudflare.com:443` can answer 503, close the connection or be silent. Then it
    is `down`, and the reason says it: give `health.target` a target that it reaches, or set `probe: off` (then the
    proxy is up with no check).
  * `HOST:PORT` with no scheme and `unix:/PATH` do not have this first check: such a network is `up` when it starts, also
    when the proxy is dead. Write `socks5h://HOST:PORT` or `socks5h+unix:/PATH`. A chain (`TOP over BELOW`) does not
    have it too.
* A check runs when a flow of the network sends and gets no byte for 3 s, when a long stream stops, and at least each
  5 min. Two checks that pass are 10 s apart or more, or 5 s when a dial had no answer. Bytes that arrive take the place
  of a check.
* A dial that has no answer for 2.5 s asks for a check, and so does a dial that a proxy network fails at once because
  the proxy gives no connection or answers with a 5xx, at most each 10 s. When the check has no
  answer in 2 s too (4 s for a proxy network, or 1 s more than its last good answer took), or no session is open for
  3 s, new flows take the fallback, and so do the dials that wait, one time each (with `reject`, they end, and a guest
  gets a RST). The state stays `up`, and `fallback_in_use` is true. The open flows stay.
  A check that passes gives new flows the network again at once.
* Three failed checks in a row are a loss. A WARP network is lost at once when its session is closed and a new one
  fails, else after 12 s with no open session. A network that nobody uses can be out for 5 min before `--status` says
  it; the first flow then asks for the check. A failed check does not count while a flow of the network gets bytes (a
  loaded uplink). With `PODNET_WARP_EXIT_CHECK=off`, the TCP connect takes the place of the trace.
* A loss also needs a control: a TCP connect over the fallback, to `health.target` or `cloudflare.com:443`.
  When it fails too, the host is out: the router cuts no flow, and the network stays `up`. A MASQUE session of WARP
  ends by itself after 20 s with no answer, and its flows end with it, also when the host was out. A control that never
  passed says nothing. `reject`, a `peer:` network and `probe: off` have no control.
* After a loss, new flows take the fallback. The flows of the network end at once: a guest gets a RST, a UDP flow of a
  guest opens again on the fallback with its next datagram, and a door closes the connection of its client. New flows
  go back to the network when it was up for 30 s with no break and no failed check, and one more check passed then. A
  time in which the router did not run (a host that stood still) does not count.
* The flows follow the rules of the way that carries them: a name resolves as it does on that network (`resolvers`,
  "The policy of a guest"), and UDP goes only when that network carries UDP.
* A member of a group whose network is not up and whose fallback is `reject` takes no flow: the other members of the
  group take them, for TCP and UDP. Its health is `down`.
* With another fallback, a group that has an optional network as a member sees the fallback while the network is not
  up. The probe of a WARP member then finds another egress and takes the member `down`. The renewal by the probe of a group does nothing for
  an optional network: the router replaces its link after a loss.

The log has one line when the network goes down, is lost or is up, and at most one line in 10 min during an outage,
with the count of the tries. The lines of each later try are at the level `debug` only.

The states of an optional network, in `--status` and in the ready file:

| State | Meaning |
| --- | --- |
| `starting` | The first try has not ended. New flows take the fallback. |
| `up` | New flows take the network. With `fallback_in_use` true, it gives no answer now, and a check runs. |
| `down` | The last try failed, the network was lost, or it is up again for less than 30 s. New flows take the fallback. |
| `idle` | Only with `start: on-demand`: no session is open. The next flow opens it. `up` is null. |

### Start at the first flow

```yaml
optional:
  warp: out
start:
  warp: on-demand         # only for a network of `optional`
idle:
  warp: 10m               # optional: 30s to 24h, the default is 5m
```

* The router opens no session and registers no device before the first flow of a guest or a door to the network. A
  check, a probe of a group and `--status` do not open it. `--reconnect` does.
* The first flow, and each one in the second after it, waits until the network is up, 1 s at most. Then it takes the
  fallback, or it is refused ("No fallback" below). The flows after that second do not wait.
* The network closes when it had no open flow and no new flow for the time of `idle`. A network that does not come up is
  not tried any more after the same time with no flow to it (a try that runs can go on to its end, 120 s at most). The
  next flow opens it again.
* A fault of a file that the spec names shows at the first flow, not at the start.

### No fallback

Two keys refuse the fallback of an optional network. While the network is away, a flow is then refused at once and never
goes another way:

```yaml
optional:
  warp: reject            # for each guest and each door
guests:
  - wire: unix:/run/g.sock
    net: 10.66.0.0/24
    via: warp
    fallback: reject      # for this guest only, whatever `optional` says; also a key of a door
```

* The guest gets a RST for TCP and the ICMP error 13 for UDP. The fake-IP DNS answers as before: it asks nobody. A name of
  a refused flow goes to no resolver, also not to the one of this host, and with `dns: off` the DNS of the guest is
  refused as each flow. The router sends no ICMP of a guest out.
* It counts from the first packet: before the first link, while the network gives no answer, after a loss, while the
  network must be stable, and through a reconnect, a rotate, a new peer on the wire and a reload. A dial that began before
  the network was lost ends too.
* The router needs some seconds to see that a network gives no answer ("Optional networks" above). A dial in that time
  waits for the network. It takes no other way.
* A network with no entry in `optional` has no fallback: a flow fails while it is away.
* A name in a datagram of a door goes to no resolver of this host ([UDP ASSOCIATE](#doors)).
* The rules choose the way of each target: a rule that names another network, and another member of the group in `via`,
  is no fallback. A member of a group that is away takes no flow of such a guest. Such a guest does not use the session of
  a TCP split, because a half of it can be on a fallback: its flows take one member.
* The status has `fallback` (`allow` or `reject`) for each guest and each door. While the flows are refused, `way` has `now` null,
  `refused` true and the `reason`.

## Guest wires

A guest (a VM, a container, a host behind one wire) uses the router as its gateway. The wire carries IPv4
packets. A userspace stack ends the TCP and the UDP of the guest, and the router sends each flow to a network
or a group, as it does for a door.

```yaml
guests:
  - wire: unix:/run/g.sock    # unix:/PATH, unix-eth:/PATH, tun:NAME or veth:NAME
    name: b1                  # optional: the name of the guest (the id of a box)
    net: 10.66.0.0/24         # the guest net
    via: egress               # a network or a group of the file
    user_rules: /home/u/net.rules  # optional: the rules of the user, before `rules`
    rules: /etc/r.rules       # optional: rules that go before `via`
    allow_shadowed_rules: false
    tailscale: warp           # optional: a network or a group for Tailscale in the guest (needs dns: fake)
    mtu: 1500                 # optional, 576 to 9000
    flows: 2048               # optional: the TCP flows of the guest
    udp_flows: 512            # optional: the UDP flows of the guest
    source_flows: 2048        # optional: the TCP flows of one source address
    source_udp_flows: 512     # optional: the UDP flows of one source address
    egress: restricted        # optional: open or restricted (the policy, below)
    dns: fake                 # optional: fake or off
    allow_domains:            # optional: the names of a restricted guest
      - api.github.com:443
      - .npmjs.org:443
    allow_cidrs:              # optional: the IPv4 nets of a restricted guest
      - 93.184.216.0/24:443
    block_host: true          # optional
    default_blocks: true      # optional
    rule_opens: none          # optional: all, rules or none ("A rule that opens a private net")
    dial_timeout: 8s          # optional: the time that a dial can take, 1s to 30s
    fallback: allow           # optional: allow or reject
    host_gateway:             # optional: pinholes to unix sockets of the host
      - gateway.pod.internal:4000=unix:/run/pod-gateway/b1.sock
    publish:                  # optional: TCP and UDP ports of the guest that the host reaches
      - 127.0.0.1:2022=10.66.0.2:22
      - udp:127.0.0.1:41641=10.66.0.2:41641
```

| Key | Meaning |
| --- | --- |
| `wire` | `unix:/PATH`: the router listens on a `SOCK_SEQPACKET` socket (mode 0600). Each message is one IPv4 packet. `unix-eth:/PATH`: the same socket, but each message is one Ethernet frame (below). One guest is connected at a time; a new connection replaces the old one. Each guest has its own socket: two guests cannot have the same wire. `tun:NAME`: the router opens the TUN device `NAME`, which must exist or be allowed (`CAP_NET_ADMIN`). The operator sets its address and routes. `veth:NAME`: the router reads the Ethernet frames of the interface `NAME` (needs `CAP_NET_RAW` and `CAP_NET_ADMIN`). See below. |
| `name` | Optional: 1 to 64 letters, digits, `-` and `_`. `--remove-guest NAME` names the guest with it. Two guests cannot have the same name. |
| `net` | `A.B.C.D/N`, N from 8 to 30. The router is the first host of the net (the gateway of the guest). Two guests can have the same net: each wire is a separate link. |
| `via`, `user_rules`, `rules`, `allow_shadowed_rules` | As for a door. |
| `tailscale` | A network or a group of the file: a stock Tailscale in the guest goes over it ("Tailscale in a guest" below). It needs `dns: fake`. A way that the file does not have, or a guest with no `dns: fake`, exits 78. |
| `fallback` | `allow` (the default) or `reject`: no flow of the guest takes the fallback of an optional network ("No fallback" above). |
| `mtu` | The MTU of the wire, 576 to 9000 (to 65520 on a `unix-eth:` wire). Default 1500. Set it to the MTU of the guest. |
| `tcp_buffer` | The bytes of the send and of the receive buffer of each TCP flow of the stack of the guest, 16384 to 16777216. Default: 16 times the MTU, from 64 KiB to 1 MiB (65535 at MTU 1500, 262140 at 9000, 1048560 at 65520). The router takes the next size of 65535, 131070, 262140 and so on, each two times the one before; a value up to 65535 stays as it is. A buffer of few segments stops a flow at each delayed ACK of the guest, so the router raises a value under 4 times the MTU to 4 times the MTU (262140 at 65520) and logs one warning with both values. The status of the guest shows the value in use (`tcp_buffer`). |
| `flows`, `udp_flows` | The TCP flows (held SYNs and open flows) and the UDP flows of the guest at one time, 1 to 65536. Default 2048 and 512. The stack reserves two times `tcp_buffer` for each connection, and uses little of it. With `ulimit -v` or `RLIMIT_DATA`, a guest takes a smaller default of `tcp_buffer` and then fewer `flows`, so that all fits in half of the room that is left; one line says it. |
| `egress` | `open` or `restricted`. Default: `restricted` when the guest has `allow_domains` or `allow_cidrs`, else `open`. A restricted guest reaches only the names of `allow_domains` and the nets of `allow_cidrs`; `open` with an allow list is an error. |
| `dns` | `fake`: the fake-IP DNS of the router answers each UDP datagram of the guest to port 53 (below). `off`: the DNS of the guest is a UDP flow as each other. Default: `fake` when the guest has `allow_domains` or `host_gateway`, else `off`. `allow_domains` needs `fake`. |
| `allow_domains` | A list of `NAME:PORT`. `*.NAME:PORT` or `.NAME:PORT` is each name under `NAME`; the port `*` is each port. |
| `allow_cidrs` | A list of `A.B.C.D/N` or `A.B.C.D/N:PORT` (IPv4 only; a single address is `/32`). |
| `block_host` | The default is `true`. Block the IPv4 and IPv6 addresses of the router host on each port. Use `false` to turn off this check. |
| `default_blocks` | `true` (the default) or `false`. With `false`, the loopback and link-local nets (with the metadata address), `0.0.0.0/8` and `::` stay in the fixed blocks. The host and guest address checks have their own rules. |
| `rule_opens` | `none` (the default), `rules` or `all`: which rules open the private net that they name ("A rule that opens a private net" below). Another value exits 78. |
| `host_gateway` | A list of `NAME:PORT=unix:/PATH`: a pinhole to a unix socket of the host. A TCP flow to `NAME` at `PORT` (through the fake-IP DNS), or to the address of the router at `PORT`, goes to `PATH`. A flow to `NAME` at another port is refused. No other port of the router or of the host is open to the guest. |
| `publish` | A list of `[tcp:\|udp:]HOST:PORT=A.B.C.D:PORT`: the router listens on the address `HOST:PORT` of the host (TCP when there is no prefix) and opens each connection or UDP flow into the guest, to `A.B.C.D:PORT`, from the address of the router (below). One port can be published for TCP and for UDP. |
| `dial_timeout` | The time that a dial of the guest can take, 1 s to 30 s. Default 30 s ("The time of a dial" above). |
| `source_flows`, `source_udp_flows` | The share of one source address of the net (T-345): its TCP flows and its UDP flows at one time. Default: `flows` and `udp_flows`. A new flow over the share is refused and counted (`share_refused`). The log gets one line for each address in each 10 s. |

* The router drops a packet whose source is outside `net`, whose destination is in `net` (except the address of
  the router at a port of the policy: the fake-IP DNS, a pinhole), a multicast or broadcast address, or whose
  protocol is not TCP, UDP or ICMP. IPv6 is dropped. A frame of a `veth:` or `unix-eth:` wire to a broadcast or
  multicast MAC address that carries IPv4 is dropped. A TCP SYN to a loopback or a link-local address, or to a port
  of the router with no pinhole from a host of `net`, gets a RST at once (the policy refuses it); each other packet
  to these addresses is dropped. A guest with no policy keys (`podnet wg serve`) keeps the drop of a SYN to the
  router. The address of the router comes before the fake-IP DNS: with `dns: fake`, a `net` that holds addresses
  of `198.18.0.0/15` exits 78.
* A `unix:` or `tun:` wire carries IP packets: the router trusts each source address of `net` that the guest sends.
  A `veth:` or `unix-eth:` wire also binds each address to one MAC address.
* ICMP: the router answers an echo request to its own address (`ping` of the gateway) with a correct checksum, and
  sends nothing out. The reply has the size of the request, and none goes over the MTU of the wire. An echo request
  to another address, or one with a wrong checksum, is dropped. Each guest has a budget of 32 replies, and 16 more
  in each second; a request that gets no reply takes none. A ping of the gateway proves the wire, not a network.
* TCP: the router holds the first SYN of a flow and dials the target (`dial_timeout`, 30 s by default) before the
  handshake. A dial that fails, or a rule that rejects, answers the SYN with a RST: `connect` of the guest fails at
  once. A copy of the SYN waits.
* The end of a TCP flow: silence does not end it. The router asks the guest whether it is still there:
  * It sends a TCP keepalive after 45 s with no packet of the flow, and then each 45 s. A program that closed a flow
    for good is forgotten by its kernel after 60 s (Linux: `tcp_fin_timeout`): the kernel answers with a RST, and
    the flow ends 1 to 2 min after the close, also when the far side stays silent. A real half-close (`ssh` with a
    slow command after the end of its input, a long upload with a late answer) gets an ACK and stays for hours. A NAT
    of the guest (containers) forgets a half-closed flow after 60 s with no packet, so the keepalive comes before it.
  * The guest that closed a flow for good sent each byte before. A far side that takes them slowly gets all of them: the
    flow keeps its place until then. The guest can open a new flow from the same port to the same target in that time.
    When the last bytes are on their way and the far side takes none for 15 min, the flow ends. After the last byte, the
    router keeps the connection to the far side open with no place, until the far side ends or sends 1 MiB, 15 min at most, and 256 of them for each guest. A slow client of a
    published port gets each byte in the same way.
  * A guest that resets a flow (a program that crashed, or that closed with unread input), and a guest that is gone, did
    not send all. The other side gets each byte that came, however late it reads (15 min at most), and then a reset, not
    a clean end: a client of a published port, and a target through `direct`, `process` with no proxy, WARP or `wg:`.
    When the wire of the guest closes, a slow side can lose the last bytes before the reset. So can a target through
    WARP or `wg:` that takes no byte for 60 s. A proxy and the relay carry no reset: the target then gets each byte and a
    clean end. Compare a size or a checksum there. `--status` counts these flows (`tcp_reset_unavailable`). In the other
    direction, a guest gets each byte of a target or a client that resets, and then the reset. The flow keeps its place
    until the guest took them, 15 min with no progress at most. A target that answers and closes while the guest still sends did send all: the guest gets the
    whole answer and a clean end, when it sends 1 MiB at most after it.
  * A guest that sends no packet for 15 min is gone, and the flow ends with a RST. A guest can stand still for 10 min
    while its disk is busy: it keeps its flows, and half of that time more is the margin.
  * A new peer on the wire can be the same guest (its link went down and up) or another kernel. The flows stay, and the
    same keepalive asks for each one. The same kernel answers with an ACK, and the flow goes on, also a flow of a
    container behind a NAT in the guest. Another kernel answers with a RST, and the flow ends about 1 min after the
    change.
  * The peers of `podnet wg serve` get a question each 20 min and are gone after 2 h 4 min: a telephone sleeps for
    hours, and each question wakes it (2 h 4 min is the time of RFC 5382 for an idle flow in a NAT).
* The limit of TCP flows: when a new SYN finds `flows` (or `source_flows`) taken, one silent flow ends for it: the
  half-closed flow with the longest silence, when that is 60 s or more, else the flow with the longest silence, when
  that is 15 min or more. The router looks at the flows of the source of the SYN first. When none of them can go and
  `flows` is taken, a flow of another source goes, but only of a source that holds more flows: a source does not push
  out the flows of a smaller one. With no such flow, the SYN is dropped, and the guest sends it again. `--status`
  counts both (`tcp_ended_for_new`, `tcp_syn_dropped`), and the log gets one line in a minute with the counts.
* UDP: each flow (guest address and target) has one socket from `Dial::datagrams` of the way that the rules
  choose, and takes one member of a group. A flow has a queue of 32 datagrams; a datagram for a full queue is
  dropped and counted. When each place is taken, a new flow takes the place of the one that is silent for the longest time,
  if that is 5 s or more. A flow ends after 60 s with no datagram, and when its way takes no datagram in 5 s (the
  datagram counts in `dropped`): its socket and its place go back. At most `udp_flows` flows and 256 ports. IPv4
  fragmentation (the feature `ipv4-fragmentation` of `pod-netstack`) carries a datagram over the MTU, up to
  65507 bytes.
* UDP that the router refuses: the flow gets an ICMP error from the address of the router, so a connected socket of
  the guest fails at once. The error is port unreachable (code 3, `ECONNREFUSED`) when the way of the flow carries
  no UDP (a proxy, a group with no member that carries UDP, a group pinned to such a member, or a split whose member
  carries no UDP), and administratively prohibited (code 13, `EHOSTUNREACH`) when the policy, a rule or a way inside
  a group refuses it. The router decides on the first datagram; the task that opens the socket decides again, and
  its refusal gets the error with the quote of that first datagram while the same peer holds the wire. The error
  quotes the IPv4 header of the datagram and its first 8 bytes; it is one packet with ID 0 and DF set. The flow keeps
  its place for 5 s: its next datagrams are dropped and counted (`udp_refused`) with no error. The router holds at
  most 1024 refused flows; a refusal that it cannot hold gets no error. Each guest has a budget of 32 errors, and 16
  more in each second. No error goes to a source that is not a host of `net`, or for a datagram to a multicast or
  broadcast address, the network or broadcast address of the net of a guest, a fragment, ICMP, a header with a wrong
  checksum, or a UDP length that does not fit. The router does not read the UDP checksum (an offload of the guest
  can leave it). A way that fails for now (a group with no healthy member) is no refusal: the flow keeps its place
  for 5 s and drops its datagrams with no error. A new peer of the wire starts with no held flow and no UDP flow:
  the UDP work of the old peer ends at once (each open, send and flow of it is cancelled, and nothing of it goes
  out), and the new peer gets a new pool of UDP places and is served at once. The stack of the wire is shared:
  a UDP reply of the old peer that is already in it can still reach the new peer for a short time. For 5 s the router
  drops such a reply to an address pair of an old flow, but not a later fragment of it, and not after the new peer opens
  a flow of the same pair or asks the fake-IP DNS on it. The late result of an open of the old peer gives no error to
  the new one.
  `udp_flows` counts the flows whose socket opened since the start, and never falls. `udp_open` is the number of the flows
  that have a place now. A QUIC client of
  the guest can go back to TCP at once; the time of a given client is not measured here.
* A group gives a UDP flow only to a member that carries UDP, among the members that its policy would choose
  (`protect`: the members that are `up`, when one is). A pin keeps its rule: the pinned member takes the flow when
  it takes flows and carries UDP, else the flow is refused; no other member takes its place. A split needs UDP on
  both members: a member with no UDP fails the flow closed, also when it learns that only at the open (a replaced network, a
  group pinned to such a member); only a failure for now of the down member keeps the up member alone. A refusal of a policy by a member, a way of a
  `failover` or a race, or a member of a split ends the flow: no other way is tried. `process` carries UDP only when
  its settings send each destination direct (`--no-proxy`, or no proxy variable and no tool's file); a proxy, also
  one with `NO_PROXY` exemptions, or a proxy variable that podnet passes over, gives no UDP. A proxy network (`http://`, `socks5h://`) carries no UDP. The flow
  never leaves the group.
* With `dns: off`, the guest resolves names itself (a flow to its resolver is a UDP or TCP flow), so a `domain:`
  rule does not match a flow of the guest. Use `cidr:` rules. With `dns: fake`, a flow to a fake address goes out
  as its name: the `domain:` rules match it, and the network resolves it.
* UDP to a fake address (T-887): the flow opens on the member that the rules choose for the name, with the name
  (`Dial::datagrams_to`). The member resolves the name, and the flow sends each datagram to the first address that
  the policy lets go: `warp` asks its resolver in the tunnel (with its cache), a network with `resolvers` asks its
  far resolver, and a network that resolves on this host (below) uses the resolver chain of podnet. The router checks
  each address of the answer as for TCP, also the answer of the tunnel of `warp`. The flow keeps that address until
  it ends; each answer comes back from the fake address. A name that the policy refuses, or an address that it
  refuses, gets code 13. A way that carries no UDP, or that resolves no name for UDP (`wg:FILE` with no `DNS`
  line), gets code 3; the socket opens before the lookup, so such a way sends the name to no resolver. A name that
  the member cannot resolve gets no error: the flow keeps its place for 5 s. A `race` or a `failover` gives the name
  to the first way that carries UDP only: when that way fails, the flow fails, and no other way gets the name.
* `--status` shows each guest with its counters. `flows` of a guest has `half_closed`, the TCP flows where one end closed
  its side and the other one did not, and `half_closed_oldest`, the seconds since the oldest of these ends (null: none).
  A program that waits for ever for its peer shows there. The metrics have `podnet_route_guest_*` rows with the label
  `guest` (the wire): `tcp_dialed`, `tcp_refused`, `tcp_syn_dropped`, `tcp_open`, `tcp_ended_for_new`,
  `tcp_reset_unavailable` (the guest cut the flow, and its way carries no reset to the target),
  `publish_waiting`, `publish_open`, `publish_refused`, `udp_flows`, `udp_open`, `udp_up`,
  `udp_down`, `udp_queue_dropped`, `udp_oversize`, `udp_refused`, `share_refused`, `policy_refused` and `dropped`. The counters of the stack are
  `stack_udp_rx_dropped` (the backlog of a port was full), `stack_udp_tx_dropped` and `stack_udp_oversize`.
  `publish_udp_no_peer` counts the datagrams to a published UDP port while no peer was on the wire. `fake_names` is the
  number of the names that have a fake address.
* `--check` prints a line for each guest, and a line for each of its rules that opens a private net or can never count.
* `--control` adds and removes a guest while the router runs (`--add-guest`, `--remove-guest`, below). Each guest
  has its own pump: a change of one guest does not cut the flows of another guest.

### The policy of a guest

The router checks each new TCP flow and each new UDP flow of a guest (T-634), before the rules and the dial. A flow
that the policy refuses gets a RST at once (TCP), or an ICMP error and its datagrams are dropped (UDP), and `policy_refused` counts
it. The checks, in this order:

1. A fake address (`198.18.0.0/15`, with `dns: fake`) goes to its name. An address of that net that this guest did
   not get from its DNS is refused (`guest:fake-ip`): each guest has its own table, so a guest cannot use the fake
   addresses of another guest. A UDP flow to a fake address goes to its name too, with the same checks (T-887).
2. A name and a port of `host_gateway` go to its unix socket. A UDP flow to it is refused (`guest:gateway`).
3. The default blocks of an address: the fixed denies of `pod_core::deny::DenyList` (PodUtils/podcrates), with its
   nets of IPv6 that carry an IPv4 address. The nets of each guest of the router are blocked too (`guest:guest-net`), so a guest
   cannot reach another guest. A name of the fixed denies (`localhost`, `*.localhost`, the names of the metadata
   services) is refused, and the fake-IP DNS gives it NXDOMAIN. A name that a proxy, a resolver or a URL reader can
   read as an address (`10.1.2.3`, `10.1`, `0x7f.1`, `167838211`: the last label is a number, which no name of the DNS
   has), or that is no host name (a character that is not a letter, a digit, `-`, `_` or `.`), is refused too, with
   NXDOMAIN and `guest:bad-name`: a proxy at the far end would connect to that address. With `rule_opens`, a rule can open a private net.
4. With `egress: restricted`: a name goes on when `allow_domains` has the name and the port; an address (an IP
   literal of the guest) goes on when `allow_cidrs` has it (`guest:allow_domains`, `guest:allow_cidrs`).

The default of `block_host` changes guest access. A new TCP or UDP flow to an interface address
of the router host now gets the same refusal as a flow to a fixed block. The rule is `host:address`.
The check covers IP literals and addresses that the router resolves for the target name. An entry
of `allow_domains` with one full name opens the host address for its name and port. An entry for all names
under a domain does not. The fixed blocks and guest nets still apply. No check holds for a name that only the far end resolves (below).
The router answers ICMP echo at its guest gateway only. Guest DNS, host gateway sockets, published
ports and doors keep their usual rules.

The router reads its interface addresses at start, after a netlink address event and after five
seconds without an event. New flows use the list in memory. An open flow continues when the list
changes. A failed read keeps the last list and logs one warning until a read succeeds. Without
a first list, the host check refuses addresses. Use `block_host: false` for the previous behavior. An address that a rule
opens with `rule_opens` keeps the check in each case, also for a full name of `allow_domains`.

The wire of a guest carries IPv4 only: `--check --to` with an IPv6 address prints `reject` for a guest, with the rule
`guest:ipv4-only`.

| Rule | Nets |
| --- | --- |
| `fixed:private` | `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7` |
| `fixed:loopback` | `127.0.0.0/8`, `::1/128` |
| `fixed:metadata` | `169.254.169.254`, `169.254.170.2`, `168.63.129.16`, `100.100.100.200`, `fd00:ec2::254` |
| `fixed:link-local` | `169.254.0.0/16`, `fe80::/10` |
| `fixed:cgnat` | `100.64.0.0/10` |
| `fixed:unspecified`, `fixed:special`, `fixed:site-local`, `fixed:multicast`, `fixed:reserved` | `0.0.0.0/8`, `::/128`, `192.0.0.0/24`, `fec0::/10`, `224.0.0.0/4`, `ff00::/8`, `240.0.0.0/4` |
| `fixed:mapped` | `::ffff:0:0/96` (an IPv4 address that a block holds keeps the rule of that block) |
| `fixed:nat64` | `64:ff9b::/96`, `64:ff9b:1::/48` (the same) |

With `state_dir`, the table of the fake addresses stays over a restart of the router ("The fake addresses over a
restart" below).

The fake-IP DNS answers an A query with a fake address, and each other type with no address. It answers NXDOMAIN
for a name that the policy refuses, and SERVFAIL when the table is full (131072 names for each guest, 122880 with `state_dir`) and no address was idle for 24 hours (below). The guest
can use the address of the router (the first host of `net`) as its resolver, or any other: each UDP datagram to
port 53 gets the answer of the router, from the address that the guest asked.

After a dial to a fake address fails, the fake-IP DNS answers NXDOMAIN for 60 seconds if the
resolver reports that the target name does not exist. The source of this answer depends on the way.

| Source | What the router can use |
| --- | --- |
| Local chain (direct, relay, TURN, SOCKS5 with local DNS, or a direct process dial) | An explicit NXDOMAIN from DNS over HTTPS. The system resolver can report the same error for an empty address family. Its error adds no record. |
| A network with a DNS upstream, including WireGuard with a DNS line | NXDOMAIN in a DNS reply for the target question. |
| WARP | The NXDOMAIN reply from the resolver inside the tunnel. |
| HTTP CONNECT, SOCKS5h and roads | A refusal or an unreachable host gives no DNS status. |
| NetBird in netstack mode, or WireGuard without a DNS line | The network needs an address and gives no DNS status. |

A timeout, a silent resolver and a reply with no address for this family add no record.
Each guest keeps at most 4096 absent names. The oldest goes first. A change of way clears the
records. A group with several unpinned members can use a different resolver on each dial and keeps
no record. A name whose TCP ports take different ways also keeps no record. The fake address stays with its name. Open flows continue.

A name goes to the network of the flow (T-654):

* A network that resolves names on this host (`direct`, `turn://`, `socks5://`, and `process` when the
  target goes direct or through a `socks5://` proxy), and `relay`: the router resolves the name with the resolver chain of podnet
  (the pins of `--resolve` apply) and checks each address as an IP literal of the guest: the nets of the guests
  (`guest:guest-net`) and the default blocks (with `default_blocks: false`, the loopback, the link-local nets, `0.0.0.0/8` and `::`).
  An IPv6 address that carries an IPv4 address (IPv4-mapped, IPv4-compatible, NAT64 `64:ff9b::/96` and
  `64:ff9b:1::/48`, 6to4) gets each check of that IPv4 address too. An address of `64:ff9b:1::/48` gives the IPv4
  address of each layout of RFC 6052 (a prefix of 48, 56, 64 and 96 bits), and one that a check refuses refuses the
  address, so a public address in that net can be refused by error.
  A rule can open an address with `rule_opens` (below), and then `allow_cidrs` needs it too. For each other address,
  `allow_cidrs` does not apply: the name passed `allow_domains`. The router dials the addresses that pass, IPv4
  first, as IP literals; the TLS of the guest is end to end, so its SNI and its `Host` keep the name. A name with no
  address that passes gets a RST, and the log has one warning with each address and its rule
  (`NAME:PORT at 127.0.0.1 is refused by the policy of the guest (fixed:loopback)`).
* A network whose far end resolves names (`http://`, `socks5h://`, `https://`, the roads of
  [egress.md](egress.md)): the name goes as it is, and the far end resolves it. The router does not see that
  address: the proxy or the far network decides what the name reaches.
* `warp`, `wg:FILE` with a `DNS` line, and a network with an entry of `resolvers`: podnet asks the resolver in the tunnel
  or at the far end, and checks each address of the answer the same way. So a name with a private address in your WARP
  network needs `rule_opens` with a rule for the net and one for the name (below), or `default_blocks: false`.

The router status lists `host_addresses` once. Each guest shows `block_host` in its policy.
The status of each guest has `name`, `policy` (the keys of the policy) and `layers` (the layers of its rules).

### A name that only the far end resolves

podnet sends a name to an `http://`, `https://` or `socks5h://` proxy, to a road, and for a door to the `relay`, and never
sees its address. So no
block of addresses and no `cidr:` or `tcp:IP` rule holds for such a name, at a door or for a guest: `x.example` can have the
address 10.1.2.3 at the proxy. Only the names `localhost`, `*.localhost` and those of the metadata services stay refused
for a guest. `.internal` and `.local` go on, because people reach such hosts through the proxy of their company.

The same is true for a group with a TCP split (`splits` with `tcp=`) when a member resolves names at its far end, or has an
entry of `resolvers`: the far host of the split gets the name. When each member resolves names on this host, podnet
resolves the name, and the far host gets a checked address.

Let the proxy refuse private addresses. Or give the guest `allow_domains`. Or use `socks5://`, which gets addresses of
podnet. The start, `--check` and `--status` give one line for each such network of a guest (with `dns: fake` and no
`allow_domains`) and of a door (with a `reject` of addresses):

```text
podnet: route  guest vm: the blocks of addresses do not hold for a name that out resolves; let the proxy refuse private addresses, or use allow_domains or socks5://
```

In the JSON of `--status --json` and `--check --json`, each guest and each door has `far_names`, the list of these networks.

### The layers of the rules

The first layer that has a rule for the target of a flow decides:

1. `user_rules`: the rules file of the user.
2. `rules`: the rules file of the operator.
3. `tailscale`: the rules of the key `tailscale` (guests only).
4. `via`: the way of each other target.

A rule of the user can come before a rule of a later layer: this is intended, and it gives no warning. The lint of
shadowed rules reads one file at a time. The policy of a guest (above) comes before all layers: no rule opens what the
policy refuses, except a private net with `rule_opens` (below). `--check`, `--check --to` and `--status` show the
layers.

### A rule that opens a private net

The default blocks refuse each private net, also when a rule names one. `default_blocks: false` opens all of them. The
key `rule_opens` opens only the nets that the rules name:

```yaml
networks:
  out: process
  road: http://192.0.2.10:8088
optional:
  road: reject
guests:
  - wire: unix:/run/g.sock
    net: 10.66.0.0/24
    via: out
    rule_opens: rules         # none (the default), rules or all
    rules: /etc/r.rules       # with the line: cidr:100.64.0.0/10=road
```

* `rules` counts the rules of the file `rules` only. `all` counts the rules of `user_rules` too: then the user of the
  guest can open a private net of your networks. A `reject` of `rules` holds against each rule of the user: no rule of
  `user_rules` opens an address, a port or a name that a `reject` of `rules` matches.
* A rule opens when it has the form `cidr:NET=WAY` or `tcp:IP:PORT=WAY`, and NET is inside `10.0.0.0/8`,
  `172.16.0.0/12`, `192.168.0.0/16` or `100.64.0.0/10`. It opens for TCP and UDP; a `tcp:` rule opens one TCP port. A
  wider rule (`cidr:0.0.0.0/0=WAY`), a rule of `tailscale`, `cidr:@FILE` and `reject` open nothing.
* The rule that decides for the flow opens, and the flow goes over its WAY. A rule that an earlier rule hides opens
  nothing.
* These stay closed, whatever a rule says: the address of the router, the net of each guest, the loopback, the link-local
  nets, each metadata address (`169.254.169.254`, and `100.100.100.200` inside `100.64.0.0/10`), and each other private
  net. ICMP to an open net is dropped, as to each other address.
* Each address of the host of the router stays closed too (`host:address`), over each WAY and also with
  `block_host: false`: the services of the host, the doors of the router and the published ports of other guests are
  there. An address that only the routes of the host make local (`ip route add local`) is not in the list of its
  interfaces: give it a `reject` rule.
* An open flow takes no fallback of an optional network: on the fallback, the same address can be another machine. The
  guest gets a RST while the network is not up. The router gives a name no address of the open net there. With `fallback: reject`
  of the guest, no other flow takes the fallback either ("No fallback" above).
* A name that the router resolves reaches an open net only when a rule names it too, with the same WAY:
  `domain:.example.ts.net=road` beside `cidr:100.64.0.0/10=road`. So a name server that answers with a private address
  opens nothing for another name. A WAY whose far end resolves names (an `http://` proxy) gets the name, and needs the
  `domain:` rule only.
* A restricted guest needs the net in `allow_cidrs` too, for an address and for a name: `allow_domains` names the name
  only.
* A change of a file counts for new flows. A flow that is open when its rule goes away stays open until it ends. The log
  says how many do, and `flows` of the guest in `--status` counts them: `rule_opened` (the open flows to an address that a rule
  opened) and `rule_outlived` (those of them that no rule opens now).

The start, each change of a file, `--check` and `--status` give one line for each of these rules:

| `effect` | The rule |
| --- | --- |
| `opens` | It opens its net, or the part of it that no earlier rule has. |
| `no_effect` | It can never count for the guest: a block refuses each address or name of it, an earlier rule has all of it, or it is of IPv6. The line names the block or the rule. |
| `opens_nothing` | With `rule_opens`: it counts for public addresses, and it opens no private net, because it is too wide or of a FILE. |

```text
podnet: route  guest vm: rules line 1 opens 100.64.0.0/10 over road
podnet: route  guest vm: rules line 2: cidr:127.0.0.0/8=out has no effect for a guest: the block fixed:loopback always refuses it
podnet: route  guest vm: rules line 3: cidr:0.0.0.0/0=out opens no private net: it is wider than each net that a rule can open
```

In the JSON of `--status --json` and of `--check --json`, the layers `user_rules` and `rules` of a guest have a list
`effects`. Each row has each of these keys, null when it has no value: `effect`, `rule` (`MATCH=WAY`), `line` (null for the
last good content after a restart), `way`, `net` and `port` (what it opens; no port: each one), `block` (the rule of the
policy that hides it, for example `fixed:loopback`) and `reason`. A file shows 64 rules that open nothing, and
`effects_left_out` counts the others. Each rule that opens a net has its row.

### The rules of a user

`user_rules` is a file that belongs to the user of the guest. It has the form of `rules`. No content of it ends the
start, and none costs the guest its network:

* A file that is missing, that cannot be read, that has more than 1 MiB, or that has one bad line, is not used. No
  part of it counts, because a `reject` line that is left out opens what the user closed. The last good content stays in
  force as a whole. When no good content was ever there, the file adds no rule, and the other layers decide.
* The last good content is also in force after a restart: `state_dir/rules.d/HASH.last` (mode 0600) has it, with a
  checksum and with the prefixes of each `cidr:@FILE`. HASH is of the path. With no `state_dir`, podnet keeps it in
  memory only.
* A file that appears or changes counts with no restart, less than one second after its last change. podnet waits
  until the file stood still for 0.5 s, because a writer can empty a file before it writes it. A look at the file (one
  `stat`) comes with a flow or a status, at most one time in each 0.25 s, and each 3 s with no flow. A thread of its own looks at the file: when
  the disk stands still or the host is busy, one flow waits 20 ms, and the flows go on with the rules in force until the look ends. This is the same for `rules`.
* A file that is deleted is a missing file: its last good rules stay. An editor that replaces the file opens nothing in
  between. To remove the rules, leave only a comment in the file. A file of 0 bytes does not remove them, because a
  full disk leaves such a file.
* A rule of the last good content whose network the router does not have is left out: the targets of this rule go to
  the next rule. The other rules stay, and `error` names the rule. It counts again when the network is there, also when
  `--add-network` adds it.
* A write of the copy that fails gives one warning, and podnet tries it again each 3 s.
* stderr has one line for each change, with the path: `podnet: route  user_rules PATH: line 2: give MATCH=WAY; the last
  good content stays in force, 3 rules`, and `...: in force, 4 rules` when the file is good. A start with a bad file gives
  the line too. `RUST_LOG` does not hide it. With no flow, the line comes some seconds after the change. The status has the fault
  in `layers`: `state` (`file`; `last_good`: an older content is in force; `none`: no rule is in force), `rules` (the
  number of the rules in force), `error` and `line`. The text status has a line for each layer under the guest or the
  door.
* The files of all `cidr:@FILE` rules have at most 4 MiB together.
* A rule of a port matches TCP only. `--check --to` answers for TCP; when UDP of a guest gets another answer, a line on
  stderr says it.
* The start of the router and `--check` exit 0 with a bad `user_rules` file. `--check` prints the fault.

### Tailscale in a guest

A stock Tailscale in the guest needs its control server, its DERP servers and its peers. A proxy that refuses them
stops it. With `tailscale: NETWORK`, these flows go over NETWORK (a `warp` network, for example), and each other name
keeps `via`:

```yaml
networks:
  out: http://proxy.corp.example:3128
  warp: warp
state_dir: /var/lib/r
guests:
  - wire: unix:/run/g.sock
    name: vm
    net: 10.66.0.0/24
    via: out
    dns: fake
    tailscale: warp
    user_rules: /home/u/net.rules
```

The key adds these rules after `rules` and before `via`:

```text
domain:tailscale.com=warp
domain:.tailscale.com=warp
cidr:198.18.0.0/15=out        # the way of `via`
cidr:0.0.0.0/0=warp
```

* tailscaled calls the DERP servers and its peers by address, so the names alone are not enough. The fake-IP DNS gives
  each name an address of `198.18.0.0/15`, so a name keeps its way. Only a flow to a real address goes over NETWORK:
  also one of another program of the guest that does not use the DNS of the router.
* A guest with `egress: restricted` needs the names and the nets of Tailscale in `allow_domains` and `allow_cidrs` too.
* NETWORK must carry UDP for direct paths to the peers. With no UDP, Tailscale uses its DERP servers.
* With a proxy that inspects TLS, start tailscaled after the root CA of the proxy is in the trust store of the guest.
  tailscaled reads the trust store at its start.
* A door has no key `tailscale`: it gets the names and the addresses that its client sends and gives no fake address, so
  the last rule would take each client that resolves names itself. Write the rules that you need in `rules`.

Cloudflare Mesh (the WARP client) in the same guest calls its edge by address, so the last rule sends it through the
WARP network: a tunnel in a tunnel. A line in the file of the user gives it the direct way, because `user_rules` comes
first:

```text
# /home/u/net.rules
cidr:162.159.192.0/20=out
```

```console
$ podnet route --config router.yml --check --to 162.159.193.5:443
door	listen	rule	way	member	health	layer
guest	wire	rule	way	member	health	layer
0	unix:/run/g.sock	cidr:162.159.192.0/20	out	-	-	user_rules
```

### The fake addresses over a restart

A guest can keep an address longer than the router runs. With `state_dir`, a name keeps its fake address over a restart
of the router. An address goes to another name only at the end of the pool, and only after 24 hours with no query of its name and
no flow to it (T-973):

* `state_dir/names.d/KEY.names` has the names, and `KEY.mark` has the end of the addresses that the router can have
  given. A start with no new name writes no mark. KEY is of the `name`, the `wire` and the `net` of the guest: a guest that has another one of them has a new
  table, and no guest reads the table of another guest. A warning says it when a new table starts beside a table of the
  same `name` or the same `wire`: start the guest again then.
* A new table begins 8192 addresses after the start of the pool. A router with no table (`v0.4.0-beta.29`, or a file with
  no `state_dir`) gives the addresses from the start, and a program of the guest can still hold them. A flow to such an
  address is refused, and the guest asks its DNS again.
* No query waits for the disk: a thread writes. After a SIGKILL, the names that the thread did not write (in most cases
  none) get a new address. Their old addresses go to no other name: the next start goes on after the mark, and it
  skips at most 64 addresses. A flow to such an old address is refused (`guest:fake-ip`), and the guest asks its DNS
  again. A clean stop loses no name and skips no address.
* When the disk stands still for more than 32 to 64 new names, or refuses the writes, a new name gets an address of
  the last 16384 of the pool. A hash of the name chooses it, so the name has the same one in most runs. Only here can an
  address get another name: when its line was lost (a SIGKILL before its write, a damaged line), and two names have the
  same hash. podnet tries a failed write again each 3 s.
* A damaged file, a file of another version and a full disk give a warning, not an error. A damaged line is not used, and
  its address goes to no other name. When both files are damaged, nothing says which addresses were given: the table
  starts in the middle of the pool, with a warning.
* The file of the names has at most 4 MiB. From 3 MiB on, a start forgets the older half of the names; their addresses
  go to no other name.
* When the pool has no new address left (122880 names, 131072 with no `state_dir`), a new name gets the address that was idle
  for the longest time. It must have had no query of its name, no new flow and no open flow for 24 hours; a start of the router
  counts as a use of each address. With `state_dir`, the disk forgets the old name first. When no address is idle for that
  time, a new name gets SERVFAIL, with one warning, and the names with an address go on. `fake_names` in `--status` and in the metrics is the number of
  the names with an address; a warning comes when 80 % of the pool have a name. A program of the guest that holds an address for
  more than 24 hours and does not use it can reach another name after that.
* The table of a guest that did not start for 30 days goes when another guest of the same `state_dir` starts. A guest that
  comes back after that has a new table.
* One router at a time has the table (a lock on `KEY.mark`). A second one reads the names, and does not write. A
  router that cannot open its table gives a warning, and tries again each 3 s. Until the table opens, a new name gets an
  address of the last 16384, then one of the addresses after the mark, from the end. An address after the mark is not
  kept: after a restart it can get another name, after about 100000 other names.

### Behind a proxy

A host whose only way out is a proxy gives the proxy as a network of the router (T-636). With `dns: fake`, a TCP
flow of a guest to a fake address goes to the proxy as its name, so a proxy that refuses an IP literal carries it.

```yaml
networks:
  corp: http://proxy.corp.example:3128   # or https://proxy.corp.example, or socks5h://127.0.0.1:1080
guests:
  - wire: unix:/run/g.sock
    net: 10.66.0.0/24
    via: corp
    dns: fake
```

* `http://` and `https://` send `CONNECT NAME:PORT`. `socks5h://` sends the name as a SOCKS5 domain address.
  `socks5://` resolves the name on this host and sends the address: do not use it with a proxy that refuses an IP
  literal.
* A flow to an IP literal (a guest with `dns: off`, or an address that the guest got from another resolver) goes
  to the proxy as `CONNECT A.B.C.D:PORT`. When the proxy refuses it, the guest gets a RST.
* `https://HOST[:PORT]` opens TLS to the proxy and checks its certificate with the roots of podnet: the file of
  `--ca-file`, else the file of `SSL_CERT_FILE`, else the system bundle and the roots in the binary
  ([proxies.md](proxies.md), "TLS roots"). For a proxy with its own root CA, start the router as
  `podnet --ca-file /etc/corp-root.pem route --config router.yml`. The credentials of an `https://` proxy are a
  setting ([networks.md](networks.md), "A proxy over TLS").
* A proxy that inspects TLS signs the TLS of the guest with its own root CA. The router carries the bytes of the
  guest and does not open its TLS: put that root CA in the trust store of the guest.
* `process` is the proxy of the process (T-674): `--proxy`, else `HTTPS_PROXY` or `ALL_PROXY` (with `NO_PROXY`),
  else the proxy of a tool file, else direct. A guest flow with a name goes to that proxy as its name, as above.
  The `via` of a guest over `process` in `--status` names the proxy and its source (`http://HOST:PORT of
  HTTPS_PROXY`), with no credentials.
* `direct` dials with no proxy, also when `HTTPS_PROXY` is set. A network that reaches a server first (`warp`,
  `relay`, `https://` and the other roads of [egress.md](egress.md)) reaches that server through the proxy of the
  process (`--proxy`, `HTTPS_PROXY`, `ALL_PROXY`).
* A UDP flow of the guest needs a network that carries UDP. An HTTP or SOCKS5 proxy does not: use TCP in the
  guest (an HTTP/3 client goes back to TCP).

### The unix-eth wire

`unix-eth:/PATH` is a `SOCK_SEQPACKET` socket of Ethernet frames, one frame in each message: the `bess` transport of
the vector driver of User-Mode Linux (`vec0:transport=bess,dst=/PATH,mac=...,mtu=...`), the peer that passt's
`--seqpacket` serves. The router listens, the guest connects; a new connection replaces the old one and gets a new
table of MAC addresses. The frames are those of the veth wire (below): the router answers ARP for its address (the
first host of `net`), learns the MAC address of the guest from its frames, strips the Ethernet header and its padding,
and drops each frame that is not IPv4 or ARP for the gateway, its own frames and frames over the MTU. One guest sits at
the far end: a packet to a guest address whose MAC address the router does not know waits (32 packets, 30 s), and the
router asks ARP for that address at once and each 200 ms. The reply of the guest (or any frame of it) teaches its MAC
address, and the packets that wait go at once. So the first SYN of a published port reaches a guest that boots as soon
as its interface is up. The guest has a static address in `net` with the router as its gateway and its resolver (there
is no DHCP):

```yaml
guests:
  - wire: unix-eth:/run/vm/net.sock
    net: 192.168.127.0/24       # the guest is 192.168.127.2, the router 192.168.127.1
    via: proxy
    mtu: 65520
    dns: fake
    publish:
      - 127.0.0.1:2022=192.168.127.2:22
```

### Published ports

The target of `publish` must be a host of the guest net. Do not give the network, gateway or broadcast address.

Each entry of `publish` is a TCP or a UDP listener of the host. The start binds each listener of each guest before
the router is ready; a listener that cannot bind fails the start (exit 69, stage `publish`) before any network comes
up, and each listener bound before it closes. The listeners stay open while peers of the wire come and go.

With no peer on the wire, a TCP connection to a published port waits in the listen queue of the kernel. When a peer
comes, the router takes each connection that waits at once and opens its flow into the guest, from its own address and a
port of the dynamic range, and copies the bytes both ways. The packets of the guest for that flow pass the screen of the
wire; each other packet to the address of the router stays dropped. A guest that does not answer has 120 s, about the
127 s that Linux gives its own connect: a guest that stands still for a shorter time gets the connection when it goes
on. A client that closed its side and sent nothing (a check of the port) has 10 s, and a client that sent nothing and
reset its connection ends at once. An open flow ends as a flow of the guest does, when the guest is gone. It also ends
when the socket of the client is gone (a TCP keepalive after 45 s of silence, 15 min at most) and the guest acknowledged
each byte of the client: a slow guest gets all of them. Then the guest has 60 s to close its side, and what it sends to the
client that is gone is dropped: after 1 MiB the guest gets a reset. A half-closed flow whose client is there
stays. The published flows have the limit `flows` beside the flows of the guest: a silent flow goes for a new one, with
the same times. `--status` counts the ones that wait for the guest (`publish_waiting`), the open ones (`publish_open`)
and the refused ones (`publish_refused`). A datagram to a published UDP port with no peer is dropped and counted
(`publish_udp_no_peer`). When a peer leaves or a new peer takes the wire, the published TCP flows of the old peer end,
and no byte of them goes to the new peer. `--status` shows the entries as `publish` (a UDP entry has the prefix `udp:`),
and each listener as `publish_listeners`: `proto`, `listen` (the address that it has) and `bound`.

A UDP entry (`udp:HOST:PORT=A.B.C.D:PORT`) has one mapping for each listener, client address and guest address: a UDP
socket of the stack of the guest at a port that the stack takes. The datagrams of the client go into the guest from
that port. The datagrams of the guest address to that port go back to the client from the listener that the client
used. A datagram from another address or port of the guest goes nowhere. A mapping ends after 120 s with no datagram.
A guest has at most 256 mappings and 4 MiB of datagrams that wait; the router drops a datagram over a limit. A datagram
of the guest must fit in one packet of the wire: the screen drops IP fragments. Publish a UDP port on the loopback
(`127.0.0.1`) unless the clients are on another host: each client of the listener can send datagrams to the guest.

### The veth wire

Make a veth pair, put one end in the guest (a container or a namespace), and leave the end `NAME` in the
namespace of the router with no address. The router sets `NAME` up and reads its frames with a packet socket.
It answers ARP for its address in the guest net (the first host), and it learns the MAC address of each guest
address from the frames of the guest. An address keeps its first MAC address while it is in use: a frame of that
address from another MAC address is dropped until the address has had no frame for 60 s, so a guest on a shared wire
cannot take the address of another guest (T-347). The table holds 4096 addresses; at the limit an idle address goes
out, and a new address waits (its frames are dropped) while no address is idle. The guest gives the router address as its default gateway:

```text
the guest end, in the guest namespace: address 10.66.0.4/24, up, default via 10.66.0.1
```

A guest kernel with segmentation offloads on (the default of veth) sends one frame of up to 64 KiB for many TCP
segments. The wire takes these frames. The router does not change the offloads of the guest end.

## Groups, health and policies

The probe connects to `health.target` through each member of each group, each `interval` seconds
(default 10). At most 8 probes of a group run at the same time.

A group of two members or more that are not links has these defaults:

* With no `policies` entry, the policy of the group is `protect`: a member that misses a probe gets no new flow
  while another member is `up`. One member, or a group of links, keeps `weighted`.
* With no `health` section, the router probes each member of such a group with the auto values: a TCP connect to
  `cloudflare.com:443` each second, 800 ms for each probe, `down_after` 3, `up_after` 2, a cooldown of 2 s and a
  window of 8. The probe of a WARP member and of a chain (`TOP over BELOW`) also waits for the exit trace, so it has
  5 s, and after it passed, four times its shortest time (800 ms to 5 s). `probe: off` stops the auto probe. With a
  `health` section, the router uses its values.
* `--status` names the cause of the last probe of a member that did not pass (`reason`; JSON: null after one that
  passed).
* A pin (`--select GROUP=MEMBER`) takes each new flow, as before.

A change of health changes the member of new flows only. An open TCP flow and a UDP flow keep their member; a flow
whose member goes down ends, and the application opens it again.

| Key | Default | Meaning |
| --- | --- | --- |
| `target` | none | `HOST:PORT` that each member must reach. |
| `interval` | 10 | Seconds between two probes. 1 or more. |
| `down_after` | 4 | K: the misses in a row that take a member down. |
| `up_after` | 3 | R: the passes in a row that take a member up. |
| `cooldown` | 30 | The least seconds in cooldown before a member is up again. |
| `timeout` | 5 | Seconds of one probe. 1 or more. |
| `window` | 8 | How many passing probe times the floor of `minrtt` reads (0 to 64). |
| `egress` | none | A map `NETWORK: HOST:PORT=IP`, the egress check of a network (below). |

The values must give `down_after` > `up_after` > 1 and `up_after` > `down_after` / 2 (K > R > 1 and R >
K/2). Other values exit 78, and the line names both keys and their values; a value that the file does not give
is marked `(the default)`, for example `health: down_after 2 and up_after 3 (the default) need down_after >
up_after > 1 and up_after > down_after / 2`. A member in `cooldown` or `probation` is not up. A group
with no member that takes flows refuses new flows.

### Groups of links

A member can be a link: a network `peer:FINGERPRINT/SERVICE`. A group whose members are links is a peer
way. A group does not mix links and other networks. The pick, the policies, the health steps and the kill
switch are the same as for other groups. A flow takes one link when it opens, and the stream stays on it.
A group of links has 1 to 16 members, and each weight is 1 to 100. The probe of a link opens one stream
to its service. See [link.md](link.md), "Link groups".

### Egress check

A probe that connects says that a network reaches the target. It does not say by which address the
traffic leaves. `egress` adds a check for the networks that it names. After the probe passes, the router
connects through the same member to `HOST:PORT`, an echo service of the operator, and reads at most 128
bytes. The service writes the address that it sees for the peer (an IP address, `IP:PORT` or `[IP]:PORT`,
then a new line or the end) and closes. The address must be the `IP` of the entry. podnet names no echo
service of another party: give one that you run or trust.

* The same address: the probe passes, and its time is the time of both connects.
* Another address: the result is `WrongEgress`. The member goes `down` at once, with no K misses, whatever
  the control probe says. No other way replaces it: the group has no direct way, so a group with no other
  member refuses its flows. One pass puts the member on `probation`, as after any `down`.
* An answer that is no address, or a read that fails: a miss that is not clean (as a time out), so it
  alone never takes the member down.

A WARP member has its own check, on by default: the trace request of the WARP session (`/cdn-cgi/trace` of
the trace endpoint of `cloudflare-dns`, over HTTPS through the session). The answer must say `warp=on` or
`warp=plus`. Another answer is `WrongEgress`, with the steps above. A trace that fails is a miss. An entry of
`egress` for the same network goes first: the router runs the entry and not the trace.

### Renewal of a WARP member

A member whose network is `warp` (see "WARP as a member") gets a new link when its probe asks for it:

* The step to `Down` (K clean misses, with a control that passed), `WrongEgress`, and `AuthExpired` ask for it.
  `AuthExpired` is a failure of class `Refused` or `Revoked` when the member opens a session: the edge refused
  the key of the device (the answer 403, or the TLS alert `access_denied`).
* The router makes the link as `--reconnect` does: the new link first, then the new flows, then the old link
  ends after 30 s. The link reads the identity file again, so it registers no new device. If the edge refuses
  the stored key, the link enrols a new key for the same device once and tries again.
* Two renewals of one network keep a gap of 30 s. Each renewal is logged on stderr.
* The control gates the renewal. When each member of a group fails, the host is out, no member goes `Down`,
  and nothing is renewed. The session of a WARP member of a router has no probe of its own
  (`pod-warp` `Live` with `probe` off): the probe of the router decides.
* A network that is not WARP is not renewed by its probe.

A policy chooses the member of a new flow:

| Policy | Choice |
| --- | --- |
| `weighted` | A random pick by weight. The default of a group of one member and of a group of links. |
| `rr` | The members that take flows, in turn. The weights do not count. |
| `minrtt` | The head: the member with the least round-trip floor. The head changes only when another member is better by a margin (the larger of 5 ms and 10 percent) for 3 probe rounds. |
| `leastload` | The least busy member (by the bytes and the open flows, with a decay). |
| `protect` | A weighted pick among the members that are `up`. A member in `cooldown` or `probation` gets no flow while a member is `up`. The default of a group of two members or more that are not links. With a split, the UDP datagrams of a split that has a member that is not `up` take the pick (a fallback) while a member is `up`. |

`splits` sends the UDP datagrams of a group out through one member and receives them on another:
`NAME: up=MEMBER down=MEMBER`. It is off by default. The words are split by a space or a comma. The byte meter
of a member counts TCP flows and UDP datagrams, in both directions. With a split, `up` counts the datagrams
that it sends and `down` counts the datagrams that it receives.

### The split of TCP

One TCP connection carries both directions, so a TCP split needs a far host that joins two connections. That
far host runs podnet: the split session of the link ([link.md](link.md), "A split session") with the service
`socks5`. Add the far end to the value (T-611):

```yaml
splits:
  egress: up=home down=proxy tcp=FINGERPRINT@203.0.113.7:7001|203.0.113.7:7002 carriers=tcp|tcp
```

```sh
# On the far host: the key of the router install is on the allow list.
podnet link listen '0.0.0.0:7001|0.0.0.0:7002' --up-carrier tcp --down-carrier tcp \
    --allow allowed.txt --service socks5
```

* `tcp=FINGERPRINT@UP|DOWN`: `FINGERPRINT` is the key of the far host (`podnet link status` shows it). `UP` and
  `DOWN` are the dial address of each half, with no key: the router dials `FINGERPRINT@UP|FINGERPRINT@DOWN`.
  The hello of the link admits only the far key.
* `carriers=UP|DOWN`: the carrier of each half (default `tcp|tcp`). A half goes through the way of its member,
  so its carrier must take a way: `tcp`, `ws`, `h2`, `quic`, `udp`, `dns`, `poll`, `sse`, `chunked` or
  `httppoll`. `unix`, `memory`, `icmp` and `s3` cannot. A carrier whose feature is off exits 69 when the router
  comes up.
* The router proves itself with the key of this install (`podnet link status`), in the state directory. Put
  its fingerprint in the allow list of the far host.
* When the router comes up, it dials one split session. The up half goes through the way of the member `up`,
  the down half through the way of the member `down`. Each TCP flow of the group is one stream of the session,
  with a SOCKS5 `CONNECT` to the service `socks5` of the far host. The bytes of the flow go up on the up half
  and come down on the down half; the far host is the exit, and the target sees its address. A refusal of the
  far host (for example, a target that it cannot reach) is the failure of the flow.
* A lost half ends the session at each end (the ruling of 2026-11-14). A flow that was open on it ends. Each
  new TCP flow then takes the pick of the policy, as with no split, and counts as a fallback. The router dials
  a new session after a back-off: 1 s, then twice the last wait, at most 30 s. A member of the split that is
  `down` (the health probe) also sends each TCP flow to the pick. A pin of the group (`pin`) takes the pick,
  and is no fallback. The lines `podnet: route  split NAME: session up` and `... session lost: WHY; next in N s`
  go to stderr.
* The UDP datagrams of the group keep the split of `up=` and `down=`.
* The byte meter of each member counts the bytes of its half.
* A bad value exits 78 when the file is read, and names the key `splits.NAME`: a `tcp=` with no `@` or no `|`,
  a fingerprint that is no key, a carrier that cannot take a way, `carriers=` with no `tcp=`, or `tcp=` with
  no `up=` and `down=`. A bare `tcp` is refused too.

The key `split` of the status of the group has `mode: tcp` with a TCP split (`udp` with only `up=` and
`down=`, `off` with none), and:

| Key | Value |
| --- | --- |
| `up`, `down` | The members of the split. |
| `sockets` | The UDP sockets that the split carries. |
| `session` | `state` (`idle` in a dry run, `dialing`, `up`, `down`), `far`, `address`, `carriers`, `sessions` (the sessions that came up), `lost` (the sessions that a lost half ended), `error` (why the session is down). |
| `streams` | The TCP flows that are open on the session now. |
| `flows` | The TCP flows that the session carried. |
| `tcp_fallbacks` | The TCP flows that took the pick because no session was up. |
| `fallbacks` | The UDP sockets and the TCP flows that took one member in place of the split. |

Limits: the far host must run podnet. The slower half sets the throughput of its direction, and the credits of
each direction ride on the other half. A flow pays the overhead of the link. A flow does not move to a new
session: the resumable layer (`pod-session`) is a later step.

### WARP as a member

`warp`, `warp:identity=FILE`, `warp:tor=auto|webtunnel|meek`, and `warp:cfaccess=HOST[,HOST...]` (comma-combinable
with `identity=FILE`) are networks of the registry ([egress.md](egress.md)). A `networks:` entry `w: warp` gives TCP
and UDP through a WARP session. A name is resolved inside the tunnel. The session is `pod-warp` `Live`: a session that
the edge ends is replaced, and a dial waits for the new one (20 s at most). When the MASQUE front door refuses the
session (or a TLS middlebox terminates it), the new session goes through the relay of `PODNET_RELAY` (else the default
relay `tcp.ssh.relay.ajam.dev`), as `podnet warp` does: the member stays `up`, adopts the higher `max_session_bytes`
published in `/relays.json`, and falls back automatically to the Split-HTTP transport (`/s/<sid>`) when a proxy strips
WebSocket upgrades (or immediately with `split+https://...` / `?transport=split`). For zero-relay or custom-origin
routing, `warp:tor=auto|webtunnel|meek` (requires `--features tor`; reads per-network `PODNET_TOR_BRIDGES_<NAME>` else
`PODNET_TOR_BRIDGES`, never global `PODNET_TOR`) and `warp:cfaccess=HOST[,HOST...]` (reads per-network
`PODNET_CLOUDFLARE_ACCESS_CLIENT_{ID,SECRET}_FILE_<NAME>` else the unsuffixed variables) carry both WARP API calls and
the MASQUE session over that outer carrier. Set `PODNET_RELAY` to an address that refuses for a router whose WARP
member must go `down` when its front door refuses, and give a relay member its URL (`relay:URL`).

The device is kept in the identity file: `FILE`, else `warp.json` in `state_dir/NETWORK`, else the default
file of `podnet warp` ([warp.md](warp.md)). A file that is new is registered, and the registration is logged
on stderr. A network of the router with a `state_dir` has a device of its own. The start of the router, a
reconnect, a rotate and a renewal read the same file, so a restart of the router registers no new device (T-636). `warp` cannot go over another
way (`Ctx::below`): that gives `cannot go over another way`. `warp` can be below another network: the chain
`wg:FILE over warp` sends the UDP of a WireGuard peer through the session ([networks.md](networks.md)).

A door over a WARP member carries SOCKS5 CONNECT, HTTP CONNECT and UDP ASSOCIATE through the session; the
datagrams use `Dial::datagrams` of the session. `podnet forward --network warp` takes the same network: TCP,
`-L udp:...` and the DNS door go through the session.

## Dry run: `--check --to`

`--check` reads the file and brings up no network. For each `tailscale:/PATH` network, it prints a line
`podnet: route  tailnet NAME: socket=PATH BackendState=... tailnet=...` after one read of the LocalAPI of
`tailscaled`. A daemon that is not `Running`, or that does not answer, gives the reason in that line; the
exit code does not change. It builds the router of the file with no dial: it parses each network spec with the
parser of the start, and it reads each group, door, rules file and guest. It exits 0 when the file is valid, and
78 with the key that is wrong (`networks.a: bogus://x: ...`). The start of the same file exits 78 with the same
text in its line of a start failure (stage `config`).

For a door or a guest with `user_rules` or `tailscale`, `--check` prints a line for each layer, in the order in which
they decide. It also prints the fault of a `user_rules` file; the exit code stays 0. For a guest, it prints a line for each
rule that opens a private net and for each rule that can never count ("A rule that opens a private net" above).

`--check --json` prints one JSON document in place of the lines: `file`, `doors` (`listen`, `via`, `layers`), `guests`
(`wire`, `name`, `net`, `via`, `policy`, `layers`), `networks` (`name`, `fallback`) and `groups` (the names). `policy` and
`layers` have the form of `--status --json`. It takes no `--to` and no `--check-bind` (exit 64).

`--check --to HOST:PORT` adds a dry run for one target. It prints, for each door (`--door INDEX` selects
one, counted from 0), the rule, the network or the group, the member, its health and the layer that decided
(`user_rules`, `rules`, `tailscale` or `via`), and it dials nothing. It exits 1 when a door refuses the target or when
its group has no member that is up.

```text
door	listen	rule	way	member	health	layer
0	unix:/run/r.sock	default	egress	home	up	via
```

The same table for the guests follows, when the file has guests. A guest that refuses the target does not change the
exit code, except with `--guest INDEX`: it prints only that guest, and exits 1 when the guest refuses the target. The
policy of the guest comes first, as in the router: a target that it refuses has the way `reject`, the layer `policy`
and the rule that refuses (`fixed:private`), and a pinhole has the rule `host_gateway`. Give the name of a target, not
its fake address.

The table names an optional network by its own name. A line on stderr then gives its fallback. `--check` prints one
line for each optional network. A dry run cannot say whether the network is up.

## State: `--status`

A router with the key `control` serves a unix socket (mode 0600). `podnet route --status unix:/PATH`
prints the state of that router: each group, each member with its health, round-trip time and floor, the
flows, the bytes, the pinned member and the head. `--json` prints the document. Exit 69 when no router
answers. `--status` cannot be used with `--config`.

`route --config FILE --detach` prints the detached document (JSON, with or without `--json`): the state of each
door, with `listen` and `listens`, and `identity` (`pid`, `boot_id`, `start_ticks`, `exe_sha256`, `started`), as in
the ready file. A second start with or without `--json` uses the same instance. `--json` with `--config` needs `--detach`
or `--check`: else it exits 64.

The document of `--status --json` has `pid`, `podnet` (the version line), `networks` (each network: `name`, `kind`,
`health` and `up`: `health` is the health that a group observes, else `unknown`, and `up` is null for `unknown`)
and, for each door and each guest, `layers` (each layer of its rules in order, with `layer`, `path` or `network`, and
the fault of a file), and, for each guest, `peer` (`none` or `connected`), `peer_changes`, `last_peer_change` (milliseconds since the epoch, or `null`) and `publish_listeners`.
`publish` stays a list of strings. An optional network also has `state` (`starting`, `up`, `down` or `idle`), `reason` (words
of a fixed list, with no address and no secret, or `null`; for a failed start: `time limit`, `the proxy answered 502`,
`the proxy refused`, `TLS`, `the name does not resolve`, `rate limit`, `the credential was refused` or a class of a
failure; `the registration failed` in place of `the start failed` while no device is saved), `since` (the time of the last change of the state, in
seconds since the epoch), `tries` (since the start or the last loss), `fallback` and `fallback_in_use` (true while new
flows take the fallback). Its `up` is false in each state but `up`. The text of `--status` has one line for it. The router logs one line at info for each peer that leaves the wire (`the guest
left the wire: ...`).

### The way in use

Each guest and each network has the object `way`, also a network with no `optional` entry. A guest with the key
`tailscale` has `tailscale_way` in the same form, else it is null.

| Key of `way` | Value |
| --- | --- |
| `asked` | The network or the group that the file names. |
| `now` | The network that takes a new flow now. When more than one member of a group takes flows, it is the name of the group. Null: a new flow is refused. |
| `fallback_in_use` | True when a fallback has the place of an optional network. |
| `refused` | True when `now` is null. |
| `since` | The time of the last change of `now`, in seconds since the epoch. |
| `reason` | Why `now` is not the way that the file names, or null. After a loss, it is the cause of the last try to come back; the log has the loss. |
| `tls_opened` | True: a proxy on the path opens TLS. False: no proxy on the path can open it. Null: podnet does not know it. |
| `tls_opened_by` | The issuer of the certificate that the proxy showed, or null. |

* `tls_opened` is false for `warp`: the session checks the pinned key of WARP, so a proxy between this host and WARP
  cannot read the flows in it. It is true for `process`, and for `direct` when the process has no proxy, after a proxy
  showed its own certificate in place of the pinned key of WARP. podnet makes no connection to learn it. A path that no session of
  WARP used gives null.
* The key `used` of a guest and of a network has one item for each network that carried its flows: `way`, `tcp` and
  `udp` (the flows since the start), `open` (the flows that are open now), `bytes_up` and `bytes_down`. A flow of a
  network that took the fallback counts at both networks, with the name of the fallback in `way`. Checks and probes do
  not count. A flow over the session of a TCP split has the name of its group.
* The [JSON schema](schema/route-status.schema.json) gives these keys. The text of `--status` has them too. The ready
  file has `way`. `podnet ps --json` asks the control socket of each router and gives them in `ways`.

### The events

`podnet route --control unix:/PATH --events` prints one JSON line for each change, at the moment of the change. It
runs until a stop signal or `--run-for` (exit 0), or until the router ends (exit 69). A program can read `GET
/route/events` of the control socket itself: the answer has no length and goes on.

| Event | When |
| --- | --- |
| `state` | The first line. `guests` and `networks` have the ways of now, so a reader needs no `--status` before it. |
| `fallback_begin`, `fallback_end` | New flows take a fallback in place of the network, and take the network again. |
| `refuse_begin`, `refuse_end` | New flows are refused, and go again. |
| `way_change` | `now` or `asked` changed in another way: a second fallback, another member of a group, another `via`. |
| `network_starting`, `network_up`, `network_down`, `network_idle` | The state of an optional network, or the probe of a group for a member. |
| `guest_online`, `guest_offline`, `guest_takeover` | A peer came to the wire of a guest, left it, or took the place of another one. |
| `lost` | This reader was too slow: it did not get `count` lines. Read `--status`, or start again. |

* Each line has `event`, `schema` (1), `seq` (the number of the event since the start) and `time_ms`. The events of a
  way have `kind` (`guest` or `network`), `name`, `layer` (`via` or `tailscale`, null for a network), `asked`, `from`,
  `now`, `fallback_in_use` and `reason`. The [JSON schema](schema/route-event.schema.json) gives all keys.
* A change of an optional network gives one line for the network and one for each guest that asks for it.
* The router waits for no reader. 256 lines wait for each one, then the oldest go. With no reader, no line is made.
* The log has one line for each change of a way too: `podnet: route  way warp  now out, a fallback (its checks fail)
  guests vm`.

Each door shows its counters: `flows` (the flows that came through the door, and the UDP associations),
`open` (the flows that have not ended), `bytes` (TCP and UDP, both directions, counted at the door), `ended_for_new`
and `turned_away` (at the limit of 1024 clients). The
counters of a door start at 0 when it is added and go with it when it is removed. A door that the file
names and a door that `--add-door` added have the same counters.

A door can have limits (T-405), for a metered way out:

```yaml
doors:
  - listen: 127.0.0.1:1080
    via: metered
    rate: 5MB          # bytes each second, in each direction
    quota: 20GB        # bytes of both directions in each period
    period: month      # day, week (from Monday) or month, UTC; none: no end
    on_exhaust: refuse # refuse: new flows are refused; close: the open flows end too
```

* The sizes are decimal: `5MB` is 5000000 bytes; the units are `B`, `KB`, `MB`, `GB` and `TB` (`k`, `M`, `G`, `T`
  too). `period` and `on_exhaust` need `quota`: else the file exits 78, and `--add-door` exits 64.
* `rate` is a token bucket for each direction, with a burst of a tenth of a second (at least 16 KiB). A UDP datagram
  over the rate is dropped.
* At the quota, a new flow gets "the quota of the door is used for this period" (a policy refusal). With `close`,
  each open flow ends at the quota: a read or a write carries at most the bytes left of the quota, and the next one
  ends the flow. The client sees a cut stream (for HTTP, a body that is not complete), not a refusal. Flows that read
  at the same time can each take the bytes left: the usage can pass the quota by that much. With `refuse`, the open
  flows go on, and the usage passes the quota. A UDP datagram is dropped.
* The usage of each door with a quota is in `router-usage.json` (mode 0600), by the `listen` of the door: in the
  `state_dir` of the router file, else in the state directory of podnet (`PODNET_STATE_DIR`, `podnet man environment`). podnet writes it each 10 s while bytes pass, and at the end. A restart in the same period keeps the usage.
* The status of the door has `limits`: `rate`, `quota`, `period`, `on_exhaust`, `used`, `period_end` (UNIX time,
  or `null`) and `exhausted`. The metrics add `podnet_route_door_rate_bytes`, `podnet_route_door_quota_bytes`,
  `podnet_route_door_quota_used_bytes` and `podnet_route_door_period_end_seconds` for the doors that have them.

Give `--status` with `--metrics`. Without it the command exits 64.

`podnet route --status unix:/PATH --metrics` prints the rows of the metrics in the text format of
Prometheus (it cannot be used with `--json`). There is one row for each member and metric, with the
labels `group` and `member`:

| Row | Type | Meaning |
| --- | --- | --- |
| `podnet_route_member_up` | gauge | 1 when the member is `up`; 0 in `cooldown`, on `probation` or `down`. |
| `podnet_route_member_takes_flows` | gauge | 1 when the member is not `down`. |
| `podnet_route_member_weight` | gauge | The weight of the member. |
| `podnet_route_member_rtt_seconds` | gauge | The time of the last probe that passed (no row before the first). |
| `podnet_route_member_rtt_floor_seconds` | gauge | The least time in the window of passing probes. |
| `podnet_route_member_open_dials` | gauge | The dials that have not ended. |
| `podnet_route_member_flows_total` | counter | The flows that the pick gave the member. |
| `podnet_route_member_bytes_total` | counter | The bytes of TCP and UDP, both directions. |
| `podnet_route_group_refused_total` | counter | The flows that the kill switch of the group refused (label `group` only). |
| `podnet_route_door_flows_total` | counter | The flows that came through the door (label `door` only: the listen address). |
| `podnet_route_door_open_flows` | gauge | The flows of the door that have not ended (label `door`). |
| `podnet_route_door_bytes_total` | counter | The bytes of TCP and UDP, both directions, that the door carried (label `door`). |
| `podnet_route_door_ended_for_new_total` | counter | The silent flows that ended for a new client at the limit of clients (label `door`). |
| `podnet_route_door_turned_away_total` | counter | The clients that the door refused at the limit of clients (label `door`). |

## Supervisor check

A supervisor can run this command at each check interval. It exits 0 when all
parts answer. On exit 69, the output names each part that failed. A busy host can
delay an answer: restart the router only after three failed checks in a row.

```sh
podnet route --control unix:/run/r.ctl --alive
```

The router starts all checks together. Each part has 1 s. The command has
2 s from launch. This includes the control exchange, the report and exit. It sends no traffic to the
internet or to a program in a guest.

| Part | What answers |
| --- | --- |
| Guest pump | The packet loop, or the loop that waits for a peer. |
| Guest DNS | The UDP port task answers a local DNS question when fake DNS is on. |
| Published port | The TCP task accepts a local connection. If a client already waits for a guest with no peer, the task reports the queued connection. The UDP task receives a local datagram. |
| Door | The SOCKS accept loop gives a local greeting to the request parser. The check uses no client slot. A DNS door accepts and closes an empty TCP request. |
| Network | The optional network task reports its state during a check, a link attempt or a retry delay. For a network without this task, the router asks the active dialer for its UDP capability and the link for its session state when available. |

With an egress policy that refuses the address of a published port or of a DNS door, the check opens no connection to it.
The part then counts as good, and `why` names the policy.

A guest with no peer can answer. A network can answer while it is down or
uses its fallback. Use `--json` to read these states in `why`. The text
on success is `alive: N parts answered`. Add `--guest NAME` to check only
that guest's pump, DNS and published ports. For an unnamed guest, give its
wire. An unknown guest or a router that does not support the request gives
exit 64.

The [JSON schema](schema/route-alive.schema.json) gives the fields of the
report. Each part has its elapsed time in milliseconds. A control socket
that does not answer appears as a failed `control` part.

## Control: `--control`

`podnet route --control unix:/PATH` changes a running router with no restart. Flows that run go on. Give one of
these flags. Each prints the new state (`--json` for the JSON document).

| Flag | What it does |
| --- | --- |
| `--select GROUP=MEMBER` | Pins the group to one member. Each new flow takes it, whatever the policy says. A pinned member that is down refuses the flows: the group does not fall back to another member or to direct. |
| `--select GROUP=auto` | Gives the choice back to the policy. |
| `--rotate MEMBER` | Makes a new identity of the network (WARP: a new MASQUE key for the stored device). The router brings up the new link first, gives it to the new flows, and ends the old link after 30 s (a flow on it can end before). The network keeps its state directory (`state_dir/NETWORK`), so it registers no new device. One rotate for each network and minute: a second one gets exit 75. Each rotate is logged on stderr. An optional network that is not up cannot rotate: exit 64. |
| `--reconnect MEMBER` | Makes a new link of the network with the same identity, make before break. For an optional network that is not up, it ends the wait for the next try. The answer has a line `note` (JSON: the key `note`) that says what goes on: the next try starts now, a try runs now, or the network is up again and must be stable first. |
| `--interval SECONDS` | Sets the seconds between two probes (1 to 86400). The wait of the probe ends at once. The router needs a probe: a `health` section, or the auto probe of a group. |
| `--add-door DOOR` | Adds a door. The value has the keys of a door of the file (`listen`, `via`, `user_rules`, `rules`, `allow_shadowed_rules`, `dns`, `dns_upstream`, `dial_timeout`, `rate`, `quota`, `period`, `on_exhaust`) as a JSON object or as YAML text. The door listens at once. A `via` is a network or a group of the file, or a network that `--add-network` added. With port 0 the router picks a port; `--status` shows it. |
| `--remove-door LISTEN` | Removes the door that listens on `LISTEN` (the text of `--status`). The listener stops and the unix socket file goes. The flows that the door has open end at their own end. The other doors are not cut. A door of the file can be removed too. |
| `--add-network NAME=SPEC` | Brings up a network (a spec of [egress.md](egress.md)) with the name `NAME`. A door can use it at once as `via` or in its rules. It is not a member of a group. It has a swap, so `--rotate` and `--reconnect` reach it. The identity goes in `state_dir/NAME`. |
| `--add-guest GUEST` | Adds a guest wire. The value has the keys of a guest of the file (`wire`, `name`, `net`, `via`, `user_rules`, `rules`, `tailscale`, ...) as a JSON object or as YAML text. The wire opens at once (a `unix:` wire gets its own socket). Exit 64 when a guest has the wire or the name, or when a key is wrong. |
| `--host-gateway NAME:PORT=unix:/PATH` | With `--add-guest`: a pinhole of the guest (an item of the key `host_gateway`). Repeat the flag for more pinholes. |
| `--remove-guest WIRE\|NAME` | Removes the guest with the wire `WIRE` (`unix:/PATH`, `tun:NAME`, `veth:NAME`) or the name `NAME`. Its pump stops, its flows end, and the socket file of a `unix:` wire goes. The other guests are not cut. A guest of the file can be removed too. |
| `--set-guest NAME KEY=VALUE...` | Changes keys of the guest `NAME` (its name or its wire) while it runs ("Change a guest or the file" below). |
| `--reload [FILE]` | Reads the file again (the one of the start with no FILE) and changes only what differs (below). |
| `--remove-network NAME` | Removes a network. Exit 64 when a group has it as a member, or when a door or a guest names it in `via`, in `tailscale`, in its rules file or in the user rules in force. The link ends after 30 s, so the flows on it can end. A network of the file that nothing uses can be removed. The fallback of an optional network is in use (exit 64). The removal of an optional network ends its tries. |

### Change a guest or the file

`--set-guest NAME KEY=VALUE...` takes the keys `via`, `tailscale`, `fallback`, `user_rules`, `rules`,
`allow_shadowed_rules` and `publish`. An empty value takes the default (`tailscale=`). `publish` is a list with commas
(`publish=127.0.0.1:2022=10.66.0.2:22,udp:127.0.0.1:41641=10.66.0.2:41641`).

`--reload` compares the file with the router. It changes these keys of the guests, adds and removes guests and
networks (with their `optional`, `start`, `idle`, `resolvers` and `dial_timeout`), and changes the fallback of an optional
network. A key that is not in the file has its default. What the control socket added stays, and a key that `--set-guest`
changed gets the value of the file.

* All of the change, or nothing. The router first does each step that can fail: the check of the keys, the start of a new
  network that is not optional, the rules files, the new ports and the new wires. When one fails, the router is as it was.
* Exit 0: the change is in force for each new flow. Exit 64: a key is wrong, or it cannot change while the router runs; the
  error names it (`guests[0].mtu: it cannot change while the guest runs`). Exit 69: a new network did not come up.
* The new keys have the checks of a start: for example, a rule with another spelling of an address is refused. The log
  says each private net that a rule opens now, and each new network that resolves the names of the guest itself.
  `rule_opens` cannot change while the guest runs.
* The open flows stay where they are, TCP and UDP. With `fallback: reject`, an open flow ends when it is on a fallback, or
  when the new rules send its target another way. A network whose fallback changes to `reject` ends the flows on that
  fallback.
* A rules file that did not change keeps its state. A published port that is in both lists keeps its listener, its queue and
  its flows. The TCP flows of a port that goes stay; its UDP mappings end.
* A rules file of a guest or a door can name a new network from the reload on, also when the guest or the door did not change.
* These keys need a new start: the spec and the entries of a network that runs, `doors`, `groups`, `policies`, `splits`, `health`,
  `probe`, `control`, `state_dir` and `kernel`, the fallback of a network that a TCP split uses, and each other key of a guest. A door can come and go with
  `--add-door` and `--remove-door`.

A `MEMBER` is a network of the file. A rotate or a reconnect reaches each group, rule and door that
uses the network. The networks of the registry (`direct`, a proxy, the relay) have no identity, so a
rotate makes a new link as a reconnect does. A network with an identity takes the rotate. A WARP network
loads its device from `state_dir/NETWORK/warp.json`, enrols a new MASQUE key for it (the old key stops
working), saves the file, and opens a session with the new key. It registers no new device, so the service
sees one device however many rotates run. The old link keeps its session for the 30 s of the drain.

The socket answers an HTTP/1.0 request with JSON. The gate is the mode 0600 of the socket and the user
of the peer: the user of the router, or root. A peer that is not allowed gets 403 and nothing changes.

| Request | Body |
| --- | --- |
| `GET /route/status` | none |
| `POST /route/alive` | `{}` or `{"guest":"b2"}`. The answer holds `alive` and `parts`. |
| `GET /route/events` | none; the answer is one JSON line for each event, with no end ("The events") |
| `GET /route/metrics` | none; the answer is the text format of Prometheus, not JSON |
| `POST /route/select` | `{"group": "egress", "member": "proxy"}`; `"member": null` or `"auto"` frees the group |
| `POST /route/rotate` | `{"member": "proxy"}` |
| `POST /route/reconnect` | `{"member": "proxy"}` |
| `PATCH /route/interval` | `{"seconds": 5}` |
| `POST /route/add-door` | the keys of a door: `{"listen": "tcp://127.0.0.1:0", "via": "egress"}` |
| `POST /route/remove-door` | `{"listen": "tcp://127.0.0.1:1081"}` |
| `POST /route/add-network` | `{"name": "lab", "spec": "direct"}` |
| `POST /route/remove-network` | `{"name": "lab"}` |
| `GET /route/guests` | none; the answer is `{"guests": [...]}`, the guests of `--status` |
| `POST /route/add-guest` | the keys of a guest: `{"wire": "unix:/run/b2.sock", "name": "b2", "net": "10.66.0.0/24", "via": "egress"}` |
| `POST /route/remove-guest` | `{"wire": "unix:/run/b2.sock"}` or `{"name": "b2"}` |
| `POST /route/set-guest` | `{"name": "b1", "set": {"via": "warp", "tailscale": null}}`; null takes the default |
| `POST /route/reload` | `{"config": "/etc/r.yml"}`, or `{}` for the file of the start. `note` of the answer says what changed |

A write answers with the status document of the new state. The answer comes when the change is done: a new link of a
network can need some seconds, 120 s at most. The change goes on when the caller leaves before.
A network that does not come up in this time gives 504, and the router is as it was. A change that is not done in
this time for another reason also gives 504: it goes on, and `--status` says the state.
A link for a network that a reload or `--remove-network` removes in the meantime is closed (409). An error answers `{"error": TEXT}` with
400 (a bad request, an unknown key of a door or a guest, a body of more than 64 KiB), 403 (the gate), 404 (an
unknown path, group, member, door, guest or network), 405 (a wrong method), 409 (no probe; a door that
listens there; a guest with that wire or name; a name that is taken; a network that a door, a guest, a group or an
optional network uses; a rotate of an optional network that is not up),
429 (a rotate too soon), 431 (a request head of more than 16 KiB), 502 (the network did not come up, the door could
not bind, or the wire of the guest did not open; the router stays as it was), 503 (the router starts or stops), 504 (no
result in 120 s) or 505 (a request that is not HTTP/1.0 or HTTP/1.1). The exit codes of the flags: 64 for 4xx except 429, 75 for 429, 69 when no router answers. A 502 for `--add-door` or `--add-guest` gives 64, also when a port is busy.

## Kernel mode

The key `kernel` makes the router write policy routing with rtnetlink (no `ip` program). It needs
`CAP_NET_ADMIN`. Without this capability, the start exits 69. If the global rp_filter is positive, one line names the affected WAN devices. At the end of the run, the router removes what it wrote.

```yaml
kernel:
  wans:
    - name: a            # letters, digits, - and _
      dev: tun0          # the interface of the WAN
      gateway: 10.0.0.1  # optional IPv4 next hop, or auto (the main table's default route by dev)
      weight: 2          # 1 to 256 in the aggregate route (default 1)
      table: 101         # optional (default 100 + position)
      mark: 1            # optional fwmark (default 1 + position)
    - name: b
      dev: tun1
  table: 200             # the aggregate table (default 200)
  mode: weighted         # weighted (default): each healthy WAN by weight; failover: the first healthy WAN
  carrier_mark: 51       # optional: `fwmark 51 lookup main` before the aggregate (warp tun --mark 51)
  priority: 1000         # the priority of the first rule (default 1000; after Tailscale's rules: see below)
  masquerade: true       # a masquerade on each WAN through nf_tables (default true)
  mss_clamp: true        # clamp the TCP MSS to the route MTU (default true)
  kill_switch: true      # an unreachable default route in the aggregate table (default true)
  rp_filter: true        # rp_filter 0 on each WAN (default true)
```

The plan has these rules, in this order of priority:

1. `lookup main suppress_prefixlength 0`: the routes of the local subnets win, and the default route of
   the main table does not.
2. `fwmark M lookup T` for each WAN: a marked packet leaves by its WAN.
3. `lookup AGGREGATE`: the other packets use the weighted multipath default route.

A change is made before the old state is broken: podnet writes the new routes with `NLM_F_REPLACE`, adds
the new rules, and then deletes the old rules that the new plan does not hold. There is no moment with no rule. With `kill_switch`, the aggregate table has an unreachable default route, so the traffic fails
when each WAN is down.

The guards on the wire (measured in network namespaces, T-120): a forwarded TCP SYN leaves a WAN with the
address of that WAN (`masquerade`), and its MSS is the route MTU of the WAN less 40 (`mss_clamp`: 1240 on a WAN
with the MTU 1280). podnet does not set `net.ipv4.ip_forward`; the host sets it.

The guards are IPv4 only: the rules, the routes, the kill switch and the table of nf_tables are of the family
IPv4, and the kernel keeps the rules of IPv6 apart. On a host with `net.ipv6.conf.all.forwarding` 1, the IPv6 of the
clients goes out by the IPv6 routes of the host, past the WANs and the kill switch. The first apply writes a
warning line then (T-347). Set `net.ipv6.conf.all.forwarding` to 0, or block the IPv6 of the clients.

### The carrier of a tunnel

A WAN that is a tunnel of this host (`podnet warp tun`) has a carrier: the sockets that carry the tunnel. The rule
`lookup AGGREGATE` takes them too, so the tunnel loops into itself and dies (measured: the MASQUE session ended 24 s
after `route` started; each reconnect went into `warp0`). Run the tunnel with `podnet warp tun --mark N` and give
`carrier_mark: N`: the plan then has `fwmark N lookup main` just before the aggregate rule, and the carrier leaves by
the host's own route. N must not be the mark of a WAN.

### Beside Tailscale

tailscaled writes four rules in each family: `5210 fwmark 0x80000/0xff0000 lookup main`, `5230 ... lookup
default`, `5250 ... unreachable` and `5270 lookup 52`. The packets of tailscaled (DERP, STUN, WireGuard) carry the
mark, and table 52 holds the routes to the peers of the tailnet. If the kernel rules come first, the rule `lookup
AGGREGATE` takes these packets: tailscaled's own traffic and each reply to a peer of the tailnet leave by a WAN
(GitHub #1005).

So when the file has no `priority`, the kernel rules start after Tailscale's rules when Tailscale is on the host:
after the last rule of Tailscale, at the next thousand (6000 for 5210-5270). Tailscale is on the host when the
kernel has one of its rules (its mark and mask, or `lookup 52`), or when the socket or the program of tailscaled
exists, so the start order of tailscaled and the router does not matter. A line names the choice:

```text
podnet: route  kernel  Tailscale is on this host (rules 5210-5270): the kernel rules start at 6000, after Tailscale's
```

With no Tailscale, the default stays 1000. `podnet route --config FILE --check` prints the first priority and a
warning when a given `priority` puts the kernel rules before a rule of Tailscale.

### The rules stay

Another program can delete the rules and the routes of the plan while the router runs. `systemd-networkd` does it
at each start (a boot, a restart, an upgrade of systemd) unless its `networkd.conf` has
`ManageForeignRoutingPolicyRules=no` and `ManageForeignRoutes=no`. With no rule, the packets go on to `lookup main`
and leave by the default route of the host, past the WANs and the kill switch.

The router listens to the rule and route messages of rtnetlink. When a rule of the plan or a route of its tables
goes away, it reads the kernel 150 ms later and writes again what is missing: the kill switch, the rules, and the
default route of each table (the aggregate with the WANs that the probe routes now). It also reads the kernel each 10
s, for a lost message. A line names what it wrote:

```text
podnet: route  kernel  rules 1000 1001 1002 deleted, routes of tables 100 200 deleted: wrote again kill switch, rule 1000, rule 1001, rule 1002, table 100, table 200
```

A WAN device that is made again gets its routes again. `podnet warp tun` restarted makes its TUN again with a new
ifindex; the kernel deletes the routes of the old device. The router also listens to the link messages: when the
device of a WAN comes or goes, it reads the kernel again and writes the routes for the new device. While the device
is absent or admin down, the WAN is out of the routes; the router keeps running. With no WAN, the kill switch holds
the aggregate table. A WAN is in the aggregate route only when its own table has its route. Thus a WAN that is up but
lost its address is out too: at the next check (10 s at most), or when its probe fails. A route that the kernel
refuses gets one line, and the router writes the other routes. It tries again at each check.

A router that ended with no stop (SIGKILL) leaves its rules. The next start takes them over. When the first priority
changed in the meantime (Tailscale, or `kernel.priority`), the start deletes the rules at the old priority: a full
block of the rules of its plan, with the same marks and tables. A line names them. A rule of another program stays,
and so do the rules of a router that runs: each router holds a lock in its network namespace. A router of
v0.4.0-beta.28 or before holds no lock: stop it before you start a newer one.

Run one router with a `kernel` section in each network namespace. The router holds a namespace lock
until it removes its rules and the table `podnet_router`. A second start exits 69 with reason
`in-use`. Stop the first router before you start the second. Stop older versions that lack this lock too.

On a host with systemd-networkd, still set the two keys above: the router restores its rules, but a packet that
leaves in the gap before it does goes by the default route of the host.

### Failover

`mode: failover` puts one WAN in the aggregate route: the first WAN of the file that takes flows, by the probe of
the `health` section; when none does, the first WAN that has a route (its device exists and is admin up). The order
of the file is the order of preference, and there is never a weighted split. The weighted mode with a tunnel and the
host's own uplink as WANs sends a share of the new flows out with the address of the host (measured with WARP and
`eth0`: 8 of 16 flows); failover sends them by the tunnel while it is healthy.

A flow keeps the WAN it started on. The table `podnet_router` gets three chains, and conntrack keeps the WAN of
each flow in its mark: `sticky_save` (postrouting) gives the first packet of a flow with no fwmark the mark of the
WAN that it leaves by (`oifname DEV meta mark 0 ct state new ct mark set M`); `sticky_in` (prerouting) and
`sticky_out` (a `route` chain of output) give each later packet of the flow the mark back (`meta mark 0 ct mark M
meta mark set M`), so the rule `fwmark M lookup T` sends it by its WAN, whatever the aggregate route holds now. A
packet with a fwmark (tailscaled's, the probe's) is not touched.

Know these limits before you use failover:

- A WAN whose device goes away or admin down leaves the aggregate route at once, on the link message. The router does
  not wait for `down_after` misses. A short restart of the tunnel device (`podnet warp tun` made again) sends the new
  flows by the next WAN, and conntrack keeps these flows on that WAN after the device comes back. When the second WAN must
  never carry the traffic of the clients, do not use failover: use one WAN with the kill switch.
- A failed probe takes a WAN out after `down_after` misses. One pass puts it back in `probation`, and failover
  gives it the aggregate route again at that pass. The kernel mode does not use the policy `protect` of the groups.
- With no `health` section, the kernel mode has no probe. The auto probe of a group does not cover the WANs. Then
  failover moves only when the device of a WAN goes away or admin down, loses its address, or loses its carrier. The keeper checks the routes when a WAN gains or loses an IPv4 address. When no WAN has a carrier,
  failover uses the first WAN with a route. Each WAN keeps its table for the probe.
- The keeper restores deleted rules and routes while a probe runs. It uses the result of the last complete round.

`gateway: auto` takes the next hop of a WAN from the default route of the main table by its device (a DHCP lease
writes it there) at each write of the route. A WAN with `auto` and no such route is left out of the routes, as a
WAN whose device is absent. This holds while the router runs. At the start, each device must exist and be admin
up, and each `auto` must find its route: else the start fails with exit 69 (for example `kernel: the device X is
down`), and nothing of the kernel mode stays.

```yaml
kernel:
  mode: failover
  wans:
    - name: warp
      dev: warp0
    - name: uplink
      dev: eth0
      gateway: auto
health:
  target: 1.1.1.1:443
  interval: 4
  timeout: 3
  down_after: 3
  up_after: 2
  cooldown: 5
```

### The probe of the WANs

With a `health` section, podnet probes each WAN each `interval`: one TCP connect to `health.target` with the
fwmark of the WAN, so the probe uses the table of that WAN, not the aggregate route. A WAN whose link is up but
whose session gives no answer (a TUN of `warp tun` with a dead session) fails its probe. The steps are the
steps of a member of a group: `down_after` misses in a row take a WAN out of the aggregate route, and one pass
puts it back in `probation`. A probe that times out is a miss. When each WAN fails in the same round, the fault
is the host or the target, and no WAN goes out. When no WAN takes flows, the route holds each WAN, and the
link state and the kill switch decide. A line names each change:

```text
podnet: route  kernel  WANs: a up, b down; the aggregate route holds a
```

The kernel mode probes IPv4 only. The file check refuses an IPv6 address in `health.target` (exit 78).
The start looks up a name once before it writes the routes. If the lookup gives no IPv4 address, the start
exits 69. Give an IPv4 address to skip DNS.

`podnet route --config FILE --export mwan-json` prints the WANs of the kernel section in the JSON form
of the mwan director (`wans` and `clients`) and runs nothing. It exits 78 when the file has no kernel
section.

## Start, ready and stop

The start runs in a fixed order, binds each listener before its ready signals, and undoes each step at a failure;
the clean stop joins each task before it removes the ready file. A socket path follows the rule of v0.4.0-beta.27. [route-lifecycle.md](route-lifecycle.md) gives the rules, the ready file (`--ready-file`),
`--start-timeout`, `--check-bind` and `NOTIFY_SOCKET`.

## Background and autostart

`--detach --name NAME` runs the router as an instance (see [background.md](background.md)).
`podnet autostart add NAME -- route --config FILE` starts it at boot.
