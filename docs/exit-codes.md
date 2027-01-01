# Exit codes

podnet uses one table of exit codes. The constant is
`podnet_core::exit::CONTRACT`. The help of the binary prints the table from
that constant, and this document holds the same table. A test compares the
two.

| Code | Name | Meaning | Commands |
| --- | --- | --- | --- |
| 64 | usage | an unknown or malformed command, flag or value | each command |
| 66 | no-input | a key, identity, allow list, origin socket or input path that must exist is missing | link, send, receive, warp, tunnel, share, serve, git, relay |
| 69 | unavailable | a carrier, listener or relay disabled by policy, or not answering | link, relay, init, harness, service |
| 71 | os-error | key or identity file permissions or ownership are wrong, or a path cannot be made | link, serve, share, cover |
| 77 | no-perm | authentication failed or the peer is not in the allow list | link, send, receive, relay, service |
| 78 | config | a schema, policy, protocol or suite mismatch | init, rules, status, harness, link |

The router supervisor check (`podnet route --control unix:/PATH --alive`)
gives 0 when all local parts answer. It gives 69 when a part fails or the
control socket does not answer. An unknown guest or an unsupported request
gives 64.

## Why the codes stay distinct

A script that retries a failure with code 77 makes a different decision from
one that retries a failure with code 78. Code 77 is a refusal of the peer:
the allow list does not admit it. Code 78 is a mismatch of a configuration,
a protocol or a suite: a retry sends the same failing request. The codes in
the first table stay distinct for that reason. `tests/exit_contract.rs`
invokes the binary for each code and reads the status directly.

`podnet doctor` and `podnet bench` give 1 (failure), not 69, when no leg
can work or no request worked. A roots file of `--ca-file` or
`SSL_CERT_FILE` that podnet cannot use gives 78 in `podnet bench` also. `podnet doctor --private-only` gives 1 when a
probe target does not answer; `podnet doctor --offline` gives 0. A stop
signal (Ctrl-C, SIGTERM) ends `podnet doctor` before its verdict with one
line and 1. It ends `podnet bench` with the result of the requests done,
and the rule of the code stays. Their job is the check, and the check
failed. 69 is for the command that needs the service, for example
`podnet tunnel` and `podnet warp` when no edge leg worked.
`podnet man exit-status` gives the full list.

## How to read each code

- 64: the command line is wrong. podnet did nothing.
- 66: a file that must exist is absent. The line names the file.
- 69: the path is disabled by policy, or the service does not answer. The
  line names the policy or the service, not a timeout.
  `podnet service` gives 69 for a host with no systemd as its service
  manager, and for a name that no service has.
- 71: the identity file has a wide mode or the wrong owner. The line gives
  the mode to set.
- 75: the WARP API limits requests from `warp status`, `rotate` or `license` (HTTP 429). Try again later.
- 77: the peer is not in the allow list, or its authentication failed.
  `podnet warp status`, `rotate` and `license` give 77 when the WARP API refuses the device (HTTP 401, 403 or 404).
  `podnet service install` and `podnet service remove` also give 77 when
  they run with no root: they change the services of the host. Run them
  with `sudo`.
- 78: the configuration, the protocol or the suite does not match. The line
  names the part that does not match.

## `podnet relay connect`

A missing `--pair-file` or ways file gives 66. An unknown local pair name
gives 69 for `relay connect` and `relay stop`.

A program that has more than one way to a host reads the code to choose the
next step:

- 75: the same command soon can work. The node is offline or does not answer,
  the relay limits requests (HTTP 429), or the node is at its limit of sessions.
- 69: take another way. The relay is away, or a hop on the way refuses the
  connection. Also: the node did not reach its target, or it ended the session.
- 74: a byte of the session moved before the failure. Bytes can be missing, and what
  ran at the other end is not known: look at it before a new try.
- 77: look at the allow list. One end of `--seal` does not allow the key of
  the other end.
- 78: a new pair or another flag is necessary. The relay refuses the token
  (the pair ended or was stopped), or the two ends do not agree on the
  resumable layer.

`--wait SECONDS` sets the time for a node that is offline and for a relay that
does not answer ([relay.md](relay.md)). For a host with several ways, `relay
connect` tries each way itself: 69 says that no way answers
([relay.md](relay.md#several-ways-to-one-host)).

These codes come only while no byte was read from stdin and none was written to
stdout: another way then loses nothing. After the first byte, each failure is 74.
podnet reads no kind of input before the node lets the session in
([relay.md](relay.md#the-exit-code-of-a-command-on-stdin-and-stdout)). `derp connect`,
`connect --stdio`, `link dial`, `link p2p`, `warp nc` and `e2e` have the same rule.

Two causes can share one code: 75 is a node that is absent and one that is full, and 69 is a relay
that is away and a target that refuses. The line ends with one word for each cause, and `--json` gives it in `reason`
([relay.md](relay.md#the-reason-of-a-failure)).

Changes from v0.4.0-beta.32:

- A failure after the first byte of a session on stdin and stdout exits 74. Before, it
  had the code of its cause, most often 69 or 1.
- `podnet derp connect` to a node that does not answer exits 75. Before, it exited 124 or 69.

## `podnet relay status`

Each state of a pair has its own code: 0 the node stands, 73 it has no free place, 75 it is
absent, 78 the pair is over or stopped, 69 no way answers
([relay.md](relay.md#the-state-of-a-pair-podnet-relay-status)).

## The changes of a running router

`podnet route --control unix:/PATH` gives 0 when the change is in force. `--set-guest` and `--reload` change all that they
name, or nothing:

- 64: a key is wrong, or it cannot change while the router runs. The line names the key (`guests[0].mtu: it cannot
  change while the guest runs`). Also a port that another program has, a file that cannot be read, and an unknown guest.
- 69: no router answers, or a network of the new file did not come up.

`--events` gives 0 at a stop signal and at the end of `--run-for`, and 69 when the router ends.

## The start of `podnet route`

A start of `podnet route --config FILE` that fails gives one line on stderr
and one exit code. The line has this form:

```text
podnet: route start failed: stage=STAGE resource=RESOURCE reason=REASON exit=CODE: TEXT
```

STAGE names the step of the start. RESOURCE names the file, the path, the
address or the network (one word, with no secret). REASON is a word of the
table. TEXT is the cause, with no secret: the mask of podnet hides each
user part of a URL and the query of a URL, and the line names a network
spec with a user part, a query or a tailnet socket as `<hidden>`. A plain proxy address can stay. The line has
no newline in it, and no other line follows it.
A detached parent (`--detach`) exits with the code of its child.

| Stage | Exit | Reasons | Cause |
| --- | --- | --- | --- |
| config | 78 | invalid, unsupported | the file, a key, a spec, or a feature that this build does not hold |
| wire | 69, 64 | in-use, refused, not-a-socket | a socket at the path that another process has, or can have (69), a pump that did not start (69), a file of another kind at the path (64) |
| control | 69, 64 | in-use, refused, not-a-socket | a socket at the path that another process has, or can have (69), a file of another kind at the path (64) |
| door | 69, 64 | in-use, refused, not-a-socket | a door or its DNS door (UDP or TCP) that cannot bind (69), a TCP door on a loopback that no client reaches (69), a file of another kind at the path (64) |
| publish | 69 | in-use, refused | a published listener that cannot bind |
| network | 78, 69 | invalid, down | a network that the file or the build cannot give (78); each other failure of a network (69), and a WARP key that stays wrong until `--start-timeout`, or for 60 s without it (69). A network of the key `optional` that does not come up does not end the start |
| kernel | 78, 69 | invalid, refused, in-use | the kernel section (78); the namespace lock is held, the host refused it or the probe name gave no IPv4 address (69) |
| ready | 78, 69, 75 | invalid, unwritable, deadline | a ready file at the config file, in the run or a state directory, at the path of another endpoint, or a path that is not a regular file of this user with one name (78); a directory of the ready file that cannot be read (a permission or an I/O fault), a ready file that cannot be written, a door or a pump that failed before the commit point (no ready file is renamed), or a process with no whole identity (69); a write of the ready file that has not passed the commit point at `--start-timeout`, or a start that is not done at the deadline and 2 s more (the watchdog) (75, reason `deadline`) |
| any | 75 | deadline | `--start-timeout` (from the end of the check of the file) ended before the commit, and no network waited for the right key of WARP |

The order of the steps is: config, ready (the checks of the path),
publish, network, door, wire, control, kernel, ready (the commit). A
failure at a step undoes each step before it: the tasks stop and the
listeners close ([route-lifecycle.md](route-lifecycle.md)). The socket files
stay, as with v0.4.0-beta.27. A stop signal before the commit ends the start
with exit 0 and no line.

Changes from v0.4.0-beta.27:

- A network that does not come up exits 69. Before, it exited with the
  class of its failure (64, 68, 75 or 77, or 1 with no class). A network
  that the file or the build cannot give stays 78.
- A published listener that cannot bind exits 69 before the ready signals.
  Before, the router became ready, then ended with exit 1.
- 124 stays the code of a `--run-for` that ends before the router is ready, and
  of the `--ready-timeout` of `--detach`; 75 is the code of `--start-timeout`. A
  `--run-for` that ends after it exits 0.

`--check` keeps its lines and its codes (0, 78). `--check-bind` exits 69
when an endpoint is busy.

## The queue of jobs

`podnet offline job submit` and `podnet offline job collect` (T-688) also
give 65 and 75. 65 (data-error): the number of the job is in the queue
already. 75 (temp-fail): the job has no result at this time (it waits in the queue,
or it runs), or another runner holds the queue; collect it again later.
66 is an id that the queue does not hold, for example a second collect of
the same id (`no such job: ID`). 64 is a program that is not an absolute
path, a bad variable name or an id that is not `NUMBER-SENDER`.
[offline.md](offline.md), "The queue of jobs", has the full list.

## The test of the table

The test `the_help_holds_the_table_of_the_one_constant` reads the help of
`podnet --help` and compares each row with the constant. The test
`the_document_holds_the_same_table` reads this page and compares each row
with the same constant.

## The labels

Each number in this document is a code, not a measurement. The four labels
of a measurement are measured here, read from source, reported by a third
party and inferred. This document has no measurement, so it has no label of
that kind.
