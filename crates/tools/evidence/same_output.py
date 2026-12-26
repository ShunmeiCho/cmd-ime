#!/usr/bin/env python3
"""Runs two builds of keyboardctl over the same settings files and compares all they say and do.

  same_output.py --old-ctl OLD --new-ctl NEW --old-commit SHA --new-commit SHA --samples DIR --work DIR --out LOG [--writes]

Each command gets a fresh copy of the file at one and the same path, so that a path in the output is no
difference. Commands that read must leave the file as it was. With --writes, commands that change the
settings run too, and the file each build leaves is compared byte by byte; where the bytes differ, by what
the OLD build shows of the two files. A home folder of its own keeps both from the user's files.
The folder a build stands in is no difference either. What each reader says is wrong with a file it cannot
use is its own wording: runs that differ in nothing else are counted and shown apart.
Selects nothing, sends no key, listens to nothing.
"""
import argparse
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys

READS = [["path"], ["show"], ["slots"], ["diagnose"], ["diagnose", "--json"], ["app-rule", "list"], ["app-rule", "launcher-default"],
         ["website-rule", "list"], ["website-rule", "test", "https://www.example.com/a?b=c"], ["program-rule", "list"], ["slot", "add"],
         ["scan"], ["scan", "--json"], ["source"], ["source", "--json"], ["shell-init", "zsh"], ["init"], ["shwo"], ["slot", "remove"]]
WRITES = [["bind", "option+k", "japanese"], ["bind", "right-command", "english"], ["bind", "left-command", "chinese"],
          ["bind", "double-right-option", "peek"], ["bind", "left-command", "toggle", "english", "chinese"], ["bind", "option+k", "nowhere"],
          ["remap", "right-control", "escape"], ["remap", "left-command", "f13"], ["slot", "remove", "chinese"], ["slot", "remove", "nowhere"],
          ["slot", "add", "1"], ["slot", "add", "1", "--name", "Mine"], ["app-rule", "set", "com.example.app", "japanese"],
          ["app-rule", "set", "com.example.app", "keep", "--remember"], ["app-rule", "set", "com.apple.Terminal", "english", "--remember"],
          ["app-rule", "remove", "com.apple.Terminal"], ["app-rule", "launcher-default", "apps"], ["app-rule", "launcher-default", "chinese"],
          ["website-rule", "set", "https://Example.com/x", "japanese"], ["website-rule", "set", "github.com", "keep", "--exact"],
          ["website-rule", "remove", "github.com"], ["website-rule", "set", "nonsense", "english"], ["program-rule", "set", "vim", "english"],
          ["program-rule", "set", "/usr/bin/Vim", "keep"], ["program-rule", "remove", "vim"], ["export", "OUT"], ["import", "IN"], ["init", "--force"]]


WORDING = re.compile(r"(?<=: )cannot use the settings file .*$", re.M)


def digest(data):
    return hashlib.sha256(data).hexdigest()


class Runs:
    def __init__(self, work):
        self.folder, self.home = os.path.join(work, "case"), os.path.join(work, "home")
        self.path = os.path.join(self.folder, "config.json")
        os.makedirs(self.folder)
        os.makedirs(self.home)
        self.env = dict(os.environ, HOME=self.home, CFFIXED_USER_HOME=self.home, LC_ALL="en_US.UTF-8")

    def run(self, ctl, words, data):
        self.empty()
        # An import finds the file in a folder, and no settings yet where they go.
        path = os.path.join(self.folder, "IN", "config.json") if "IN" in words else self.path
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as out:
            out.write(data)
        words = [os.path.join(self.folder, word) if word in ("IN", "OUT") else word for word in words]
        done = subprocess.run([ctl, "--config", self.path] + words, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=self.env, timeout=60)
        files = {}
        for top, _, names in os.walk(self.folder):
            for name in names:
                full = os.path.join(top, name)
                with open(full, "rb") as handle:
                    files[os.path.relpath(full, self.folder)] = handle.read()
        said = [text.decode("utf-8", "replace").replace(os.path.dirname(ctl), "BUILD") for text in (done.stdout, done.stderr)]
        return {"exit": done.returncode, "stdout": said[0], "stderr": said[1], "files": files}

    def empty(self):
        for top, folders, names in os.walk(self.folder, topdown=False):
            for name in names:
                os.unlink(os.path.join(top, name))
            for name in folders:
                os.rmdir(os.path.join(top, name))


def shorter(old, new):
    lines = [(a, b) for a, b in zip(old.splitlines() + [""], new.splitlines() + [""]) if a != b]
    return "old %r new %r" % (lines[0][0][:200], lines[0][1][:200]) if lines else "old %d new %d lines" % (old.count("\n"), new.count("\n"))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("old-ctl", "new-ctl", "old-commit", "new-commit", "samples", "work", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--writes", action="store_true")
    args = parser.parse_args()
    if os.path.exists(args.work):
        sys.exit("%s exists; every run gets a new folder" % args.work)
    runs, ctl = Runs(os.path.abspath(args.work)), [os.path.abspath(args.old_ctl), os.path.abspath(args.new_ctl)]
    ask = lambda *words: subprocess.run(list(words), stdout=subprocess.PIPE, check=True).stdout.decode().strip()
    out = open(args.out, "w", encoding="utf-8")
    line = lambda text: print(text, file=out, flush=True)
    line("commit " + args.new_commit)
    line("cmd " + " ".join(shlex.quote(word) for word in ["same_output.py"] + sys.argv[1:]))
    line("sw_vers %s %s" % (ask("sw_vers", "-productVersion"), ask("sw_vers", "-buildVersion")))
    line("swift --version " + ask("swift", "--version").splitlines()[0])
    line("machine " + ask("sysctl", "-n", "hw.model"))
    line("old %s new %s" % (args.old_commit, args.new_commit))

    problems, other_bytes, other_words, count = [], [], [], 0
    for name in sorted(n for n in os.listdir(args.samples) if n.endswith(".json")):
        with open(os.path.join(args.samples, name), "rb") as handle:
            data = handle.read()
        for words in READS + (WRITES if args.writes else []):
            count += 1
            old, new = (runs.run(one, words, data) for one in ctl)
            what, wrong = "%s: %s" % (name, " ".join(words)), []
            for part in ("exit", "stdout", "stderr"):
                if part == "stderr" and old[part] != new[part] and WORDING.sub("", old[part]) == WORDING.sub("", new[part]):
                    other_words.append("%s: %s" % (what, " | ".join(WORDING.search(one[part]).group(0).replace(runs.path, "FILE") for one in (old, new))))
                elif old[part] != new[part]:
                    wrong.append("%s differs: %s" % (part, shorter(str(old[part]), str(new[part]))))
            if words in READS:
                if new["files"] != {"config.json": data}:
                    wrong.append("the file or its folder changed: %s" % sorted(new["files"]))
            else:
                # A copy put aside has a name of its own each time.
                settled = [{(k if k.count(".") < 3 else k.split(".")[2]): v for k, v in one["files"].items()} for one in (old, new)]
                if sorted(settled[0]) != sorted(settled[1]):
                    wrong.append("files: old %s new %s" % (sorted(old["files"]), sorted(new["files"])))
                elif settled[0] != settled[1]:
                    other_bytes.append(what)
                    for key in settled[0]:
                        if settled[0][key] != settled[1][key]:
                            shown = [runs.run(ctl[0], ["show"], one[key]) for one in settled]
                            if [s["exit"] for s in shown] != [0, 0] or shown[0]["stdout"] != shown[1]["stdout"]:
                                wrong.append("%s holds other settings: %s" % (key, shorter(shown[0]["stdout"], shown[1]["stdout"])))
            line("record " + json.dumps({"sample": name, "words": words, "exit": [old["exit"], new["exit"]],
                                         "stdout": [digest(one["stdout"].encode())[:16] for one in (old, new)],
                                         "stderr": [digest(one["stderr"].encode())[:16] for one in (old, new)], "same": not wrong}))
            for text in wrong:
                line("differs %s: %s" % (what, text))
                problems.append("%s: %s" % (what, text))
    line("other bytes, same settings: %d%s" % (len(other_bytes), "".join("\n  " + text for text in other_bytes)))
    line("the reader's own words for a file it cannot use: %d%s" % (len(other_words), "".join("\n  " + text for text in other_words)))
    line("checked %d runs, %d differ" % (count, len(problems)))
    line("exit %d" % (1 if problems else 0))
    print("checked %d runs, %d differences, %d with other bytes and the same settings, %d where only the words for a file it cannot use differ" % (
        count, len(problems), len(other_bytes), len(other_words)))
    for text in sorted({words.split(": ", 2)[2] for words in other_words}):
        print("  words: " + text)
    seen = {}
    for text in problems:
        sample, words, wrong = text.split(": ", 2)
        seen.setdefault((words, wrong[:700]), []).append(sample)
    for (words, wrong), samples in seen.items():
        print("  %s (%d files, %s): %s" % (words, len(samples), samples[0], wrong[:260]))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
