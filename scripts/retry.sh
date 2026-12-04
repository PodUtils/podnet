#!/bin/sh
# Run COMMAND up to 5 times, 10, 20, 40 and 80 s apart. A fault of the
# network (DNS, a mirror) that lasts less than 150 s does not stop a job.
# Each try has a time limit: RETRY_TIMEOUT seconds (default 600). A try
# that hangs (ci 47251279993: apt-get waited 40 min on a mirror) is
# stopped at the limit and counts as a failed try (T-741).
#
#   sh scripts/retry.sh COMMAND [ARGUMENT...]
#   RETRY_TIMEOUT=300 sh scripts/retry.sh COMMAND [ARGUMENT...]
set -u
[ "$#" -gt 0 ] || { echo "usage: retry.sh COMMAND [ARGUMENT...]" >&2; exit 2; }
limit=${RETRY_TIMEOUT:-600}
case $limit in
    '' | *[!0-9]* | 0) echo "retry.sh: RETRY_TIMEOUT must be a count of seconds above 0, not '$limit'" >&2; exit 2 ;;
esac
delay=10
for try in 1 2 3 4 5; do
    timeout -k 15 "$limit" "$@" && exit 0
    rc=$?
    why="failed (exit $rc)"
    [ "$rc" -eq 124 ] && why="did not end in $limit s"
    [ "$try" -eq 5 ] && { echo "retry.sh: $1 $why; 5 tries" >&2; exit "$rc"; }
    echo "retry.sh: $1 $why; try $((try + 1)) in $delay s" >&2
    sleep "$delay"
    delay=$((delay * 2))
done
