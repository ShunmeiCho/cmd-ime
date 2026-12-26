#!/usr/bin/python3
"""Runs named Swift tests before a change, with it, and with it undone, and writes down what came out.

  evidence.py items  --repo R --commit SHA --work DIR --out DIR [--only REGEX]
  evidence.py full   --repo R --commit SHA --work DIR --out DIR
  evidence.py cargo  --repo R --commit SHA --work DIR --out DIR
  evidence.py tsan   --repo R --commit SHA --work DIR --out DIR
  evidence.py reads  --repo R --commit SHA --work DIR --out DIR --old SHA
  evidence.py clean  --repo R --commit SHA --work DIR --out DIR --from URL --branch NAME

items reads items.json beside this file: for each entry the test, the commit before the change, test files
to lay over that commit when it has no such test yet, and the patch that undoes the change. Every commit
gets a worktree of its own under --work with its own build folder. Nothing here starts the app, makes an
event tap or touches a setting.

Runs on the Python that comes with macOS (3.9), standard library only.
"""

import argparse
import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
import xml.etree.ElementTree as ElementTree

HERE = os.path.dirname(os.path.abspath(__file__))
BROKEN = re.compile(r"(?i)could not compile|compile command failed|fatal error:|SIG(?:SEGV|ABRT)|segmentation fault|unexpected signal")
# How swift test ends when a test failed. A run that was stopped or killed ends otherwise.
FAILING = 1
STALL_SWITCH = "CmdIMEStallMainThread"
RACE_TESTS = "Listener|EventTapMonitorTests|InputSourceSwitcherTests|InputSourceScansTests|FileChangeSourceTests"


def run(cmd, cwd=None, env=None, timeout=1800):
    """The exit code and the merged output of a command: 124 out of time, below zero when a signal ended it."""
    merged = dict(os.environ, **(env or {}))
    process = subprocess.Popen(cmd, cwd=cwd, env=merged, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        out, _ = process.communicate(timeout=timeout)
        return process.returncode, out.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        process.kill()
        out, _ = process.communicate()
        return 124, out.decode("utf-8", "replace") + "\nstopped after %d s\n" % timeout


def must(cmd, cwd=None, env=None):
    code, out = run(cmd, cwd, env)
    if code:
        sys.exit("failed (%d): %s\n%s" % (code, " ".join(cmd), out[-4000:]))
    return out.strip()


def must_print(cmd, cwd):
    """The output as it is, to the last byte."""
    return subprocess.run(cmd, cwd=cwd, check=True, stdout=subprocess.PIPE).stdout.decode("utf-8")


def say(text):
    print("%s %s" % (time.strftime("%H:%M:%S"), text), flush=True)


def header(commit, cmd):
    return [
        "commit " + commit,
        "cmd " + cmd,
        "sw_vers %s %s" % (must(["sw_vers", "-productVersion"]), must(["sw_vers", "-buildVersion"])),
        "swift --version " + must(["swift", "--version"]).splitlines()[0],
        "machine " + must(["sysctl", "-n", "hw.model"]),
    ]


def write_log(path, head, body, code):
    with open(path, "w", encoding="utf-8") as out:
        out.write("\n".join(head + body + ["exit %d" % code]) + "\n")


def nothing(count):
    """A run that found no test proves nothing, and swift test calls it a good one."""
    return 0 if count else 1


def digest(path):
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()


class Tree:
    """One commit, checked out and built in a folder of its own."""

    def __init__(self, args, commit, label, overlay=None):
        self.commit = must(["git", "rev-parse", commit + "^{commit}"], cwd=args.repo)
        self.path = os.path.join(args.work, "%s-%s" % (label, self.commit[:8]))
        if not os.path.isdir(self.path):
            must(["git", "worktree", "add", "--detach", self.path, self.commit], cwd=args.repo)
        for source, names in (overlay or {}).items():
            for name in names:
                # "FILE without TEST": a test beside the named one may need something that came with the change.
                name, _, left_out = name.partition(" without ")
                text = must_print(["git", "show", "%s:%s" % (source, name)], args.repo)
                if left_out:
                    text, times = re.subn(r"\n    func %s\(.*?\n    }\n" % re.escape(left_out), "", text, flags=re.S)
                    if times != 1:
                        sys.exit("%s has no single test %s" % (name, left_out))
                with open(os.path.join(self.path, name), "w", encoding="utf-8") as out:
                    out.write(text)
        self.built = None

    def build(self):
        """Builds the core, if the commit has one the app links, and the tests. Returns what went wrong, or None."""
        package = open(os.path.join(self.path, "Package.swift"), encoding="utf-8").read()
        if "CmdimeCore" in package:
            code, out = run(["bash", "script/build_rust_core.sh"], self.path)
            if code:
                return out
            # A test bundle that is there may be from before the core changed.
            code, out = run(["swift", "build", "--show-bin-path"], self.path)
            folder = out.strip().splitlines()[-1] if not code else ""
            for name in os.listdir(folder) if os.path.isdir(folder) else []:
                if "PackageTests" in name or name in ("keyboardctl", "CmdIME"):
                    full = os.path.join(folder, name)
                    shutil.rmtree(full) if os.path.isdir(full) and not os.path.islink(full) else os.unlink(full)
        code, out = run(["swift", "build", "--build-tests"], self.path)
        self.built = code == 0
        return None if code == 0 else out

    def test(self, name):
        """Runs one test and says how it went: the cases, the exit code and the output as it came."""
        report = os.path.join(self.path, ".build", "one-test.xml")
        extra = report[:-4] + "-swift-testing.xml"
        for old in (report, extra):
            if os.path.exists(old):
                os.unlink(old)
        pattern = "^" + re.escape(name) + ("" if name.endswith(")") else "$")
        code, out = run(["swift", "test", "--skip-build", "--filter", pattern, "--xunit-output", report], self.path, timeout=300)
        return {"cases": cases(out, extra), "exit": code, "output": out}

    def dirt(self):
        return must(["git", "status", "--porcelain", "--untracked-files=no"], cwd=self.path)


def cases(output, report):
    """Each test that ran and how it went: passed, skipped, assertion, or error when it failed in another way."""
    found = []
    for suite, function, state in re.findall(r"Test Case '-?\[?([\w.]+)[ .](\w+)\]?' (passed|failed|skipped) \(\d+\.\d+ seconds\)", output):
        found.append(["%s/%s" % (suite, function), "assertion" if state == "failed" else state])
    for case in reported(report):
        kinds = [part.tag for part in case]
        if "error" in kinds:
            state = "error"
        elif "failure" in kinds:
            asserted = any(part.get("message", "").startswith("Expectation failed") for part in case if part.tag == "failure")
            state = "assertion" if asserted else "error"
        else:
            state = "skipped" if "skipped" in kinds else "passed"
        found.append(["%s/%s" % (case.get("classname", ""), case.get("name", "")), state])
    return found


def reported(path):
    """The test cases in a report of swift test, none when it wrote no report."""
    return list(ElementTree.parse(path).getroot().iter("testcase")) if os.path.exists(path) else []


ENDED = r" after \d+\.\d+ seconds(?: with \d+ issues?)?\.$"


def unheard(output, name, state):
    """What the output lacks to say, about the named test and in full, that it went this way. Or None."""
    if name.endswith(")"):
        # Swift Testing calls a test by its title here. So exactly one ran, and every line has to be about that one.
        totals = re.findall(r"(?m)^\S+ Test run with (\d+) tests? in \d+ suites? (passed|failed)" + ENDED, output)
        results = re.findall(r"(?m)^\S+ Test (?!run with )(.+?)(?: with \d+ test cases?)? (passed|failed)" + ENDED, output)
        if totals != [("1", state)] or [one[1] for one in results] != [state]:
            return "no line with its result"
        if state == "passed":
            return None
        for issue in re.finditer(r"(?m)^\S+ Test (.+?) recorded an issue\b", output):
            # What went wrong comes right after the place. Further on it may be anybody's words.
            place = re.compile(r" at \S+\.swift:\d+:\d+: ").search(output, issue.end(), issue.end() + 4000)
            if issue.group(1) == results[0][0] and place and output.startswith("Expectation failed", place.end()):
                return None
        return "failed without an assertion that says so"
    suite, _, function = name.partition("/")
    case = r"-\[%s %s\]" % (re.escape(suite), re.escape(function))
    if re.findall(r"(?m)Test Case '%s' (passed|failed) \(\d+\.\d+ seconds\)\.$" % case, output) != [state]:
        return "no line with its result"
    if state == "passed" or re.search(r"\S\.swift:\d+: error: %s : XCTAssert\w* failed" % case, output):
        return None
    return "failed without an assertion that says so"


def trouble(result, name, red):
    """What keeps a run from being the proof it is meant to be, or None."""
    if BROKEN.search(result["output"]):
        return "crashed or did not compile"
    names = [case[0] for case in result["cases"]]
    if names.count(name) != 1:
        return "the test did not run once: %s" % names
    others = {state for one, state in result["cases"] if one != name} - {"passed"}
    state = dict(map(tuple, result["cases"]))[name]
    if not red:
        return "failed" if result["exit"] or others or state != "passed" else unheard(result["output"], name, "passed")
    if state == "error":
        return "failed with no assertion"
    if result["exit"] == 0 or others or state != "assertion":
        return "did not fail"
    if result["exit"] != FAILING:
        return "was ended (%d), which is no answer" % result["exit"]
    return unheard(result["output"], name, "failed")


def shown(result):
    """The lines a reader judges a run by: every issue, every result whole, and how the run ended."""
    lines = []
    for line in result["output"].splitlines():
        if re.search(r"Test Case .* (?:passed|failed|skipped) \(| (?:passed|failed) after \d|Executed \d+ test", line):
            lines.append(line)
        elif re.search(r"error:|failed|recorded an issue|stopped after", line):
            lines.append(line if len(line) <= 300 else "%s ... %d more characters" % (line[:300], len(line) - 300))
    return lines + ["exit %d" % result["exit"]]


def line_at(tree, place):
    path, number = place.rsplit(":", 1)
    with open(os.path.join(tree, path), encoding="utf-8") as handle:
        return handle.read().splitlines()[int(number) - 1]


def items(args):
    with open(os.path.join(HERE, "items.json"), encoding="utf-8") as handle:
        entries = [e for e in json.load(handle) if re.search(args.only or "", e["name"])]
    if not entries:
        sys.exit("no entry is called anything like %s" % args.only)
    problems = []
    runs = {e["name"]: {} for e in entries}

    def note(entry, kind, result, red):
        wrong = trouble(result, entry["test"], red)
        runs[entry["name"]][kind] = result
        say("%s %s %s: %s" % ("ok " if wrong is None else "BAD", entry["name"], kind, wrong or ("red" if red else "green")))
        if wrong:
            problems.append("%s %s: %s" % (entry["name"], kind, wrong))
        for line in shown(result):
            print("      " + line, flush=True)

    def broken(entry, kind, out):
        problems.append("%s %s: no build" % (entry["name"], kind))
        errors = [line for line in out.splitlines() if "error:" in line][:12]
        say("BAD %s %s: no build\n%s" % (entry["name"], kind, "\n".join(errors) or out[-2000:]))

    subject = Tree(args, args.commit, "with")
    out = subject.build()
    if out:
        sys.exit("the commit itself does not build\n" + out[-6000:])
    for entry in entries:
        for key, words in (("app", entry.get("entry")), ("test_call", "keyboardctl" if entry.get("area") == "cli" else entry.get("entry"))):
            if entry.get("area") and words not in line_at(subject.path, entry[key]):
                sys.exit("%s: %s is not where %s stands" % (entry["name"], entry[key], words))
    for entry in entries:
        note(entry, "clean", subject.test(entry["test"]), False)
    if subject.dirt():
        sys.exit("the tree of the commit changed: " + subject.dirt())

    earlier = {}
    for entry in entries:
        if entry.get("pre"):
            key = (entry["pre"], json.dumps(entry.get("overlay") or {}, sort_keys=True))
            earlier.setdefault(key, []).append(entry)
    for number, ((pre, overlay), group) in enumerate(sorted(earlier.items())):
        before = Tree(args, pre, "before%d" % number, json.loads(overlay))
        out = before.build()
        for entry in group:
            if out:
                broken(entry, "before", out)
            else:
                note(entry, "before", before.test(entry["test"]), True)

    undone = Tree(args, args.commit, "undone")
    for entry in entries:
        patch = os.path.join(HERE, "patches", entry["patch"])
        must(["git", "apply", patch], cwd=undone.path)
        out = undone.build()
        if out:
            broken(entry, "mutant", out)
        else:
            note(entry, "mutant", undone.test(entry["test"]), True)
        must(["git", "apply", "-R", patch], cwd=undone.path)
        if undone.dirt():
            sys.exit("the patch did not come off: " + undone.dirt())

    head = header(subject.commit, args.line)
    groups = {}
    for entry in entries:
        record = {"test": entry["test"], "patch": digest(os.path.join(HERE, "patches", entry["patch"])),
                  "clean": "passed", "mutant": "assertion", "failed": [entry["test"]], "runs": runs[entry["name"]]}
        if entry.get("area"):
            record.update(entry=entry["entry"], mode="process" if entry["area"] == "cli" else "entry", test_call=entry["test_call"])
        elif entry.get("pre"):
            record.update(boundary=entry["boundary"], pre=must(["git", "rev-parse", entry["pre"]], cwd=args.repo), before="assertion")
        else:
            record.update(what=entry["what"])
        groups.setdefault(entry["log"], []).append((entry, record))
        if entry.get("overlay") and entry.get("item") and "before" in runs[entry["name"]]:
            body = ["the tests of %s laid over it: %s" % (source, " ".join(names)) for source, names in entry["overlay"].items()]
            body.append("record " + json.dumps({"test": entry["test"], "run": runs[entry["name"]]["before"]}, ensure_ascii=False))
            write_log(os.path.join(args.out, "upstream-%s.log" % entry["item"]), header(record["pre"], args.line), body, 1)
    for log, group in groups.items():
        bad = [p for p in problems if any(p.startswith(entry["name"] + " ") for entry, _ in group)]
        body = ["%s: %s" % (entry["name"], entry["test"]) for entry, _ in group] + ["problem " + p for p in bad]
        body += ["record " + json.dumps(record, ensure_ascii=False) for _, record in group]
        write_log(os.path.join(args.out, log), head, body, 1 if bad else 0)
    say("%d entries, %d problems" % (len(entries), len(problems)))
    for problem in problems:
        print("  " + problem)
    return 1 if problems else 0


def full(args):
    tree = Tree(args, args.commit, "with")
    out = tree.build()
    if out:
        sys.exit(out[-6000:])
    code, out = run(["swift", "test"], tree.path, timeout=3600)
    code = code or nothing(sum(int(n) for n in re.findall(r"(?:Executed|Test run with) (\d+) tests?", out)))
    write_log(os.path.join(args.out, "swift-full.log"), header(tree.commit, "swift test"), out.splitlines(), code)
    summary = [line for line in out.splitlines() if re.search(r"Executed \d+ tests|Test run with|error:", line)]
    say("swift test: exit %d\n%s" % (code, "\n".join(line[:300] for line in summary[:40])))
    report = os.path.join(tree.path, ".build", "full.xml")
    both = (report, report[:-4] + "-swift-testing.xml")
    for old in both:
        if os.path.exists(old):
            os.unlink(old)
    second, out = run(["swift", "test", "--parallel", "--xunit-output", report], tree.path, timeout=3600)
    counts = [len(reported(one)) for one in both]
    say("swift test --parallel: exit %d, %d and %d tests in its reports" % (second, *counts))
    second = second or nothing(min(counts))
    if second:
        say("swift test --parallel: exit %d\n%s" % (second, "\n".join(l[:300] for l in out.splitlines() if "error:" in l or "failed" in l)[:4000]))
    say(must([sys.executable, os.path.join(tree.path, "crates/tools/export_test_results.py"), "--commit", tree.commit, "--xctest", both[0],
              "--swift-testing", both[1], "--out", args.out]))
    return code or second


def cargo(args):
    tree = Tree(args, args.commit, "with")
    cmd = "cargo test --workspace --locked"
    code, out = run(shlex.split(cmd), tree.path, timeout=3600)
    passed = sum(int(n) for n in re.findall(r"test result: ok\. (\d+) passed", out))
    code = code or nothing(passed)
    write_log(os.path.join(args.out, "cargo.log"), header(tree.commit, cmd), out.splitlines(), code)
    say("cargo test: exit %d, %d tests passed" % (code, passed))
    return code


def tsan(args):
    tree = Tree(args, args.commit, "with")
    code, out = run(["bash", "script/build_rust_core.sh"], tree.path)
    if code:
        sys.exit(out[-4000:])
    cmd = ["swift", "test", "--scratch-path", ".build-tsan", "--sanitize=thread", "--filter", RACE_TESTS]
    code, out = run(cmd, tree.path, timeout=3600)
    # The same words and the same order the reports are looked for in.
    reports = [line.strip() for line in out.splitlines() if re.search(r"ThreadSanitizer: (?:data race|race)", line)]
    tests = [int(n) for n in re.findall(r"Executed (\d+) tests?, with", out)][-1:] + [int(n) for n in re.findall(r"Test run with (\d+) tests?", out)][-1:]
    code = code or nothing(sum(tests)) or (1 if reports else 0)
    body = out.splitlines() + ["record " + json.dumps({"tests": sum(tests), "reports": reports}, ensure_ascii=False)]
    write_log(os.path.join(args.out, "tsan.log"), header(tree.commit, " ".join(shlex.quote(part) for part in cmd)), body, code)
    say("thread sanitizer: exit %d, %d tests, %d reports" % (code, sum(tests), len(reports)))
    return code


def reads(args):
    tree, old = Tree(args, args.commit, "with"), Tree(args, args.old, "old")
    must(["bash", "script/build_rust_core.sh"], tree.path)
    ctl = []
    for one in (old, tree):
        must(["swift", "build", "--product", "keyboardctl"], one.path)
        ctl.append(os.path.join(must(["swift", "build", "--show-bin-path"], one.path).splitlines()[-1], "keyboardctl"))
    folder = os.path.join(args.work, "reads-%d" % int(time.time()))
    os.makedirs(folder)
    must(["cargo", "test", "-p", "cmdime-core", "--locked", "--test", "config"], tree.path, {"CMD_IME_EVIDENCE_DIR": folder})
    code, out = run([sys.executable, "crates/tools/old_reads_new.py", "--old-ctl", ctl[0], "--new-ctl", ctl[1], "--old-commit", old.commit,
                     "--new-commit", tree.commit, "--actual", os.path.join(folder, "config-actual.json"), "--work", os.path.join(folder, "runs"),
                     "--out", os.path.join(args.out, "old-reads-new.log")], tree.path)
    say("old reads new: exit %d\n%s" % (code, out[-1500:]))
    return code


def same(args):
    """What the keyboardctl of two commits says and does with the same settings files."""
    tree, old = Tree(args, args.commit, "with"), Tree(args, args.old, "old")
    must(["bash", "script/build_rust_core.sh"], tree.path)
    ctl = []
    for one in (old, tree):
        must(["swift", "build", "--product", "keyboardctl"], one.path)
        ctl.append(os.path.join(must(["swift", "build", "--show-bin-path"], one.path).splitlines()[-1], "keyboardctl"))
    folder = os.path.join(args.work, "same-%d" % int(time.time()))
    code, out = run([sys.executable, os.path.join(HERE, "same_output.py"), "--old-ctl", ctl[0], "--new-ctl", ctl[1], "--old-commit", old.commit,
                     "--new-commit", tree.commit, "--samples", os.path.join(tree.path, "crates/cmdime-core/tests/config"), "--work", folder,
                     "--out", os.path.join(args.out, "same-output.log")] + (["--writes"] if args.writes else []), tree.path, timeout=1800)
    say("the same output: exit %d\n%s" % (code, out[:20000]))
    return code


def clean(args):
    """Follows crates/BUILDING.md in a new clone and looks at the app that comes out."""
    commit = must(["git", "rev-parse", args.commit + "^{commit}"], cwd=args.repo)
    folder = os.path.join(args.work, "clone-%d" % int(time.time()))
    os.makedirs(folder)
    was_empty = not os.listdir(folder)
    clone_code, out = run(["git", "clone", "--branch", args.branch, args.source, folder])
    if clone_code:
        sys.exit(out)
    text = open(os.path.join(folder, "crates/BUILDING.md"), encoding="utf-8").read()
    fence = "\x60" * 3
    blocks = re.findall(r"(?ms)^" + fence + r"(?:sh|bash|shell)\n(.*?)^" + fence + r"\s*$", text)
    commands = [line for block in blocks for line in block.splitlines() if line.strip() and not line.lstrip().startswith("#")]
    body, code = [], 0
    for command in commands:
        code, out = run(["bash", "-c", command], folder, timeout=3600)
        body += ["$ " + command] + out.splitlines() + ["exit code %d" % code]
        say("%s: exit %d" % (command, code))
        if code:
            print(out[-3000:])
            break
    app = os.path.join(folder, "dist", "CmdIME.app")
    if not os.path.isdir(app):
        found = [os.path.join(top, name) for top, names, _ in os.walk(os.path.join(folder, "dist")) for name in names if name == "CmdIME.app"]
        app = found[0] if found else app
    verify = ["codesign", "--verify", "--strict", app]
    verify_code, out = run(verify)
    body += ["$ " + " ".join(verify)] + out.splitlines()
    files, matches = [], []
    for top, _, names in os.walk(app):
        for name in names:
            full = os.path.join(top, name)
            files.append(os.path.relpath(full, app))
            with open(full, "rb") as handle:
                if STALL_SWITCH.encode() in handle.read():
                    matches.append(files[-1])
    binaries = {}
    for name in ("CmdIME", "keyboardctl"):
        path = os.path.join(app, "Contents/MacOS", name)
        shown = must(["vtool", "-show-build", path])
        linked = [line.split(" (")[0].strip() for line in must(["otool", "-L", path]).splitlines()[1:]]
        binaries[name] = {"minos": re.search(r"minos (\S+)", shown).group(1), "arch": must(["lipo", "-archs", path]).split(), "libs": linked,
                          "resolved": {lib: os.path.join("Contents/Frameworks", os.path.basename(lib)) for lib in linked if lib.startswith("@rpath/")}}
        body += [shown, must(["otool", "-L", path])]
    shipped = [f for f in files if os.path.basename(f) == "THIRD-PARTY-LICENSES"]
    record = {"new_clone": True, "clone_dir": folder, "clone_head": must(["git", "rev-parse", "HEAD"], cwd=folder), "clone_exit": clone_code,
              "clone_empty_before": was_empty, "commands": commands, "app": app, "verify": verify, "verify_exit": verify_code,
              "debug_switch": STALL_SWITCH, "package_matches": matches, "binaries": binaries, "bundle_files": sorted(files),
              "license_sha256": digest(os.path.join(app, shipped[0])) if shipped else None}
    good = (code == 0 and verify_code == 0 and not matches and record["clone_head"] == commit and shipped
            and record["license_sha256"] == digest(os.path.join(folder, "crates/THIRD-PARTY-LICENSES"))
            and all(b["minos"] == "13.0" and b["arch"] == ["arm64"] for b in binaries.values())
            and all(lib.startswith(("/usr/lib/", "/System/Library/")) or b["resolved"].get(lib) in files for b in binaries.values() for lib in b["libs"]))
    write_log(os.path.join(args.out, "clean-build.log"), header(commit, args.line), body + ["record " + json.dumps(record, ensure_ascii=False)], 0 if good else 1)
    shown = {k: v for k, v in record.items() if k != "bundle_files"}
    say("clean build: %s\n%s\n%d files in the app" % ("good" if good else "NOT good", json.dumps(shown, indent=1), len(files)))
    return 0 if good else 1


def main():
    parser = argparse.ArgumentParser(description="Evidence for a change to the Mac app.")
    parser.add_argument("what", choices=["items", "full", "cargo", "tsan", "reads", "same", "clean"])
    parser.add_argument("--repo", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--only")
    parser.add_argument("--old")
    parser.add_argument("--from", dest="source")
    parser.add_argument("--branch")
    parser.add_argument("--writes", action="store_true")
    args = parser.parse_args()
    args.line = " ".join(shlex.quote(part) for part in ["evidence.py"] + sys.argv[1:])
    args.repo, args.work, args.out = (os.path.abspath(p) for p in (args.repo, args.work, args.out))
    for folder in (args.work, args.out):
        os.makedirs(folder, exist_ok=True)
    return {"items": items, "full": full, "cargo": cargo, "tsan": tsan, "reads": reads, "same": same, "clean": clean}[args.what](args)


if __name__ == "__main__":
    sys.exit(main())
