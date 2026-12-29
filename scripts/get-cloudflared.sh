#!/bin/sh
# Print the path of a cloudflared: $CLOUDFLARED, the one in PATH, or the
# pinned release, which goes into DIR and is checked against its SHA-256.
#
#   sh scripts/get-cloudflared.sh DIR
set -eu
dir=${1:?usage: get-cloudflared.sh DIR}
here=$(cd "$(dirname "$0")" && pwd)
version="2026.11.2"
case "$(uname -m)" in
    x86_64) arch=amd64 sha256="56f13335143ec0e22772963290683a84a04114a35ec64cbc794a4d39ff9bb8cf" ;;
    aarch64) arch=arm64 sha256="04a7b7f08bce85d56b26ffe1fdbfbb21a074495a363d16f0783c40e25b5c5281" ;;
    *) arch='' sha256='' ;;
esac
url="https://github.com/cloudflare/cloudflared/releases/download/${version}/cloudflared-linux-$arch"

if [ -n "${CLOUDFLARED:-}" ] && [ -x "$CLOUDFLARED" ]; then
    echo "$CLOUDFLARED"
elif command -v cloudflared > /dev/null 2>&1; then
    command -v cloudflared
elif [ -z "$arch" ]; then
    echo "no pinned cloudflared for $(uname -m)" >&2
    exit 1
else
    sh "$here/retry.sh" curl -fsSL --max-time 120 -o "$dir/cloudflared" "$url" >&2
    printf '%s  %s\n' "$sha256" "$dir/cloudflared" | sha256sum -c - > /dev/null
    chmod +x "$dir/cloudflared"
    echo "$dir/cloudflared"
fi