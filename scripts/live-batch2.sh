#!/bin/sh
# The live checks of the second batch (issues 132 to 159): warp exit, warp
# scan, the rules of warp proxy, warp forward, a nested session, warp
# export, and a QUIC probe of the front door.
#
#   sh scripts/live-batch2.sh PODNET
#
# The log of CI is public: no line prints a device id, a token, a private
# key or the exit address.
set -eu
podnet=${1:?usage: live-batch2.sh PODNET}
dir=$(mktemp -d)
pids=""
cleanup() {
    for pid in $pids; do kill "$pid" 2> /dev/null || true; done
    for id in a b; do
        if [ -f "$dir/$id.json" ]; then
            "$podnet" warp --identity "$dir/$id.json" delete > /dev/null 2>&1 || true
        fi
    done
    # The WireGuard device of --transport wireguard (the state directory),
    # and the carried device of --carry wg.
    "$podnet" warp export --delete > /dev/null 2>&1 || true
    "$podnet" warp export --export-identity "${XDG_STATE_HOME:-$HOME/.local/state}/podnet/warp-carry.json" --delete > /dev/null 2>&1 || true
    if [ -f "$dir/wg.json" ]; then
        "$podnet" warp export --export-identity "$dir/wg.json" --delete > /dev/null 2>&1 || true
    fi
    rm -rf "$dir"
}
trap cleanup EXIT

# The listeners of this script use the fixed ports 40010 to 40017, inside
# the range of the kernel's ephemeral ports (32768 to 60999): an outgoing
# connection of another step can hold one (live run 43603465996: port 40014
# "Address already in use"). Reserve them for this job. The job of
# live.yml reserves the same list; a write replaces the list (T-847).
sudo -n sysctl -q -w net.ipv4.ip_local_reserved_ports=40000-40999,47000-47999 2> /dev/null || true

# The last 20 lines of the log FILE, with each device id masked.
redact() {
    sed -E 's/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|t\.[0-9a-f-]{8,}/<id>/g' "$1" | tail -20
}

# Wait for a TCP port, at most 90 s.
wait_port() {
    i=0
    until nc -z 127.0.0.1 "$1" 2> /dev/null; do
        i=$((i + 1))
        if [ "$i" -gt 90 ]; then
            echo "port $1 does not listen after 90 s"
            redact "$2"
            exit 1
        fi
        sleep 1
    done
}

echo "== warp exit (issue 147)"
"$podnet" warp --identity "$dir/a.json" exit --json > "$dir/exit.json"
python3 -c '
import json, sys
d = json.load(open(sys.argv[1]))
assert len(d["colo"]) == 3, d["colo"]
print("exit colo", d["colo"], "country", d["loc"], "warp", d["warp"], "rtt_ms", d["rtt_ms"])
# Issue 184: the IPv6 egress address. The log is public: the family and
# the first group only.
v6 = d.get("ipv6")
if v6:
    assert ":" in v6, v6
    print("exit ipv6: yes, prefix", v6.split(":")[0] + "::/16")
else:
    print("exit ipv6: no:", (d.get("ipv6_error") or "")[:200])
' "$dir/exit.json"

echo "== warp scan (issue 139)"
# A door can miss one try (live 44002295224: each door failed once while a
# session to 162.159.198.2:443 was open). Print the error of each door, and
# scan once more before the step fails.
scan_ok() {
    python3 -c '
import json, sys
d = json.load(open(sys.argv[1]))
for door in d["doors"]:
    if door["ok"]:
        print("door", door["endpoint"], "tcp", door["tcp_ms"], "ms tls", door["tls_ms"], "ms")
    else:
        print("door", door["endpoint"], "failed:", door.get("error", ""))
sys.exit(0 if any(door["ok"] for door in d["doors"]) else 1)
' "$dir/scan.json"
}
"$podnet" warp --identity "$dir/a.json" scan --candidate 162.159.198.1 --json > "$dir/scan.json" || true
if ! scan_ok; then
    echo "no door answered; the scan runs once more in 10 s"
    sleep 10
    "$podnet" warp --identity "$dir/a.json" scan --candidate 162.159.198.1 --timeout-ms 10000 --json > "$dir/scan.json" || true
    scan_ok || { echo "no door answered"; exit 1; }
fi

echo "== warp proxy rules (issues 132, 136, 142)"
printf 'domain:.example.org=reject\n' > "$dir/rules"
# A local web server with a mark of its own (an earlier step of live.yml
# keeps a proxy on 18080).
mkdir -p "$dir/www"
echo "podnet-batch2-$$" > "$dir/www/mark.txt"
python3 -m http.server 18731 --bind 127.0.0.1 --directory "$dir/www" > /dev/null 2>&1 &
pids="$pids $!"
"$podnet" warp --identity "$dir/a.json" proxy --listen tcp://127.0.0.1:40010 \
    -r cidr:127.0.0.0/8=direct -r domain:example.com=reject \
    --rules-file "$dir/rules" --run-for 240 > "$dir/rules.log" 2>&1 &
pids="$pids $!"
wait_port 40010 "$dir/rules.log"
curl -fsS --max-time 30 -x socks5h://127.0.0.1:40010 https://www.cloudflare.com/cdn-cgi/trace | grep '^warp=on'
code=$(curl -sS --max-time 20 -o /dev/null -w '%{http_code}' -x http://127.0.0.1:40010 http://example.com/ || true)
echo "reject over HTTP: $code"
[ "$code" = 403 ]
if curl -sS --max-time 20 -o /dev/null -x socks5h://127.0.0.1:40010 https://example.com/ 2> "$dir/socks.err"; then
    echo "a rejected name was carried"
    exit 1
fi
grep -i 'not allowed\|ruleset\|denied' "$dir/socks.err" || cat "$dir/socks.err"
i=0
until nc -z 127.0.0.1 18731 2> /dev/null; do
    i=$((i + 1)); [ "$i" -lt 40 ] || { echo "the local web server does not listen"; exit 1; }
    sleep 0.25
done
mark=$(curl -fsS --max-time 10 -x socks5h://127.0.0.1:40010 http://127.0.0.1:18731/mark.txt)
[ "$mark" = "podnet-batch2-$$" ] || { echo "direct to the host: another answer: $mark"; exit 1; }
echo "direct to the host: the mark of the local server"
# The rules file is read again when it changes.
printf 'domain:.example.org=reject\ndomain:.cloudflare.com=reject\n' > "$dir/rules"
sleep 5
code=$(curl -sS --max-time 20 -o /dev/null -w '%{http_code}' -x http://127.0.0.1:40010 http://www.cloudflare.com/ || true)
echo "reject after the reload: $code"
[ "$code" = 403 ]

echo "== warp forward (issue 143)"
"$podnet" warp --identity "$dir/a.json" forward -L 127.0.0.1:18443=1.1.1.1:443 --run-for 200 > "$dir/fwd.log" 2>&1 &
pids="$pids $!"
wait_port 18443 "$dir/fwd.log"
curl -fsS --noproxy '*' --max-time 30 --resolve one.one.one.one:18443:127.0.0.1 https://one.one.one.one:18443/cdn-cgi/trace | grep '^warp='

echo "== a nested session (issue 156)"
# The WARP service limits new devices for each address (HTTP 429). When
# the session stops on that limit, wait the time that the service asks
# for, then start it again. Do this at most 3 times.
attempt=1
while :; do
    "$podnet" --proxy socks5h://127.0.0.1:40010 warp --identity "$dir/b.json" proxy \
        --listen tcp://127.0.0.1:40011 --run-for 180 > "$dir/nested.log" 2>&1 &
    nested=$!
    pids="$pids $nested"
    i=0
    while kill -0 "$nested" 2> /dev/null && ! nc -z 127.0.0.1 40011 2> /dev/null && [ "$i" -lt 90 ]; do
        i=$((i + 1))
        sleep 1
    done
    if nc -z 127.0.0.1 40011 2> /dev/null; then
        break
    fi
    if kill -0 "$nested" 2> /dev/null || [ "$attempt" -ge 3 ] || ! grep -q 'HTTP 429' "$dir/nested.log"; then
        wait_port 40011 "$dir/nested.log"
    fi
    pause=$(grep -o 'wait [0-9]* s' "$dir/nested.log" | head -1 | tr -dc 0-9)
    pause=$(( ${pause:-60} + 5 ))
    echo "the WARP service limits new devices (HTTP 429): wait $pause s, then start again"
    sleep "$pause"
    attempt=$((attempt + 1))
done
# T-535: a failed request through the nested session prints the lines of
# both proxies (live 45396168492 printed only the line of curl).
if ! curl -fsS --max-time 30 -x socks5h://127.0.0.1:40011 https://one.one.one.one/cdn-cgi/trace | grep '^warp=on'; then
    echo "the nested session: no warp=on through 127.0.0.1:40011"
    echo "== the nested proxy"
    redact "$dir/nested.log"
    echo "== the outer proxy (127.0.0.1:40010)"
    redact "$dir/rules.log"
    exit 1
fi

echo "== warp export (issue 148)"
"$podnet" warp export --export-identity "$dir/wg.json" --format json > "$dir/wg-out.json" 2> /dev/null
# Issue 177: the redirected file holds the private key: mode 0600.
[ "$(stat -c %a "$dir/wg-out.json")" = 600 ] || { echo "export: the file of stdout is not 0600"; exit 1; }
python3 -c '
import json, sys
d = json.load(open(sys.argv[1]))
assert len(d["private_key"]) == 44 and len(d["peer_public_key"]) == 44
assert d["endpoint"].endswith(":2408"), d["endpoint"]
print("export: keys ok, endpoint port 2408, reserved", "yes" if d["reserved"] else "no")
' "$dir/wg-out.json"
# T-074: the data path of the device, with the reserved bytes and with
# zeros. Exit 0, 1 or 69 is a verdict; each other code is a fault.
rc=0
"$podnet" warp export --export-identity "$dir/wg.json" --check > "$dir/check.out" 2> /dev/null || rc=$?
cat "$dir/check.out"
case $rc in 0 | 1 | 69) ;; *) echo "export --check: exit $rc"; exit 1 ;; esac
tail -1 "$dir/check.out" | grep -Eqx 'device ok|needs reserved bytes|device data path dead, use --new' ||
    { echo "export --check: no verdict"; exit 1; }
echo "export --check: exit $rc"
"$podnet" warp export --export-identity "$dir/wg.json" --delete > /dev/null 2>&1
[ ! -e "$dir/wg.json" ]
echo "export: the device is deleted"

echo "== the ClientHello in records (issue 135)"
for mode in record sni; do
    "$podnet" warp --identity "$dir/a.json" --no-relay --fragment-client-hello "$mode" probe > "$dir/frag.out" 2>&1 ||
        { grep -E '^(FAIL|TIMEOUT)' "$dir/frag.out"; echo "the front door refused the split ClientHello ($mode)"; exit 1; }
    grep -E '^(tunnel|OK) ' "$dir/frag.out" | head -2
    echo "fragment $mode: ok"
done

echo "== an upload of 16 MiB with each congestion controller (issue 134)"
# Before 0.3.0-beta.9, an upload of more than the send buffer of the stack
# was corrupt (the TLS peer answered bad record mac).
head -c 16777216 /dev/urandom > "$dir/up16"
for cc in none reno cubic; do
    # Up to 3 tries, each with its own proxy: the public endpoint can drop one
    # connection (HTTP 000), and podnet ends when its new session carries no
    # packet for 5 s.
    for try in 1 2 3; do
        "$podnet" warp --identity "$dir/a.json" --cc "$cc" proxy --listen tcp://127.0.0.1:40012 --run-for 120 > "$dir/cc.log" 2>&1 &
        pid=$!
        pids="$pids $pid"
        wait_port 40012 "$dir/cc.log"
        out=$(curl -sS -o /dev/null -w '%{http_code} %{speed_upload}' --max-time 90 \
            -x socks5h://127.0.0.1:40012 --data-binary @"$dir/up16" https://speed.cloudflare.com/__up) || true
        echo "upload cc $cc (try $try): HTTP ${out%% *}, $(echo "${out#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
        kill "$pid" 2> /dev/null || true
        wait "$pid" 2> /dev/null || true
        [ "${out%% *}" = 200 ] && break
        tail -n 5 "$dir/cc.log"
        sleep 2
    done
    [ "${out%% *}" = 200 ] || { echo "the upload failed with cc $cc"; exit 1; }
done

echo "== MASQUE over HTTP/3 (issue 157; a report, not a check yet)"
if "$podnet" warp --identity "$dir/a.json" --no-relay --masque-transport h3 probe > "$dir/h3.out" 2>&1; then
    grep -E '^(tunnel|OK|exit) ' "$dir/h3.out" | head -4
    echo "h3 probe: ok"
    "$podnet" warp --identity "$dir/a.json" --no-relay --masque-transport h3 proxy --listen tcp://127.0.0.1:40013 --run-for 150 > "$dir/h3p.log" 2>&1 &
    pid=$!
    pids="$pids $pid"
    wait_port 40013 "$dir/h3p.log"
    down=$(curl -sS -o /dev/null -w '%{http_code} %{speed_download}' --max-time 60 -x socks5h://127.0.0.1:40013 'https://speed.cloudflare.com/__down?bytes=20000000') || true
    echo "h3 download 20 MB: HTTP ${down%% *}, $(echo "${down#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
    up=$(curl -sS -o /dev/null -w '%{http_code} %{speed_upload}' --max-time 90 -x socks5h://127.0.0.1:40013 --data-binary @"$dir/up16" https://speed.cloudflare.com/__up) || true
    echo "h3 upload 16 MiB: HTTP ${up%% *}, $(echo "${up#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
    kill "$pid" 2> /dev/null || true
    # Issue 100: the TCP window of the stack over h3 and over h2 (on h2, a
    # window over 1 stalled on the direct path).
    for transport in h3 h2; do
        for burst in 16 none; do
            PODNET_WARP_TCP_BURST=$burst "$podnet" warp --identity "$dir/a.json" --no-relay --masque-transport "$transport" \
                proxy --listen tcp://127.0.0.1:40016 --run-for 80 > "$dir/burst.log" 2>&1 &
            bpid=$!
            pids="$pids $bpid"
            wait_port 40016 "$dir/burst.log"
            down=$(curl -sS -o /dev/null -w '%{http_code} %{speed_download}' --max-time 45 -x socks5h://127.0.0.1:40016 'https://speed.cloudflare.com/__down?bytes=20000000') || true
            echo "$transport download 20 MB, TCP window $burst: HTTP ${down%% *}, $(echo "${down#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
            kill "$bpid" 2> /dev/null || true
            wait "$bpid" 2> /dev/null || true
        done
    done
else
    echo "h3 probe: FAIL"
    sed -E 's/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|t\.[0-9a-f-]{8,}/<id>/g' "$dir/h3.out" | tail -5
fi
# The same download over HTTP/2, for the comparison.
"$podnet" warp --identity "$dir/a.json" --no-relay proxy --listen tcp://127.0.0.1:40014 --run-for 100 > "$dir/h2p.log" 2>&1 &
pid=$!
pids="$pids $pid"
wait_port 40014 "$dir/h2p.log"
down=$(curl -sS -o /dev/null -w '%{http_code} %{speed_download}' --max-time 60 -x socks5h://127.0.0.1:40014 'https://speed.cloudflare.com/__down?bytes=20000000') || true
echo "h2 download 20 MB: HTTP ${down%% *}, $(echo "${down#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
kill "$pid" 2> /dev/null || true

echo "== warp proxy --l4 (issue 140)"
"$podnet" warp --identity "$dir/a.json" proxy --l4 --listen tcp://127.0.0.1:40017 --run-for 150 > "$dir/l4.log" 2>&1 &
lpid=$!
pids="$pids $lpid"
wait_port 40017 "$dir/l4.log"
l4_trace=$(curl -sS --max-time 30 -x socks5h://127.0.0.1:40017 https://one.one.one.one/cdn-cgi/trace)
echo "$l4_trace" | grep -q 'warp=on' || { echo "l4 trace missing warp=on"; echo "$l4_trace"; exit 1; }
echo "l4 trace: $(echo "$l4_trace" | grep -E '^(warp|colo)=' | tr '\n' ' ')"
# One flow of the download can stall on the path (live 47138524838: 5 of
# 20 MB in 45 s, colo YUL). A failed try prints the log of the proxy, gives
# a warning, and the download runs once more on a new flow; a second
# failure ends the step (T-733).
l4_try=1
while :; do
    # A timeout after the head gives HTTP 200 and curl exit 28: both count.
    l4_rc=0
    down=$(curl -sS -o /dev/null -w '%{http_code} %{speed_download}' --max-time 45 -x socks5h://127.0.0.1:40017 'https://speed.cloudflare.com/__down?bytes=20000000') || l4_rc=$?
    l4_code=${down%% *}
    echo "l4 download 20 MB (try $l4_try): HTTP ${l4_code}, curl exit $l4_rc, $(echo "${down#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
    [ "$l4_code" = "200" ] && [ "$l4_rc" = 0 ] && break
    redact "$dir/l4.log"
    # HTTP 429: the speed service limits the address of the runner (live
    # 48122371378: each download of the run got 429). The reply came back
    # through the L4 door, so the path works; the rate is not measured.
    # Give a warning, not a failure (T-837).
    if [ "$l4_code" = "429" ] && [ "$l4_try" -ge 2 ]; then
        echo "::warning::the speed service limits this address (HTTP 429 two times); the l4 path answers, its rate is not measured (T-837)"
        break
    fi
    if [ "$l4_try" -ge 2 ]; then
        echo "l4 download failed two times: HTTP $l4_code, curl exit $l4_rc"
        exit 1
    fi
    echo "::warning::the l4 download failed one time (HTTP $l4_code, curl exit $l4_rc); it runs once more (T-733)"
    l4_try=2
done
kill "$lpid" 2> /dev/null || true
wait "$lpid" 2> /dev/null || true

echo "== the WireGuard leg (issue 152; a report, not a check yet)"
if "$podnet" warp --transport wireguard probe > "$dir/wgp.out" 2>&1; then
    grep -E '^(tunnel|OK|exit) ' "$dir/wgp.out" | head -4
    echo "wireguard probe: ok"
    "$podnet" warp --transport wireguard proxy --listen tcp://127.0.0.1:40015 --run-for 120 > "$dir/wgproxy.log" 2>&1 &
    pid=$!
    pids="$pids $pid"
    wait_port 40015 "$dir/wgproxy.log"
    down=$(curl -sS -o /dev/null -w '%{http_code} %{speed_download}' --max-time 60 -x socks5h://127.0.0.1:40015 'https://speed.cloudflare.com/__down?bytes=20000000') || true
    echo "wireguard download 20 MB: HTTP ${down%% *}, $(echo "${down#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
    up=$(curl -sS -o /dev/null -w '%{http_code} %{speed_upload}' --max-time 90 -x socks5h://127.0.0.1:40015 --data-binary @"$dir/up16" https://speed.cloudflare.com/__up) || true
    echo "wireguard upload 16 MiB: HTTP ${up%% *}, $(echo "${up#* }" | awk '{ printf "%.2f MB/s", $1 / 1e6 }')"
    kill "$pid" 2> /dev/null || true
else
    echo "wireguard probe: FAIL"
    sed -E 's/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|t\.[0-9a-f-]{8,}/<id>/g' "$dir/wgp.out" | tail -5
fi

echo "== a WireGuard device in the tunnel (issues 154 and 155; a report)"
for leg in masque wireguard; do
    if "$podnet" warp --identity "$dir/a.json" --transport "$leg" --carry wg exit --json > "$dir/carry.json" 2> "$dir/carry.err"; then
        python3 -c '
import json, sys
d = json.load(open(sys.argv[1]))
print("carry over", sys.argv[2] + ": exit colo", d["colo"], "warp", d["warp"], "rtt_ms", d["rtt_ms"])
' "$dir/carry.json" "$leg"
    else
        echo "carry over $leg: FAIL"
        sed -E 's/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|t\.[0-9a-f-]{8,}/<id>/g' "$dir/carry.err" | tail -4
    fi
done

echo "== QUIC on the front door (issue 157)"
python3 scripts/quic-vn.py 162.159.198.2 443 5 || true
python3 scripts/quic-vn.py 2606:4700:103::2 443 5 || true

for log in "$dir/rules.log" "$dir/fwd.log" "$dir/nested.log"; do
    if grep -q panicked "$log"; then grep -A2 panicked "$log"; exit 1; fi
done
echo "batch 2 live checks: ok"
