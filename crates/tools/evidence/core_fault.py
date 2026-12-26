"""What keyboardctl and a Toggle do while the core panics, before and after the fix, in both kinds of build.

  core_fault.py --repo . --old COMMIT --commit COMMIT --work DIR --out DIR

Each version is checked out in a folder of its own and gets one change: the core panics in the call that
CMDIME_PANIC_IN names. Then the real keyboardctl runs against a settings file of this script's own, always with
--config. Nothing is selected, sent or listened to.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
DOOR = "        let name = std::str::from_utf8(name.unwrap_or_default()).unwrap_or(\"\");\n"
PANIC = DOOR + "        if std::env::var(\"CMDIME_PANIC_IN\").is_ok_and(|call| call == name) {\n            panic!(\"made to crash in {name}\");\n        }\n"
RECORD = "$record.withValue(CoreFaults.Record())"
SETTINGS = {"version": 0, "slots": [{"id": "english", "displayName": "English", "tintHex": "#4D8CFF"}], "bindings": [], "inputSources": {}}
RUNS = [("triggers.bindSlot", ["bind", "left-control", "english"]), ("triggers.leftWithout", ["bind", "left-control", "english"]),
        ("triggers.bindPeek", ["bind", "left-control", "peek"]), ("triggers.reserved", ["bind", "left-control", "peek"]), ("triggers.remap", ["remap", "right-control", "escape"]),
        ("rules.setApp", ["app-rule", "set", "com.example.app", "english"]), ("rules.setWebsite", ["website-rule", "set", "example.com", "english"]),
        ("rules.setProgram", ["program-rule", "set", "vim", "english"]), ("config.save", ["remap", "right-control", "escape"]),
        ("config.open", ["remap", "right-control", "escape"])]


def run(cmd, cwd, env=None, timeout=1800):
    done = subprocess.run(cmd, cwd=cwd, env=dict(os.environ, **(env or {})), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=timeout)
    return done.returncode, done.stdout


def must(cmd, cwd):
    code, out = run(cmd, cwd)
    if code:
        sys.exit("%s: %d\n%s" % (" ".join(cmd), code, out[-5000:]))
    return out


def tree(args, label, commit):
    path = os.path.join(args.work, "fault-%s" % label)
    if not os.path.isdir(path):
        must(["git", "worktree", "add", "--detach", path, commit], args.repo)
    source = os.path.join(path, "crates/cmdime-ffi/src/lib.rs")
    with open(source, encoding="utf-8") as handle:
        text = handle.read()
    if "CMDIME_PANIC_IN" not in text:
        if text.count(DOOR) != 1:
            sys.exit("the way into the core looks different in " + commit)
        with open(source, "w", encoding="utf-8") as handle:
            handle.write(text.replace(DOOR, PANIC))
    must(["bash", "script/build_rust_core.sh"], path)
    return path


def commands(program, folder, version, env):
    """One line for each command: how it ended, what it said and what became of the file."""
    config = os.path.join(folder, "settings.conf")
    text = json.dumps(dict(SETTINGS, version=version)).encode()
    lines = []
    for call, words in RUNS:
        for panics in (None, call):
            shutil.rmtree(folder, ignore_errors=True)
            os.makedirs(folder)
            with open(config, "wb") as handle:
                handle.write(text)
            extra = dict(env, HOME=folder, CFFIXED_USER_HOME=folder)
            if panics:
                extra["CMDIME_PANIC_IN"] = panics
            done = subprocess.run([program, "--config", config] + words, env=dict(os.environ, **extra), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
            with open(config, "rb") as handle:
                after = handle.read()
            errors = [line for line in done.stderr.decode(errors="replace").splitlines() if not line.startswith("note: run with") and line.strip()]
            lines.append({"call": call, "words": words, "panics": bool(panics), "exit": done.returncode, "said": done.stdout.decode(errors="replace").strip()[:200],
                          "errors": " / ".join(errors)[:300], "same": after == text, "before": hashlib.sha256(text).hexdigest()[:12],
                          "after": hashlib.sha256(after).hexdigest()[:12], "files": sorted(os.listdir(folder))})
    return lines


def is_right(line):
    if not line["panics"]:
        return line["exit"] == 0 and not line["same"]
    said_so = "error: CmdIME ran into an internal error (%s: crashed)." % line["call"] in line["errors"]
    return line["exit"] == 1 and line["same"] and line["said"] == "" and said_so and line["files"] == ["settings.conf"]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("repo", "old", "commit", "work", "out"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args()
    args.repo, args.work, args.out = (os.path.abspath(p) for p in (args.repo, args.work, args.out))
    os.makedirs(args.work, exist_ok=True)
    os.makedirs(args.out, exist_ok=True)
    body, wrong = [], []
    for label, commit in (("old", args.old), ("new", args.commit)):
        path = tree(args, label, commit)
        with open(os.path.join(path, "crates/cmdime-core/src/model.rs"), encoding="utf-8") as handle:
            version = int(re.search(r"const CURRENT_VERSION: i64 = (\d+);", handle.read()).group(1))
        for kind in ("debug", "release"):
            must(["swift", "build", "-c", kind, "--product", "keyboardctl"], path)
            program = os.path.join(must(["swift", "build", "-c", kind, "--show-bin-path"], path).strip().splitlines()[-1], "keyboardctl")
            lines = commands(program, os.path.join(args.work, "fault-case"), version, {"LC_ALL": "en_US.UTF-8"})
            for line in lines:
                right = is_right(line)
                body.append("record " + json.dumps(dict(line, version=label, build=kind, right=right), ensure_ascii=False))
                print("%s %s %s %-20s exit %d, file %s, said %r, %s" % ("ok   " if right else "WRONG", label, kind, line["call"] if line["panics"] else "-",
                                                                     line["exit"], "unchanged" if line["same"] else "changed", line["said"][:70], line["errors"][:150]), flush=True)
            bad = [line for line in lines if not is_right(line)]
            if label == "new" and bad or label == "old" and not [line for line in bad if line["panics"]] or [line for line in bad if not line["panics"]]:
                wrong.append("%s %s: %d of %d commands wrong" % (label, kind, len(bad), len(lines)))
        tests = os.path.join(path, "Tests/KeyboardSwitcherCoreTests")
        for name in os.listdir(tests):
            if name.endswith(".swift") and name != "FakeTaps.swift":
                os.unlink(os.path.join(tests, name))
        with open(os.path.join(HERE, "ToggleFaultTests.swift"), encoding="utf-8") as handle:
            text = handle.read()
        with open(os.path.join(path, "Sources/KeyboardSwitcherCore/Core/CoreBridge.swift"), encoding="utf-8") as handle:
            if "@TaskLocal static var record" not in handle.read():
                # Before there was a record, a test that had something stand in for the core went on after a fault.
                text = text.replace(RECORD, "$standIn.withValue({ _ in nil })")
        with open(os.path.join(tests, "ToggleFaultTests.swift"), "w", encoding="utf-8") as handle:
            handle.write(text)
        for kind in ("debug", "release"):
            flags = ["-c", kind] + (["-Xswiftc", "-enable-testing"] if kind == "release" else [])
            must(["swift", "build", "--build-tests"] + flags, path)
            code, out = run(["swift", "test", "--skip-build", "--filter", "ToggleFaultTests"] + flags, path, timeout=300)
            seen = [line for line in out.splitlines() if line.startswith("toggle ") or "XCTAssert" in line or "signal" in line]
            body.append("record " + json.dumps({"version": label, "build": kind, "toggle": seen, "exit": code}, ensure_ascii=False))
            print("%s %s Toggle: exit %d\n    %s" % (label, kind, code, "\n    ".join(line[-230:] for line in seen)), flush=True)
            if (code == 0) != (label == "new") or len([line for line in seen if line.startswith("toggle ")]) != 3:
                wrong.append("%s %s Toggle: exit %d" % (label, kind, code))
    code = 1 if wrong else 0
    with open(os.path.join(args.out, "core-fault.log"), "w", encoding="utf-8") as handle:
        handle.write("\n".join(["old " + args.old, "new " + args.commit] + body + ["problem " + text for text in wrong] + ["exit %d" % code]) + "\n")
    print("%d problems" % len(wrong))
    for text in wrong:
        print("  " + text)
    return code


if __name__ == "__main__":
    sys.exit(main())
