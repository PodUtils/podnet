# shellcheck shell=sh
# docs/quic.md: the download of the TUIC server. The check compares its
# SHA-256 with the pin of the document.

# shellcheck disable=SC2034
LIMIT=60

setup() {
    :
}

check() {
    echo "e4bedb20539a59198c8547050dee3320514a8e8c1f2b7a8239e3757319b9bbf0  ${TMPDIR:-/tmp}/tuic-server-v2" |
        sha256sum -c -
    test -x "${TMPDIR:-/tmp}/tuic-server-v2"
}
