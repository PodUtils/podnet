#!/bin/bash
# T-589: the shell of each step of the job live (defaults.run.shell). It
# runs the script of the step as `bash -e` does, with the output to the log
# of the step. The quick-tunnel service refuses a busy address for an hour
# (HTTP 429, error code 1015), and podnet then exits 75 as documented: a
# step that fails with that line in its output gives a warning, sets
# LIVE_QUICK_REFUSED=1 for the later steps, and passes. A step whose quick
# tunnel has a name that does not work, as the one of cloudflared in the same
# minutes, gives a warning that starts with NOT JUDGED, and passes (quick-tunnel-control.sh). A step that fails
# because WARP's door shows a certificate of Let's Encrypt (T-587) gives a
# warning and passes too, and so does one whose quick tunnel got a name that podnet
# does not take (T-1016). Each other failure keeps its exit code.
#
# T-659: a cause excuses only the command that met it. A step that gives a
# FAIL verdict of a sub-step keeps its exit code, also with the line of a
# cause of another sub-step in its output. A FAIL verdict is a line that
# starts with "FAIL " (scripts/doc-commands.py) or a line with
# "step NAME: FAIL" (scripts/test_in_box.sh). A script with sub-steps
# handles each cause itself (skip, n.a.).
#
#   shell: bash scripts/live-step.sh {0}
set -u

# excuse LOG RC: give the exit code of the step. Print the warning of a
# cause, and set LIVE_QUICK_REFUSED=1 for the quota.
excuse() {
    local log=$1 rc=$2
    if [ "$rc" -eq 0 ]; then
        return 0
    fi
    if grep -Eq '^FAIL |step [^:]+: FAIL( |$)' "$log"; then
        echo "live-step: a sub-step gave FAIL; the cause of another sub-step does not excuse it (T-659)"
        return "$rc"
    fi
    if grep -q 'quick-tunnel service returned HTTP 429' "$log"; then
        echo "::warning::the quick-tunnel service refuses this runner for now (HTTP 429); the step is not measured (T-589)"
        if [ -n "${GITHUB_ENV:-}" ]; then
            echo "LIVE_QUICK_REFUSED=1" >> "$GITHUB_ENV"
        fi
        return 0
    fi
    # A line of a report (`report: ...`) is of a command that cannot fail the step.
    if grep -v '^report: ' "$log" | grep -Eq "WARP's (door|side) shows a certificate of Let's Encrypt"; then
        # T-587: WARP's door shows a certificate of Let's Encrypt in place of
        # its key at times (an outage of WARP's side, T-406); podnet names it
        # and cannot go around it.
        echo "::warning::WARP's door shows a certificate of Let's Encrypt in place of its key; the step is not measured (T-587, T-406)"
        return 0
    fi
    if grep -q 'quick tunnel hostname label is invalid' "$log"; then
        # The service gave a name of the form A.B.trycloudflare.com. A new start gets
        # another name. Remove this with T-1016: podnet then asks again by itself.
        local why="the quick-tunnel service gave a name with one more level, which podnet does not take (T-1016)"
        echo "::warning::NOT JUDGED: $why"
        if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
            echo "**NOT JUDGED: $why.** One step of live is not measured." >> "$GITHUB_STEP_SUMMARY"
        fi
        return 0
    fi
    # A quick tunnel whose name does not work: the client of Cloudflare is the
    # control. Only when its name does not answer either, the step is not judged. The control says itself which failures it looks at.
    local control judged
    control=$(sh "$(dirname "${BASH_SOURCE[0]}")/quick-tunnel-control.sh" "$log")
    judged=$?
    control=$(tail -n 1 <<< "$control")
    if [ "$judged" -eq 3 ]; then
        echo "::warning::$control (the step is not measured)"
        if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
            echo "**$control** One step of live is not measured." >> "$GITHUB_STEP_SUMMARY"
        fi
        return 0
    fi
    [ "$judged" -eq 4 ] || echo "live-step: $control"
    return "$rc"
}

script=$1
# The control answered in a step before: a step that opens a quick tunnel would
# wait 3 minutes for a name that does not come. It is not judged, and does not run.
state="${RUNNER_TEMP:-/tmp}/quick-tunnel-control"
if [ -s "$state" ] && read -r at why < "$state" && [ $(($(date +%s) - at)) -lt 3600 ] &&
    grep -Eq 'demo --exit-on-verify|--hello-world|live-wait-name|live-share|live-throughput|live-ws-url|live-bench-compare|agent up' "$script"; then
    echo "::warning::NOT JUDGED: the names of quick tunnels do not work: $why (the step did not run)"
    if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
        echo "**NOT JUDGED: the names of quick tunnels do not work.** One more step of live did not run." >> "$GITHUB_STEP_SUMMARY"
    fi
    exit 0
fi
log=$(mktemp)
# The output goes to a file, and tail streams it until the step ends: a
# process that the step leaves in the background (a stand-in proxy) keeps
# no pipe open, and does not hold the step.
bash --noprofile --norc -eo pipefail "$script" > "$log" 2>&1 &
step=$!
tail -n +1 -f --pid="$step" "$log"
wait "$step"
excuse "$log" "$?"
rc=$?
rm -f "$log"
exit "$rc"
