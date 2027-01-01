# Background runs, autostart and system services

## Run in the background: `--detach`

```sh
podnet tunnel --port 3000 --detach --name web   # prints one JSON line, exits 0
podnet warp proxy --listen unix:/tmp/warp.sock --detach
podnet ps                                        # name, state, pid, URL or listen address
podnet logs web -f                               # -n LINES: only the last lines
podnet wait web                                  # the ready document again (exit 124 at --timeout)
podnet stop web                                  # or: podnet stop --all
```

`--detach` works with `tunnel`, `serve`, `share`, `demo`, `connect`,
`warp proxy`, `warp forward`, `warp tun`, `warp exec`, `relay node`,
`relay connect`, `ssh-relay`, `git serve`, `route`, `link listen`, `link connect`,
`net proxy`, `net switch`, `forward`, `wg serve` and `cover`. `forward` and `cover` have their own `--name` (a
name of a host, the name of the site): their instance name is `--instance NAME`. `exit` has no `--detach`: its
session is its stdin and stdout. The command runs in the foreground until it
is ready: until the public URL answers, or until the listener is bound.
Then it leaves the terminal (`setsid`, SIGHUP ignored, stdin to
`/dev/null`, stdout and stderr to its log), and the start prints one JSON
document on stdout. The lines of the instance before the ready go to stderr.

Each detached document has these keys; the keys of each command follow them:

| Key | Value |
| --- | --- |
| `command`, `event` (`detached`), `name`, `pid`, `log` | the instance |
| `schema`, `podnet` | 1, and the version line ([cli.md](cli.md), "JSON documents") |
| `url` | the URL for a client, or `null` when the command has none |
| `listen` | the first local listener (`tcp://HOST:PORT` or `unix:PATH`), or `null`. `link listen` gives the address of its carrier, in the form of the carrier: `HOST:PORT`, a path or a name |
| `listens` | each local listener, or `[]` |

* `tunnel`, `serve`, `share` and `demo`: `url` is the public URL (or the URL of `--local`).
* `git serve`: `url` is the tunnel URL, else the first URL of `http`, else the first URL of `ssh`. `http` and `ssh`
  list each URL. `listens` has each local listener (`--local`, `--ssh`).
* `route`: `listen` and `listens` are the `listen` of the doors; `doors` has their state.
* `forward`: `listens` has each bound listener (`tcp://ADDR:PORT`, `udp:ADDR:PORT`, `unix:PATH`, and
  `dns:ADDR:PORT` for `--dns`), with the port that port 0 took.
* `wg serve`: `listen` is `udp:ADDR:PORT`; `net` and `via` are the net of the peers and the way out.
* `cover`: `listen` is the bound `tcp://ADDR:PORT`.
* `relay node`: `url` is `null`; `pair`, `relay` and `target` name the pair.
* A reader of `.url` gets `null` (not a missing key) from a command that has no URL.
The instance keeps running when the shell or the terminal closes. A sandbox
or a container that kills each process of its run also ends it.

* A second start with the same name and the same arguments prints the same
  document and starts nothing. Other arguments exit 69; `--replace` stops
  the instance and starts the new one. When the instance runs another
  version or another build of podnet (for example after `podnet update`), a
  start with the same arguments says so in one line on stderr, and
  `--replace` starts the new program. `link listen` and `link connect`
  exit 64 for a name that a live link instance holds, also with the same
  arguments ([link.md](link.md), "Names for live links").
* Without `--name`, the name is the command and a hash of its arguments.
* `--ready-timeout SECS` (default 240: the check of a new public name takes up to 180 s): after it, the start stops the
  instance and exits 124 (as `timeout`). An instance that ends before it is ready gives its
  own exit code.
* A token or a proxy password on the command line goes to the environment
  of the instance, not to its arguments or its record. The record of a
  foreground `--name` (no `--detach`) has no secret either.
* The files are in `PODNET_RUN_DIR`, else `$XDG_RUNTIME_DIR/podnet/run/`, else
  `run` in the state directory (mode 0700): `NAME.json` (0600), `NAME.lock`
  (held while the instance runs), `NAME.secrets` (0600, only when the
  instance has a token or a proxy password: the variables that hold them)
  and `NAME.log` (0600, cut at 1 MiB, or at the size of `--log-max SIZE`; the
  part before goes to `NAME.log.1`). The size is read each 5 s, so a log can pass it by what comes in that time. Each start writes a line
  `podnet: ---- start TIME pid PID name NAME ----`, then its log lines from
  the start (also the lines before the ready, which the start shows too).
  The log has no colour codes.
* A supervisor starts the instance again when it ends, with a backoff of
  1 s doubled to 30 s, but not after exit 64 or 78, and not before the first
  ready. A planned end is not restarted: `--run-for` (and `--stop-after`
  and `--idle-secs` of `share`) end the instance for good (a crash or a
  kill still restarts it). `--run-for` counts from the start of each run, and
  a run whose start is not done then exits 124 ([cli.md](cli.md)). When the quick-tunnel service refused a provision with a
  `Retry-After` (HTTP 429), the next start waits that long (at most 1 h),
  and the run is not a quick failure. After 5 quick failures in sequence it
  runs `podnet.prev` (the binary before the last `podnet update`). A quick
  tunnel gets a new URL at a restart: `podnet ps` shows it, and the log has a
  line for it.
  `--no-restart` turns the supervisor off. `podnet stop` stops the supervisor
  and its instance.
* `podnet ps` shows the URL of an instance, else its first listener. Each
  other listener of `listens` of the ready document gets a row
  `listen ADDRESS`, and each forward a row `forward ...`.
* podnet never removes a lock file that a live process holds. When the
  record of a live instance cannot be read, `podnet ps` shows the instance
  with the state `unknown`, and `podnet stop` exits 69 and removes nothing.
  `podnet stop --all` goes on to the next instance after a failure.
* `podnet autostart add NAME --from INSTANCE` makes a detached instance start
  at boot too. It copies the arguments of the record and the secrets of
  `INSTANCE.secrets`.
* `podnet status` lists the instances. Each has the keys of `podnet ps --json` (`name`, `state`, `pid`,
  `supervisor`, `command`, `restarts`, `log`) and `url`, `listen` and `listens` of its ready document. A relay node adds `pair`,
  `expires`, `expires_in` and `renewed_at` ([relay.md](relay.md#the-end-of-the-pair)). `podnet ps
  --json` has the same keys, and `args`, `cwd`, `started` and the whole `ready` document.
* `--name NAME` with no `--detach` registers the process in the foreground
  (for a program that runs podnet as its child): it is not forked and not
  restarted, its stdout and stderr stay, and its log lines go to `NAME.log`
  too. `podnet ps`, `logs`, `wait` and `stop` see it. A second process with
  the name fails ("runs already") and exits 69, as a start with `--detach`
  and other arguments does: stop the instance first (`podnet stop NAME`), or
  use another `--name`. `--replace` needs `--detach`. `forward` and `cover`
  take `--instance NAME` for this.

## Autostart

`podnet autostart` starts a podnet command at boot and after a logout, with no
root. It uses a systemd user unit when `systemctl --user` answers, else an
`@reboot` line in the crontab. With neither, it prints the line to run at
login, writes no entry and exits 69. `--manual` installs no unit and no crontab line: it writes
the entry, prints the line to run at login and exits 0.

```sh
TUNNEL_TOKEN=... podnet autostart add web -- tunnel --url http://127.0.0.1:8080
podnet autostart list
podnet autostart list --json
podnet autostart add --manual web -- tunnel --url http://127.0.0.1:8080
podnet autostart remove web
```

* The arguments and the variables (`TUNNEL_TOKEN`, the proxy variables,
  `SSL_CERT_FILE`, `PODNET_*`) go to private files (mode 0600) in
  `<state>/autostart/`. `--token` and a `--proxy` with a password move to
  `TUNNEL_TOKEN` and `PODNET_PROXY`. The unit, the crontab line and the
  command line of the process hold no secret.
* The unit and the line run this binary by its absolute path. A binary in
  a directory that the host clears at a reboot or a logout (the temporary
  directory, `/tmp`, `/dev/shm`, `$XDG_RUNTIME_DIR`) is refused with exit 78;
  `/var/tmp` is kept across a reboot. The unit quotes for systemd (`%` and
  `$` are escaped), the crontab line for `sh`.
* An entry runs in the foreground under its service manager: `add`
  removes `--detach`, `--name`, `--ready-timeout`, `--log-max` and `--no-restart`, and
  says so.
* A systemd user manager stops at logout unless linger is on:
  `loginctl enable-linger`.
* `pod-unit` (PodUtils/podcrates) renders the unit and the crontab lines,
  and installs and removes them. The unit restarts the entry after a
  failure, not after exit 64 or 78. It has the lines of seccomp of the
  hardening of `pod-unit` that a user manager applies; the lines that a pod
  backend, a virtual network or the router needs are relaxed, each with its
  reason in a comment.
* `remove` deletes only what `add` wrote: the unit and the crontab lines
  have the mark `# Written by podnet autostart`. A unit or a crontab line
  of an older podnet (`# podnet autostart NAME`) counts as podnet's too.
* Each program that `add` or `remove` runs has a limit of 10 s.
* `podnet autostart run NAME --dir DIR` is the entry point of the unit and of the crontab line. It reads
  `NAME.args` and `NAME.env` in DIR and runs the command in the place of its own process. The default
  DIR is `<state>/autostart`, the directory of `add`. Use `podnet autostart run NAME` to run an entry
  by hand. The unit and the crontab line give `--dir`.
* `podnet autostart list --json` prints one document: `{"entries": [...]}`. Each entry has `name`,
  `args` (the arguments, with no secret), `env` (the names of the variables, not the values), `way`
  (`systemd`, `cron` or `manual`) and `line` (the run line).
* With no systemd user manager and no cron, `add` exits 69. Its error text
  gives a `nohup` line: put it in a login script (for example
  `~/.profile`). No entry is written, so a retry is clean. `add --manual`
  writes the entry, prints the same line and exits 0. A crontab that takes
  the line and keeps nothing also exits 69 with no entry.

## A system service

`podnet service` runs a podnet command as a hardened systemd service of the
system. root installs it, and the host starts it at each boot, with no user
logged in. Use `podnet autostart` on a host with no root.

```sh
sudo env TUNNEL_TOKEN=... podnet service install web -- tunnel --url http://127.0.0.1:8080
podnet service install web --print-unit -- tunnel --url http://127.0.0.1:8080
podnet service status web
podnet service status web --json
sudo podnet service remove web
```

* `install` writes the unit `/etc/systemd/system/podnet-NAME.service`, then
  enables and starts it. `pod-unit` (PodUtils/podcrates) renders and
  installs the unit. A unit that does not start is removed.
* The unit holds no secret. `TUNNEL_TOKEN`, the proxy variables,
  `SSL_CERT_FILE`, the `PODNET_*` variables, `--token` and a `--proxy` with a
  password go to `/etc/podnet/NAME.env` (mode 0600, of root). systemd reads
  this file before the start (`EnvironmentFile=`). A word of the command
  that looks like a secret is refused with exit 64.
* The service runs as an account of the service alone (`DynamicUser=yes`),
  or as `--user ACCOUNT`, which must exist and must not be root. podnet
  reads the account in the passwd database, then with `id -u`. root (the
  name, or an account of uid 0) gives exit 64 for `install` and for
  `--print-unit`. An account that is not on the host gives exit 64 for
  `install`, before the check of root.
* The state directory is fixed: `StateDirectory=podnet-NAME` and
  `PODNET_STATE_DIR=/var/lib/podnet-NAME`. Each start reads the same
  `warp.json`, so a restart makes no new WARP device.
* The unit has `LimitNOFILE=70000`, `Restart=always` (not after exit 64 or
  78), and each line of the hardening of `pod-unit`: `NoNewPrivileges=yes`,
  `ProtectSystem=strict`, `ProtectHome=tmpfs`, `PrivateTmp=yes`, the filter
  of system calls and the others. `AF_NETLINK` is added to the address
  families, as the kernel gives the addresses of the host by netlink.
* The tree is read-only for the service, and the homes are hidden. Put the
  files of the command (for example a `--config` file) under `/etc`. Give
  each other path that the service writes with `--write-path PATH`. The
  binary must not be under `/home`, `/root` or `/run/user` (exit 78): copy
  it to `/usr/local/bin`.
* A binary in a directory that the host clears at a reboot or a logout (the
  temporary directory, `/tmp`, `/dev/shm`, `$XDG_RUNTIME_DIR`) is refused
  with exit 78, as for autostart, also with `--print-unit`.
* `--print-unit` prints the unit and writes nothing. It needs no root. A
  binary under `/home`, `/root` or `/run/user`, or a `--user ACCOUNT` that is
  not on the host, gives a warning line on stderr, and the exit code is 0.
* `install` and `remove` need root: with no root they exit 77. The line of
  `install` names the command with `sudo` (for example
  `sudo podnet service install web ...`); the line of `remove` says
  `run it as root (such as with sudo)`. A host with no systemd as its
  service manager exits 69.
* `remove` removes the unit and `/etc/podnet/NAME.env`. The state directory
  stays: a new install takes it again. A name that no service has exits 69.
* `status` prints the unit, the state of systemd (`ActiveState`,
  `SubState`, `MainPID`, `NRestarts`), the mode of the file of variables,
  the state directory and each line of the hardening that the unit lacks.
