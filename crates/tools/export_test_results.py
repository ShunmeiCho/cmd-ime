#!/usr/bin/python3
"""Turns the xUnit files of one `swift test` run into results-<short>.tsv and results-<short>.json.

    crates/tools/export_test_results.py --commit <40 hex> --xctest <xunit.xml> \
        --swift-testing <xunit-swift-testing.xml> --out <folder>

SwiftPM writes the XCTest file only with --parallel; the Swift Testing file comes either way, named after
the --xunit-output path with -swift-testing added. Every test is `Module.Suite/function` with passed,
failed or skipped. A parameterized Swift Testing function is one test there already; were it listed
once per argument, the rows are folded into one, failed if any failed, skipped only if all were.

Runs on the Python that comes with macOS (3.9), standard library only.
"""

import argparse
import json
import re
import sys
import xml.etree.ElementTree as ElementTree

STATES = ("passed", "failed", "skipped")


def state_of(case):
    if case.find("failure") is not None or case.find("error") is not None:
        return "failed"
    if case.find("skipped") is not None:
        return "skipped"
    return "passed"


def function_of(name):
    """The function a test case belongs to, without the arguments a parameterized case may carry."""
    match = re.match(r"^([^(]+\([^)]*\))", name)
    return match.group(1) if match else name


def read(path):
    """The cases of one xUnit file as (name, state), in file order, and how many testcase entries it had."""
    root = ElementTree.parse(path).getroot()
    folded = {}
    order = []
    entries = 0
    for case in root.iter("testcase"):
        entries += 1
        name = "{}/{}".format(case.get("classname", ""), function_of(case.get("name", "")))
        state = state_of(case)
        if name not in folded:
            order.append(name)
            folded[name] = [state]
        else:
            folded[name].append(state)
    results = []
    for name in order:
        states = folded[name]
        if "failed" in states:
            state = "failed"
        elif all(s == "skipped" for s in states):
            state = "skipped"
        else:
            state = "passed"
        results.append((name, state))
    return results, entries


def main():
    parser = argparse.ArgumentParser(description="Export the results of one swift test run.")
    parser.add_argument("--commit", required=True)
    parser.add_argument("--xctest", required=True)
    parser.add_argument("--swift-testing", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        sys.exit("--commit needs the 40 hex digits")

    xctest, xctest_entries = read(args.xctest)
    testing, testing_entries = read(args.swift_testing)
    for path, cases in ((args.xctest, xctest), (args.swift_testing, testing)):
        if not cases:
            sys.exit("{} holds no test; a whole run has some in both files".format(path))
    rows = sorted(xctest) + sorted(testing)
    names = [name for name, _ in rows]
    shared = sorted({n for n, _ in xctest} & {n for n, _ in testing})
    parameterized = sorted(n for n, _ in testing if re.search(r"\([^)]*:[^)]*\)$", n))

    notes = []
    folded_xctest = xctest_entries - len(xctest)
    folded_testing = testing_entries - len(testing)
    if folded_xctest or folded_testing:
        notes.append("folded {} XCTest and {} Swift Testing entries of parameterized tests into their function".format(
            folded_xctest, folded_testing))
    if shared:
        notes.append("{} names stand in both frameworks: {}".format(len(shared), ", ".join(shared)))
    if len(set(names)) != len(names):
        notes.append("the TSV has {} rows for {} names".format(len(names), len(set(names))))
    if not notes:
        notes.append(
            "none: {} rows = {} XCTest + {} Swift Testing; the xUnit files already list each of the {} parameterized "
            "Swift Testing functions once".format(len(rows), len(xctest), len(testing), len(parameterized)))
    difference = "; ".join(notes)

    short = args.commit[:7]
    with open("{}/results-{}.tsv".format(args.out, short), "w", encoding="utf-8") as tsv:
        for name, state in rows:
            tsv.write("{}\t{}\n".format(name, state))
    document = {
        "commit": args.commit,
        "frameworks": {
            "XCTest": [[n, s] for n, s in sorted(xctest)],
            "Swift Testing": [[n, s] for n, s in sorted(testing)],
        },
        "difference": difference,
    }
    with open("{}/results-{}.json".format(args.out, short), "w", encoding="utf-8") as out:
        json.dump(document, out, ensure_ascii=False, indent=1)
        out.write("\n")
    counts = {state: sum(1 for _, s in rows if s == state) for state in STATES}
    print("XCTest {} Swift Testing {} rows {} {}".format(len(xctest), len(testing), len(rows), counts))
    print("difference: " + difference)


if __name__ == "__main__":
    main()
