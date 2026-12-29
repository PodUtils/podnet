# File server, file transfer and git hosting

This page gives `podnet serve` (a directory), `podnet share` (one transfer with a PIN)
and `podnet git` (git repositories). Each one has a local listener, a public quick tunnel
and the relay as roads to the visitors.

## Serve a directory

```sh
podnet serve ./public                   # DIR, or --dir DIR
podnet serve ./app --spa                # send index.html for unknown paths
podnet serve ./public --local 127.0.0.1:8080      # this host only, no tunnel
podnet serve ./public --local unix:/run/site.sock # a unix socket, no tunnel
podnet serve ./public --local 127.0.0.1:8080 --ingress tunnel  # both
podnet serve ./public --ingress relay --pair NAME     # through a relay pair
```

A directory that does not exist exits 66, and a path that is not a
directory exits 64. `git serve --root` has the same rule.

`--ingress` gives the road to the visitors:

* `tunnel` (the default with no `--local`): a public quick tunnel, or the
  named tunnel of `--token`.
* `relay`: the node of a relay pair (`podnet relay pair`). `--pair NAME`
  names the pair; the default is the pair with the most time left. The
  files listen on a private unix socket in the run directory, and the node
  connects each session of an operator to it. The operator runs
  `podnet relay connect NAME --listen tcp://127.0.0.1:8080` and opens
  `http://127.0.0.1:8080/`.
* `none` (the default with `--local`): only the local listeners.

`--local ADDR` (more than one is permitted) serves the same files on a
local listener:

* `ADDR` is `HOST:PORT`, `tcp://HOST:PORT` or `unix:PATH`.
* Port 0 takes a free port. podnet prints the bound address
  (`podnet: serve DIR on http://127.0.0.1:PORT/`). With `--json`, the
  `ready` line has `url` and `listen`.
* A unix socket has mode 0600. A socket that answers is refused (exit
  69; `--detach --replace` takes it over). `--replace` needs `--detach`
  (exit 64 with no `--detach`; [background.md](background.md)). A stale
  socket is removed. A file that is not a socket is refused (exit 64).
  podnet removes its socket at the end.
* A client can half-close its connection after the request (`nc -N`,
  `printf ... | podnet link dial`). It still gets the answer.
* An address in use is refused (exit 69).
* A loopback address that no TCP connect reaches (a host with no address on
  `lo`) is refused (exit 69), with the step: a unix socket. `--check` fails
  the row of that listener. `forward -L`, `connect -L` and each `--listen
  tcp://` of a loopback address do the same.
* `--check` with `--local` checks the directory (and `--spa`), each
  `--local` listener, and starts nothing: podnet binds a TCP address with no
  listen and closes it at once (an address in use fails the row), and a unix
  socket needs a directory that exists. With `--ingress tunnel`, the rows of
  the listeners come after the rows of the tunnel. `git serve --check` with
  `--local` or `--ssh` does the same for the root and each listener; it
  makes no host key. Each row names its flag (`local N`, `listen N` for
  `--listen` of `--acme`, `ssh N`). `--check` is refused with `--ingress relay`.
  With `--ingress none`, the tunnel flags have no effect, except `--auth-user`
  (see below). The `--json` ready line has `listens`, each listener.

### Serve at a peer through a running link (`--ingress peer:`)

`--ingress peer:FINGERPRINT/SERVICE` serves the files on the streams that the peer of a running `podnet link connect` opens for
the service SERVICE (T-297). The link instance is found as `forward` finds it: `PODNET_LINK_CONTROL`, else the control sockets in
the run directory.

```sh
podnet link connect /run/hub.sock --allow hub.allow --control /run/link.ctl   # hub.allow: HUB-FINGERPRINT services=files
podnet serve ./public --ingress peer:HUB-FINGERPRINT/files                                        # at the connector
podnet forward -L 8080=peer:CONNECTOR-FINGERPRINT/files                                           # at the hub: HTTP on 127.0.0.1:8080
```

* `serve` binds the file server (the router of `--local`) on a unix socket in a private directory (mode 0700) and asks the link
  instance, with the verb `accept` of its control socket ([link.md](link.md)), to send each stream for SERVICE to that socket. The
  service lasts while `serve` runs. When the instance ends, `serve` exits 69.
* The grant of the peer in the `--allow` file of the connector must name SERVICE (a bare key has every service). A name that the
  instance serves already (`--service`) exits 64. A link to another peer exits 77. No instance, or no link up, exits 69.
* `--ingress peer:` is refused (64) with `--local`, `--pair` and `--check`. `--list`, `--spa`, `--tar`, `--upload`, `--users` and
  `--pin` apply as on any listener. `--name` of the entry is not built: `--name` names the instance of `serve` (`--detach`).

Proof: `tests/service_serve_ingress.rs`.

### Serve at a peer (`--at`)

`--at` makes the serving process the link listener. Use it when no `link connect` runs.

`--at peer:FINGERPRINT/SERVICE --at-listen ADDRESS` serves the files to one peer of a link, on a stream of the service SERVICE (T-297):

```sh
podnet serve ./public --at peer:CLIENT-FINGERPRINT/files --at-listen /run/files.sock
podnet link dial /run/files.sock --peer SERVER-FINGERPRINT --service files   # the peer: HTTP on stdin and stdout
```

* The file server is the one of `--local`: the same router, the same index, range and `HEAD` answers. `--list`, `--spa`, `--tar`,
  `--upload`, `--users` and `--pin` apply. A directory has no listing unless `--list` is given (a directory with no `index.html`
  answers 404).
* A link listener (as `podnet link listen ADDRESS`, see `docs/link.md`) runs at `--at-listen ADDRESS`. A query `?carrier=NAME` on the
  address picks another carrier. Only the peer of `--at` is admitted (an other key exits 77 at the dialer). The fingerprint is the
  one that `podnet link status` shows. The file server is bound on a unix socket in a private directory (mode 0700), which is removed
  at the end.
* `--at` and `--at-listen` need each other. `--at` is refused with `--ingress`, `--pair`, `--local` and `--check`. A bad spec exits 64.
* `--name` of the entry is not built: `--name` names the instance of `serve` (see `--detach`). The form `peer:FINGERPRINT` is the only
  one.

Proof: `tests/service_serve_at.rs`.

### HTTPS on a public port (`--acme`)

`--acme DOMAIN --listen tcp://ADDR:PORT` serves the files over HTTPS on a
public TCP listener, with a certificate for DOMAIN from an ACME CA (RFC
8555). `git serve` takes the same flags for smart HTTP. Off by default.

```sh
podnet serve ./public --acme files.example.com --listen tcp://0.0.0.0:443
podnet git serve --root ./repos --anon-read \
  --acme git.example.com --listen tcp://0.0.0.0:443
```

* DOMAIN must point to this host, and the CA must reach TCP port 443 of
  DOMAIN. The listener answers the challenge TLS-ALPN-01 (RFC 8737) itself:
  podnet needs no other port and no other server. A port other than 443
  needs a forward of port 443 to it (podnet writes a warning).
* The CA is Let's Encrypt (the directory of `letsencrypt-acme` of
  `pod-services`). `--acme-directory URL` gives another CA (an `https://`
  URL; another URL exits 64). `--ca-file` gives the roots of a test CA, for
  example Pebble. The requests to the CA use `--proxy` and `--egress` as
  each other client of podnet.
* `--acme-email ADDRESS` gives the account a contact (`mailto:ADDRESS`,
  RFC 8555): the CA can then warn about the end of a certificate. Give one
  e-mail address (`LOCAL@DOMAIN`, no `,` and no `?`); another text exits
  64. A new account gets the contact; an account that exists takes it at
  the next order. With no `--acme-email`, the account has no contact. A
  contact that the CA refuses ends the first order (exit 69), and the line
  names the contact.
* podnet keeps the account key and the certificate in
  `acme/HOST-DIGEST/` of the state directory: each directory has mode 0700,
  `account.key` and `DOMAIN.pem` (the key and the chain in one file) have
  mode 0600. A restart serves a kept certificate at once and asks the CA for
  nothing, while the certificate holds and names DOMAIN.
* podnet renews the certificate 30 days before its end (at a third of its
  life for a short certificate). A renewal that fails keeps the certificate,
  writes a warning, and tries again after 5 min, doubled up to 6 h. Each
  connection after a renewal gets the new certificate.
* The log has the lines `acme.account` (a new account at the CA),
  `acme.issued` (a certificate and its renewal time), `acme.held` (a kept
  certificate) and `acme.renewal` (a renewal that failed).
* podnet prints the ready line only after the first certificate. The URL is
  `https://DOMAIN/`; with `--json`, `listen` is the bound address.
* `--listen` is `tcp://ADDR:PORT`. `ADDR:PORT` with no `tcp://` exits 64, also
  with `--check`.
* `--check` checks the form of `--listen`, and its bind in the row `listen 1`
  after the rows of `--local`. It checks DOMAIN, `--acme-email` and
  `--acme-directory` with the rules of the start: a value that the start
  refuses fails the check with the same line and exit 64. It asks the CA
  for nothing.

| Exit | Cause |
| --- | --- |
| 64 | A DOMAIN that TLS-ALPN-01 cannot prove (an IP address, a wildcard, a name with no dot, a bad label), a `--listen` that is not `tcp://ADDR:PORT`, an `--acme-directory` that is not `https://`, an `--acme-email` that is not one e-mail address, `--acme` with `--at` or `--ingress peer:`. |
| 69 | `--listen` cannot be bound, or the first order failed: the CA refused, gave a problem or did not answer. The line names the CA and the step (`the directory`, `the account`, `the order`, `the challenge`, `the authorization of DOMAIN`, `the finalization`, `the certificate`). |
| 71 | The state of ACME cannot be kept or read (no private directory). |
| 78 | No state directory (`PODNET_STATE_DIR=none`): a restart must find the certificate. |
| 124 | The first order did not end in 600 s. |

Proof: `cargo test -p podnet-serve --lib acme` (with a whole order against the stand-in CA of `pod-acme`: TLS-ALPN-01 on the
listener, the kept chain, the contact of the account, a refused contact; T-645), and the `live.yml` step "HTTPS with a
certificate of ACME (Pebble)".

`podnet serve` serves only the files in `--dir`:

* A symlink is served only when its real path is in `--dir`.
* A name that starts with a dot (`.git`, `.env`) is not served.
* Only regular files and directories are served (no FIFO, socket or
  device).

Each other path answers 404. With `--spa`, an unknown path answers the
`index.html` with status 200.

With `--tar`, `GET /PATH/?tar` gives the directory `PATH` as one ustar
archive (`application/x-tar`, `PATH.tar`). The archive has the same rules:
no dot name, no link out of `--dir`, no FIFO, socket or device. A link to a
directory is not followed. A name that does not fit in ustar (more than 255
bytes) is left out with a warning. Without `--tar`, `?tar` has no effect.
With `--list --tar`, the HTML listing of each directory has a link to
`?tar`.

```sh
podnet serve --dir ./public --tar --local 127.0.0.1:8080
curl -fsS 'http://127.0.0.1:8080/docs/?tar' | tar -xf -
```

With `--list`, a directory with no `index.html` answers a listing of its
files. A browser gets HTML: the name, the size and the time of the last
change (UTC, `YYYY-MM-DD HH:MM`) of each entry. A request with
`Accept: application/json` gets
`{"path": "/docs/", "entries": [{"name", "type", "size", "modified"}]}`,
with `type` `dir` or `file` and `modified` in seconds after the Unix epoch.
The listing has the same rules: no dot name, no link out of `--dir`, no
FIFO, socket or device. A directory path with no `/` at its end goes to
the path with the `/` (308).

```sh
podnet serve --dir ./public --list --local 127.0.0.1:8080
curl -fsS -H 'Accept: application/json' http://127.0.0.1:8080/docs/
```

### Users, roles and a PIN

The file server checks its visitors itself, on each listener (`--local`,
the tunnel and the relay):

* `--users FILE`: the users (HTTP Basic). Each line is
  `USER:ROLE:HASH` or `USER:ROLE:@PASSWORD-FILE`. `ROLE` is `read` or
  `write`; a write user can also read. A relative `PASSWORD-FILE` starts at
  the directory of `FILE`. `FILE` and each password file must have mode
  0600. An empty line and a line that starts with `#` are skipped.
* `--auth-user USER --auth-password-file FILE`: one more user, with the
  write role.
* `--pin`: the files are locked with a 6-digit PIN, as `share --password`
  (the unlock flow is under `podnet share`).
  podnet prints the PIN (`pin` in the `--json` line). With no users, the
  PIN gives the write role. The line `podnet: unlock` (`unlock` in the
  `--json` line and in the ready document: `/__podnet/unlock`) tells how a
  client opens the site: POST the form fields `password=PIN` and
  `next=PATH` to `/__podnet/unlock`. The answer sets the cookie `podnet_pin`.
* `--anon-read`: a GET or HEAD needs no user and no PIN. A change still
  needs a write user (or the PIN).

A request with no user or a wrong password gets 401 with a Basic
challenge. A read user that sends a change gets 403.

`podnet serve --hash-password` reads a password from the first line of
stdin and prints its hash (`pbkdf2-sha256$ITERATIONS$SALT$KEY`, PBKDF2 with
HMAC-SHA256, hex).

`podnet serve --add-user USER:ROLE --users FILE` reads a password from the
first line of stdin and adds the line `USER:ROLE:HASH` to `FILE`. A new
`FILE` gets mode 0600. An old `FILE` must be private, as for `--users`. A
user that is in `FILE` already is refused (exit 64): `--replace-user`
replaces its line.

```sh
printf '%s\n' "$PASSWORD" | podnet serve --hash-password
# pbkdf2-sha256$210000$...$...
printf '%s\n' "$PASSWORD" | podnet serve --add-user alice:read --users users
podnet serve --dir ./public --list --users users --local 127.0.0.1:8080
curl -fsS -u alice http://127.0.0.1:8080/
```

### Uploads

With `--upload`, a write user (or a visitor with the PIN) can add files:

* `PUT /PATH` writes the body to the file `PATH` (`curl -T`). A new file
  gets 201, a replaced file 204. The directory of `PATH` must exist (else
  409).
* A multipart form `POST` to a directory adds each file of the form to the
  directory. A name in use gets a number (`name-1.ext`); no file is
  replaced. The listing of `--list` shows the form to a write user, with
  the limit of `--max-upload` (`Max 95.4 MiB per upload`).
* A file goes to a hidden part file (mode 0600) first. A rename gives it
  its name when it is complete: a reader never sees a part of a file.
* `--max-upload BYTES` (default 100000000) is the most bytes of one
  request. A larger `Content-Length` gets 413 before podnet reads the
  body. A larger body with no `Content-Length` gets 413 at the limit. No
  file stays.
* A name that starts with a dot (also `..`), a link out of `--dir` and a
  read user are refused (403 or 409).

```sh
mkdir -p share/inbox
printf '%s\n' "$PASSWORD" | podnet serve --add-user bob:write --users users
podnet serve --dir ./share --list --upload --users users --local 127.0.0.1:8080
curl -fsS -u bob -T report.pdf http://127.0.0.1:8080/inbox/report.pdf
```

The library type `podnet::origin::StaticDir` has the same rules. It also
applies them to the directory index and to the SPA index.
`podnet::feature::StaticServer::respond` gives a `StaticResponse`. Its
`body` is a reader (`std::io::Read`) that reads the file when you read
it, and `write_to` writes the head and the body. A file of any size is
served with a bounded memory.

## Git hosting

`podnet git` serves the git repositories of a root with the installed
`git` (`git http-backend`, `git upload-pack`, `git receive-pack`):

```sh
podnet git init --root ./repos app      # the bare repository ./repos/app.git
podnet git serve --root ./repos --anon-read \
  --push-user me --push-password-file ./pass   # smart HTTP through a quick tunnel
podnet git serve --root ./repos --local 127.0.0.1:8080 --ssh 127.0.0.1:2222 \
  --users users --authorized-keys ~/.ssh/authorized_keys --ingress none
podnet git serve --root ./repos --ingress relay --pair NAME \
  --authorized-keys ~/.ssh/authorized_keys     # SSH through a relay pair
podnet git urls --root ./repos          # the clone URLs and the host key
```

- `git init` prints the directory of the bare repository. A second `git init`
  of an existing bare repository passes and changes nothing. Another file or
  directory at the path is refused (exit 64).
- A fetch needs the read role: `--anon-read`, or a user of `--users`. A
  push needs the write role: `--push-user`, a write user of `--users`, or
  a key of `--authorized-keys` (ed25519 and ECDSA only).
- `--create-on-push`: a push of a write user to a new path makes a bare
  repository there.
- The SSH host key is ed25519. podnet makes it one time
  (`git/ssh_host_ed25519_key` in the state directory, or `--host-key`).
- The operator of a relay pair clones with
  `GIT_SSH_COMMAND="ssh -o ProxyCommand='podnet relay connect NAME'" git clone ssh://git@NAME/REPO`.
- Limits: the quick tunnel takes at most 100 MB in one request body, so a
  larger push over HTTPS fails; a clone has no limit. A session through
  the node of `--ingress relay` goes past the byte limit of the relay when the
  pair states the resumable layer (the default of `podnet relay pair`). With a
  pair of `relay pair --plain`, a clone or push over that limit fails
  ([relay.md](relay.md)).
- `podnet doctor` reports a missing `git`.

## Share files

```sh
podnet share --mode upload --password                 # receive files, with a PIN
podnet share --mode download --file ./report.pdf      # send one file
podnet share --file ./photos                          # send a directory as one tar
podnet share --file ./report.pdf --local 127.0.0.1:8080  # no tunnel
podnet share --mode proxy --port 3000                 # share a local port, with a PIN
podnet share --mode proxy --unix /run/api.sock        # share an HTTP unix socket, with a PIN
podnet share --mode upload --dir /tmp/inbox --stop-after --idle-secs 600
```

* Give a mode: `--mode upload` (or `--dir DIR`), `--file FILE`, `--port
  PORT` or `--unix PATH`. A bare `podnet share` is a usage error (exit 64),
  and opens no session. A `--unix` path that does not exist exits 66, a path
  that is not a socket exits 64, as for `tunnel --unix`. A `--file` that does
  not exist exits 66, and a `--file` that is no regular file or directory
  exits 64. A `--dir` that is no directory exits 64; a `--dir` that podnet
  cannot make (no permission) exits 71. With `--mode upload` and no `--dir`, the files go
  to `~/Downloads/podnet` (or `~/podnet-uploads` when `~/Downloads` does not
  exist).
* The public path is `/s/<token>/`. The token has 32 random bytes, and a
  path with another token answers 404.
* `--password` adds a 6-digit PIN. The host shows the PIN, and the line
  `podnet: unlock` (`unlock` in the `--json` line), as for `serve --pin`. The PIN check uses
  a constant-time compare. After 10 wrong codes, no code opens the session:
  start a new one. Requests at the same time get at most 10 compares in
  total. A correct code sets the count of wrong codes to 0. After the
  unlock, the browser goes back to a path of the same site only.
* A client unlocks with one POST of a form to `/__podnet/unlock` of the
  same site, with the fields `password` (the PIN) and `next` (the path to
  go to). The answer is 303 with the cookie `podnet_pin`. Each later
  request sends the cookie. The PIN is not HTTP Basic, and not a header.
  The same flow opens `serve --pin`:

  ```sh
  curl -c jar -d "password=$PIN&next=/" "$ORIGIN/__podnet/unlock"
  curl -b jar "$URL"                                   # the files
  curl -b jar -T file.txt "$URL/file.txt"              # an upload (--upload)
  ```

* The unlock cookie has `HttpOnly`, `Secure` and `SameSite=Lax` on the
  tunnel, the relay, the virtual network and a unix socket. On a plain-HTTP
  TCP listener (`--local HOST:PORT`) the cookie has no `Secure`: a browser
  does not keep a `Secure` cookie of a plain-HTTP origin that is not the
  loopback, so the PIN could not open the gate from the LAN. On that
  listener the PIN and the cookie go over plain HTTP in each request, and
  `Secure` protects nothing. A request with `X-Forwarded-Proto: https` or
  `Forwarded: proto=https` (a proxy of TLS in front of the listener) keeps
  `Secure`. Use the tunnel, or a proxy of TLS, when the network is not
  trusted. An unlock POST from another site (`Sec-Fetch-Site`, or an
  `Origin` that is not the host) gets 403 and uses no try. A client that
  knows the URL can still use the 10 tries: the edge does not give podnet
  the address of the visitor, so the limit is for the session, not for
  each visitor.
* A locked GET or HEAD gets the PIN page with 200 (for a browser). A locked
  request with another method (an upload POST, an API call) gets the page
  with 403, and nothing is done. A wrong PIN gets 403.
* The upload limits are 512 MiB for each file, 32 files and 4 GiB in total
  for each session. A request over a limit gets 413, and no file of that
  request is saved: each file waits in a hidden `.part` file until the
  request ends. A body with no data for 60 s gets 408 and leaves no file.
* An uploaded file has mode 0600 (only the user of podnet can read it),
  with each umask.
* One upload request holds at most `--max-request` bytes (default
  100000000, the limit of the Cloudflare edge for one request body). Each
  field of the request counts, also a field with no file. A
  larger `Content-Length` gets 413 and saves nothing: podnet reads the body
  and drops it first (until its end, a pause of 5 s, or 120 s), because an
  answer before the end of the upload does not reach the visitor reliably
  through the edge. The page refuses such a selection before it sends. To
  send more, use more uploads.
* A directory in `--file` goes as one ustar stream (`DIR.tar`), with the
  rules of `serve --tar`: no dot name, no link out of the directory, no
  FIFO, socket or device.
* `--local ADDR` serves the session on a local listener (HOST:PORT,
  tcp://HOST:PORT or unix:PATH, as `serve --local`) and makes no tunnel.
  podnet prints the session URL (`url` and `path` in the `--json` line).
  It is for upload and download; proxy mode needs the tunnel.
* A download name that is not ASCII goes in `filename*=UTF-8''...` (RFC
  5987), with an ASCII `filename=`.
* `--stop-after` stops the session after the first transfer. `--idle-secs`
  stops it after a time with no activity. The idle clock starts when the
  session serves, not before the provisioning.
* Each reply of a share session has `Cache-Control: no-store`. In proxy
  mode, the replies of the local server keep their own headers.
* A download answers `If-None-Match: *` and a weak tag (`W/"..."`) with
  304.

## Deferred responses

`src/defer` is the response cache of a relay (T-371, GitHub #494; `podnet::defer`). It is a library primitive: as of 2026-11-20 no road of the
CLI runs it.

* The first request of a key is served live, with the origin's own timing. Its answer is then prepared for the next request of
  the same key. The next request is served from the prepared copy after half of the origin's delay: the copy was made while
  the last client was served, and it never replaces a response on its way (DEFER-1 and DEFER-4).
* A miss is live, with the origin's timing. A miss that is faked is not a path of the cache.
* The chunk size of `Defer::new` bounds the bytes of one prepared response. A larger response is served live each time, so the
  bandwidth that the cache adds stays within the chunk (DEFER-2).
* A response can carry a control stream inside bytes that an HTTP/1.1 application parses (GitHub #494). `Defer::carrying`
  takes a `Carrier`; `Carrier::push` queues one frame, and splits a payload over 1024 bytes. `Defer` adds the next frame to
  the head of the response as `x-pod-carrier: HEX`, before the blank line, on both the live and the replayed answer; the
  prepared copy stays without it. HEX is `[u32 big-endian length][payload]`; `defer::carrier::frames` decodes every such
  header of a response. One frame goes in each response, and only when the response with the line fits the chunk: else the
  frame waits for a later response (DEFER-2). The status line, `Content-Length` and the body are unchanged, and an HTTP/1.1
  parser ignores the unknown header.
* `podnet::defer::Generator` gives request/response alternation at human timescales for the tests. Its profiles are data files
  under `src/defer/profiles/`: a page load, a video call, a terminal and a file transfer. A new application is a new file
  (SIM-1 to SIM-4). It is a tool of the tests and of the classifier harness, not a mode of a road.
