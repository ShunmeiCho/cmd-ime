#!/usr/bin/env python3
"""Checks that an older keyboardctl reads every config the Rust core writes, without changing it.

  old_reads_new.py --old-ctl OLD --new-ctl NEW --old-commit SHA --new-commit SHA \
      --actual config-actual.json --work DIR --out LOG [--expect N]

config-actual.json comes from `cargo test -p cmdime-core --locked --test config` with
CMD_IME_EVIDENCE_DIR set; every sample with status "ok" carries the text the core wrote. Each such
text goes, byte for byte, into two files of their own (DIR/<n>-<sample>/old/config.json and
.../new/config.json, nothing else in either folder). Each keyboardctl runs `--config <its file> show`.
One `record {...}` line per sample; the script fails (exit 1) when there is no such sample, either run
exits non-zero, prints no settings, a file changes or gains a neighbour, a stderr says the config was unreadable,
or the two `show` outputs differ. A warning about an unknown binding is expected from an older build and is only recorded.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
from typing import Any

UNREADABLE = "config was unreadable"


def run_text(cmd: list[str]) -> str:
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout.strip()


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def file_sha(path: str) -> str:
    with open(path, "rb") as handle:
        return sha256(handle.read())


def folder_name(index: int, sample: str) -> str:
    return "%02d-%s" % (index, re.sub(r"[^A-Za-z0-9._-]+", "_", sample))


def show(ctl: str, folder: str, written: bytes) -> dict[str, Any]:
    os.makedirs(folder)
    path = os.path.join(folder, "config.json")
    with open(path, "wb") as handle:
        handle.write(written)
    before = file_sha(path)
    argv = [ctl, "--config", path, "show"]
    done = subprocess.run(argv, capture_output=True)
    try:
        shown = json.loads(done.stdout.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        shown = None
    return {
        "argv": argv,
        "exit": done.returncode,
        "stderr": done.stderr.decode("utf-8", errors="replace"),
        "before": before,
        "after": file_sha(path),
        "extra": sorted(name for name in os.listdir(folder) if name != "config.json"),
        "show": shown,
        "stdout": done.stdout.decode("utf-8", errors="replace"),
    }


def has_settings(run: dict[str, Any]) -> bool:
    """The settings are an object with something in it. Two answers of any other kind are equal and say nothing."""
    return isinstance(run["show"], dict) and bool(run["show"])


def problems(written_sha: str, old: dict[str, Any], new: dict[str, Any]) -> list[str]:
    found = []
    for side, run in (("old", old), ("new", new)):
        if run["exit"] != 0:
            found.append("%s exit %d" % (side, run["exit"]))
        if run["before"] != run["after"] or run["before"] != written_sha:
            found.append("%s file changed (written %s before %s after %s)" % (side, written_sha, run["before"], run["after"]))
        if run["extra"]:
            found.append("%s extra files %s" % (side, run["extra"]))
        if UNREADABLE in run["stderr"]:
            found.append("%s stderr says the config was unreadable" % side)
        if not has_settings(run):
            found.append("%s show printed no settings: %r" % (side, run["stdout"][:200]))
    if has_settings(old) and has_settings(new):
        keys = sorted(set(old["show"]) | set(new["show"]))
        for key in keys:
            sides = [
                json.dumps(run["show"][key], ensure_ascii=False, sort_keys=True) if key in run["show"] else "nothing"
                for run in (old, new)
            ]
            if sides[0] != sides[1]:
                found.append("show differs at %s: old %s new %s" % (key, *sides))
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("old-ctl", "new-ctl", "old-commit", "new-commit", "actual", "work", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--expect", type=int, help="how many samples with status ok there must be")
    parser.add_argument("--cmd", help="the command line to write into the log's cmd line")
    args = parser.parse_args()

    with open(args.actual, encoding="utf-8") as handle:
        actual = json.load(handle)
    samples = [(name, entry["written"]) for name, entry in actual.items() if entry.get("status") == "ok"]
    work = os.path.abspath(args.work)
    if os.path.exists(work):
        sys.exit("%s exists; every run writes into a new folder" % work)

    out = open(args.out, "w", encoding="utf-8")

    def line(text: str) -> None:
        out.write(text + "\n")
        out.flush()

    line("commit " + args.new_commit)
    line("cmd " + (args.cmd or shlex.join([sys.executable] + sys.argv)))
    line("sw_vers %s %s" % (run_text(["sw_vers", "-productVersion"]), run_text(["sw_vers", "-buildVersion"])))
    line("swift --version " + run_text(["swift", "--version"]).splitlines()[0])
    line("machine " + run_text(["sysctl", "-n", "hw.model"]))
    line("old-ctl %s (commit %s)" % (os.path.abspath(args.old_ctl), args.old_commit))
    line("new-ctl %s (commit %s)" % (os.path.abspath(args.new_ctl), args.new_commit))
    line("samples with status ok: %d of %d" % (len(samples), len(actual)))

    failed: list[str] = []
    # Nothing read is nothing checked, whatever number was expected.
    count_ok = len(samples) > 0 and args.expect in (None, len(samples))
    if not count_ok:
        line("mismatch count: expected %s samples with status ok, found %d" % (args.expect or "some", len(samples)))
    for index, (name, written) in enumerate(samples, start=1):
        data = written.encode("utf-8")
        base = os.path.join(work, folder_name(index, name))
        old = show(os.path.abspath(args.old_ctl), os.path.join(base, "old"), data)
        new = show(os.path.abspath(args.new_ctl), os.path.join(base, "new"), data)
        record = {
            "sample": name,
            "old": args.old_commit,
            "new": args.new_commit,
            "argv": old["argv"],
            "exit": old["exit"],
            "stderr": old["stderr"],
            "before": old["before"],
            "after": old["after"],
            "extra": old["extra"],
            "old_show": old["show"],
            "new_show": new["show"],
        }
        line("record " + json.dumps(record, ensure_ascii=False, separators=(",", ":")))
        if new["stderr"] != old["stderr"]:
            line("note %s new stderr: %s" % (name, json.dumps(new["stderr"], ensure_ascii=False)))
        found = problems(sha256(data), old, new)
        for problem in found:
            line("mismatch %s: %s" % (name, problem))
        if found:
            failed.append(name)
    line("checked %d samples, %d with problems%s" % (len(samples), len(failed), (": " + ", ".join(failed)) if failed else ""))
    code = 1 if failed or not count_ok else 0
    line("exit %d" % code)
    out.close()
    print("checked %d samples, %d with problems; log %s" % (len(samples), len(failed), args.out))
    return code


if __name__ == "__main__":
    sys.exit(main())
