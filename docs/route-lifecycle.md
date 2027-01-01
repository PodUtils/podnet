# The start, the ready signals and the stop of `podnet route`

This page belongs to [router.md](router.md). [exit-codes.md](exit-codes.md), "The start of `podnet route`", has the
line of a start that fails and its codes.

## The order of the start

The router reads the file once and checks it (a fault is 78). The specs that a failure line hides and the config come
from the same text, so a FIFO or a file that changes gives one config. With `--detach`, the parent does not read the
file: only the child reads it, once. Then the start runs its steps in this order. A failure
at a step undoes each step before it: the tasks stop and the router waits for them, the listeners close, and the
kernel mode goes.

1. The ready file (`--ready-file`), when the command has one: see "The ready file". A path that is not good fails the
   start with 78. If the process identity is incomplete, the start exits 69 before it binds a listener.
   `--check-bind` checks the same identity.
2. The published listeners of each guest, all or none.
3. Each network. They come up at the same time; when more than one fails, the line names the first one by name. An
   optional network ([router.md](router.md), "Optional networks") starts here and goes on in the background: the start
   does not wait for it, and a stop ends its try. A start that registers a WARP device beside a network that
   failed, or at a stop, goes on until the device is saved (3 s at most): a restart then registers no second device.
4. The doors and their DNS doors (UDP and TCP), the guest wires and the control socket. Each pump starts; the start
   waits until each one serves its wire and its published listeners. A door or a pump that fails or panics before
   the commit fails the start. The control socket is bound here and serves after the commit: a client waits in its
   listen queue until then.
5. The kernel mode.
6. The commit point, then the rename of the ready file, then the ready document of `--detach` and `--name`, then
   `READY=1` to the service manager when `NOTIFY_SOCKET` is set. The ready file needs a whole identity of the
   process.

A unix socket path (a wire, a door, the control socket) has one rule: a socket file is stale only when a connect gives
`ECONNREFUSED` and no process has it bound; it goes. Each other answer counts as in use (69, reason `in-use`), also a
refused permission: the line names it. A file of another kind stays and fails the start (64, reason `not-a-socket`).
`--replace` (with `--detach`) also takes a socket in use. A socket file stays after the router ends; the next start
removes it. The rule is the same for a guest wire, which is a socket of packets: the probe does not take the place of
the guest. Of two starts on one stale path, one gets it. To change a router, stop the old router and wait for its
process to end first.

The commit point is one state of the router: pending, then committed or abandoned, with one atomic change under one
lock. The writer of the ready file writes and syncs its new file. Then, under that lock, it checks that no door and no
pump reported a failure, that no stop signal came and that the deadline did not pass, and only then changes the state
to committed. It renames the file only when it made that change; else it removes its new file. Nothing
else renames the file. A stop signal, the deadline, a failure of a door or a pump and the end of the start change the
state to abandoned, under the same lock; a timer does it at the deadline, so a writer that comes back late always
loses. Then the start reads only the state: committed, it waits for the rename and the router is ready;
abandoned, the start fails, and no ready file was renamed. With no ready file, the start makes the change itself.
"Ready" means that the start passed the commit point. A failure of a door or a pump after it ends the router that
runs: its stop removes the ready file, and the command exits with the code of that failure. The first cause wins:
when a stop signal abandoned the start, a failure of a task after it does not change the exit (0). A writer that
passed its checks under the lock made the commit before a stop or the deadline that comes later: the router is ready,
and that stop is a stop of the router that runs (the ready file goes, exit 0). A start that ends after
the commit point and before the router runs (its task is dropped) waits for the rename on a thread of its own, then
removes the ready file.

`--start-timeout SECONDS` sets one deadline. It starts after the file is read and checked: the time to read the file
is not in it. A start that is not done then undoes each step and exits 75 with the stage that waited. A late start or
a stop signal before the commit point leaves no ready file. A stop signal at each step of the start (also while a
network comes up and while the start waits for the pumps) ends it at once: the steps are undone, and the exit is 0
with no line. The write of the ready file (the file, its `sync` and its rename) runs on a thread of its own. A
write that has not passed the commit point at the deadline fails the start (75, stage `ready`), and a stop signal
ends it (exit 0); the thread then does not rename its file. A watchdog thread bounds the process. It fires at the first of the deadline + 2 s and a stop signal + 2 s: when the
start is not done then (a write or a rename that does not end, the kernel mode, a check of a path), the process ends.
The exit is 0 when a stop signal came before the watchdog fired; else the watchdog prints the line of the start
failure and the exit is 75. The watchdog needs no runtime: SIGTERM and SIGINT write to a pipe that it reads, and keep the time of the first stop.
The router installs the watchdog action before the signal streams. A stop before the start of the
watchdog thread counts from the time of the signal.
It writes the line directly to a pipe, socket or terminal. For a regular file a helper thread writes the line.
The watchdog waits at most 100 ms for the helper. A slow file can miss the line.
An exit of the watchdog is the same as a SIGKILL for the ready file, the kernel mode and the socket
files. They stay, and the next start takes the stale sockets over. `--start-timeout` takes 1 to 86400 seconds; another value exits 64. A deadline that ends after the commit changes nothing. Without the flag, the start has no limit, except for the tries after another key of WARP (below). With `--detach`, the first of
`--start-timeout` (exit 75) and `--ready-timeout` (exit 124, from the start of the command) ends the start, and the
parent waits for its child to end.

WARP's side shows at times another key than the pinned one. A network that the router needs (not `optional`) then
comes up again after a pause (1 s, then up to 15 s), until `--start-timeout`, or for 60 s without the flag. Each try
checks the key: podnet opens no session with another key. When the key stays wrong, the start ends at the limit with
exit 69 and the last cause. A certificate of a middlebox does not change with time, so it ends the start at once, as
does a failure of another network.

## The ready file

`--ready-file FILE` writes the ready document (mode 0600) at the commit. The router writes it again when a peer of
a wire comes or goes, after each change of the control socket, after each change of an optional network (`tries` alone writes nothing), and when
the health of a network changes (a pass each 5 s).

The rules of the path:

* FILE is not the config file, not a file in the run directory of the instances (`podnet ps`), not a file in a state
  directory of the router (the `state_dir` of the file, else the state directory of podnet when a network keeps a
  state there or a door has a quota), and not the path of a unix wire, of a door or of the control socket (78).
* The directory of FILE must be there (78: no such directory, or not a directory). A directory that the router
  cannot read (a permission fault, an I/O fault) fails the start with 69, with the kind of the error.
* At FILE there is no file, or a regular file of this user with one name. A link, a directory, a socket, a file of
  another user or a file with two names stays, and the start fails with 78.
* Each write goes to a new private file in the same directory (`O_EXCL`, `O_NOFOLLOW`, mode 0600), with a `sync`,
  and then replaces FILE with one rename: a reader sees a whole document. A file that cannot be written fails the
  start with 69.
* After the first write, the router replaces only the file that it wrote last. When another file came to FILE, that
  file stays. The router gives a warning and stops updates to FILE. When FILE went, the next write makes it again.
* Limit: the router checks FILE, then renames its new file over it; at the stop it checks that FILE is its own, then
  removes it. These are two steps each. A file that another process of the same user puts at FILE between the check
  and the rename is replaced. A file that it puts there between the check of the owner and the removal at the stop
  is removed. Give FILE a directory that only the router writes.
* A clean stop removes FILE only while it is the file that the router wrote last (the same device and inode, and the
  same time of change and size). Each other file stays.

```json
{
  "schema": 1, "podnet": "0.4.0-beta.28 (COMMIT)", "state": "ready", "seq": 1,
  "pid": 4242, "boot_id": "6f0c...", "start_ticks": 912345, "started": 1766300000,
  "exe_sha256": "9a1f...",
  "config": "/run/vm/podnet-route.yml", "control": "unix:/run/vm/podnet-route.ctl",
  "state_dir": null, "state_dirs": [],
  "guests": [{"name": "vm", "wire": "unix-eth:/run/vm/net.sock", "peer": "none", "peer_changes": 0,
              "last_peer_change": null, "publish": ["127.0.0.1:2022=192.168.127.2:22"],
              "publish_listeners": [{"proto": "tcp", "listen": "127.0.0.1:2022", "bound": true}]}],
  "doors": [],
  "networks": [{"name": "out", "kind": "process", "health": "unknown", "up": null}]
}
```

* A ready file is valid only while its `pid` lives with the same `boot_id` and `start_ticks`; a reader must check
  them. A SIGKILL, an exit of the watchdog or another end with no clean stop can leave a ready file of a process that
  ended (the drop of a start after its commit point removes it when it can).
* `pid`, `boot_id` (`/proc/sys/kernel/random/boot_id`) and `start_ticks` (field 22 of `/proc/PID/stat`) name one
  process. A reader checks all three, and that the process has not ended (state `Z` or `X` of `/proc/PID/stat`),
  before it trusts the file. A host where `/proc` gives no part of it cannot have a ready file (69).
* `exe_sha256` is the digest of the program that runs, read once at the start: a new file at the path of the program
  does not change it. `started` is the start of the command.
* `seq` grows with each write. `last_peer_change` is in milliseconds since the epoch.
* `health` of a network is the health that a group of the router observes (`up`, `probation`, `cooldown`, `down`).
  With no group, a network whose link gave a state other than `Running` at its start (a tailnet daemon that is not
  logged in) is `down`; else `unknown`: no probe observes it. `up` is true for `up`, false for each other health, and
  null for `unknown`.
* Each guest and each network has `way`, the way that carries its new flows now ([router.md](router.md), "The way in
  use"). A guest has `tailscale_way` too.
* An optional network also has `state`, `reason`, `since`, `tries`, `fallback` and `fallback_in_use` ([router.md](router.md),
  "State: `--status`"). `state: ready` of the document does not say that an optional network is up:

  ```json
  {"name": "warp", "kind": "warp", "health": "down", "up": false, "state": "down",
   "reason": "the start failed: the proxy answered 502", "since": 1766300004, "tries": 3,
   "fallback": "out", "fallback_in_use": true}
  ```

* The document holds no network spec and no secret: `kind` is a word of a fixed list (`direct`, `process`, `proxy`,
  `warp`, `tailscale`, `chain`, ...).

## The state of a network

The router takes no lock of its own on a state directory. A WARP network writes its device under the lock of its
state file (`warp.json.lock`, `pod-warp`): two routers on one state directory do not write the device at the same
time. Do not give one `state_dir` to two routers that run at the same time.

## The peers of a wire and the published ports

The published listeners stay open while peers come and go. With no peer, a TCP connection waits in the listen queue
of the kernel, and a datagram is dropped and counted (`publish_udp_no_peer`). Each connection and each datagram that
waits in the router carries the number of the peer session that was current before its accept or its receive began;
one of an older session goes nowhere. A TCP connection that waits in the listen queue of the kernel at a change goes
to the next peer, as the connections that wait for the first peer. The datagrams that wait in the kernel at a change
of the peer (a peer that comes, goes, or takes the place of another) are dropped and counted. When a peer leaves or a
new peer takes the wire, the published TCP flows and the UDP mappings of the old peer end, and no byte of them goes
to the new peer. The flows that the old guest opened to the outside stay. The TCP keepalive of the router asks the new
peer for each one after 45 s with no packet ([router.md](router.md), "Guest wires"): they go on when the new peer is the
same guest. A guest that does not know a flow answers with a reset, and the flow ends.

## The stop

The clean stop (SIGINT, SIGTERM, SIGHUP, the end of `--run-for`) has one order: `STOPPING=1` once; the verbs of the
control socket close (503), and a verb that runs ends first; the writer of the ready file ends; the control socket
closes; each door, DNS door, pump and task that holds a published listener ends, and the router waits for each one
(at most 5 s); the kernel mode goes; the ready file goes while it is the file that the router wrote last. The socket
files stay, as with v0.4.0-beta.27. One line gives the count of the listeners: `route: stopped, released N
listeners`. A stop that is cut, and a router that ends with no stop, abort the tasks and remove the kernel mode and
the ready file, with no wait for the tasks. A router that a SIGKILL ended leaves its files; the next router on the
same paths removes the stale sockets, replaces the ready file, and reads the same `state_dir` (a WARP network keeps
its device).

## `--check-bind`

`--check-bind` runs the checks of `--check`, then tries each endpoint with no start. Each doubt is busy:

* It binds each published listener, each TCP door and each DNS door at the same time, as the router binds them. The file check rejects two
  entries at one address for the same protocol and a nonzero port. A DNS door binds UDP first, then TCP on the port of the UDP socket.
* A TCP door or a published TCP listener on a loopback address that no client of this host can reach (the loopback has no address) is busy. The
  start refuses the listener too (69, reason `refused`).
* A unix path (a wire, a door, the control socket) needs a directory that this user can write. No file at the path
  is free; a file of another kind is busy. The check never connects. A socket file is busy when `/proc/net/unix`
  lists a socket that listens (or a SEQPACKET socket) bound at that path, or bound in a staging directory `.pnb-*` of
  the same directory (the router binds there and then moves the socket to its path); else it is stale and free (the
  start takes it). The names are compared byte for byte; a relative name in the list is a doubt (busy). When
  `/proc/net/unix` cannot be read, a socket file is busy (`unknown`). The check also reads
  `/proc/PID/net/unix` once for each other network namespace of this user. A read error gives `unknown`.
  The check cannot see a namespace with no visible process of this user.
* The ready file follows the rules of the start, and its directory must be writable.

It releases each listener at the end, prints one line for each endpoint (`free` or `busy: WHY`) and exits 0 when each
one is free now, 69 when one is busy. It starts no network, resolves no name, writes no file and sends no ready
signal. `--check-bind` with `--export` exits 64.

## The notify socket

With `NOTIFY_SOCKET` (a path, or `@NAME` of the abstract namespace), the router sends `READY=1` with `MAINPID` after
the commit and `STOPPING=1` once at its stop. A send never waits: a full queue or no receiver changes nothing, and the
address never reaches the log.
