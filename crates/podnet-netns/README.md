# podnet-netns

`podnet-netns` runs a program with all its network traffic sent through an
upstream: a SOCKS5 proxy, an HTTP `CONNECT` proxy, a chain of proxies, or a
tailnet through `tailscaled`. It does not use `LD_PRELOAD`. The kernel enforces
the redirection, so static binaries, Go binaries and programs that do not use
libc `connect(3)` get the same treatment.

`podnet-netns` is a library. `podnet pod` is its command line.

```sh
podnet pod -x socks5://127.0.0.1:1080 -- curl https://example.com
podnet pod -x socks5://unix:/run/proxy.sock -- ./static-binary
podnet pod -x socks5://hop1:1080 -x socks5://hop2:1080 -- ssh host
podnet pod -x tailscale:/run/tailscale/tailscaled.sock -- curl http://100.64.0.5/
podnet pod doctor --json
```

## Options

| Option | Function |
| --- | --- |
| `-x, --proxy SPEC` | An upstream. Repeat it to make a chain. Forms: `socks5://[user:pass@]host:port`, `http://[user:pass@]host:port`, `https://[user:pass@]host[:port]` (TLS to the proxy with the trust of `upstream::set_proxy_tls`, then `CONNECT`; port 443 by default), `socks5://unix:/path`, `http://unix:/path`, `tailscale:/path/to/tailscaled.sock`. Default: `$ALL_PROXY`, `$HTTPS_PROXY` or `$HTTP_PROXY`. A SOCKS5 user or password longer than 255 bytes is an error (the limit of RFC 1929). A SOCKS5 target name longer than 255 bytes is refused. |
| `-r, --rule SPEC` | A route for some destinations: `domain:NAME=PROXY`, `domain:.NAME=PROXY` (the name and each name under it) `cidr:ADDR/PREFIX=PROXY` (IPv4 or IPv6) or `cidr:@FILE=PROXY` (one prefix on each line of FILE; `#` starts a comment), `port:N=PROXY` or `port:N-M=PROXY` (these ports of each host), or `tcp:HOST:PORT=PROXY` (one host and one port: a name, an IPv4 address or `[IPv6]`). A rule of a port matches a TCP connect only: a datagram has no port for the rules. `tcp:127.0.0.1:5432=PROXY` with `--loopback-rules` sends that port of the loopback to PROXY. PROXY can be `direct` (TCP from podnet-netns, no proxy). PROXY can be `reject` or `block` (the words of the WARP rules): the pod refuses the flow. With `seccomp`, `connect` fails with `ECONNREFUSED` and a datagram send with `EACCES`. With `netns`, the program gets a RST, and the pod drops a datagram. `--serve` answers SOCKS5 reply `0x02` or HTTP 403. A TCP connect to `127.0.0.0/8` with `seccomp` does not read the rules, unless `--loopback-rules` is given. `-v` prints each refusal with the count. The first rule that matches is used. |
| `--default-action ACTION` | `allow` (default) or `reject`: what the pod does with a target that no rule matches. `reject` refuses it as a `reject` rule does: with `seccomp`, `connect` fails with `ECONNREFUSED` and a datagram send with `EACCES`; with `netns`, the program gets a RST, and the pod drops a datagram. The rule name of the refusal is `default`. |
| `--loopback-rules` | The seccomp backend applies the rules to a TCP connect to `127.0.0.0/8` and `::1`. By default such a connect goes direct and reads no rule. A loopback target that a rule (or `--default-action reject`) refuses gets `ECONNREFUSED`; an allowed one goes direct, to a listener of the program or of the host. The flow log names the rule. The netns backend does not use it: its loopback is the loopback of the namespace (T-231). |
| `--flow-log FILE` | Append one JSON line to `FILE` (mode 0600) for each decision: `time`, `event` (`dial`), `flow`, `proto` (`tcp` or `udp`), `target`, `rule` (the rule text, `default` or `loopback`), `chain` and `verdict` (`allow`, `direct` or `reject`). A UDP socket gets one line for each destination. Each relayed TCP flow also gets a line at its close (`event` `close`, `bytes_out` from the program, `bytes_in` to the program). With `seccomp`, the pod then relays each TCP flow: the program does not get the socket of the upstream. `-v` stays the log for humans. |
| `--learn FILE` | Write each destination of the run to `FILE` at the exit of the program: one line `PROTO TARGET` (`tcp` or `udp`) for each destination. A flow that a rule refuses goes through the `-x` chain, so the run sees each destination. A TCP connect to `127.0.0.0/8` with `seccomp` is not recorded. |
| `--fail-on-violation FILE` | Read a file of `--learn`. The pod refuses each destination that is not in `FILE`, as a `reject` rule does (the rule name is `not-learned`). A destination of `FILE` that a rule refuses is also a violation. At the exit of the program, the pod writes each violation on stderr. When the program exits 0 and a violation occurred, the exit status is 4. A bad line in `FILE` is a usage error (exit 64). Not with `--serve`. |
| `--flow-budget N` | Seccomp backend: the most sockets of the program that the pod tracks at one time (64 to 1048576). A `socket` call above it gets `EMFILE`. The default comes from `RLIMIT_NOFILE`: the supervisor raises its soft limit to the hard limit after the start of the program (the program keeps its limit), takes 64 descriptors as a reserve and two descriptors for each socket, and stops at 65536. `pod doctor` shows the default. A budget above the default gives a warning. The netns backend does not use it. |
| `--map NAME=ADDR` | Resolve `NAME` to `ADDR`, with no upstream. |
| `--ca-file FILE` | The only TLS roots (PEM) for the certificate of an `https://` upstream (`upstream::set_ca_file`). Roots that cannot be used exit 78 before the program starts. |
| `--backend NAME` | `auto` (default), `netns`, `netns-kernel` or `seccomp`. `auto` never takes `netns-kernel`. |
| `--prefer-udp` | With `auto`: `seccomp` first when it works. `podnet warp run` sets it. |
| `--host-gateway` | Netns backend: a TCP connect to the gateway of the pod (`10.66.255.254`) and a port goes to `127.0.0.1` and that port on the host, and a UDP datagram to the gateway (not port 53) goes from a UDP socket of the host. Off by default: the connect gets a RST, and the datagram is dropped. |
| `--session DIR` | Seccomp backend: the pods of DIR share the inbound listeners (`DIR/inbound`, unless `--inbound-dir`) and the fake DNS table (`DIR/dns`, one line `ADDRESS NAME` for each fake address, under `flock`). A name thus gets the same address in each pod of DIR. The netns backend does not use it. `podnet warp exec --detach` and `--join` set it. |
| `--name-backend` | Write one line on stderr that names the backend that runs (also after `auto`), its limits and the reason of the choice (`Choice: ...`). `podnet warp exec` and `podnet warp shell` set it. `PODNET_NETNS_QUIET` (`podnet -q`) removes the line. |
| `--keep-proxy-env` | Keep `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY` and their lower-case forms for the program. By default the program does not get them: the pod is its egress, and a program that used them would send to a host proxy that it cannot reach. |
| `--allow-raw icmp` | Seccomp backend: a raw socket of `AF_INET` or `AF_INET6` goes to the kernel. By default the kernel filter refuses it with `EPERM`. A packet socket (`AF_PACKET`, `AF_XDP`, `SOCK_PACKET`) gets `EPERM` in each case, and a ping socket is emulated in each case (T-334, T-350). |
| `--inbound-dir DIR` | Seccomp backend only: where a port that the program listens on becomes a unix socket (`DIR/<port>.sock`). The default is `$XDG_RUNTIME_DIR/podnet-netns-inbound` when that directory is of the user, else `$TMPDIR/podnet-netns-inbound-<uid>`. A new directory gets mode 0700. A directory of another user, a symbolic link, or a directory that the group or others can write is refused (exit 3). With `--backend netns` it is a usage error (exit 64); when `auto` picks netns, a warning says that it is not used. |
| `--serve LISTEN` | Serve SOCKS5, HTTP `CONNECT` and UDP ASSOCIATE on `unix:/path` or `tcp://host:port`, through the `-x` chain. The door is `door::Door` over the rules and the chain. It serves at most 1024 live clients. A plain `http://` request gets 405 and BIND gets `0x07`. |
| `--early-reply` | With `--serve`: answer a SOCKS5 or HTTP CONNECT that the rules take before the dial (T-237). The door holds the first 64 KiB of the client, and sends the SOCKS5 greeting and request to a hop without a user in one write. A dial that fails then closes the connection: the client gets no error code. The flow log has a `refused` line with the target and the upstream code. Off by default. |
| `-v, --verbose` | Log each flow. With `seccomp`, also log each socket that the pod makes as a socket pair and each `setsockopt` that the pod answers. |

The pod counts each refused `socket` call of the seccomp backend by class:
`table full` (the flow budget), `socketpair failed` (the descriptor limit of
the supervisor) and `other` (a handler failed: `EIO`, or `ECONNREFUSED` for
`connect`). At the exit of the program, the pod writes one line with the
counts on stderr when a call was refused. `-v` writes one line for each
refusal.

`podnet pod doctor` prints what the host permits. The exit status is 3 when no
backend can run. The seccomp probe runs in a child process. It sets
`no_new_privs` before it installs its filter, as the backend does: an
unprivileged process cannot install the filter without it.

The row `netfilter in a namespace` is the probe of the `netns-kernel` backend
(T-152, T-153). In a child process, in a new user and network namespace,
the probe adds an nftables table, a `nat` chain of the output hook and the
rule `tcp dport 80 redirect to :9999` through nfnetlink. Then it reads
`SO_ORIGINAL_DST` of a redirected loopback connection and finds the
conntrack entry of a UDP datagram through ctnetlink. The row names the
first step that fails, with its error. `pod doctor` prints the verdict of the
backend, and `--json` has `backend_netns_kernel`.

## The `netns-kernel` backend

`--backend netns-kernel` is the `netns` backend with the netfilter of its
own namespace as the data plane. `auto` does not take it. The child makes
the namespace, brings `lo` up, adds the route `local default dev lo` (each
IPv4 address is local, so `connect` passes the route lookup), installs one
`nat` chain of the output hook, and makes three listeners on `lo`: TCP, UDP
and DNS. The rules (source: `src/nfrules.rs`):

1. `udp dport 53 redirect to :DNS`
2. `ip daddr != 127.0.0.0/8 tcp redirect to :TCP`
3. `ip daddr != 127.0.0.0/8 udp redirect to :UDP`

The child sends the listeners and its netfilter socket to the parent over
the `SCM_RIGHTS` pair, then starts the program (under the reaper, as in
`netns`). The parent serves each TCP connection (`SO_ORIGINAL_DST` gives
the target; `connect_upstream_async` and the rules dial the upstream), each
DNS query (the fake-IP pool of the pod) and each UDP flow (one flow for
each client address; the conntrack entry of the client gives the original
destination, and a reply leaves from the redirect port, which conntrack
turns into the address that the program sent to). Limits: IPv4 only;
a destination on `127.0.0.0/8` stays in the pod; `--host-gateway`,
`--inbound-dir` and `--session` do not apply; a ping of another address is
answered by the pod (ICMP cannot be redirected), and `ping_group_range` of
the namespace is the mapped group. The backend needs the same host as
`netns`: a user namespace and, in it, `nf_tables`, `nf_nat` and conntrack.
Test: `cargo test --test pod_netns_kernel`.

The rows `hold netns` and `hold seccomp`, and the object `hold` of
`--json`, give the hold of each backend on this host (T-230). The object
has `netns` and `seccomp`, each with `level` and `not_held` (a list of
names):

| Level | Meaning |
| --- | --- |
| `enforced` | The kernel keeps the program in the network namespace of the pod (netns). |
| `advisory` | The supervisor holds the `AF_INET` and `AF_INET6` sockets of the kinds stream and datagram (seccomp). Each other socket goes to the kernel. |
| `none` | The backend cannot run here. |

`not_held` of seccomp: unix, netlink and vsock sockets, raw sockets of
`AF_INET` and `AF_INET6` under `--allow-raw icmp` (they need `CAP_NET_RAW`;
a packet socket gets `EPERM` in each case), loopback TCP (`127.0.0.0/8`), and the
descriptors that the program inherits. `not_held` of netns: the unix sockets
of the file system and the descriptors that the program inherits.

The row `read program memory` is the read of `/proc/<pid>/mem` of a child.
The seccomp backend reads the address of each `connect` there. When the
read fails, `hold seccomp` is `none`, and a pod with the seccomp backend
stops at its start with exit status 3 (T-231).

## The life of the pod

`podnet pod` gives the exit code of its program at the exit of the program.
A process that the program starts (a daemon) keeps the network of the pod:

* The pod runs in a back process. The front process returns the exit code
  of the program, and the back stays while a process of the pod lives.
* `netns`: the first process of the namespace is a reaper
  (`PR_SET_CHILD_SUBREAPER`). It starts the program and reaps each orphan.
  The router ends when the reaper has no child.
* `seccomp`: the supervisor is the reaper. It ends when no task uses the
  filter, or when it has no child.
* When no other process lives, the pod ends as before, and the front
  returns after the relays finish.
* After the exit of the program, the back puts `/dev/null` on its standard
  input and output. With `-v`, it keeps its standard error when that is a
  terminal or a file.
* `podnet warp run` runs the pod on a thread: there the pod ends with its
  program.

## Backends

`--backend auto` uses `netns` when the host permits `unshare` and a TUN or a veth pair in the namespace, else `seccomp`.
With the `seccomp` backend, a TCP connect to `127.0.0.0/8` does not go to
the proxy: it goes to a listener of the program itself (its inbound
socket) when there is one, else to TCP on the host.

### netns

* The child calls `unshare(CLONE_NEWUSER | CLONE_NEWNET)` (or
  `CLONE_NEWNET` with privileges). The parent writes the uid and gid maps.
* When the namespace cannot open `/dev/net/tun`, the child makes a veth pair
  instead (T-174): `eth0` gets the address and the route of the TUN, and an
  `AF_PACKET` socket on the other end (`wire0`) carries the frames. The
  parent answers ARP for the gateway and gives the IP packets to the same
  stack. The offloads of `eth0` (checksum, TSO, GSO) are off. `-v` prints
  `the wire of the namespace is a veth pair`. `pod doctor` has the row
  `veth wire (no TUN)`. `PODNET_NETNS_TEST_VETH=1` makes the veth wire also
  where the TUN opens (a test hook). The setup of the pair, the packet
  socket, the ARP answer and the frames are `pod_hold::netns` of
  PodUtils/podcrates (`open_wire`, `create_veth`, `take_frame`,
  `frame_for`, `Wire`).
* The child brings up `lo` and makes a TUN device with `ioctl` calls (not with
  `ip`), then gives the TUN descriptor to the parent with `SCM_RIGHTS`.
* The parent runs the stack of `pod-netstack` on the wire (the TUN or the
  veth pair). A pump reads each packet of the program before the stack. The
  stack answers for each destination address (`any_ip`), and a listener on
  any address of the destination port accepts each connection: the
  `local_addr` of the stream is the target. For each SYN of the program,
  the pump dials the upstream first, in a task. When the dial succeeds, it
  gives the SYN to the stack, which accepts the connection, and a task
  copies the bytes. When the dial fails (a dead
  proxy, a 407 of the proxy), the program gets a RST, and its `connect()`
  fails with `ECONNREFUSED`. The program cannot read the HTTP status of the
  proxy; `-v` prints it. A new SYN past the budget (4096 connections:
  held, dialed and open) waits: the program sends it again. The hold of each
  SYN (`pod_hold::syn_hold`), the parse of a SYN and the RST
  (`pod_hold::packet`) are of PodUtils/podcrates; the dial, the rules, the
  flow log and the copy of a flow are podnet's.
* The parent answers each UDP query to port 53, to any resolver address, from
  the fake-IP pool. The answer comes from the address that the program sent
  the query to.

* The parent takes each other UDP datagram of the program before the stack
  (T-111). Each flow (source, source port, destination, destination port)
  has its own task, so two flows to one port stay apart. The task sends the
  datagrams to the first proxy of the chain of the destination: in the
  stream of the proxy (SOCKS5 command `0x83`) for a proxy on a unix socket,
  else with `UDP ASSOCIATE`. A `direct` rule sends them from a UDP socket
  of the host. A fake address goes to the proxy as its name. Each reply
  comes from the address that the program sent to.
* A flow with no datagram for 60 seconds ends. The table holds 256 flows;
  a new flow above that ends the flow that was idle longest.
* Each flow has a queue of 64 datagrams. When the queue is full, the
  parent stops the read of the TUN until the queue has room: the kernel of
  the pod then counts the loss. A full queue does not end the flow.
* A datagram of the program that is larger than 1472 bytes (the TUN MTU of
  1500 less the 20-byte IPv4 header and the 8-byte UDP header) arrives as
  IPv4 fragments. The backend reassembles them before it makes the flow, so
  the datagram goes through whole, up to the UDP payload limit of 65507
  bytes. A larger reply goes to the program as fragments. An overlapping or
  incomplete set is dropped after 30 seconds. A carrier that wraps the
  datagram in its own header carries fewer bytes: the SOCKS5 UDP header
  takes at least 10 more.

Needs: unprivileged user namespaces, and `/dev/net/tun` or a veth pair. This backend carries
TCP and UDP. No backend of the pod carries ICMP (`ping`) to the internet. The `seccomp` backend answers an echo to the
gateway of the pod (see below).

A listener of the program (for example `podnet connect -L tcp://127.0.0.1:8080`)
is in the network namespace of the pod: a process outside the pod does not
see it. Use a unix socket for it (`-L unix:///path`).

### seccomp

* A helper thread sets `no_new_privs`, installs a `SECCOMP_RET_USER_NOTIF`
  filter, and forks the child. Thus the supervisor threads have no filter.
* The filter stops: `socket`, `connect`, `bind`, `listen`, `accept`, `accept4`,
  `sendto`, `sendmsg`, `sendmmsg`, `recvfrom`, `recvmsg`, `recvmmsg`, `setsockopt`,
  `getsockopt`, `getsockname`, `getpeername`, `close`, `shutdown`, `io_uring_setup`,
  `io_uring_enter`, `io_uring_register`. A system call of a foreign ABI (i386 or x32 on x86_64)
  gets `ENOSYS`.
* `socket(AF_INET | AF_INET6)` gets one end of a socketpair, installed with
  `SECCOMP_IOCTL_NOTIF_ADDFD`. Thus `poll` and `epoll` work on a real
  descriptor, and `read` and `write` of a TCP socket go on the socketpair.
  The UDP path is below.
* The supervisor keeps one entry for each socket of the program. The key is
  the inode of the socket (`/proc/<pid>/fd/<n>` gives `socket:[INODE]`), so a
  copy made by `fork`, `dup`, `dup2`, `dup3` or `fcntl(F_DUPFD)` finds the
  entry. A `close` removes the entry only when no other descriptor of the pod
  refers to the socket. A sweep removes the entries of sockets that closed
  with no `close` call (the exit of a process, `close_range`).
* `connect` is answered after the supervisor dials the upstream. The dial
  runs in its own task: the caller waits, and the other system calls of the
  program get their answers during the dial. A second `connect` of the same
  socket during the dial waits for the same dial. A `close` of the socket
  during the dial gives `ECONNABORTED` to the waiting `connect`. When no
  caller waits at the end of the dial (a signal, or the exit of the caller),
  the supervisor drops the connection. The
  supervisor reads the address from `/proc/<pid>/mem` of the calling task. It
  opens that file again for each notification, and it checks the notification
  with `SECCOMP_IOCTL_NOTIF_ID_VALID` after the open. A connect that fails
  gives `ECONNREFUSED`, and `getsockopt(SO_ERROR)` then gives 0, as the
  kernel does.
* A `connect` of a nonblocking socket gives `EINPROGRESS` at once, and the
  dial goes on (T-223). A second nonblocking `connect` during the dial gives
  `EALREADY`. The socketpair is writable before the dial ends, so `poll`
  does not wait: `getsockopt(SO_ERROR)` during the dial waits for the end of
  the dial. It gives 0 or `ECONNREFUSED` one time, and 0 after that. A
  `read` or `write` after a failed nonblocking dial does not give the error.
* When the host refuses writes to the memory of the program, the supervisor
  cannot write the value of `SO_ERROR`. Then a `connect` of a nonblocking
  socket waits for the end of the dial, as a blocking `connect` does, and
  gives 0 or `ECONNREFUSED` (issue 610). Before, it gave `EINPROGRESS`,
  `SO_ERROR` gave 0, and the program waited for bytes that did not come.
* `bind` of a TCP socket keeps the address, with an ephemeral port for
  port 0; a second `bind` gives `EINVAL`. `listen` with no `bind` binds the
  unspecified address and an ephemeral port. `shutdown` of a TCP socket
  with no connection gives `ENOTCONN` (T-223).
* `bind`, `listen` and `accept` make a unix listener in `--inbound-dir`. The
  listener fd of the program is readable while a connection waits, so
  `poll`, `select` and `epoll` wake for it. A non-blocking `accept` with no
  connection gets `EAGAIN`; a blocking `accept` waits without stopping the
  other system calls of the program. The peer address of an accepted
  connection is not known (the client is a unix socket). The program gets
  the accepted unix stream itself: the kernel moves the bytes, and the
  supervisor starts no relay (T-150). `-v` prints one line for each accept.
* UDP to port 53 is answered from the fake-IP pool. Other UDP goes through
  SOCKS5 UDP ASSOCIATE. `sendmmsg` sends all messages when the supervisor can
  write `msg_len` into the child. Else it sends one message and returns 1.
  glibc does not send the other messages, so the seccomp backend adds
  `single-request` to `RES_OPTIONS` of the program: glibc then sends the A
  and the AAAA query in two calls (issue 113). A program that clears its
  environment loses this option.
* A TCP connect to port 53 is answered by the fake-IP pool too (DNS over
  TCP, RFC 7766; T-383). The `netns` backend does the same for port 53 of
  the gateway. When the pod cannot make an `AF_INET` UDP socket (`EPERM`,
  `EACCES` or `ENOSYS`: a seccomp filter of the host), the program has the
  same filter. The pod then adds `use-vc` to `RES_OPTIONS` of the program
  and prints one line: glibc sends each query over TCP. musl reads no
  `use-vc` and needs a UDP socket, so a musl program resolves no name there.
* The filter does not stop `write` and `writev`: a stop costs one
  notification for each write of each program. On a UDP socket, a reader
  task of the supervisor takes each datagram that the program writes on the
  socketpair, and the supervisor sends it to the address of `connect`, as
  `sendto` does (a query to port 53 gets its answer from the fake-IP pool).
  The `write` gives the length at once, so an error of the relay does not
  get to the program. A datagram written on a socket with no `connect` has
  no destination: the supervisor drops it, and the `write` gives no
  `EDESTADDRREQ`. `-v` prints one line for each dropped datagram.
* The entry of a UDP socket holds its relay: the relay socket or the control
  connection, and the tasks that read them. The drop of the entry stops the
  relay, and the supervisor closes its descriptors of the socket. A `close`
  of the last descriptor drops the entry, a sweep drops the entry of a
  socket that closed with no `close` call, and the end of the pod drops each
  entry.
* The supervisor checks each length that the program gives before it reads
  the memory of the program. A datagram that does not fit in one SOCKS5 UDP
  datagram of 65507 bytes (the header and the payload) gets `EMSGSIZE`, as
  the kernel gives for a datagram that is too large. A `msghdr` with more
  than 1024 iovecs also gets `EMSGSIZE`. A buffer that cannot be read gets
  `EFAULT`. A datagram to a name over 255 bytes (the limit of a SOCKS5
  name) gets `EINVAL`, and the pod writes one log line.
* `recvfrom`, `recvmsg` and `recvmmsg` on an unconnected UDP socket give the source
  address of the datagram, not the `AF_UNIX` address of the socketpair. The
  source is the address that the program sent to: the fake IP of a name
  also when the proxy answers from the address of the host, and the address
  of the resolver for a DNS answer. The supervisor reads the datagram from
  the socketpair and writes the data, the address and its length into the
  memory of the program. `MSG_PEEK`, `MSG_TRUNC` and `MSG_DONTWAIT` work. A
  blocking read waits without stopping the other system calls of the
  program. These reads stay direct: a read of a connected socket, a read of
  a socket that is not of the pod, `read`, and each read when
  the host refuses writes to the memory of the program. A `recvfrom` with
  no source buffer (`recv`, the usual read of a TCP program) does not go
  through the supervisor: the kernel runs it. Each other `recvfrom` and each
  `recvmsg` goes through the supervisor, also a read of a TCP socket, which
  the supervisor passes on at once.
* A connected UDP socket takes the datagrams of its peer only, as in the
  kernel. The supervisor compares the source of each datagram of the relay
  (after it maps a name to its fake IP) with the address of `connect`, and
  drops a datagram of another source before it gets to the socketpair.
* No ICMP error gets to a UDP socket of the program. The relay peers with
  the proxy, and the SOCKS5 UDP header has no ICMP field. Thus the program
  gets no `ECONNREFUSED` from a port-unreachable, no `EMSGSIZE` with the
  path MTU, and `IP_MTU` has no value. The error queue is always empty:
  `recvmsg` with `MSG_ERRQUEUE` on a UDP or ICMP socket gets `EAGAIN` from
  the supervisor (the kernel would read the socketpair). `pod doctor`
  prints this limit.
* `recvmmsg` is a series of `recvmsg` reads: each `mmsghdr` gets the real
  source and its `msg_len`. The call waits for the first message only, as
  with `MSG_WAITFORONE`, then takes each message that waits. The timeout
  is not used (the kernel also checks it only after a message).
* `socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP)` (a ping socket) and the
  `AF_INET6` socket with `IPPROTO_ICMPV6` get their own kind. The proxy
  carries no ICMP. The supervisor answers an echo request to the gateway of
  the pod, `10.66.255.254`, with an echo reply from that address. An echo
  to another destination gets `EACCES`, and each echo of an IPv6 socket
  gets `EACCES` (the pod has no IPv6 gateway). A message that is not an
  echo request gets `EINVAL`, as the kernel gives.
* With a proxy on a unix socket, UDP goes on the control connection first
  (SOCKS5 command `0x83`, "UDP in the stream"). The supervisor then needs no
  kernel UDP socket, and a host that refuses `AF_INET` sockets keeps UDP. A
  proxy that answers `0x07`, or closes, gets UDP ASSOCIATE.
* `io_uring` is refused with `EPERM`, because its operations do not go through
  the filter.
* A TCP socket keeps its entry in the supervisor after its `connect`
  (`src/sockopt.rs`). `setsockopt` gives 0 and the supervisor keeps the
  value; `getsockopt` gives the value that the program set (for example
  `TCP_NODELAY` and `TCP_KEEPIDLE`). `getpeername` gives the address and
  the port of the `connect` (a name keeps its fake address); a stream with
  no `connect` gives `ENOTCONN`. `getsockname` gives the bound address,
  else the unspecified address of the family with an ephemeral port.
* A UDP socket and an ICMP socket keep their options too. The values are
  echoes: `getsockopt` gives the value that the program set (for example
  `IP_TTL`), and SOCKS5 carries no IP option, so the value has no effect on
  the datagrams upstream. An option that the program did not set gives
  zeros: `IP_MTU` has no value.
* A UDP socket keeps the address of `bind`. Port 0 gets a stable port of
  the ephemeral range, and a second `bind` gets `EINVAL`. `getsockname`
  gives the bound address, else the unspecified address of the family: with
  an ephemeral port after a `connect` or a relayed datagram, with port 0
  before. `getpeername` gives the address of `connect`, else `ENOTCONN`.
  `connect` with `AF_UNSPEC` dissolves the association, as in the kernel:
  then `getpeername` gives `ENOTCONN`, `send` with no address gives
  `EDESTADDRREQ`, and `recvfrom` gives the source of each datagram again.
  No datagram arrives at a bound port: the relay carries only the answers to
  the datagrams that the socket sent. An ICMP socket keeps only the
  identifier of `bind` (its port), and its `getsockname` gives the
  unspecified address with that identifier.
* `getsockname` and `getpeername` give the logical address. The supervisor
  writes it into the child memory through `/proc/<pid>/mem`, else with
  `process_vm_writev`. As the kernel does, it writes at most the length that
  the caller gives, and it sets the length to the full size of the address. When the host refuses both, the calls fail with
  `EOPNOTSUPP` (not the `AF_UNIX` address of the socketpair), the pod prints
  a warning once, and `pod doctor` shows the row `write program memory` as
  `fail`. A QUIC client (`curl --http3`) then fails; `curl --http3` falls back
  to HTTP/2. A program that reads its own address can crash: for example a
  Go program with a type assertion on `LocalAddr()`. Use `--backend netns`
  where the host permits it. No other way gives the address to the program
  without a write to its memory. Exception (T-456): a TCP socket. On such a
  host, `socket` gives the program a TCP socket of the kernel. The kernel
  answers each call before the `connect` (a socket option such as
  `IPV6_V6ONLY`, which .NET reads, and `bind`). A `connect` to a loopback
  address goes to the kernel, and the names stay true. Any other `connect`
  puts the socket pair of the pod in place of the socket, and the names fail
  as above. A host with no IPv6 refuses an `AF_INET6` socket of the kernel;
  then the program gets the socket pair (for .NET, set
  `DOTNET_SYSTEM_NET_DISABLEIPV6=1` on such a host).
* An errno of the supervisor is a failure of the system call (-1 and the
  errno), for example `EPERM` for `io_uring_setup`.
* After the child exits, the supervisor waits up to 3 seconds for the relays
  to finish.

Needs: seccomp with `SECCOMP_RET_USER_NOTIF` and `SECCOMP_ADDFD_FLAG_SEND` (Linux 5.14 or newer). The core of this backend (the filter, the receive, the memory of the program, the reply, the table of the sockets and the dial state of a held `connect`) is the crate `pod-hold` of PodUtils/podcrates.

### UDP in the stream (SOCKS5 command `0x83`)

The request is a SOCKS5 request with the command `0x83` and the address
`0.0.0.0:0`. The reply is a SOCKS5 reply. After a reply of `0x00`, each
datagram in each direction is one frame on the same connection:

| Bytes | Field |
| --- | --- |
| 2 | The length of the datagram, big endian |
| N | A SOCKS5 UDP datagram (RFC 1928, section 7): header and payload |

The association ends when the connection closes. `podnet warp proxy` and
`podnet pod --serve` serve the command. A server that does not know it
answers `0x07`.

## DNS

Both backends answer A queries from the pool `198.18.0.0/15`. The same name
always gets the same address. Names match with no case, and with no
trailing dot: `Example.COM` and `example.com.` get the address of
`example.com`. The pool has 131072 addresses, and it gives each address
once: a pod that asks for more names gets `SERVFAIL` for each new name (the
names that have an address keep it). A reused address would send the flows
of an older name to the newer name. With the `seccomp` backend, AAAA queries get
an address of the ULA prefix `fd63:6672:7300::/96` that holds the same pool
address, so `getaddrinfo(AF_INET6)` works. The `netns` backend (IPv4 only)
answers AAAA with no address. When the program connects to a pool address
of either family, the upstream gets the name (SOCKS5 `ATYP=3`, or the
`CONNECT` host), so the upstream resolves it. A name of `--map` gets no
AAAA answer. `--map` names match with no case too.

## Library

```rust
// Run the command line in this process. Return the exit status.
let status = podnet_netns::main_with_args(&["-x".into(), "socks5://127.0.0.1:1080".into(),
                                         "--".into(), "curl".into(), "https://example.com".into()]);
```

The public modules are also used alone:

| Module | Contents |
| --- | --- |
| `upstream` | Proxy specs, rules, SOCKS5 and HTTP `CONNECT` clients, chains, UDP ASSOCIATE. |
| `socks` | The server side of SOCKS5 and HTTP `CONNECT`. |
| `door` | The front door over a `pod_core::Dial` (T-061): the listener, the request deadline, the cap of clients, users, UDP ASSOCIATE over the datagrams of the dialer, and the hooks `Extension` and `on_error`. `pod --serve`, `net proxy`, `net tailscale` and `route` use it. |
| `dns` | DNS query and answer encoding. |
| `listen` | `unix:/path` and `tcp://host:port` listen addresses. |
| `tailscale` | A dialer for the `ts-dial` endpoint of the `tailscaled` LocalAPI, and a SOCKS5 front door for it. |

## Tests

The tests of the pod backends are in `tests/pod_seccomp/` and in the
`tests/pod_*.rs` files of the workspace root (`podnet pod` end to end), and in
`crates/podnet-netns/tests/` (the raw IP pod and the veth wire). The seccomp
tests compile small C programs (static and dynamic) and run them with both
backends. A backend that the host does not permit is skipped. Each test
program has a 10-second alarm, so a lost reply fails the test.

`tests/pod_seccomp_diff.rs` (a test of the workspace root) runs one series
of socket calls on the host kernel and in a seccomp pod, and compares the
result or the errno of each call and the form of each address. A
difference fails the test, except a known difference that names its entry
of the record.

## DNS of the program (netns backend)

The netns backend gives the program a private `/etc/resolv.conf` with
`nameserver 10.66.255.254` (the gateway of the TUN, where the pod answers
DNS): a bind mount in a mount namespace of the program, so the file of the
host stays as it is. The resolver of the host (for example `127.0.0.53`) is
on the loopback of the host, which the namespace of the program does not
have. When the mount fails, a warning says so and the program keeps the file
of the host. The seccomp backend reads the DNS packets of the program
itself, with any resolver file.
