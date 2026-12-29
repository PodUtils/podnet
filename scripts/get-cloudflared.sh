#!/bin/sh
# Print the path of a cloudflared: $CLOUDFLARED, the one in PATH, or the
# pinned release, which goes into DIR and is checked against its SHA-256.
#
#   sh scripts/get-cloudflared.sh DIR
set -eu
dir=${1:?usage: get-cloudflared.sh DIR}
here=$(cd "$(dirname "$0")" && pwd)
version="2026.11.2"
sha256="56f13335143ec0e22772963290683a84a04114a35ec64cbc794a4d39ff9bb8cf"
url="https://github.com/cloudflare/cloudflared/releases/download/${version}/cloudflared-linux-amd64"

if [ -n "${CLOUDFLARED:-}" ] && [ -x "$CLOUDFLARED" ]; then
    echo "$CLOUDFLARED"
elif command -v cloudflared > /dev/null 2>&1; then
    command -v cloudflared
else
    sh "$here/retry.sh" curl -fsSL --max-time 120 -o "$dir/cloudflared" "$url" >&2
    printf '%s  %s\n' "$sha256" "$dir/cloudflared" | sha256sum -c - > /dev/null
    chmod +x "$dir/cloudflared"
    echo "$dir/cloudflared"
fi