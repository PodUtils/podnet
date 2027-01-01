#!/bin/sh
# Carry a known count of bytes through a proxy of podnet, and judge podnet only by
# bytes that a server sent or took.
#
#   sh scripts/live-bytes.sh down PROXY SECONDS        20 MB from a server
#   sh scripts/live-bytes.sh up PROXY SECONDS FILE     FILE to a server
#
# PROXY is a proxy URL of curl, for example socks5h://127.0.0.1:40000.
#
# A public server can refuse the shared address of WARP: HTTP 429, or a page that
# asks for a browser (a challenge). That answer came through podnet, and it says
# nothing about the rate. Then `down` takes the next server: a file of a release of
# podnet. When each server refuses, the result is not judged. A cut download, a wrong
# count of bytes and each other answer are failures at the first server that gives
# them: no second server hides them.
#
# The last line of stdout has six words: WORD RATE BYTES STATUS CURL HOST. WORD is ok,
# failed or not-judged, RATE is in bytes/s, and CURL is the exit code of curl. The
# lines on stderr say what a server answered.
#
# Exit codes: 0 ok, 1 failed, 2 usage, 3 not judged.
set -u

usage() {
    echo "usage: live-bytes.sh down PROXY SECONDS | up PROXY SECONDS FILE" >&2
    exit 2
}
way=${1:-}
proxy=${2:-}
limit=${3:-}
file=${4:-}
[ -n "$limit" ] || usage
size=20000000
last=$((size - 1))
# One release that does not change: its file has more than 20 MB.
asset=https://github.com/PodUtils/podnet/releases/download/v0.4.0-beta.32/podnet-x86_64-unknown-linux-musl
case $way in
    down) servers="https://speed.cloudflare.com/__down?bytes=$size $asset" ;;
    up)
        [ -f "$file" ] || usage
        size=$(wc -c < "$file" | tr -d ' ')
        servers=https://speed.cloudflare.com/__up
        ;;
    *) usage ;;
esac

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

# Whether the server refuses this client in place of an answer.
refuses() {
    case $status in
        429) return 0 ;;
        403 | 503)
            grep -qi '^cf-mitigated: *challenge' "$dir/head" ||
                head -c 65536 "$dir/body" | grep -aqi '<title>Just a moment\|/cdn-cgi/challenge-platform/'
            ;;
        *) return 1 ;;
    esac
}

line=
for url in $servers; do
    host=${url#https://}
    host=${host%%/*}
    : > "$dir/head"
    : > "$dir/body"
    code=0
    if [ "$way" = up ]; then
        said=$(curl -sS --max-time "$limit" -x "$proxy" -D "$dir/head" -o "$dir/body" \
            -w '%{speed_upload} %{size_upload} %{http_code}' --data-binary @"$file" "$url") || code=$?
    else
        set --
        [ "$url" != "$asset" ] || set -- -L -r "0-$last"
        said=$(curl -sS --max-time "$limit" -x "$proxy" -D "$dir/head" -o "$dir/body" "$@" \
            -w '%{speed_download} %{size_download} %{http_code}' "$url") || code=$?
    fi
    read -r rate bytes status << EOF
${said:-0 0 000}
EOF
    line="$rate $bytes $status $code $host"
    if [ "$code" = 0 ] && [ "$bytes" = "$size" ]; then
        case $status in
            200 | 206)
                echo "ok $line"
                exit 0
                ;;
        esac
    fi
    echo "$way $host: HTTP $status, $bytes of $size bytes, curl exit $code" >&2
    [ ! -s "$dir/body" ] || [ "$bytes" -ge 1000000 ] || head -c 200 "$dir/body" | od -An -c | head -4 >&2
    if ! refuses; then
        echo "failed $line"
        exit 1
    fi
done
echo "NOT JUDGED: each server refuses this address (HTTP 429, or a page that asks for a browser)" >&2
echo "not-judged $line"
exit 3
