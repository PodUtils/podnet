# Exit codes

podnet uses one table of exit codes. The constant is
`podnet_core::exit::CONTRACT`. The help of the binary prints the table from
that constant, and this document holds the same table. A test compares the
two.

| Code | Name | Meaning | Commands |
| --- | --- | --- | --- |
| 64 | usage | an unknown or malformed command, flag or value | each command |
| 66 | no-input | a key, identity, allow list, origin socket or input path that must exist is missing | link, send, receive, warp, tunnel, share, serve, git |
| 69 | unavailable | a carrier, listener or relay disabled by policy, or not answering | link, relay, init, harness, service |
| 71 | os-error | key or identity file permissions or ownership are wrong, or a path cannot be made | link, serve, share, cover |
| 77 | no-perm | authentication failed or the peer is not in the allow list | link, send, receive, relay, service |
| 78 | config | a schema, policy, protocol or suite mismatch | init, rules, status, harness, link |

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
- 77: the peer is not in the allow list, or its authentication failed.
  `podnet service install` and `podnet service remove` also give 77 when
  they run with no root: they change the services of the host. Run them
  with `sudo`.
- 78: the configuration, the protocol or the suite does not match. The line
  names the part that does not match.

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
