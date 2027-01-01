#!/usr/bin/env python3
"""Write and check SHA256SUMS of the files of a release.

  python3 -I scripts/release-sums.py names DIR
  python3 -I scripts/release-sums.py write DIR
  python3 -I scripts/release-sums.py check DIR TAG
  python3 -I scripts/release-sums.py --self-test

DIR has the files of the release and no other file. Each file has a line in
SHA256SUMS, but SHA256SUMS and its signature bundle: these two cannot be in it.

names  print each file that release-index.json names: each file with a line,
       but the index itself.
write  write DIR/SHA256SUMS, one line for each file, sorted by its name.
check  fail when a file has no line, when a line has no file, two lines or
       another SHA-256, and when release-index.json does not name the same files
       with the same SHA-256 and the tag TAG. The releases before
       v0.4.0-beta.33 can have a file of OLD with no line.

Exit 0: good. Exit 1: a fault, one line for each. Exit 2: a usage error.
"""

import hashlib
import json
import re
import sys
import tempfile
from pathlib import Path

SUMS = "SHA256SUMS"
INDEX = "release-index.json"
# The two files with no line.
OWN = {SUMS, SUMS + ".sigstore.json"}
# The files with no line in a release before FIRST.
OLD = {"THIRD-PARTY-LICENSES.md", "provenance.sigstore.json", "CHANGES.md"}
FIRST = (0, 4, 0, 33)


def is_old(tag: str) -> bool:
    """Whether TAG is a release before FIRST. A tag of another form is not old."""
    m = re.fullmatch(r"v(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?", tag)
    if not m:
        return False
    beta = int(m[4]) if m[4] else 1 << 30
    return (int(m[1]), int(m[2]), int(m[3]), beta) < FIRST


def files(d: Path) -> list[str]:
    return sorted(p.name for p in d.iterdir() if p.name not in OWN)


def digest(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def write(d: Path) -> None:
    lines = [f"{digest(d / name)}  {name}\n" for name in files(d)]
    (d / SUMS).write_text("".join(lines), encoding="utf-8", newline="\n")


def check(d: Path, tag: str) -> list[str]:
    faults = []
    sums: dict[str, str] = {}
    for line in (d / SUMS).read_text(encoding="utf-8").splitlines():
        m = re.fullmatch(r"([0-9a-f]{64})  (\S+)", line)
        if not m:
            faults.append(f"{SUMS} has a bad line: {line!r}")
        elif m[2] in sums:
            faults.append(f"{SUMS} has two lines for {m[2]}")
        else:
            sums[m[2]] = m[1]
    have = files(d)
    for name in have:
        if name not in sums:
            if not (is_old(tag) and name in OLD):
                faults.append(f"{SUMS} has no line for {name}")
        elif digest(d / name) != sums[name]:
            faults.append(f"{name} has another SHA-256 than its line in {SUMS}")
    faults += [f"{SUMS} names {name}, which is no file of the release" for name in sums if name not in have]
    if (d / INDEX).exists():
        index = json.loads((d / INDEX).read_text(encoding="utf-8"))
        named = {f["name"]: f["sha256"] for f in index["files"]}
        if index["version"] != tag:
            faults.append(f"{INDEX} is of {index['version']}, not of {tag}")
        want = {name: sha for name, sha in sums.items() if name != INDEX}
        faults += [f"{INDEX} and {SUMS} do not agree about {name}"
                   for name in sorted(want.keys() | named.keys()) if want.get(name) != named.get(name)]
    elif not is_old(tag):
        faults.append(f"the release has no {INDEX}")
    return faults


def self_test() -> list[str]:
    bad = []
    new, old = "v0.4.0-beta.33", "v0.4.0-beta.32"
    for tag, want in ((old, True), ("v0.3.0-beta.9", True), (new, False), ("v0.4.0", False), ("v0.5.0-beta.1", False),
                      ("x", False)):
        if is_old(tag) != want:
            bad.append(f"is_old({tag!r}) is not {want}")
    whole = ["podnet-x86_64-unknown-linux-musl", "podnet.1", *sorted(OLD)]

    def case(what, tag, fault, change=lambda d: None, listed=whole):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            for name in whole:
                (d / name).write_text(name, encoding="utf-8")
            named = [{"name": n, "sha256": digest(d / n)} for n in listed]
            (d / INDEX).write_text(json.dumps({"version": tag, "files": named}), encoding="utf-8")
            write(d)
            if listed != whole:
                lines = (d / SUMS).read_text(encoding="utf-8").splitlines(True)
                kept = [line for line in lines if line.split()[1] in (*listed, INDEX)]
                (d / SUMS).write_text("".join(kept), encoding="utf-8", newline="\n")
            (d / (SUMS + ".sigstore.json")).write_text("{}", encoding="utf-8")
            change(d)
            got = check(d, tag)
            if (fault is None) != (not got) or (fault and not any(fault in g for g in got)):
                bad.append(f"{what}: {got}, not {fault}")

    def append(name, text):
        def change(d):
            with (d / name).open("a", encoding="utf-8") as f:
                f.write(text)
        return change

    without = [n for n in whole if n not in OLD]
    case("a whole release", new, None)
    case("an old release with each line", old, None)
    case("an old release as it is", old, None, listed=without)
    case("no line for a file", new, "no line for provenance.sigstore.json", listed=without)
    case("a new file", new, "no line for more.txt", append("more.txt", "x"))
    case("a new file in an old release", old, "no line for more.txt", append("more.txt", "x"))
    case("a changed file", new, "podnet.1 has another SHA-256", append("podnet.1", "x"))
    case("a line with no file", new, "names podnet.1, which", lambda d: (d / "podnet.1").unlink())
    case("two lines", new, "two lines for podnet.1", append(SUMS, "0" * 64 + "  podnet.1\n"))
    case("a bad line", new, "a bad line", append(SUMS, "podnet.1\n"))
    case("no index", new, "names release-index.json, which", lambda d: (d / INDEX).unlink())
    case("an index with fewer files", new, "do not agree about podnet.1", lambda d: (
        (d / INDEX).write_text(json.dumps({"version": new, "files": []}), encoding="utf-8"), write(d)))
    case("an index of another tag", new, "is of v1", lambda d: (
        (d / INDEX).write_text(json.dumps({"version": "v1", "files": []}), encoding="utf-8"), write(d)))
    return bad


def main(argv: list[str]) -> int:
    faults = []
    match argv:
        case ["--self-test"]:
            faults = self_test()
        case ["names", d]:
            print("\n".join(name for name in files(Path(d)) if name != INDEX))
            return 0
        case ["write", d]:
            write(Path(d))
        case ["check", d, tag]:
            faults = check(Path(d), tag)
        case _:
            print("usage: release-sums.py names DIR | write DIR | check DIR TAG | --self-test", file=sys.stderr)
            return 2
    for fault in faults:
        print(f"release-sums: {fault}")
    if not faults:
        print("release-sums: ok")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
