#!/bin/sh
# Run a command of the live check and print its output with the tunnel
# hosts (not api.trycloudflare.com), the UUIDs and the WARP device ids
# masked: the log of CI is public. Do not send the stdout of this script to
# /dev/null: it holds the ::add-mask:: commands.
#
#   sh scripts/live-run.sh NAME COMMAND [ARGUMENT...]
#
# stdout goes to NAME.out and stderr to NAME.err. The script gives an
# ::add-mask:: command to GitHub Actions for each value, then prints the two
# files. The exit code is the exit code of COMMAND, with one exception: a COMMAND
# with --exit-on-verify that exited 0 with no answer of its public URL gives 69.
# In a job of GitHub Actions, it gives a warning and 0 when no name of a quick
# tunnel works (quick-tunnel-proof.sh): the rest of the step is judged.
set -u
name=${1:?usage: live-run.sh NAME COMMAND [ARGUMENT...]}
shift
"$@" > "$name.out" 2> "$name.err"
rc=$?
cat "$name.out" "$name.err" |
    grep -oE '[a-z0-9-]+\.trycloudflare\.com|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|t\.[0-9a-f-]{8,}|ephm1\.[A-Za-z0-9._-]+' |
    grep -vxE 'api\.trycloudflare\.com' |
    sort -u |
    while read -r value; do
        echo "::add-mask::$value"
    done
cat "$name.out"
cat "$name.err" >&2
case "$rc $* " in
"0 "*" --exit-on-verify "*)
    cat "$name.out" "$name.err" > "$name.proof"
    # The control needs the way out of the host: a box has none (test_in_box.sh).
    if [ -n "${RUNNER_TEMP:-}" ]; then
        why=$(sh "$(dirname "$0")/quick-tunnel-proof.sh" "$name.proof")
        proof=$?
    else
        why=$(QUICK_CONTROL=no sh "$(dirname "$0")/quick-tunnel-proof.sh" "$name.proof")
        proof=$?
    fi
    why=$(echo "$why" | tail -n 1)
    if [ "$proof" -eq 3 ]; then
        echo "::warning::$why (the public URL is not measured)"
        [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "**$why** One public URL is not measured." >> "$GITHUB_STEP_SUMMARY"
    elif [ "$proof" -ne 0 ]; then
        echo "live-run: $why" >&2
        rc=69
    fi
    ;;
esac
exit "$rc"
