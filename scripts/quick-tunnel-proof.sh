#!/bin/sh
# Did the public URL of a quick tunnel answer? `podnet demo --exit-on-verify`
# exits 0 also when the tunnel is registered and this host cannot resolve its name
# (docs/cli.md). A check that needs the answer reads the output, not the exit code.
#
#   sh scripts/quick-tunnel-proof.sh LOG
#
# LOG is the output of a command that exited 0: its text lines, or --json.
#
# Exit codes:
#   0  the public URL answered
#   1  it did not answer, and the names of quick tunnels work, or nothing says that
#      they do not
#   3  it did not answer, and the control fails too (quick-tunnel-control.sh). The
#      last line starts with NOT JUDGED. This is no proof.
#
# QUICK_CONTROL=no: do not run the control. The answer is then 0 or 1.
set -u

log=${1:?usage: quick-tunnel-proof.sh LOG}
if grep -Eq '^ *podnet: PROOF |"event":"verified"' "$log" &&
    ! grep -Eq '^ *podnet: NOT PROVED |"event":"unverified"' "$log"; then
    exit 0
fi
if [ "${QUICK_CONTROL:-}" = no ]; then
    echo "the public URL of the quick tunnel is not proved (this host cannot run the control)"
    exit 1
fi
QUICK_CONTROL_STATE=${QUICK_CONTROL_STATE:-${RUNNER_TEMP:-/tmp}/quick-tunnel-control}
export QUICK_CONTROL_STATE
rc=0
sh "$(dirname "$0")/quick-tunnel-control.sh" "$log" || rc=$?
[ "$rc" -ne 3 ] || exit 3
echo "the public URL of the quick tunnel is not proved"
exit 1
