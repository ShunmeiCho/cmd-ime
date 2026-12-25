#!/usr/bin/env python3
"""Draws the conclusions of the measurement from the archives of its runs, as PROTOCOL.md says in "Which runs count"
and "What the archive may take away". It begins with the conclusions of "lab report" and can only turn one into 测不了.

    conclude.py [--one] [--out FILE] ARCHIVE...

An archive is what one run uploaded: run.json, begun.json, summary.json, selftest-*.json and attempts/. All of them are
given, from the first run on, also those that did not get as far as to begin; one that is missing is noticed, because every
run lists those before it. When a run was lost with its machine, its folder holds run.json and, if it began, begun.json as
its log shows them, and the report of no attempts. --one looks at a single run by itself. Exit code 1 when a cell has no
wide conclusion, 2 when the archives cannot belong together or one of them cannot be read."""

import json
import sys
from datetime import datetime
from pathlib import Path

OPEN = "测不了"
DETECTED = "测到了"
NOT_DETECTED = "没测到"
NO_TEXT = "没出字"
UNDECIDED = "判不了"
FRESH = "没打过"
# How letters that wait for the commit key read in each host: what the text was, and whether an Enter key was sent to ask.
WAITING = {
    "lab": (NO_TEXT, False),
    "notepad": (NO_TEXT, False),
    "chromium": (UNDECIDED, False),
    "vscode": (UNDECIDED, True),
    "terminal": (NO_TEXT, False),
}
ASKED_WITH_ENTER = ("notepad", "vscode")
FOCUS = 3


class Wrong(Exception):
    pass


def load(path):
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError) as error:
        raise Wrong(f"{path.parent.name}/{path.name}: {error}") from error


def protocol():
    text = (Path(__file__).parent / "PROTOCOL.md").read_text(encoding="utf-8")
    return json.loads(text.split("```json\n")[1].split("\n```")[0])


def seconds(later, earlier):
    return (datetime.fromisoformat(later.replace("Z", "+00:00")) - datetime.fromisoformat(earlier.replace("Z", "+00:00"))).total_seconds()


def focus_passed(sentinel):
    return (
        sentinel["stopped"]
        and sentinel["exit"] == FOCUS
        and 1 <= sentinel["keys_pressed"] < sentinel["keys_planned"]
        and sentinel["before"] != ""
        and sentinel["before"] == sentinel["after"]
    )


def first_text(trial):
    """Seconds from the commit key to the first text, or None."""
    for read in trial["reads"]:
        if read["ok"] and read["text"].strip() and read["time"] >= trial["submit_time"]:
            return seconds(read["time"], trial["submit_time"])
    return None


def unlike_before(calibration, limit):
    """Why the group without the commit key does not show what it is there for, or None."""
    host = calibration["host"]
    group = calibration.get("unsubmitted")
    if group is None:
        return None
    ways = [(trial["typing"], trial.get("after_enter") is not None) for trial in group["trials"]]
    if len(ways) != 3 or any(way != WAITING[host] for way in ways):
        return "read as " + ", ".join(typing + (" after an Enter key" if asked else "") for typing, asked in ways)
    if WAITING[host][0] == NO_TEXT:
        # Text that may come that late cannot be told from no text.
        waits = [first_text(trial) for name in ("unswitched", "preset") for trial in calibration[name]["trials"]]
        if any(wait is None or wait * 2 > limit for wait in waits):
            return "the text of another group came after more than half of the time limit, or never"
    return None


def after_nothing(folder):
    """Attempts that began with a new field right after one in the same window whose text did not come out or settle."""
    found = []
    for path in sorted((folder / "attempts").glob("*.jsonl")):
        starts, ended = [], {}
        for line in path.read_text(encoding="utf-8").split("\n"):
            try:
                row = json.loads(line)
            except ValueError:
                continue
            if row.get("event") == "开始" and row["host"] == "lab":
                starts.append(row)
            elif row.get("event") == "结束":
                ended[row["attempt"]] = row["typing"]
        for before, start in zip(starts, starts[1:]):
            typing = ended.get(before["attempt"], "no end")
            if start["state"] == FRESH and typing in (NO_TEXT, UNDECIDED, "无效", "no end"):
                found.append({"cell": start["id"], "attempt": start["attempt"], "after": before["attempt"], "which_read": typing})
    return found


def one_run(folder, limit):
    run = load(folder / "run.json")
    head = {name: run[name] for name in ("number", "run", "commit", "registered", "protocol", "what", "refused", "earlier")}
    if not (folder / "begun.json").exists():
        return {**head, "counts": False, "focus_failed": [], "without_the_commit_key": [], "after_nothing": [], "cells": {}}

    summary = load(folder / "summary.json")
    tests = [load(path) for path in sorted(folder.glob("selftest-*.json"))]
    calibrations = [calibration for test in tests for calibration in test["calibrations"]]
    unlike = {}
    for calibration in calibrations:
        why = unlike_before(calibration, limit)
        if why:
            unlike.setdefault(calibration["host"], []).append(f"{calibration['source']} to {calibration['target']}: {why}")
    late = after_nothing(folder)

    cells = {}
    for cell in summary["cells"]:
        why = []
        if cell["host"] in unlike:
            gate = "回车那一关这次没验到" if cell["host"] in ASKED_WITH_ENTER else "没提交的字怎样读这次没验到"
            why.append(f"{gate}（{'; '.join(unlike[cell['host']])}）")
        if any(row["cell"] == cell["id"] for row in late):
            why.append("可能串了上一次的键")
        row = {name: cell[name] for name in ("wide_n", "wide_fail", "strict_n", "strict_fail")}
        for scope in ("wide", "strict"):
            said = cell[f"{scope}_conclusion"]
            row[f"{scope}_by_the_tool"] = said
            row[scope] = f"{OPEN}，{'；'.join(why)}" if why and not said.startswith(OPEN) else said
        cells[cell["id"]] = row
    return {
        **head,
        "counts": run["what"] == "measurement",
        "focus_failed": [f"{s['host']} {s['kind']}" for test in tests for s in test["sentinels"] if not focus_passed(s)],
        "without_the_commit_key": [
            f"{c['host']}, {c['source']} to {c['target']}: {', '.join(trial['typing'] for trial in c['unsubmitted']['trials'])}"
            for c in calibrations
            if c.get("unsubmitted")
        ],
        "after_nothing": late,
        "cells": cells,
    }


def over_all(given):
    runs = [run for run in given if run["counts"]]
    names = {run["run"] for run in given}
    left_out = [
        earlier["title"]
        for run in runs
        for earlier in run["earlier"]
        if earlier["run"] not in names and earlier["title"].endswith(run["registered"])
    ]
    if left_out:
        raise Wrong(f"there is no archive of {'; '.join(sorted(set(left_out)))}")
    if [run["number"] for run in runs] != [str(number + 1) for number in range(len(runs))] or len(runs) > 3:
        raise Wrong("the runs that count are not number 1, 2 and 3 in their order")
    if len({run["commit"] for run in runs}) > 1 or any(run["commit"] != run["registered"] for run in runs):
        raise Wrong("the runs that count are not all of the registered commit")
    if len({(run["protocol"], tuple(run["cells"])) for run in runs}) > 1:
        raise Wrong("the runs that count do not have the same cells")
    failed = [f"run {run['number']}: {what}" for run in runs for what in run["focus_failed"]]
    cells = {}
    for cell in runs[0]["cells"] if runs else ():
        cells[cell] = {}
        for scope in ("wide", "strict"):
            rows = [(run["number"], run["cells"][cell][scope], run["cells"][cell][f"{scope}_by_the_tool"]) for run in runs]
            taken = [number for number, now, tool in rows if tool.startswith(DETECTED) and not now.startswith(DETECTED)]
            if failed:
                chosen = f"{OPEN}，焦点自检没过（{'; '.join(failed)}）"
            elif any(now.startswith(DETECTED) for _, now, _ in rows):
                chosen = DETECTED
            elif taken:
                # Another run without it does not make up for something that was seen, and may have been there.
                chosen = f"{OPEN}，第 {'、'.join(taken)} 次运行里工具说过测到了，核数时降掉了"
            else:
                chosen = NOT_DETECTED if any(now.startswith(NOT_DETECTED) for _, now, _ in rows) else OPEN
            cells[cell][scope] = chosen
            cells[cell][f"{scope}_in_each_run"] = [
                f"run {number}: {now}" + ("" if now == tool else f" (the tool said {tool})") for number, now, tool in rows
            ]
    return cells


def main(args):
    out, one = None, args[:1] == ["--one"]
    args = args[one:]
    if args[:1] == ["--out"]:
        out, args = Path(args[1]), args[2:]
    if not args or (one and len(args) > 1):
        raise Wrong(__doc__)
    limit = protocol()["settle"]["timeout_ms"] / 1000
    runs = [one_run(Path(folder), limit) for folder in args]
    cells = {} if one else over_all(runs)
    result = {"cells": cells, "runs": runs}
    if out:
        out.write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

    for run in runs:
        print(f"{run['what']} {run['number']}, run {run['run']}, {'counts' if run['counts'] else 'does not count'}")
        if not run["cells"]:
            print(f"  did not begin{': ' + '; '.join(run['refused']) if run['refused'] else ''}")
            continue
        for title in ("focus_failed", "without_the_commit_key", "after_nothing"):
            for item in run[title] or ["none"]:
                print(f"  {title.replace('_', ' ')}: {item}")
        for cell, row in run["cells"].items():
            lowered = [scope for scope in ("wide", "strict") if row[scope] != row[f"{scope}_by_the_tool"]]
            note = f"; the tool said {row[lowered[0] + '_by_the_tool']}" if lowered else ""
            print(f"  {cell}: wide {row['wide']}; strict {row['strict']}{note}")
    if cells:
        print("over all runs that count")
        for cell, row in cells.items():
            print(f"  {cell}: wide {row['wide']}; strict {row['strict']}")
    # A rehearsal is told what it would have lacked.
    asked = cells or runs[-1]["cells"]
    lacking = [cell for cell, row in asked.items() if row["wide"].startswith(OPEN)]
    print(f"without a wide conclusion: {', '.join(lacking) or 'none'}")
    return int(bool(lacking))


if __name__ == "__main__":
    sys.stdout = open(sys.stdout.fileno(), "w", encoding="utf-8", closefd=False)
    try:
        sys.exit(main(sys.argv[1:]))
    except (Wrong, KeyError, TypeError) as error:
        print(f"{type(error).__name__}: {error}", file=sys.stderr)
        sys.exit(2)
