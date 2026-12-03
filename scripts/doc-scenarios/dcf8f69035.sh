# shellcheck shell=sh
# docs/quic.md: the TUIC server of the block before. Each block has its own
# TMPDIR: the set-up runs the block before (the download), and the server
# runs only when its SHA-256 is the pin of the document. Upstream deletes
# old releases: a failed download prints one line with the pin (T-658).

# shellcheck disable=SC2034
LIMIT=60

setup() {
    pin=v2.1.0
    curl -fsSL -o "${TMPDIR:-/tmp}/tuic-server-v2" \
        "https://github.com/Itsusinn/tuic/releases/download/$pin/tuic-server-x86_64-linux-musl" ||
        { echo "tuic-server $pin: no download; at HTTP 404 upstream deleted it: pin a current release" >&2; false; }
    echo "e4bedb20539a59198c8547050dee3320514a8e8c1f2b7a8239e3757319b9bbf0  ${TMPDIR:-/tmp}/tuic-server-v2" |
        sha256sum -c -
    chmod +x "${TMPDIR:-/tmp}/tuic-server-v2"
}

check() {
    test "$("${TMPDIR:-/tmp}/tuic-server-v2" --version)" = "tuic-server 2.1.0"
}
