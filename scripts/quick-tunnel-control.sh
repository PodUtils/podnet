#!/bin/sh
# The control of a quick tunnel whose name does not work: is the service of
# Cloudflare at fault, or podnet? Cloudflare's own client asks for a quick tunnel in
# the same minutes, and its public URL must answer.
#
#   sh scripts/quick-tunnel-control.sh LOG [known]
#
# LOG is the output of the command of podnet that failed. known: start no
# cloudflared, and take only an answer of this job.
#
# Exit codes:
#   1  the failure stays: cloudflared works
#   2  the failure stays: the control gave no answer. There is no cloudflared,
#      or it did not start, or it registered no tunnel (a refusal of the
#      service too: a box on the way of the host can give it).
#   3  no name of a quick tunnel works: podnet registered its tunnel, and no
#      resolver knows its name; cloudflared registered one too, and its name
#      does not answer either. The last line starts with NOT JUDGED.
#   4  the failure stays: it is another one, and the control did not run
#
# No input and no variable makes a failure pass: cloudflared has 180 s, and it is
# the one of PATH or the pinned release. In a job of GitHub Actions, the answer of
# exit 3 counts for one hour (the file quick-tunnel-control of RUNNER_TEMP).
# The script prints no host of a tunnel (the log is public).
set -u

log=${1:?usage: quick-tunnel-control.sh LOG [known]}
limit=180
state=${RUNNER_TEMP:+$RUNNER_TEMP/quick-tunnel-control}
unset CLOUDFLARED
here=$(cd "$(dirname "$0")" && pwd)

# The one failure of podnet that the control looks at: the tunnel is
# registered, and no resolver knows its name.
down='this host cannot resolve the name yet|"unverified":"resolution"|the name does not resolve after'
if ! grep -Eq "$down" "$log" || grep -Eq "panicked at|SIGSEGV|core dumped" "$log"; then
    echo "control: the failure of podnet is not a name that no resolver knows"
    exit 4
fi

if [ -n "$state" ] && [ -s "$state" ]; then
    read -r at why < "$state"
    if [ $(($(date +%s) - at)) -lt 3600 ]; then
        echo "NOT JUDGED: the names of quick tunnels do not work: $why"
        exit 3
    fi
fi
if [ "${2:-}" = known ]; then
    echo "control: no answer of this job"
    exit 2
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

# Only a tunnel of cloudflared that is registered says something here.
if [ -z "$url" ] || ! grep -q 'Registered tunnel connection' "$dir/log"; then
    echo "control: cloudflared registered no tunnel: $(tail -n 1 "$dir/log" | sed -E 's/[a-z0-9-]+\.trycloudflare\.com/<host>/g' | cut -c1-200)"
    exit 2
fi
# The look at the name must work for a page that is up.
if [ "$(curl -sS -o /dev/null --max-time 10 --doh-url https://1.1.1.1/dns-query -w '%{http_code}' https://www.cloudflare.com/cdn-cgi/trace 2> /dev/null)" != 200 ]; then
    echo "control: this host does not reach a page that is up"
    exit 2
fi
why="cloudflared registered a tunnel too, and its name did not answer in $limit s"
[ -z "$state" ] || echo "$(date +%s) $why" > "$state"
echo "NOT JUDGED: the names of quick tunnels do not work: $why"
exit 3