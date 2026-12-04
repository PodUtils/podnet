#!/bin/sh
# SPDX-License-Identifier: 0BSD
# podnet pod beside and inside a podvm unit, on one tier of podvm (T-637,
# GitHub #813).
#
#   sh scripts/pod-podvm-matrix.sh get DIR
#   sh scripts/pod-podvm-matrix.sh run [--plant kill] PODVM PODNET TIER
#
# get downloads the pinned release of podvm (PODVM_VERSION below) for this
# machine to DIR/podvm, and checks it against its pinned SHA-256.
#
# run tests one TIER of podvm: namespace, userland or syscall.
#   namespace  podvm run with no tier flag: the ladder must enter the
#              namespace rung (it needs user namespaces).
#   userland   PODVM_USERNS=0 and --tmpfs /tmp: the userland rung.
#   syscall    --podvm-tier=syscall: a static program on the native-static
#              rung; Syscall User Dispatch gives each system call of the
#              program to podvm (SIGSYS).
# The image is a rootfs with two static programs: /payload
# (scripts/pod-podvm-payload.c, built with cc -static) and /podnet (a copy
# of PODNET), and the empty directories /proc, /sys, /dev, /tmp and /w. A
# stand-in egress broker (an HTTP CONNECT proxy on a unix socket and on a
# TCP port of 127.0.0.1) logs each CONNECT. There are four rows:
#   beside-netns, beside-seccomp  podnet pod --backend B -x http://unix:SOCK
#       -- podvm run IMAGE /payload: the hold of podrunner around a unit
#       (crates/podrunner-podvm/src/unit/hold.rs of PodUtils/podrunner).
#       TMPDIR is a directory of the work directory.
#   inside-netns, inside-seccomp  podvm run -e TMPDIR=/w IMAGE /podnet pod
#       --backend B -x http://127.0.0.1:PORT -- /payload: the hold in the
#       unit. /w is a directory of the tree of the unit (no -v: a volume
#       makes podvm leave the namespace rung).
# The payload connects 10.255.0.1:Q through the hold and exits 7. On the
# seccomp rows it also listens on 127.0.0.1:L. The seccomp backend then
# makes the inbound socket L.sock in its inbound directory (the default:
# TMPDIR/podnet-netns-inbound-UID, crates/podnet-netns/src/listen.rs). The
# script finds the socket in /proc/net/unix, connects to it (through
# /proc/PID/root of a process of the row when the path is in the unit, or
# through the tree of the unit on the userland and syscall tiers),
# and must get the answer of the payload. A row passes when:
#   - the pod exits 7 (an exit 159, SIGSYS, or "Bad system call" is a
#     trap collision of podvm and podnet),
#   - the stand-in logged CONNECT 10.255.0.1:Q,
#   - podvm entered the rung of TIER (podvm inspect: .Rung and .Tier),
#   - on seccomp: L.sock was there during the run, and after the exit no
#     *.sock is in the inbound directory (TMPDIR of the beside rows, /w of
#     the tree of the unit) and /proc/net/unix holds no inbound socket of
#     the row (T-619, crates/podnet-netns/src/inbound.rs),
#   - no process of the row stays after the exit.
# A row is n.a. when `podnet pod doctor --json`, run where the row runs,
# gives its backend the level none; inside rows are n.a. when PODNET is not
# static (the image has no libc).
#
# --plant kill: only the beside-seccomp row runs; the script sends SIGKILL to
# podnet pod when L.sock is there. The end of the pod then cannot remove
# the socket, and the row must fail ("left").
#
# The last line is the verdict: "pod-podvm TIER: pass ...",
# "pod-podvm TIER: fail: ..." or "pod-podvm TIER: skip: REASON". A skip
# comes when podvm does not enter the rung of TIER on this host, or when
# each row is n.a. Exit codes: 0 pass, 1 fail, 3 skip, 64 usage.
# Environment: POD_PODVM_DIR (the work directory; default a new directory
# from mktemp -d; keep its paths short: a unix socket path has at most 107
# bytes). It needs cc with a static libc, python3, tar, timeout, readelf,
# pgrep and, for get, curl and sha256sum.
set -u

# The pinned release of podvm (PodUtils/podvm). Change the version and each
# SHA-256 together: the values are the lines of the SHA256SUMS of the
# release.
PODVM_VERSION=v0.2.0-beta.41
PODVM_SHA256_x86_64=1c19864f28843ed6b45bd1582b64ed752b6229f943852aaf9aca42d51091b118
PODVM_SHA256_aarch64=31758c19637236257f05b74b5e20debc23df3caff2ac1fdfebaea92173103d7c

usage() {
    echo "usage: sh scripts/pod-podvm-matrix.sh get DIR" >&2
    echo "       sh scripts/pod-podvm-matrix.sh run [--plant kill] PODVM PODNET namespace|userland|syscall" >&2
    exit 64
}
say() { printf 'pod-podvm: %s\n' "$*" >&2; }
abs() { (cd "$(dirname "$1")" && printf '%s/%s\n' "$(pwd)" "$(basename "$1")"); }
here=$(cd "$(dirname "$0")" && pwd)

get() {
    dir=$1
    arch=$(uname -m)
    case $arch in
    x86_64) sum=$PODVM_SHA256_x86_64 ;;
    aarch64) sum=$PODVM_SHA256_aarch64 ;;
    *) say "no pinned podvm for $arch"; exit 1 ;;
    esac
    mkdir -p "$dir" || exit 1
    url=https://github.com/PodUtils/podvm/releases/download/$PODVM_VERSION/podvm-$arch
    sh "$here/retry.sh" curl -qfsSL --proto '=https' --max-time 300 -o "$dir/podvm.part" "$url" || exit 1
    if ! echo "$sum  $dir/podvm.part" | sha256sum -c - >/dev/null 2>&1; then
        say "podvm-$arch of $PODVM_VERSION has another SHA-256 than the pin $sum"
        rm -f "$dir/podvm.part"
        exit 1
    fi
    chmod 755 "$dir/podvm.part"
    mv "$dir/podvm.part" "$dir/podvm"
    echo "pod-podvm: $dir/podvm: podvm-$arch $PODVM_VERSION, SHA-256 $sum"
}

test $# -ge 1 || usage
case $1 in
get)
    test $# -eq 2 || usage
    get "$2"
    exit 0
    ;;
run) shift ;;
*) usage ;;
esac
plant=
if test "${1:-}" = --plant; then
    test "${2:-}" = kill || usage
    plant="kill"
    shift 2
fi
test $# -eq 3 || usage
test -x "$1" || { say "PODVM $1 is not an executable file"; exit 64; }
test -x "$2" || { say "PODNET $2 is not an executable file"; exit 64; }
podvm=$(abs "$1")
podnet=$(abs "$2")
tier=$3
case $tier in
namespace | userland | syscall) ;;
*) usage ;;
esac

work=${POD_PODVM_DIR:-}
if test -z "$work"; then
    work=$(mktemp -d "${TMPDIR:-/tmp}/pod-podvm.XXXXXX") || exit 1
else
    rm -rf "$work" && mkdir -p "$work" && chmod 700 "$work" || exit 1
fi
work=$(cd "$work" && pwd)
# The longest socket path of a row: the inbound socket of the beside rows.
if test "$(printf '%s' "$work/in/tmp/podnet-netns-inbound-4294967295/65535.sock" | wc -c)" -gt 107; then
    say "the work directory $work is too long for a unix socket path: give a short POD_PODVM_DIR"
    exit 64
fi
mkdir -p "$work/root/w" "$work/root/tmp" "$work/root/proc" "$work/root/sys" "$work/root/dev" "$work/root/etc" \
    "$work/in/tmp" "$work/store" || exit 1
chmod 700 "$work/in" "$work/in/tmp"
export PODVM_STORE="$work/store"
# podrunner turns the spare tree off under podnet pod (hold.rs).
export PODVM_SPARE_TREE=0
unset XDG_RUNTIME_DIR HTTPS_PROXY https_proxy HTTP_PROXY http_proxy ALL_PROXY all_proxy
img=podnet-pod-podvm:$tier
fails=
passed=0
na=0

row() {
    echo "row $1: $2"
    case $2 in
    pass*) passed=$((passed + 1)) ;;
    n.a.*) na=$((na + 1)) ;;
    *) fails="$fails${fails:+; }$1: $2" ;;
    esac
}
verdict() {
    echo "pod-podvm $tier: $1"
    case $1 in
    pass*) exit 0 ;;
    skip*) exit 3 ;;
    *) exit 1 ;;
    esac
}

# The flags and the environment of podvm run for TIER, and the rung that
# podvm inspect must give.
tier_env=
tier_flags=
case $tier in
namespace) want="namespace -" ;;
userland)
    tier_env=PODVM_USERNS=0
    tier_flags="--tmpfs /tmp"
    want="userland -"
    ;;
syscall)
    tier_flags=--podvm-tier=syscall
    want="userland syscall"
    ;;
esac
# podvm run of TIER: the words of $tier_env and $tier_flags split on purpose.
pv_run() {
    # shellcheck disable=SC2086
    env $tier_env "$podvm" run $tier_flags "$@"
}
rung_of() { "$podvm" inspect --format '{{.Rung}} {{.Tier}}' "$1" 2>&1; }

# The image: /payload and /podnet, both static.
echo "podvm: $("$podvm" version 2>&1 | head -n 1)"
echo "podnet: $("$podnet" --version 2>&1 | head -n 1)"
echo "tier: $tier ($tier_env $tier_flags), work: $work"
if ! cc -static -O2 -o "$work/root/payload" "$here/pod-podvm-payload.c" 2>"$work/cc.txt"; then
    cat "$work/cc.txt"
    verdict "fail: cc -static of scripts/pod-podvm-payload.c failed"
fi
cp "$podnet" "$work/root/podnet" || exit 1
static=yes
sh "$here/check-static.sh" "$podnet" >"$work/static.txt" 2>&1 || static=no
cat "$work/static.txt"
tar -C "$work/root" -cf "$work/rootfs.tar" . || exit 1
if ! "$podvm" import "$work/rootfs.tar" "$img" >"$work/import.txt" 2>&1; then
    cat "$work/import.txt"
    verdict "fail: podvm import of the rootfs failed"
fi

# The probe: does podvm enter the rung of TIER here?
pv_run --name pm-probe "$img" /payload >"$work/probe.txt" 2>&1
code=$?
got=$(rung_of pm-probe)
"$podvm" rm pm-probe >/dev/null 2>&1
echo "probe: podvm run -> exit $code, rung and tier: $got"
if test "$code" -ne 64; then
    cat "$work/probe.txt"
    reason=$(grep -m 1 . "$work/probe.txt")
    verdict "skip: podvm run on the $tier tier exits $code, not the usage exit 64 of the payload: $reason"
fi
if test "$got" != "$want"; then
    hint=
    test "$tier" = namespace && hint=" (the namespace rung needs user namespaces; on Ubuntu 24.04: sysctl kernel.apparmor_restrict_unprivileged_userns=0)"
    verdict "skip: podvm entered the rung and tier '$got' here, not '$want'$hint"
fi


# The stand-in egress broker.
cat >"$work/standin.py" <<'EOF'
import os, socket, sys, threading
# An HTTP CONNECT proxy on the unix socket PATH and on a TCP port of
# 127.0.0.1: it appends "CONNECT TARGET" to LOG, answers 200, then
# "standin:" and the first bytes of the client, and closes. It prints
# "ready PORT" when it listens.
path, log = sys.argv[1], sys.argv[2]
u = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
u.bind(path)
u.listen(16)
t = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
t.bind(("127.0.0.1", 0))
t.listen(16)
print("ready %d" % t.getsockname()[1], flush=True)
lock = threading.Lock()
def serve(c):
    c.settimeout(30)
    try:
        head = b""
        while b"\r\n\r\n" not in head:
            b = c.recv(4096)
            if not b:
                return
            head += b
        words = head.split(b"\r\n", 1)[0].decode("ascii", "replace").split()
        with lock, open(log, "a") as f:
            f.write(" ".join(words[:2]) + "\n")
        if len(words) != 3 or words[0] != "CONNECT":
            c.sendall(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n")
            return
        c.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
        rest = head.split(b"\r\n\r\n", 1)[1]
        c.sendall(b"standin:" + (rest or c.recv(4096)))
    except OSError:
        pass
    finally:
        c.close()
def loop(s):
    while True:
        c, _ = s.accept()
        threading.Thread(target=serve, args=(c,), daemon=True).start()
threading.Thread(target=loop, args=(u,), daemon=True).start()
loop(t)
EOF
cat >"$work/inbound.py" <<'EOF'
import os, socket, sys
# Connect the first unix socket PATH that answers, send "x", print the
# answer. The connect goes from the directory of PATH: a path in the tree
# of a unit can be longer than a socket address.
for path in sys.argv[1:]:
    c = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    c.settimeout(10)
    try:
        os.chdir(os.path.dirname(path) or ".")
        c.connect(os.path.basename(path))
    except OSError:
        continue
    c.sendall(b"x")
    data = b""
    while True:
        b = c.recv(100)
        if not b:
            break
        data += b
    print(data.decode(errors="replace"))
    sys.exit()
print("no answer of %s" % " ".join(sys.argv[1:]))
EOF
sock=$work/in/egress.sock
log=$work/standin.log
: >"$log"
python3 -I "$work/standin.py" "$sock" "$log" >"$work/standin.txt" 2>&1 &
standin=$!
trap 'kill $standin 2>/dev/null' EXIT
i=0
while ! grep -q '^ready ' "$work/standin.txt" 2>/dev/null && test $i -lt 100; do
    i=$((i + 1))
    sleep 0.1
done
sport=$(sed -n 's/^ready //p' "$work/standin.txt")
test -n "$sport" || { cat "$work/standin.txt"; verdict "fail: the stand-in broker did not start"; }

# levels FILE: the levels of netns and seccomp in the JSON of pod doctor.
levels() {
    python3 -I -c '
import json, sys
try:
    v = json.load(open(sys.argv[1]))
except ValueError:
    print("none none")
    sys.exit()
def level(name):
    h = v.get("hold") if isinstance(v.get("hold"), dict) else {}
    return (h.get(name) or {}).get("level") or (v.get(name) or {}).get("level") or "none"
print(level("netns"), level("seccomp"))' "$1"
}
"$podnet" pod doctor --json </dev/null >"$work/doctor-beside.json" 2>"$work/doctor-beside.err"
beside_levels=$(levels "$work/doctor-beside.json")
echo "pod doctor beside the unit: netns seccomp = $beside_levels"
inside_levels="none none"
if test $static = yes; then
    pv_run --rm "$img" /podnet pod doctor --json </dev/null >"$work/doctor-inside.json" 2>"$work/doctor-inside.err"
    inside_levels=$(levels "$work/doctor-inside.json")
    echo "pod doctor inside the unit: netns seccomp = $inside_levels"
fi

q=$(python3 -I -c 'import random; print(random.randint(20000, 40000))')
lp=$((q + 20000))

# bound L: the path of the bound inbound socket L.sock in /proc/net/unix.
# On the userland and syscall tiers podvm binds a long path of the tree of
# the unit through /proc/self/fd/N of its directory, and /proc/net/unix
# holds that form (T-660).
bound() {
    grep -E "(podnet-netns-inbound[^ /]*|/proc/self/fd/[0-9]+)/$1\\.sock\$" /proc/net/unix 2>/dev/null \
        | head -n 1 | awk '{print $NF}'
}

# run_row PLACE BACKEND
run_row() {
    place=$1
    b=$2
    r=$place-$b
    # shellcheck disable=SC2086
    set -- $beside_levels
    # shellcheck disable=SC2086
    test "$place" = inside && set -- $inside_levels
    lvl=$1
    test "$b" = seccomp && lvl=$2
    if test "$place" = inside && test $static = no; then
        row "$r" "n.a.: PODNET is not static, and the image has no libc"
        return
    fi
    if test "$lvl" = none; then
        row "$r" "n.a.: pod doctor --json $place the unit gives the $b level none"
        return
    fi
    q=$((q + 1))
    lp=$((lp + 1))
    listen=
    test "$b" = seccomp && listen=$lp
    name=pm-$r
    out=$work/$r.txt
    rm -rf "$work/in/tmp" && mkdir -m 700 "$work/in/tmp"
    if test "$place" = beside; then
        # shellcheck disable=SC2086
        TMPDIR=$work/in/tmp timeout 60 "$podnet" pod --backend "$b" -x "http://unix:$sock" -- \
            env $tier_env "$podvm" run --name "$name" $tier_flags "$img" /payload 10.255.0.1 $q 7 $listen \
            >"$out" 2>&1 &
    else
        # shellcheck disable=SC2086
        timeout 60 env $tier_env "$podvm" run --name "$name" $tier_flags -e TMPDIR=/w \
            "$img" /podnet pod --backend "$b" -x "http://127.0.0.1:$sport" -- /payload 10.255.0.1 $q 7 $listen \
            >"$out" 2>&1 &
    fi
    pid=$!
    seen=
    answer=
    if test -n "$listen"; then
        i=0
        while kill -0 $pid 2>/dev/null && test $i -lt 300; do
            seen=$(bound "$listen")
            test -n "$seen" && break
            i=$((i + 1))
            sleep 0.1
        done
        if test -n "$seen" && test "$plant" = kill && test "$r" = beside-seccomp; then
            echo "plant: SIGKILL to podnet pod (the socket $seen stays)"
            pkill -KILL -f -- "pod --backend seccomp -x http://unix:$sock" 2>/dev/null
        elif test -n "$seen"; then
            # The path as the pod bound it; in the unit, through the root
            # of each process of the row.
            paths=$seen
            for p in $(pgrep -f -- "/payload 10.255.0.1 $q "); do
                paths="$paths /proc/$p/root$seen"
            done
            # The socket in the tree of the unit (the userland and syscall
            # tiers have no root of their own).
            tree=$("$podvm" inspect --format '{{.RootfsPath}}' "$name" 2>/dev/null)
            for f in "${tree:-/nonexistent}"/w/podnet-netns-inbound-*/"$listen".sock; do
                test -S "$f" && paths="$paths $f"
            done
            # shellcheck disable=SC2086
            answer=$(python3 -I "$work/inbound.py" $paths 2>&1)
        fi
    fi
    wait $pid
    code=$?
    cat "$out"
    echo "$r -> exit $code; inbound socket: ${seen:-none}; its answer: ${answer:-none}"
    got=$(rung_of "$name")
    tree=$("$podvm" inspect --format '{{.RootfsPath}}' "$name" 2>/dev/null)
    left=$(find "$work/in/tmp" "${tree:-$work/in/tmp}/w" -name '*.sock' 2>/dev/null | tr '\n' ' ')
    "$podvm" rm "$name" >/dev/null 2>&1
    held=
    test -n "$listen" && held=$(bound "$listen")
    stay=$(pgrep -f -- "/payload 10.255.0.1 $q " | tr '\n' ' ')
    if test $code -eq 159 || grep -q 'Bad system call\|SIGSYS' "$out"; then
        row "$r" "fail: a trap collision (exit $code, or SIGSYS in the output)"
    elif test -n "$left"; then
        row "$r" "fail: an inbound socket is left after the exit: $left"
    elif test -n "$held"; then
        row "$r" "fail: /proc/net/unix holds an inbound socket after the exit: $held"
    elif test $code -ne 7; then
        row "$r" "fail: exit $code, not the exit 7 of the payload"
    elif ! grep -qx "CONNECT 10.255.0.1:$q" "$log"; then
        row "$r" "fail: the stand-in logged no CONNECT 10.255.0.1:$q"
    elif test "$got" != "$want"; then
        row "$r" "fail: podvm entered '$got', not '$want'"
    elif test -n "$listen" && test -z "$seen"; then
        row "$r" "fail: the inbound socket $listen.sock did not come"
    elif test -n "$listen" && test "$answer" != "inbound:x"; then
        row "$r" "fail: the inbound socket gave '$answer', not 'inbound:x'"
    elif test -n "$stay"; then
        row "$r" "fail: a process of the row stays after the exit (pid $stay)"
    else
        row "$r" pass
    fi
}

if test -n "$plant"; then
    run_row beside seccomp
else
    for place in beside inside; do
        for b in netns seccomp; do
            run_row "$place" "$b"
        done
    done
fi

if test -n "$fails"; then
    verdict "fail: $fails"
fi
if test $passed -eq 0; then
    verdict "skip: each row is n.a. ($na rows): podnet pod has no backend here"
fi
verdict "pass ($passed rows pass, $na n.a.)"
