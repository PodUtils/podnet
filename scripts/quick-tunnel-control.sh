#!/bin/sh
# The control of a failed quick tunnel: does the service of Cloudflare give
# this host no tunnel, or is podnet at fault? Cloudflare's own client asks for a quick tunnel in
# the same minutes, and its public URL must answer.
#
#   sh scripts/quick-tunnel-control.sh LOG
#
# LOG is the output of the command of podnet that failed.
#
# Exit codes:
#   1  the failure stays: cloudflared works
#   2  the failure stays: the control itself gave no answer (no cloudflared,
#      or this host has no network)
#   3  no tunnel works from this host: podnet failed as a service that is down
#      makes it fail, and cloudflared failed too. The last line starts with
#      NOT JUDGED. A box on the way of the host can give the same refusal, so
#      the line does not say that the service is down for everybody.
#   4  the failure stays: it is another one, and the control did not run
#
# No input and no variable makes a failure pass. The environment:
#   QUICK_CONTROL_LIMIT  the most seconds for cloudflared (default 180)
#   QUICK_CONTROL_STATE  a file that keeps the answer "down" for 10 minutes,
#                        for the steps of one job
# The script prints no host of a tunnel (the log is public).
set -u

log=${1:?usage: quick-tunnel-control.sh LOG}
limit=${QUICK_CONTROL_LIMIT:-180}
state=${QUICK_CONTROL_STATE:-}
here=$(cd "$(dirname "$0")" && pwd)

# The failures of a service that is down: it refuses the tunnel, or it gives
# a tunnel whose name no resolver knows.
down='quick-tunnel service returned HTTP (403|5[0-9][0-9])|this host cannot resolve the name yet|"unverified":"resolution"|the name does not resolve after'
if ! grep -Eq "$down" "$log" || grep -Eq "panicked at|SIGSEGV|core dumped" "$log"; then
    echo "control: podnet failed in another way than a service that is down makes it fail"
    exit 4
fi

if [ -n "$state" ] && [ -s "$state" ]; then
    read -r at why < "$state"
    if [ $(($(date +%s) - at)) -lt 600 ]; then
        echo "NOT JUDGED: the quick-tunnel service gives this host no working tunnel: $why"
        exit 3
    fi
fi

dir=$(mktemp -d)
pid=
cleanup() {
    [ -z "$pid" ] || kill "$pid" 2> /dev/null
    rm -rf "$dir"
}
trap cleanup EXIT

if ! cloudflared=$(sh "$here/get-cloudflared.sh" "$dir" 2> "$dir/get.err"); then
    echo "control: no cloudflared: $(tail -n 1 "$dir/get.err")"
    exit 2
fi
"$cloudflared" tunnel --no-autoupdate --hello-world > "$dir/log" 2>&1 &
pid=$!
start=$(date +%s)
url=
while [ $(($(date +%s) - start)) -lt "$limit" ]; do
    ended=no
    kill -0 "$pid" 2> /dev/null || ended=yes
    if [ -z "$url" ]; then
        url=$(grep -oE 'https://[a-z0-9-]+\.trycloudflare\.com' "$dir/log" | grep -vFx 'https://api.trycloudflare.com' | head -n 1)
    fi
    if [ -n "$url" ]; then
        # DoH: the resolver of the host can keep a negative answer.
        code=$(curl -sS -o /dev/null --max-time 10 --doh-url https://1.1.1.1/dns-query -w '%{http_code}' "$url/" 2> /dev/null)
        if [ "$code" = 200 ]; then
            echo "control: cloudflared works: its quick tunnel answered after $(($(date +%s) - start)) s"
            exit 1
        fi
    fi
    [ "$ended" = no ] || break
    sleep 1
done

# cloudflared failed. That says nothing on a host with no network, or when it
# did not ask the service.
if [ "$(curl -sS -o /dev/null --max-time 10 -w '%{http_code}' https://www.cloudflare.com/cdn-cgi/trace 2> /dev/null)" != 200 ]; then
    echo "control: this host does not reach Cloudflare at all"
    exit 2
fi
if ! grep -q 'Requesting new quick Tunnel' "$dir/log"; then
    echo "control: cloudflared did not ask for a quick tunnel: $(tail -n 1 "$dir/log" | cut -c1-200)"
    exit 2
fi
if [ -n "$url" ]; then
    why="cloudflared got a tunnel too, and its URL did not answer in $limit s"
else
    why="cloudflared got no tunnel either: $(grep -v 'Requesting new quick Tunnel' "$dir/log" | tail -n 1 | sed -E 's/[a-z0-9-]+\.trycloudflare\.com/<host>/g' | cut -c1-160)"
fi
[ -z "$state" ] || echo "$(date +%s) $why" > "$state"
echo "NOT JUDGED: the quick-tunnel service gives this host no working tunnel: $why"
exit 3