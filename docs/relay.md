# Relays: `podnet relay`, `podnet derp` and `podnet ssh-relay`

This page gives the reverse relay (`podnet relay`), the DERP road (`podnet derp`) and the SSH forward relay (`podnet ssh-relay`).

## Inbound access through the relay: `podnet relay`

A host with outbound HTTPS only cannot take inbound connections (SSH, a
debugger, a database client). A quick tunnel carries HTTP and WebSocket
only. The reverse mode of the WebSocket relay (`--relay`, default
`https://tcp.ssh.relay.ajam.dev`) carries raw TCP bytes to a local service.

```sh
# On the host:
podnet relay pair                                   # name, connect token; the part of the node stays in 0600 files
podnet relay node --to 127.0.0.1:22 --detach        # stand at the relay and at DERP; one local connection for each session

# On the computer of the operator:
export PODNET_RELAY_CONNECT_TOKEN=<connect token>
ssh -o ProxyCommand='podnet relay connect NAME' USER@NAME
podnet relay connect NAME --listen tcp://127.0.0.1:2222   # or a local port for each client

# On the host, at the end:
podnet relay stop NAME
```

A pair can travel as a file, with no token to copy:

```sh
# On the host:
podnet relay pair --operator-file operator.json     # the part of the operator, mode 0600
podnet relay node --to 127.0.0.1:22 --detach

# On the computer of the operator (operator.json came over a channel that you trust):
ssh -o ProxyCommand='podnet relay connect --pair-file operator.json' USER@HOST
```

* A new host has two ways: the relay and a DERP server. See
  [Several ways to one host](#several-ways-to-one-host).
* `podnet relay pair` asks the relay for a pair (`POST /v1/pair`). A pair lasts
  72 h, and a node that runs renews it. The file is `relay/pair-NAME.json` in the state directory,
  with mode 0600. podnet also reads a pair file that you wrote as `relay/NAME.json`. When both files
  are there, podnet uses `pair-NAME.json` and writes one line that names both. A renewal writes to
  the file that podnet read, and `podnet relay stop NAME` removes that file. When podnet
  finds no pair, the error names a file that is there and is not read, and why.
* A new pair states that its node runs the resumable layer (next section).
  `podnet relay pair --plain` makes a pair that states the plain mode.
* `podnet relay pair` prints the connect token in the form to give away. It
  has each way of the host, in two lines: the mark `layer-ways1+`, and the parts
  in base64url. Put it in quotes in a shell, and keep the line break: podnet
  v0.4.0-beta.30 and older take the text in one line for a token and send it to
  the relay. With the break, each released version refuses it before the dial.
  For a pair with the relay alone, it is the token of the relay after the mark `layer1+`. The marks are for
  `relay connect` only. podnet sends the bare token to the relay.
* `podnet relay pair --json` prints `name`, `relay`, `expires`, `file`,
  `layered` (whether the pair states the layer), `ways` (the kind and the server
  of each way), `connect_token`, `connect_token_text`, `relay_token` and
  `operator_file` (null with no `--operator-file`). For a host with DERP,
  `connect_token` and `connect_token_text` are the form to give away. For a pair
  with the relay alone, `connect_token` is the bare token, which states nothing
  about the layer: give `connect_token_text` to the operator. `relay_token` is
  always the bare token of the relay.
* `podnet relay pair --operator-file PATH` writes the part of the operator: the
  name and each way with its token. The file has mode
  0600, and no token of the node. A path that exists exits 64 before the relay
  makes a pair. With `--replace`, a regular file of this user is replaced;
  each other thing at the path exits 78.
* `podnet relay node [NAME] --to TARGET` takes the pair with the most time left
  when no name is given. `TARGET` is `host:port` or `unix:/path`. The node
  answers each `open` with `ready` after its local connection is ready, or
  with `reject` and the cause. A lost node socket is opened again at once
  after a socket that served, else after a backoff with jitter (`pod-relay`
  of PodUtils/podcrates).
* A node that runs renews its pair at half of the life of the pair, and writes
  the new end into the pair file. Each token stays, so an operator needs
  nothing: a token or an operator file goes on to work after the end that it
  names. A renewal that fails is tried again. A relay that cannot renew a pair
  is named one time. Only when no renewal moves the end, the node warns 24 h,
  6 h and 1 h before it.
* The relay says when a pair is over. A node does not end at the end that its
  file names, also when another program renewed the pair and the file is old.
* While a node runs, it holds the lock `relay/pair-NAME.lock`. A new start of
  the node then takes the place of its own older socket at the relay at once. A
  second node of the same pair on this host does not hold the lock, and waits. For
  a host with several ways it stands at no way in that time, and exits 69 after 30 s.
* A node that loses its link with no Close takes the place of its lost socket at
  once too, also while the relay still holds that socket. This needs a relay that
  takes `?replace=1` (the default relay and `podrelay` name it in their
  documents). At another relay, the node waits for the 409 to end.
* Two hosts with a copy of one pair file: the node that started last has the name.
  The other one does not take it back. It waits 30 s for the name, then it takes
  the next stored pair (with no pair name), or it exits 78 and is not started
  again. With several ways it leaves DERP too. While the relay is away, two such
  hosts can both stand at DERP. Make a pair for each node.
* A node with no pair name takes the next stored pair at the end of its pair (a
  pair that `podnet relay pair` made since), with no new start. Its operators
  need the name and the connect token of the next pair. For a node with the relay
  alone (a node with DERP stays there,
  [the end of a way](#the-end-of-a-way-and-of-an-access)): when the
  relay ends the pair (it expired with no next pair, or `podnet relay stop`
  ran), or refuses the node token (a 401 or 403 at the upgrade of the node
  socket), the node exits 78 and is not started again. A Close 1008 that
  names the token does not stop the node: it opens the socket again. When
  another node holds the name for 30 s from the start of a node, that node exits
  69. When the relay
  still holds the lost socket of this node (409) for 60 s, the node stops
  on that route too (T-406): with a pair directory it takes the next stored
  pair, else it exits 69 and says to make a new pair or to use another relay.
* `podnet relay node --json` prints one JSON line on stdout when the node is
  at its first way: `event` (`ready`), `pair`, `relay`, `target`,
  `expires`, `expires_in` and `renewed_at`. For a host with DERP, `ways` has the `kind` of each
  way, its server, and `up` (whether the node stands there now). The node stays in the foreground. `--detach`
  prints the same document and returns.
* `podnet relay node --run-for SECONDS` stops the node that time after the
  start of the command, with exit 0 (a planned end: the supervisor of
  `--detach` does not start it again). A start that is not done then exits
  124 ([cli.md](cli.md)). For a host with several ways, a node that ends by
  `--run-for` or a stop signal ends its sessions first: its operators exit 74 (69 before the first byte) at
  once. A node that is killed says nothing, and they wait for the time of `--keep`.
* `podnet relay connect --pair-file PATH` reads the name, the relay, the
  connect token, the end and the layer, or each way of the host, from the
  operator file. The file must be
  a regular file of this user (no symlink) of at most 64 KiB that other users
  cannot read (`chmod 600`), else exit 78. A file that is missing exits 66. A
  NAME beside it must be the name in the file, else exit 64. The file wins over
  `PODNET_RELAY_CONNECT_TOKEN`; with `--token` or `--token-file`, exit 64.
* A token file that other users of the host can read gives one line with the step (`chmod 600`).
* `--token`, `--token-file` and `PODNET_RELAY_CONNECT_TOKEN` take the token
  with the mark and the bare token. A mark that this version does not know
  exits 78. No log, record, error or crash log has the token in one of the two
  forms.
* `podnet relay connect NAME` waits for `ready`, then copies stdin and stdout.
  A name that is not a valid pair name exits 64.
  A refused session exits 69 with the cause from the node. A refused token
  exits 78. After the end of stdin, the session ends when the node closes,
  or 15 s (the idle time of the relay) after the last data. A close of the
  relay other than 1000 (for example 1009 at its byte limit) or a lost link
  exits 74, also after the end of stdin: the output can be cut.
* Before a session starts, `podnet relay connect` waits for a node that is
  offline, and says so in one line. `--wait SECONDS` sets the time (0 to 3600);
  the default is 5 s, because a node that lost its socket is back within some
  seconds. A program that has another way gives `--wait 0`: the command then
  ends within 2 s when the node is offline or the relay is away. A node whose
  host is gone can stay at the relay for a while: it has 5 s to answer with
  `--wait` (or the time of `--wait`, when that is longer), and 15 s without it.
  The exit codes separate the causes:

  | Code | Cause | What helps |
  | --- | --- | --- |
  | 75 | The node is offline or does not answer, the relay limits requests (429), or the node is at its limit of sessions | A try soon |
  | 69 | The relay is away: it refuses the dial, or it does not answer | Another way, or a try later |
  | 74 | Each failure after the first byte of the session | Look at what ran at the other end before a new try |
  | 77 | A key that one end of `--seal` does not allow | The allow list |
  | 78 | The relay refuses the token (the pair ended or was stopped), or the two ends do not agree on the layer | A new pair, or another flag |

  With `--wait`, a relay that does not answer is away after that time, 2 s at
  least. With no `--wait`, a slow relay has 20 s for each step, and one line
  after 2 s says what the command waits for.
* A proxy that does not pass a WebSocket upgrade answers it with its own
  page. `relay connect` then says that a hop on the way refused the upgrade,
  not the relay, and exits 69: the token is not the cause. Each relay
  connection takes the roots of `--ca-file` or `SSL_CERT_FILE`, as the other
  clients of podnet do ([proxies.md](proxies.md)).
* The relay authenticates tokens, not persons. Give the connect token only
  over a channel that you trust. Check the host key of SSH as usual.
* The relay sets its own limits; podnet does not enforce them. The key
  `limits.max_reverse_session_bytes` of its `/relays.json` gives the most bytes
  of a session of a pair. The default relay has no byte limit: it publishes
  9007199254740991 (read on 2026-12-29), so a long copy needs no parts. Take a
  relay that does not publish the key as one with 64 MiB. A session lasts at most
  12 h, and the relay can end it after 180 s with no payload. In the plain mode,
  open a new session after a limit. With the resumable layer, the session goes on past
  the limits (next section).
* The default relay takes 120 requests a minute from one address, for a new pair, for a
  new token, and for a forward connection with no token. The next one gets a 429. `relay pair`
  and `relay connect` exit 75 then; a command that uses the relay as its way out has the exit
  code of a way that failed. The sockets of a pair (`relay node`, `relay connect`) and its
  renewal have a token and do not count (read on 2026-12-29). A node carries 64 sessions at one
  time.

## The state of a pair: `podnet relay status`

`podnet relay status` says whether the node stands at each way now. It opens no
session, and it asks all ways at one time, 6 s at most.

```sh
podnet relay status                               # on the host of the node: the pair with the most time left
podnet relay status NAME                          # on the host of the node
podnet relay status --pair-file operator.json     # for the holder of the operator file
podnet relay status NAME --token-file token       # for the holder of the connect token
```

| State | Exit code | Meaning |
| --- | --- | --- |
| `stands` | 0 | The node stands at one way or more, and has a place there |
| `full` | 73 | The node is there, and the relay carries its most sessions of one node (64) |
| `absent` | 75 | A server answers, and the node is not there or does not answer |
| `over` | 78 | The pair ended or was stopped, or the relay refuses the token |
| `unreachable` | 69 | No way answers |

* The state of the host is the first one of the table that one of its ways has.
* `--json` prints one document ([`docs/schema/relay-status.schema.json`](schema/relay-status.schema.json)):
  `name`, `state`, `exit`, `reason` (null for `stands`), `expires` and `expires_in` (the end of the pair, null when
  nobody says it), `expires_from` and `ways`. `expires_from` says who names the end: `relay`, `node_file` (a node writes
  each renewal there) or `operator_file` (the end of the day when the pair was made: a renewal moves the true one). Each way has `way` (`relay` or `derp`), `server`, `state`, `reason` and `message`. For the
  relay, `sessions` and `limit` are the sessions that it carries for the node and the most of them.
* The relay answers from its own table. For a node whose host is gone, it says `stands` until its
  pings find the loss. A DERP server is asked for the greeting of the node, so a node there answers itself.
* The relay counts a session while an operator has its socket. A session that waits
  for a lost operator is not in the count of the relay. So a node whose places are all held by such sessions "stands", and a
  new `relay connect` can get `node_full` (75) until the first of them gives its place, after 15 s.
* After `podnet relay stop` on the host of the node, the files of the pair are gone there: the answer is `no_pair` (69). For the
  holder of the operator file of a pair with two ways it is `absent` (75): the relay says that the pair is over, and a DERP server
  knows only that no node is there. With one way at the relay it is `over` (78).
* `--no-relay` and `--no-derp` leave one way out of the question.

## A program that owns a relay command

`podnet components --json` says what this version can do: `capabilities` (words such as
`relay.status`), `schemas` (each JSON document with a published schema, and its version), `relay_reasons` (the
table below) and `commands` (the flags of each command, from the parser). A program does not need the help text.

### The exit code of a command on stdin and stdout

`relay connect` and `derp connect` carry a session on stdin and stdout. Their caller can have another way. One rule holds:

* A failure has the exit code of its cause (64, 66, 68, 69, 71, 75, 77, 78, 124) only while no byte was read from stdin and none
  was written to stdout. The caller can then take another way, and nothing is lost.
* After the first byte, each failure is 74. The word of the cause stays.

podnet takes no byte of stdin before the node lets the session in, so each failure before that has the code of its cause. This
holds for a pipe, a socket, a file and a terminal. The next program on the same stdin reads each byte:

* podnet can look at the bytes of a pipe or a socket and leave them there (`tee`, `MSG_PEEK`). It sends the first 16 KiB of them
  (less for a small pipe) beside the handshakes, before the node said yes. That saves a round trip: `ssh` sends its first line at
  once.
* The bytes of a terminal, a file or a kernel with no `tee` cannot be seen in their place. They are read and sent after the yes.
* `--hold-stdin` sends nothing of a pipe or a socket either before the yes. It costs one round trip more.
* A node that stands at the relay alone, with no `--seal`, says yes before it reached its target. podnet takes the bytes when the
  target sends its first one, or 1 s after that yes. A target that fails later than that gives 74.
* Bytes that podnet only looked at count as read when the session had started and was then lost: the far side can have them.
* When the input ends before the far side answers, the session gets the bytes and the end at once. A command that exits 0 took
  each byte that its session had, also when the far side sent nothing, and no byte after them.

`podnet connect --stdio`, `link dial`, `link p2p`, `warp nc` and `e2e` have the same rule. They read stdin only after their dial, and a
read takes the bytes.

### The reason of a failure

The text of a failure ends its first line with the word of the cause: `[cause: node_absent]`. `--json` of `relay connect`,
`relay node`, `relay pair`, `relay status` and `derp connect` gives the failure as one JSON line on stderr, in place of the
text ([`docs/schema/relay-failure.schema.json`](schema/relay-failure.schema.json)). It is the last line, and it comes with
`-q` too:

```json
{"event":"failed","reason":"node_absent","exit":75,"moved":false,"moved_sides":[],"message":"...","ways":[{"way":"relay","server":"https://...","reason":"node_absent"},{"way":"derp","server":"...","reason":"node_absent"}],"retry_after_s":null,"schema":1,"podnet":"..."}
```

`moved` says whether a byte of the session moved (exit 74), and `moved_sides` names the sides that had one: `stdin`,
`stdout`. For a session of `--listen` nobody counts the sides, and the list is empty. `ways` has each way that was tried. `retry_after_s` is the
time that the relay asks for, when it names one. With `--log-format json`, the last line has the keys `reason` and `ways`
in `fields`.

| Reason | Exit code before the first byte | Meaning |
| --- | --- | --- |
| `relay_unreachable` | 69 | the relay, or the DERP server of the way, does not answer |
| `proxy_refused` | 69 | a proxy or another hop on the way refuses the connection |
| `no_network` | 68 | the name of no server resolves |
| `clock_wrong` | 69 | the clock of this host is wrong |
| `node_absent` | 75 | the server answers, and the node is not there or does not answer |
| `node_full` | 75, 73 | the node is there and has no free place |
| `busy` | 75 | the relay limits the requests of this address (429) |
| `target_refused` | 69 | the node did not reach its target |
| `target_failed` | 69 | the connection of the node to its target broke after the start |
| `node_ended` | 69 | the node ended the session: it stopped, or it leaves its pair |
| `cut` | 69 | a session that had started lost its way, and no way brought it back |
| `key_refused` | 77 | one end does not allow the key of the other end |
| `pair_over` | 78 | the pair ended, or its owner stopped it |
| `pair_refused` | 78 | the relay refuses the token: the pair ended, was stopped, or the token is wrong |
| `name_taken` | 78, 69 | another node has the name of the pair |
| `mismatch` | 78, 69 | the two ends do not agree on the layer, on the channel or on the suite |
| `no_pair` | 69 | this host has no such pair |
| `usage` | 64 | the command line is wrong |
| `no_input` | 66 | a file that must exist is missing |
| `os_error` | 71 | a file of the host cannot be used |
| `config` | 78 | a file or a variable cannot be used |
| `timeout` | 124 | a time limit ended |
| `failed` | 1, 69 | another cause; the message names it |

* The list is closed: a new word is a change of the schema.
* A DERP server that says nothing of a node that is gone can look like one that is away: its word in `ways` is then
  `relay_unreachable`. `relay status` asks the server itself, and gives `absent`.
* `pair_refused` and `pair_over` differ in what the relay says. The default relay gives one answer (403) for a pair
  that ended, one that was stopped and a wrong token: `pair_refused`.
* A host with several ways has `node_ended` also when the connection of the node to its target broke: the node says no more
  there. `target_failed` comes for a pair with one way.
* A relay can have the same words for a node that is offline and for one with 64 sessions. `relay connect` then asks the
  status address one time, after the failure, and gives `node_full` or `node_absent`.
* A session of `relay connect --listen` that fails gives a line with the event `session_failed`. The command goes on.

### The events of a session

`relay connect --events PLACE` writes one JSON line for each change of a session to an open descriptor, or adds it to a file
([`docs/schema/relay-event.schema.json`](schema/relay-event.schema.json)). Each line has `session`, the number of the session in
this command (1 with no `--listen`). `PLACE` is the number of an open descriptor or a path. With no `--listen`, the
session has the descriptors 0 and 1, and the line of `--json` has 2: `--events` refuses them (64). A named pipe needs its
reader first: with none, the command exits 71. A reader that is slow or goes holds no session.

| Event | When | Keys |
| --- | --- | --- |
| `took` | the session started | `way`, `server` |
| `lost` | its way is lost | `message`, `wait_s` |
| `waiting` | no way came back: 1 s after the loss when a way says that the node is absent, else 3 s | `reason`, `ways`, `message`, `wait_s` |
| `resumed` | a way carries it again | `way`, `server`, `after_ms` |
| `moved` | it went to another way, or to a new leg, with no loss | `way`, `server` |
| `ended` | its last event | `reason` and `exit` (null and 0 for a good end, both null for a signal), else the keys of a failure |

With no option, `relay connect` writes one warning when a session has no way for 3 s, and one when it has a way again. They come
with `-q` too.

### The end of the pair

A node renews its pair at half of its life. The new end is in each of these places at most 1 s later, for a pair with
both ways and for one of `--no-derp`: `expires` (milliseconds since the epoch), `expires_in` (seconds) and
`renewed_at` (the time of the last renewal in this run of the node, null before it).

| Place | When |
| --- | --- |
| `relay status NAME --json` on the host of the node | at each question |
| the ready file (`--ready-file`) | written again |
| `podnet ps --json`, for a node with `--detach` or `--name` | the record changes |
| a line on stdout of `relay node --json`: `{"event":"renewed","pair":...,"expires":...,"expires_in":...,"renewed_at":...}` | one line for each renewal |

The tokens stay the same, so an operator needs nothing. A holder of the operator file gets the new end only from a relay
that says it: `podrelay` does, and the default relay does not. `expires_from` of `relay status` tells the two apart.

### The ready file, and the end with the owner

`relay node` and `relay connect --listen` have these options:

* `--ready-file PATH` writes the ready document when the command is ready, with mode 0600 and in one step
  ([`docs/schema/relay-ready.schema.json`](schema/relay-ready.schema.json)). It is there before the ready line on stdout.
  It has the identity of the process (`pid`, `start_ticks`, `boot_id`, `started`) and `seq`, the number of the write. The
  node writes it again when a way comes or goes, at a renewal and for the next pair. It goes at the end. After a SIGKILL it
  stays: compare the identity. A path that is not a regular file of this user exits 78.
* `--exit-with-parent` stops the command, as at SIGTERM, when the parent process ends, also by SIGKILL. The kernel says it
  (a pidfd). A kernel with no pidfd (before 5.3) says it for the thread that started podnet. Give the process id
  (`--exit-with-parent=PID`): podnet then exits 69 when another process is its parent, because the owner ended before podnet
  looked.
* `--exit-on-eof FD` stops the command when the descriptor FD gives its end. The owner holds the other end of a pipe. Give 0
  for stdin. A descriptor that is not open exits 64.
* `--log-max SIZE` with `--detach` or `--name` sets the size of the log ([background.md](background.md)).

`--exit-with-parent` and `--exit-on-eof` do not go with `--detach`: a detached command has no owner.

### When one end is killed

* The node is killed. The relay closes the socket of each operator at once. The operator gives the event `lost` at once, and its
  warning after 3 s. The session waits for the node, because a node whose link was cut is the same for the relay. `relay connect
  --resume-wait SECONDS` sets the longest wait. The default is the time of `--keep` of the node, 600 s. Then the command
  ends with the cause `cut`, and `ways` says `node_absent`. When the node starts again before that, it does not know the session, and
  the command ends at once.
* The operator is killed. The relay tells the node that the socket closed. It has the same words for a SIGKILL, for a link
  that was cut and for a clean end, and a clean end ended the session before that. So the session waits for `--keep`, and
  the node writes one line. When a new session comes and the node has no free place, the session that waited longest gives its
  place, after 15 s at least. The time in which the operators cannot come back does not count: while the node has no way, in the
  first 60 s after it lost one of several, and for 5 s after the way is back. An operator whose line was cut has its session again for the whole time of `--keep`, while the
  node has a free place.
* The target of a session that waits stays connected. A smaller `--keep` ends it sooner.
* A lost host, a silent way, or a killed operator over DERP: nothing says it. The other end finds it after 30 s with no
  sign of life.

## Several ways to one host

`podnet relay pair` makes a host with two ways: the pair at the relay, and a home
at a DERP server. The operator gets one text or one file with both. The commands
stay the same.

```sh
# On the host:
podnet relay pair --operator-file host.json
podnet relay node --to 127.0.0.1:22 --detach
# On the computer of the operator:
ssh -o ProxyCommand='podnet relay connect --pair-file host.json' USER@HOST
```

* The home is the nearest DERP server, the first that answers of the four servers of
  tailcat, which are asked at one time; when none does, the next one of the list of
  `podnet derp node`. `relay pair --derp-server LIST` gives your own servers, in their
  order. When no server answers in 10 s, the pair has the relay alone, one line says so, and the exit
  code is 0.
* The part of the node is `relay/pair-NAME.ways.json` beside the pair file, with
  mode 0600: the public keys of the operators and the home. The key of the node is
  the key of the install (`podnet link status`).
* The part of the operator has a key of its own. Who has the text or the file can
  open a session: keep it secret. Each `relay pair` makes a new key.
* Each session has the resumable layer and the end-to-end channel, on each way.
  Neither server can read it. The node dials the target only for a key that it
  knows. On the host itself, `relay connect NAME` needs no token.
* The node stands at both ways with one set of places (`--sessions`, `--keep`).
  A lost way opens again by itself. The log has the loss with its cause, one line each hour while the
  relay is away, and the return. `RUST_LOG=podnet=debug` shows each try. [The end of a way](#the-end-of-a-way-and-of-an-access)
  says what ends a way, and how to take an access away.
* A new session tries the relay first, and DERP 2 s later, or at once when the
  relay fails. The first way whose node answers takes the session. A way that lost
  this race gives no head start to the sessions of the next 10 minutes: they try both
  ways at one time, until it answers (`ways-away-NAME.json` in the state directory).
* When the way of a session is lost, the session goes on over the other one: no
  byte is lost, and the target sees one connection. A way that goes silent with no
  reset is found in some seconds. The session returns to the relay some minutes
  after the relay is back.
* With no way at all, a session waits for the time of `--keep`, or of
  `--resume-wait` when that is shorter. Then `relay connect` ends, and its line
  names each way with its cause.
* At SIGHUP, SIGINT or SIGTERM, `relay connect` ends the session at the node over
  the first way that answers, 5 s at most.

The switches:

| Switch | `relay pair` | `relay node`, `relay connect` |
| --- | --- | --- |
| `--no-derp` | the relay alone: resumable, not sealed, the token `layer1+...` | do not use DERP |
| `--no-relay` | DERP alone: the relay is not asked, and the host has no end | do not use the relay |
| `--plain` | the relay alone in the plain mode | `relay node`: as a pair with one way; `relay connect`: exit 64 |

Switches that leave no way exit 64 before a dial, and before a listener is ready: both
together, `--no-relay` for a pair with the relay alone, `--no-derp` for a host with DERP
alone. `relay node --plain` for a host with DERP alone exits 64 too. An operator with podnet
v0.4.0-beta.31 or older cannot read the ways: it says that the file "holds no operator's part
of a pair". Update it, or make its pair with `--no-derp`. No operator of a pair with two ways gets
a session from a `relay node --plain`, and one line says so. A
pair of such a version keeps its one way and its form.

The exit codes of `relay connect` to a host with several ways:

| Code | Cause |
| --- | --- |
| 75 | A way says that the node is offline, the node has no free place or leaves its pair, or the relay limits the requests (429) and no other way answers |
| 69 | No way answers, the node did not reach its target, or it ended a session that had no byte |
| 74 | Each failure after the first byte of the session ([the rule](#the-exit-code-of-a-command-on-stdin-and-stdout)) |
| 68 | The name of no server resolves: this host has no network or no DNS |
| 77 | The node does not know the key of the operator, or the node has another key |
| 78 | The pair is over or its token is refused, and no way says that the node is offline; or the file or the text is wrong |

* `--wait SECONDS` is the time for a node that is offline, 5 s by default. One try
  asks each way, and a way has 6 s to answer.
* A DERP server that says nothing of a node that is gone looks like a server that
  is away. The second try tells the two apart. `--wait 0` makes one try only, so
  that a program with another way does not wait: with DERP alone it can then exit 69
  after 6 s (measured), and not 75. With no `--wait`, the same node gives 75 after 12.5 s at
  most (measured). A server that says that the node is not there gives 75 at once.

### The end of a way, and of an access

What ends the relay as a way of a node, for a host with both ways:

| Cause | The node at DERP | Running sessions | Exit code of the node |
| --- | --- | --- | --- |
| The pair expired | stays, and the log says it | go on over DERP | none; 78 with `--no-derp` |
| The next stored pair takes over (a node with no pair name) | stands for the new pair | end; the operators of the old pair are out (77) | none |
| The owner stopped the pair | ends | end | 78 |
| `--run-for SECONDS` | ends | end | 0 |
| The relay refuses the pair before its end (403) | stays, and the log says it at first and each hour | go on over DERP | none; 78 with `--no-derp` |

Each pair has its own operators and its own sessions: nothing goes from one pair to
the next.

To take the access of the operators of a pair away, run `podnet relay stop NAME` on
the host of the node:

1. It ends the detached nodes of the pair, and marks the pair as stopped in
   `pair-NAME.ways.json`. Each other node of the pair on this host sees the mark
   within 3 s and ends at the relay and at DERP, with its sessions and exit 78. This
   needs no relay.
2. It stops the pair at the relay. Then both files go away, and the exit code is 0.
   Each new start of the node exits 69 (no pair).
3. When the relay is away, it exits 69 and says how long the relay takes the connect
   token. No node of this host answers it. The pair file stays: run the command
   again. A new start of the node exits 78, with no dial.

* At the node, a session ends at once. Its `relay connect` hears it over a way that
  still stands, also when its target ended before, and exits 74 (69 before the first byte) with the words "the node ended the
  session". With no such
  way, it exits 78 when each way refuses the pair for 10 s. When a way is only away, it
  waits for the time of `--keep`.
* The mark does not reach a copy of the pair file on another host. A node there ends
  when the relay says the stop on its socket (`1001 operator stopped reverse relay`).
  When that node had no socket at that moment, the relay answers it later with the
  same 403 as for a pair that it does not know, and the node stays at DERP. A relay
  that says `reverse: pair stopped` in that 403 closes this gap. No relay says it now.
* A pair with one way has no mark. Its node ends when the relay says the stop.

## Sessions past the limits of the relay: the resumable layer

The resumable layer (`pod-session` of PodUtils/podcrates) runs in each session
of a pair that states it, and `podnet relay pair` states it by default. A
session then goes on past the byte and time limits of the relay, and after the
loss of a leg. The two ends need no flag.

| The pair states | `relay node` | `relay connect` |
| --- | --- | --- |
| the layer (the default) | the layer | the layer |
| the plain mode (`relay pair --plain`) | plain | plain |
| nothing (a bare token, or a pair of an older podnet) | plain | plain, with one line that names `--resume` |

* `--resume` forces the layer and `--plain` forces the plain mode, at the node
  and at the operator. The flag wins over the pair. The node warns when its
  flag is not what the pair states: give the same flag to each operator then.
* A node that takes the next stored pair at the expiry follows the statement of
  that pair.
* `serve --ingress relay`, `git serve --ingress relay` and `expose --via relay`
  follow the pair too. `send --relay-pair` always runs the layer: its two ends
  agree on it in the messages of the transfer, and the statement has no effect.
* The key `layered` of each pair in `podnet status` gives the statement (null:
  nothing).
* Versions. The statement needs a podnet with `relay connect --pair-file` at the
  two ends. An older operator:
  * with the token with the mark: the relay refuses it (403, exit 78), and no
    session starts;
  * with the bare token and no `--resume`: exit 78, with the words "the node
    NAME runs the resumable layer";
  * another client of the reverse road that reads the operator file and does not
    know the statement: it gets the bytes of the layer.

  Make the pair with `--plain` for such an operator.

* A leg is one relay session: one operator socket to `/v1/connect/NAME`.
  The first leg starts the session of the layer. Before a leg meets the byte
  limit of the relay or becomes 11 h old, `relay connect` opens
  `/v1/connect/NAME` again, and the session moves to the new leg. The old leg
  stops at a record boundary. With `-v`, podnet prints each move.
* The moves follow `limits.max_reverse_session_bytes` of the relay: a move at
  three quarters of the limit (both ways), and no move for bytes at a relay that
  publishes no limit. At a relay that does not publish the key, a move at
  48 MiB. The bytes in flight follow `limits.reverse_queue_bytes`: three
  quarters of it, 6 MiB at most, and 768 KiB at a relay that does not publish
  it. podnet reads `/relays.json` one time a day for each relay, beside the
  first session, and keeps it in the state directory.
* After the loss of a leg (a close of the relay, a lost link), `relay connect`
  opens a new leg with a backoff. Each side sends again from the offset that
  the other side received. The node keeps a session with no leg for 10
  minutes, and the connection to the target stays open. `relay node --keep
  SECONDS` sets that time (1 to 259200), and the operator tries for the same
  time. A session that waits keeps its place.
* A node has a place for each of the 64 sessions that a relay lets it carry, with
  a replay buffer of 4 MiB: at most 260 MiB with the one of a session that comes in, when each buffer is full. `relay node
  --sessions COUNT` sets the number of places (1 to 1024). Sessions that wait
  count too, so more places than the limit of the relay help a node whose
  operators go with no word. A session past the places, while each one has a live operator, exits 75 at the operator. The
  log of the node says so too, one time in a minute at most. A `podrelay` answers
  with the same words for a node that is offline and for one with 64 sessions,
  so `relay connect` waits for the time of `--wait` first.
* Each end of `relay connect` ends the session at the node too, and its place is
  free at once: the end of the input, a closed output, the end of the target,
  and SIGHUP, SIGINT or SIGTERM (`ssh` sends SIGHUP to its `ProxyCommand` at
  each logout). At a signal, podnet says the end first. That is one round trip
  after the bytes that are on their way. When it takes more than 0.7 s (a long
  upload on a slow way, a target that reads no more), podnet drops these bytes
  and ends the session on a relay session of its own. The limit is 5 s, and 10 s
  when the relay took that one. The same signal again ends the command at once.
  The exit status is the one of the signal.
* `SIGKILL`, a lost host, or a signal while no relay can be reached leave the
  session waiting. The node sees at once that the leg ended when the relay says so.
  With a lost host, a silent way, or a killed operator over DERP, nothing says it: the
  node then waits 30 s for a sign of life first. The session ends after that time, the
  time of `--keep`, and 10 s more at most. So `--keep 4` can take 44 s. Its place goes to a
  new session before that ([When one end is killed](#when-one-end-is-killed)).
* `--sessions` and `--keep` need the resumable layer: with `--plain`, or for a
  pair that does not state the layer and no `--resume`, exit 64. A plain session
  ends with its leg.
* When the node cannot reach its target, or the target fails, `relay connect`
  exits 69 with the reason of the node.
* The end of the input of `relay connect` ends one direction only: the answer
  of the target still comes.
* The end of the bytes of the target ends one direction only too. `relay connect`
  closes its standard output then, and the session goes on until its input ends.
  `ssh` ends its `ProxyCommand` at the end of that output (T-963). A shell
  script between `ssh` and podnet must run podnet with `exec`: a shell that
  waits keeps the output open.
* A session cannot go past the end of its pair, and the node moves that end
  while it runs. When the relay refuses the connect token for a new leg (the pair
  expired or was stopped), the session ends with exit 78.
* When the two ends do not agree (a flag, or a token with no mark):
  * A node with the layer and an operator in the plain mode: the operator
    exits 78, with the words "the node NAME runs the resumable layer". An
    operator of podnet before T-087, and other clients of the reverse road,
    get the bytes of the layer and fail.
  * An operator with the layer and a node in the plain mode: the session
    runs in the plain mode, with a warning, and it ends at the limits of the
    relay. A target that sends first (sshd) starts at once. A target that
    waits for the client (HTTP) gets the first bytes after 30 s.

## Sealed sessions: `--seal`

`relay node --seal --allow FILE` and `relay connect --seal`
run an end-to-end channel above the resumable layer (T-087;
`podnet::relay_reverse::Seal`, over `pod-e2e` and `pod-relay` of
PodUtils/podcrates). The relay then sees sealed messages only. It is for a pair
with the relay alone, and it is off by default there. A host with several ways
always has the channel, with the key of its token: `relay connect --seal` exits 64
for it, and `relay node --seal --allow FILE` lets in the keys of the file too.

```sh
# On the host: the fingerprint of the node key.
podnet link status --create
podnet relay node --to 127.0.0.1:22 --seal --allow operators.allow --detach
# On the computer of the operator:
ssh -o ProxyCommand='podnet relay connect NAME --seal --peer NODE-FINGERPRINT' USER@NAME
```

* The key of each end is the key of the install: the key of `podnet link`
  (`<state directory>/link-identity.key`, made on first use). `podnet link
  status` prints its fingerprint.
* The handshake is Noise XX with the Ed25519 key of each end. The operator
  checks the key of the node against `--peer FINGERPRINT` (repeat it for more
  than one) or `--allow FILE` before it proves its own key. The node checks
  the key of the operator against its `--allow FILE`. A file has the form of
  `link listen --allow` (one key on each line, default deny).
* A node keeps a limited number of sealed sessions at one time (`--sessions`). One
  more exits 75 at the operator, with the words "this node keeps as many sessions as its
  budget allows": try again when another session ended.
* A key that the other end does not allow exits 77 at the operator. The node
  dials the target only after it lets the operator in: a refused operator
  costs no connection to the target and no replay memory of the layer. The
  node writes each refusal to its log.
* The channel is above the layer. A move to a new leg and a resume after a
  lost leg carry the same channel on.
* `--seal` runs the resumable layer, also for a pair that does not state it.
  The node needs `--allow`. The operator needs `--peer` or `--allow`. Else, and
  with `--plain`, exit 64.
* Both sides must use `--seal`:
  * A sealed operator and a node with no `--seal`: the handshake fails, and
    the operator exits 69 with the words "the channel's handshake failed".
  * A node with `--seal` and an operator with no `--seal`: the operator gets
    the bytes of the handshake of the node (not the bytes of the target), and
    the target gets no connection. The session ends with exit 0. Give
    `--seal` to the node only when each operator uses it.
* The connect token still decides who reaches the node at the relay. The keys
  decide who reaches the target.

## Meet at a DERP server: `podnet derp`

Two hosts with outbound HTTPS only can meet at a DERP server: a server of
Tailscale's fleets (no account) or a `derper` of your own. DERP runs in a
WebSocket at `wss://HOST/derp` on port 443, through the way out of podnet
(`--proxy`, `--resolve`, `--ca-file`). `pod-derp` of PodUtils/podcrates does
the work (T-128). No pair and no token are necessary: the ticket of the node
is its address, and the keys decide who comes in.

```sh
# On the host: the fingerprint of the key of the client.
podnet derp node --to 127.0.0.1:22 --peer CLIENT-FINGERPRINT --detach
# On the computer of the client:
ssh -o ProxyCommand='podnet derp connect TICKET' USER@HOST
```

* `podnet derp node --to TARGET` goes online at the first server of the list
  that answers its probe and its DERP handshake, and prints its ticket
  (`derp:` and one word of base32): the key of the node, its key on the
  server, and the server. `TARGET` is `host:port` or `unix:/path`. The key on
  the server comes from the key of the install, so a new start at the same
  server gives the same ticket.
* The servers: `--server HOST[:PORT][,HOST[:PORT]...]` (port 443 by default),
  else the fleet of the data of `pod-services`: the four servers for tailcat,
  then Tailscale's main fleet. `--main-fleet no` keeps the four servers alone.
  podnet holds no host of a DERP server.
* When the home of the node goes away (three failed connections in a row),
  the node moves to the next server of the list and prints its new ticket. It
  does not go back by itself. A client of the old ticket and of the same list
  tries the other servers of the list after the server of the ticket, 6 s for
  each, and stops after 30 s. So it finds the node only at one of the first
  servers of the list. After some minutes with no network, a node comes back at the
  server of its ticket.
* `podnet derp connect TICKET` copies stdin and stdout to the node. Give it the
  same `--server` list as the node (or none).
  If no link opens, the client lists each cause once. Use `-v` for each attempt.
* Each session runs the resumable layer (`pod-session`), with the end-to-end
  channel of `pod-e2e` above it (Noise XX with the key of each install, as
  `relay --seal`). The server sees the keys, the sizes and the times only.
  After the loss of a link, the client opens a new link, and the session goes
  on from the offsets of each end. The node keeps a session with no link for
  10 minutes; its replay memory is at most 64 MiB for all its sessions.
* The node admits the keys of `--peer FINGERPRINT` (repeat it) or `--allow
  FILE` (the form of `link listen --allow`); give one of them, else exit 64.
  The client checks that the node proves the key of the ticket. A key that an
  end refuses exits 77 at the client, and the node does not dial the target.
* A DERP node has 16 places for sessions. A client that ends by SIGHUP, SIGINT
  or SIGTERM says the end of its session first, so its place is free at once:
  `ssh` ends its `ProxyCommand` with SIGHUP. These clients leave their place
  taken for 10 minutes: one that ends by SIGKILL or with a lost link, one that
  a signal ends before the session is open, and one whose bytes on their way
  need more than 3 s at the signal (a large upload on a slow path). A node with
  no free place gives exit 75 and the reason. No flag changes this limit.
* The end of the input of `derp connect` ends one direction only: the answer of
  the target still comes.
* The end of the bytes of the target closes the standard output of `derp connect`, as for
  `relay connect --resume` (T-963).
* `--json` prints the ready document of the node as one JSON line: `ticket`,
  `server`, `fingerprint` and `target`. `--detach` prints the same document.
  `--run-for SECONDS` stops the node that time after the start of the
  command, with exit 0; a start that is not done then exits 124.
* Exit codes: 64 for a bad value (a ticket, `--server`, `--main-fleet`,
  `--to`), 69 when no server takes the node or the client, when the target does not
  answer, or when the session ends with an error, 75 when a server takes the client and
  the node does not answer there (it is stopped or offline), or when the node has no free
  place, 77 for a key that an end refuses, 78 when the two ends share no suite. The client
  asks each server one time, 20 s at most.
* `podnet send --derp` offers a node of the run at a DERP server as a way of the
  transit to a podnet receiver ([transfer.md](transfer.md), A DERP server).
* `podnet doctor` has the row `derp`: the first server of the list that
  answers derper's probe through the way out, and its round trip, or the
  reason why none does. `podnet doctor --derp-server LIST` probes your own
  servers ([doctor.md](doctor.md)).
* The step "The DERP road through a derper on the runner" of
  `.github/workflows/live.yml` runs a node and a client through a `derper` of a
  pinned version (v1.104.4) on the runner, then the row `derp` of the doctor
  and a transfer of 8 MiB by `send --derp` through the same `derper`.

## Hosts and limits

* A list in `--relay` (comma-separated) is a preference of order. A host that
  fails with an error that another host can repair, or that says nothing while
  a host after it opens, is tried last for 10 minutes. A host that opens is
  tried first for the same time. One failure moves a host. No host is left
  out. The record is a private file in the state directory
  (`pod-relay` of PodUtils/podcrates).
* The default relay with no list takes up to 3 alternates of its pool. A
  run reads the pool file again at the next connect when `pod-relay` wrote it
  again (after a mint), with no new start (T-680). podnet reads the file only
  when its time of change, its size or its inode changed. A list in `--relay`
  stays as it is.
* The default relay with no list puts first a host that is faster from this
  host (T-869). The first measure is the data path: the time from the end of
  the send of the DNS question of the check of a WARP session to its answer,
  kept for the host and the proxy of the relay stream that carries that
  session. A host whose median is at least 3 times and 40 ms faster than
  the one of the first host goes first. When the first host is on port 443
  and has no sample, a host whose median is under 40 ms goes first: no host
  can be 3 times and 40 ms faster than it. When the first host gets a sample,
  the first rule decides again. Each sample holds 24 hours, for the
  same proxy. A sample comes only from a session that a pool admitted as a
  lane (`warp proxy`, `warp run`, the WARP networks of the router), through
  a relay on port 443 and the proxy that podnet uses for the process. A
  sample counts once its session proved healthy: a check of the lane passed
  60 s or more after the first answer, the process stopped in order (a stop
  signal, the end of `--run-for`) while the lane was healthy, or the session
  ended with no failure. A kill or a crash leaves it held. The pool takes it
  back, also when it counts, when the checks of the lane condemn it, and the
  TCP probe (`--probe`) when it finds the path of that session dead; a stop
  never confirms such a session. One thread of the process writes the
  samples, in the order of the events. At most 1024 sessions have a sample
  at once; a later session gives no sample. When 1024 confirms wait, a new
  one is dropped (the sample stays held); a withdrawal is never dropped.
  The guarantee is weaker in two races: a confirm that runs when the
  session is condemned may commit, and the withdrawal comes after it; a
  withdrawal at the same time as the stop may miss the last write of the
  stop. Then the sample of a failed session can count until a later
  process takes it out or until it is 24 hours old. A failed open still
  puts its host back at once. The stop of the samples and
  the shutdown wait at most 2 s together. When the state directory cannot
  be written, a sample keeps its last state on disk: a held sample stays
  held, and no reader counts it; a sample that counted before a later
  failure of its session counts until a later write of the process takes it
  out. The writer tries again before its next write (at most once each
  second) and at the stop, also after the end of the session. With 256
  withdrawals that wait, the process writes and confirms no new sample. A
  sample that is still not out at the exit counts until it is 24 hours old.
  No proxy,
  a check that is off, a resend, a second server, DNS over TLS, a direct
  session and a session of `warp forward` give no sample. Else a host whose
  recent opens are 1.5 times and 100 ms faster goes first. A host that
  failed lately or rests stays last. The samples are in `relay-rank.json` in
  the state directory: each sample is under a digest of its host and proxy
  (the other fields of the file name hosts). A podnet before this version
  reads the file, and drops the samples when it writes it.
* The budget of a stream through the relay (the edge leg of a tunnel and the
  MASQUE leg of WARP) follows the `limits` of the pool document of the relay
  (`max_session_bytes`, `max_session_ms`): 4 MiB under the byte cap and 30
  minutes under the time cap. A relay with no `limits` gives 60 MiB and
  11.5 h. A byte cap above 64 MiB raises the budget only at a host that
  `--relay` names and at a host of the default relay: 4 MiB under the cap, and
  at most 95% of it. When such a relay publishes "no cap", a stream has no byte
  budget. At each other relay, the budget is never more than 60 MiB. The HTTP/2
  edge leg still counts the constants (T-163).
* This is the forward road. The sessions of a pair (`relay node`, `relay
  connect`) have their own limit, `limits.max_reverse_session_bytes`. A relay
  that publishes "no cap" for the forward road can have a limit there.
* `--relay-budget SIZE` or `PODNET_RELAY_SESSION_BUDGET` sets a session
  budget for the deployment (T-681): bytes, or a number with `k`, `m`, `g`
  or `t` (powers of 1024; `KiB`, `MiB`, `GiB` and `TiB` also), at least
  `1MiB`. The flag wins over the variable. The value can only
  lower the budget: the budget is the smaller of the value and the
  budget under the limits of the relay. A value that does not parse, or that is
  less than 1 MiB, exits 64 with one line that names the flag or the
  variable. The MASQUE leg of WARP and the HTTP/2 edge leg of a tunnel
  follow it (T-682).
* `podnet status` gives the time that is left of each cached relay token and
  of each stored pair in its key `relay` ([cli.md](cli.md)). A token or a
  pair with less than 10 minutes left is `expiring`, one past its expiry is
  `expired`. The relay sets the lifetime of each token. The end of a
  pair is the one of its last renewal by a node of this host.
* A pair is made on the control host of the relay only. The node and the
  operator use the first host of the list (T-200).

## Other uses of the relay

* `podnet serve --ingress relay --pair NAME` and `podnet git serve --ingress relay --pair NAME` put the
  file server and the git SSH server on the node of a pair ([serve.md](serve.md)).
* `podnet expose TARGET --via relay` starts a node for a local service ([forward.md](forward.md)).
* `podnet send --relay-pair NAME` runs the node of a stored pair for the time of a transfer: the last way of the
  transit to a podnet receiver, with the resumable layer ([transfer.md](transfer.md), The podnet relay).
* `--egress relay` (or `--transport relay`) sends the edge connection of a tunnel in a WebSocket to the
  relay ([tunnels.md](tunnels.md), "Edge protocol and transport"). `--egress relay` is also a network of
  `podnet forward` and of a router ([egress.md](egress.md)).
* `podnet warp nc --via-relay HOST PORT` and the relay path of the MASQUE connection ([warp.md](warp.md))
  use the same relay. `warp nc --via-relay` and the network `relay` send the name of the target to the relay. With
  `--resolve HOST=IP` the address goes, and the name does not (T-965; the table of [forward.md](forward.md)).
* `podnet relay connect` and `podnet relay node` take `--detach` ([background.md](background.md)).
* A program that uses the library gives a node a handler in place of a target:
  `relay_reverse::channel(depth)` returns a handler and a receiver. Each
  session that the relay opens is one end of a pipe; the receiver gives the
  other end with the session id. `relay_reverse::run_node_with` runs the node
  over the handler. No socket file is made, and a closed receiver refuses a
  session.
* `podnet doctor` tests the TCP and TLS path to the relay ([doctor.md](doctor.md)).

## SSH forward relay: `podnet ssh-relay`

Some hosted relays give a public URL for a unix socket through an SSH remote forward on port 443 (the
server prints the URL in its banner). `podnet ssh-relay` is the client for them. It publishes a unix
socket and keeps the session: when the relay ends a running session, podnet connects again with a backoff
and prints the new URL. If the first start fails before a session comes up, podnet prints the cause and
exits with no retry: exit 68 when the relay name does not resolve, or exit 69 when the relay or proxy
cannot be reached or does not answer in time. A failed SSH handshake names the cause (the relay closed the
connection before its SSH banner, or its banner is not SSH) and the step: `podnet doctor --ssh-relay`,
`--connect-proxy`, or another `--service` or `--server` (T-776).

```sh
podnet ssh-relay --socket /run/user/1000/origin.sock --detach
podnet ssh-relay --service serveo --socket /run/user/1000/origin.sock --detach
podnet ssh-relay --server relay.example.net:443 --user podnet \
  --url-skip dashboard.example.net --socket /run/user/1000/origin.sock --detach
```

* `--service NAME` selects a known relay. Its endpoints, its SSH user and its URL rule are data of
  `pod-services` (`pod_services::forward`). The default is `pinggy`. An unknown name exits 64 and lists the
  known relays. podnet holds no relay host.
* `--server HOST:PORT` replaces the endpoints of the relay. Use a port that the egress allows (443 for most
  proxies). With `--server` and no `--service`, the relay is not a known one: give `--user` and a URL rule
  (else exit 64). Without `--server`, podnet tries the plain SSH endpoints of the relay in order, and goes
  to the next endpoint on a transport error only.
* `--user USER` replaces the SSH user of the facts. podnet tries the methods in this order: a key made for
  the run (kept in memory only), no key (this also reads the list of methods of the relay), and an empty
  answer to keyboard-interactive (up to four rounds), when the relay offers it. It stops at the first
  success. It sends no password. When the relay takes none, the error names the methods that the relay
  offers. podnet checks RSA host keys (the relay Pinggy presents one) and keeps no known-hosts file.
* The banner of the relay can hold more than one URL, and a URL can cross two data frames. podnet reads the
  whole banner, then picks the URL. `--url-match TEXT` selects the tunnel URL: it holds this text (the
  tunnel domain of the relay). `--url-skip TEXT` removes a URL: it holds this text. Both are repeatable,
  and each replaces its list of the facts. The default skip list holds the dashboards of all known relays.
* `--remote-port PORT` (1 to 65535) is the port that the relay opens for the forward. A relay can refuse
  port 0 (the Sandhole demo needs 80). The service data of such a relay has the fact `remote-port`
  (`forward::Relay::remote_port`), and `--service sandhole` asks for port 80 from it. The flag replaces the
  fact. A relay with no fact gets port 0, and the relay chooses. `--server` with no `--service` has no
  fact. `--json` and the ready document show the port of the forward.
* `--socket PATH` is the unix socket of the origin. The relay opens one channel for each visitor, and
  podnet connects it to this socket. The origin must listen on the socket before the first visitor comes.
  The default is `origin.sock` in the private run directory of this user.
* `--connect-proxy HOST:PORT` reaches the relay through an HTTP CONNECT proxy. The default is a direct
  connection. `--proxy`, `--egress` and `--resolve` apply as for the other commands ([proxies.md](proxies.md)).
* `--json` prints each URL as one JSON line: `{"event": "ready" or "reconnected", "url", "remote_port",
  "relay"}`.
* The banner of the relay goes to stderr, with the prefix `[relay]`. `-q` hides it. The line of the URL on
  stdout stays.
* `--run-for SECONDS` stops the command that time after its start, with exit 0; a start that is not done then exits
  124 ([cli.md](cli.md)).
* `--detach`, `--name` and the other options of [background.md](background.md) work. The ready document
  has the URL. `podnet ps` shows the new URL after each reconnect.
* `podnet doctor --ssh-relay HOST:PORT --ssh-user USER [--connect-proxy HOST:PORT]` tests the relay with no
  session: the TCP connect (through the proxy of the process, or the given HTTP CONNECT proxy), the SSH banner
  and the login of the user. With no flag, it reads the relay of a running
  `ssh-relay` instance ([doctor.md](doctor.md)).
