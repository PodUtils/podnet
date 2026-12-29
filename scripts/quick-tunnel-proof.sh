#!/bin/sh
# Did the public URL of a quick tunnel answer? `podnet demo --exit-on-verify`
# exits 0 also when the tunnel is registered and this host cannot resolve its name
# (docs/cli.md). A check that needs the answer reads the output, not the exit code.
#
#   sh scripts/quick-tunnel-proof.sh LOG [known]
#
# LOG is the output of a command that exited 0: its text lines, or --json. known:
# as for quick-tunnel-control.sh.
#
# Exit codes:
#   0  the public URL answered
#   1  it did not answer, and the names of quick tunnels work, or nothing says that
#      they do not
#   3  it did not answer, and the control fails too (quick-tunnel-control.sh). The
#      last line starts with NOT JUDGED. This is no proof.
set -u

log=${1:?usage: quick-tunnel-proof.sh LOG [known]}
if grep -Eq '^ *podnet: PROOF |"event":"verified"' "$log" &&
    ! grep -Eq '^ *podnet: NOT PROVED |"event":"unverified"' "$log"; then
    exit 0
fi
rc=0
sh "$(dirname "$0")/quick-tunnel-control.sh" "$log" ${2:+"$2"} || rc=$?
[ "$rc" -ne 3 ] || exit 3
echo "the public URL of the quick tunnel is not proved"
exit 1
