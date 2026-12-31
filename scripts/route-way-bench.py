#!/usr/bin/env python3
"""Measure the ways of one guest of `podnet route` on the same host.

    python3 -I scripts/route-way-bench.py --podnet PODNET [--way NAME=SPEC ...]
        [--state DIR] [--rounds N] [--small URL] [--medium URL] [--large URL]
        [--no-large] [--json FILE]

For each way (default: out=process and warp=warp:lanes=4) the script starts a
router with one guest on a `unix-eth:` wire (MTU 65520, `dns: fake`). The guest is a
network namespace with a TAP device: it needs user namespaces, /dev/net/tun,
`unshare`, `ip` and `curl`, and no root. The ways take turns, one round after
the other. Each round gives, for each way:

* start: the time from the start of the router to its ready file, and to the end of
  the first request of the guest;
* single: 20 commands one after the other, each a new process with one small
  request: the times of TCP connect, of the end of TLS and of the whole request
  (`curl`; the guest asks the DNS of the router for each name one time before);
* echo: 20 small requests on one open connection;
* medium and large: one download on one connection;
* burst: 32 downloads of the small file at once, each in a process of its own.

The table has the median of the rounds. A value that failed is `-`, and the count
of the failed requests is in the row `failed`. --json writes each round.

The network `warp` registers a WARP device one time and keeps it in DIR (default: a
directory of the state of the user). The pump of the guest is Python, in two
processes: compare the ways with each other, not with another tool.

Exit 0: each way gave a result. Exit 1: a way gave none. Exit 2: a usage error.
"""

import argparse
import fcntl
import http.client
import json
import os
import socket
import ssl
import statistics
import struct
import subprocess
import sys
import tempfile
import time
import urllib.parse
from pathlib import Path

SMALL = "https://speed.cloudflare.com/__down?bytes=10000"
MEDIUM = "https://speed.cloudflare.com/__down?bytes=25000000"
LARGE = "https://ash-speed.hetzner.com/1GB.bin"
SINGLES, BURST, MTU = 20, 32, 65520
NET, GUEST, GATEWAY = "10.66.0.0/24", "10.66.0.2/24", "10.66.0.1"
PROXY = ("http_proxy", "https_proxy", "all_proxy", "no_proxy")


def config(root, spec, state):
    """The router file of one way."""
    return f"""networks:
  way: {spec}
state_dir: {state}
control: unix:{root}/ctl
guests:
  - wire: unix-eth:{root}/wire
    name: bench
    net: {NET}
    via: way
    mtu: {MTU}
    tcp_buffer: 1048576
    dns: fake
"""


# The part that runs in the namespaces of the guest.


def tap():
    fd = os.open("/dev/net/tun", os.O_RDWR)
    # TUNSETIFF with IFF_TAP and IFF_NO_PI.
    fcntl.ioctl(fd, 0x400454CA, struct.pack("16sH22x", b"eth0", 0x0002 | 0x1000))
    return fd


def pump(fd, wire):
    """Carry the frames between the TAP device and the wire in two processes."""
    if os.fork() == 0:
        while True:
            wire.send(os.read(fd, 70000))
    if os.fork() == 0:
        while True:
            frame = wire.recv(70000)
            if not frame:
                os._exit(0)
            os.write(fd, frame)


def lookup(host):
    """The address that the DNS of the router gives for `host`."""
    name = b"".join(bytes([len(part)]) + part.encode() for part in host.split("."))
    query = struct.pack(">6H", 7, 0x0100, 1, 0, 0, 0) + name + struct.pack(">BHH", 0, 1, 1)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as ask:
        ask.settimeout(2)
        for _ in range(10):
            try:
                ask.sendto(query, (GATEWAY, 53))
                return socket.inet_ntoa(ask.recv(512)[-4:])
            except socket.timeout:
                pass
    raise OSError(f"no answer of the router for {host}")


KNOWN = {}


def address(url):
    host = urllib.parse.urlsplit(url).hostname
    if host not in KNOWN:
        KNOWN[host] = lookup(host)
    return host, KNOWN[host]


def curl(url, *more):
    host, ip = address(url)
    more = ["--resolve", f"{host}:443:{ip}", *more]
    form = "%{http_code} %{time_connect} %{time_appconnect} %{time_total} %{size_download} %{speed_download}"
    return ["curl", "-sS", "-o", "/dev/null", "-w", form, *more, url]


def parse(out):
    """The numbers of one `curl`, or None when the request failed."""
    words = out.split()
    if len(words) != 6 or words[0] not in ("200", "206"):
        return None
    connect, tls, total, size, speed = map(float, words[1:])
    return {"connect": connect, "tls": tls, "total": total, "size": size, "speed": speed}


def fetch(url, limit):
    done = subprocess.run(curl(url, "-m", str(limit)), stdout=subprocess.PIPE, text=True)
    return parse(done.stdout) if done.returncode == 0 else None


def echo(url):
    """The times of small requests on one open connection."""
    at = urllib.parse.urlsplit(url)
    (host, ip), times = address(url), []
    try:
        tcp = socket.create_connection((ip, 443), timeout=20)
        tcp.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        conn = http.client.HTTPSConnection(host, timeout=20)
        conn.sock = ssl.create_default_context().wrap_socket(tcp, server_hostname=host)
        for _ in range(SINGLES + 1):
            began = time.monotonic()
            conn.request("GET", f"{at.path}?{at.query}")
            conn.getresponse().read()
            times.append(time.monotonic() - began)
    except (OSError, http.client.HTTPException) as e:
        print(f"echo: {e}", file=sys.stderr)
    # The far side can need more time for the first one.
    return times[1:]


def burst(url):
    began = time.monotonic()
    pipes = {"stdout": subprocess.PIPE, "text": True}
    all_of_them = [subprocess.Popen(curl(url, "-m", "60"), **pipes) for _ in range(BURST)]
    got = [parse(one.communicate()[0]) for one in all_of_them]
    return time.monotonic() - began, [one for one in got if one]


def middle(values):
    return statistics.median(values) if values else None


def guest(args):
    """Bring the guest up, measure, and print one JSON object."""
    fd = tap()
    for line in (
        "link set lo up",
        f"link set eth0 mtu {MTU} up",
        f"addr add {GUEST} dev eth0",
        f"route add default via {GATEWAY}",
    ):
        subprocess.run(["ip", *line.split()], check=True)
    wire = socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    # A frame of the MTU needs more than the default buffer.
    wire.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 4 << 20)
    wire.connect(str(Path(args.guest, "wire")))
    pump(fd, wire)

    out, failed = {}, 0
    for _ in range(30):
        if fetch(args.small, 20):
            out["first_s"] = time.time() - args.began
            break
        failed += 1
        time.sleep(0.2)
    singles = [fetch(args.small, 20) for _ in range(SINGLES)]
    failed += singles.count(None)
    singles = [one for one in singles if one]
    for key in ("connect", "tls", "total"):
        value = middle([one[key] for one in singles])
        out[f"single_{key}_ms"] = value and value * 1000
    value = middle(echo(args.small))
    out["echo_ms"] = value and value * 1000
    for name, url, limit in (("medium", args.medium, 120), ("large", args.large, 600)):
        if url:
            one = fetch(url, limit)
            failed += one is None
            out[f"{name}_mb_s"] = one and one["speed"] / 1e6
    seconds, got = burst(args.small)
    failed += BURST - len(got)
    out["burst_s"] = seconds
    out["burst_slowest_s"] = max((one["total"] for one in got), default=None)
    out["failed"] = failed
    print(json.dumps(out), flush=True)


# The part that runs on the host.


def round_of(args, spec, state):
    """One router and one guest over the way `spec`; None when it gave no result."""
    with tempfile.TemporaryDirectory(prefix="way-bench-") as root:
        file, ready = Path(root, "route.yml"), Path(root, "ready.json")
        file.write_text(config(root, spec, state))
        began = time.time()
        route = [args.podnet, "route", "--config", str(file), "--ready-file", str(ready)]
        with open(Path(root, "log"), "w+") as log:
            router = subprocess.Popen(
                [*route, "--start-timeout", "70"], stdout=subprocess.DEVNULL, stderr=log
            )
            try:
                while not ready.exists() and router.poll() is None:
                    time.sleep(0.005)
                start = time.time() - began
                if router.poll() is not None:
                    log.seek(0)
                    print(f"{spec}: the router did not start\n{log.read()}", file=sys.stderr)
                    return None
                me = [sys.executable, "-I", os.path.abspath(__file__)]
                urls = ["--small", args.small, "--medium", args.medium, "--large", args.large]
                done = subprocess.run(
                    ["unshare", "--user", "--map-root-user", "--net", "--pid"]
                    + ["--fork", "--kill-child", *me, "--guest", root]
                    + ["--began", str(began), *urls],
                    stdout=subprocess.PIPE,
                    text=True,
                    env={k: v for k, v in os.environ.items() if k.lower() not in PROXY},
                )
            finally:
                router.terminate()
                router.wait()
    if done.returncode != 0:
        return None
    return {"start_s": start, **json.loads(done.stdout)}


def table(names, rounds):
    keys = dict.fromkeys(key for one in rounds for key in one["result"] or {})
    print("| | " + " | ".join(names) + " |")
    print("| --- |" + " --- |" * len(names))
    for key in keys:
        row = []
        for name in names:
            mine = [r["result"] for r in rounds if r["way"] == name and r["result"]]
            values = [one[key] for one in mine if one.get(key) is not None]
            if key == "failed":
                row.append(str(sum(values)))
            else:
                row.append(f"{middle(values):.3g}" if values else "-")
        print(f"| {key} | " + " | ".join(row) + " |")


def main():
    state = os.environ.get("XDG_STATE_HOME") or os.path.expanduser("~/.local/state")
    p = argparse.ArgumentParser(description="Measure the ways of one guest of podnet route.")
    p.add_argument("--podnet", default="podnet")
    p.add_argument("--way", action="append", metavar="NAME=SPEC")
    p.add_argument("--state", default=os.path.join(state, "podnet-way-bench"))
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--small", default=SMALL)
    p.add_argument("--medium", default=MEDIUM)
    p.add_argument("--large", default=LARGE)
    p.add_argument("--no-large", action="store_const", const="", dest="large")
    p.add_argument("--json", metavar="FILE")
    p.add_argument("--guest", help=argparse.SUPPRESS)
    p.add_argument("--began", type=float, help=argparse.SUPPRESS)
    args = p.parse_args()
    if args.guest:
        return guest(args)
    ways = [way.partition("=") for way in args.way or ["out=process", "warp=warp:lanes=4"]]
    if args.rounds < 1 or not all(name and spec for name, _, spec in ways):
        p.error("give --way NAME=SPEC and 1 round or more")
    rounds = []
    for n in range(args.rounds):
        for name, _, spec in ways:
            home = Path(args.state, name)
            home.mkdir(mode=0o700, parents=True, exist_ok=True)
            result = round_of(args, spec, home)
            rounds.append({"round": n + 1, "way": name, "result": result})
            print(json.dumps(rounds[-1]), file=sys.stderr)
    names = [name for name, _, _ in ways]
    table(names, rounds)
    if args.json:
        Path(args.json).write_text(json.dumps(rounds, indent=2) + "\n")
    whole = {r["way"] for r in rounds if r["result"]}
    return 0 if whole == set(names) else 1


if __name__ == "__main__":
    sys.exit(main())
