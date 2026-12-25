"""What evidence.py takes for a test that failed: python3 crates/tools/evidence/evidence_test.py"""
import contextlib
import io
import json
import os
import tempfile
import unittest
from types import SimpleNamespace

import evidence

OLD = "KeyboardSwitcherCoreTests.ListenerThreadTests/testAnAlarmKeepsTheRunLoopItIsOn"
NEW = "KeyboardSwitcherCoreTests.CoreFaultTests/launch()"
CASE = "-[KeyboardSwitcherCoreTests.ListenerThreadTests testAnAlarmKeepsTheRunLoopItIsOn]"
ASSERTION = "/x/ListenerThreadTests.swift:105: error: %s : XCTAssertNotNil failed\n" % CASE
RESULT = "Test Case '%s' failed (0.012 seconds).\n" % CASE
ISSUE = '✘ Test "a launch" recorded an issue at CoreFaultTests.swift:49:9: Expectation failed: a == b\n'
END = '✘ Test "a launch" failed after 0.011 seconds with 1 issue.\n✘ Test run with 1 test in 1 suite failed after 0.012 seconds with 1 issue.\n'
GREEN_OLD = "Test Case '%s' passed (0.012 seconds).\n" % CASE
GREEN_NEW = '✔ Test "a launch" passed after 0.011 seconds.\n✔ Test run with 1 test in 1 suite passed after 0.012 seconds.\n'


def red(name, output, code=1, state="assertion"):
    return evidence.trouble({"cases": [[name, state]], "exit": code, "output": output}, name, True)


class RedRuns(unittest.TestCase):
    def test_a_test_that_failed_by_its_assertion_is_one(self):
        self.assertIsNone(red(OLD, ASSERTION + RESULT))
        self.assertIsNone(red(OLD, RESULT + ASSERTION), "the two come by different ways")
        self.assertIsNone(red(NEW, ISSUE + END))
        self.assertIsNone(red(NEW, ISSUE.replace("an issue", "an issue with 1 argument text → \"a\\nb\"") + END.replace('launch" failed', 'launch" with 3 test cases failed')))

    def test_every_kind_of_assertion_counts(self):
        for kind in ("", "Equal", "NotNil", "Nil", "True", "LessThanOrEqual", "ThrowsError", "Identical"):
            self.assertIsNone(red(OLD, ASSERTION.replace("NotNil", kind) + RESULT), kind)

    def test_a_run_that_was_stopped_or_killed_is_none(self):
        for name, output in ((OLD, ASSERTION + RESULT), (NEW, ISSUE + END)):
            for code in (124, -9, -11, 137, 2):
                self.assertIn("was ended", red(name, output, code), code)

    def test_a_run_without_the_line_with_its_result_is_none(self):
        self.assertEqual(red(OLD, ASSERTION), "no line with its result")
        self.assertEqual(red(OLD, ASSERTION + RESULT[:-20]), "no line with its result")
        self.assertEqual(red(NEW, ISSUE), "no line with its result")
        other = RESULT.replace("testAnAlarm", "testAnotherAlarm")
        self.assertEqual(red(OLD, ASSERTION + other), "no line with its result")
        run_only = END.splitlines()[1]
        self.assertEqual(red(NEW, ISSUE + run_only), "no line with its result")

    def test_a_failure_of_another_kind_is_none(self):
        without = "failed without an assertion that says so"
        self.assertEqual(red(OLD, ASSERTION.replace("XCTAssertNotNil failed", 'failed: caught error: "gone"') + RESULT), without)
        self.assertEqual(red(OLD, "XCTAssertNotNil failed, said the program\n" + RESULT), without)
        self.assertEqual(red(OLD, ASSERTION.replace("testAnAlarm", "testAnotherAlarm") + RESULT), without)
        self.assertEqual(red(NEW, ISSUE.replace("Expectation failed: a == b", "Caught error: gone") + END), without)

    def test_what_an_error_says_about_another_test_is_none(self):
        caught = ISSUE.replace("Expectation failed: a == b", "Caught error: child said: Expectation failed: child assertion")
        self.assertEqual(red(NEW, caught + END), "failed without an assertion that says so")
        at_child = ISSUE.replace("Expectation failed: a == b", "Caught error: at Child.swift:3:9: Expectation failed: b")
        self.assertEqual(red(NEW, at_child + END), "failed without an assertion that says so")
        self.assertIn("no assertion", red(NEW, caught + END, 1, "error"))
        self.assertIn("no assertion", red(OLD, ASSERTION + RESULT, 1, "error"))

    def test_the_lines_of_another_test_are_none(self):
        other = ISSUE.replace("a launch", "another")
        self.assertEqual(red(NEW, other + END), "failed without an assertion that says so")
        self.assertEqual(red(NEW, ISSUE + END.replace('"a launch"', '"another"')), "failed without an assertion that says so")
        self.assertEqual(red(NEW, ISSUE + '✘ Test "another" failed after 0.010 seconds with 1 issue.\n' + END), "no line with its result")
        self.assertEqual(red(NEW, ISSUE + END.replace("with 1 test in", "with 2 tests in")), "no line with its result")
        self.assertEqual(red(OLD, ASSERTION + RESULT + RESULT), "no line with its result")

    def test_a_line_cut_short_is_none(self):
        cut = END.splitlines()[0]
        for lines in (cut[:-1] + "\n" + END.splitlines()[1] + "\n", cut + "\n" + END.splitlines()[1][:-9]):
            self.assertEqual(red(NEW, ISSUE + lines), "no line with its result")
        self.assertEqual(red(OLD, "said the program: XCTAssertNotNil failed in %s\n" % CASE + RESULT), "failed without an assertion that says so")
        self.assertEqual(red(OLD, "error: %s : XCTAssertNotNil failed\n" % CASE + RESULT), "failed without an assertion that says so", "no file it stands in")

    def test_a_crash_is_none(self):
        self.assertIn("crashed", red(OLD, ASSERTION + RESULT + "error: Exited with unexpected signal code 11\n"))

    def test_a_test_that_passed_or_did_not_run_is_none(self):
        self.assertEqual(red(OLD, RESULT, 1, "passed"), "did not fail")
        self.assertEqual(red(OLD, ASSERTION + RESULT, 0), "did not fail")
        self.assertIn("did not run once", evidence.trouble({"cases": [], "exit": 1, "output": ASSERTION + RESULT}, OLD, True))


class GreenRuns(unittest.TestCase):
    def test_only_one_that_ended_well_is_one(self):
        def green(name, output, code=0, state="passed"):
            return evidence.trouble({"cases": [[name, state]], "exit": code, "output": output}, name, False)
        self.assertIsNone(green(OLD, GREEN_OLD))
        self.assertIsNone(green(NEW, GREEN_NEW))
        self.assertIsNone(green(NEW, GREEN_NEW.replace('launch" passed', 'launch" with 3 test cases passed')))
        for name, output in ((OLD, GREEN_OLD), (NEW, GREEN_NEW)):
            for code in (1, 124, -9):
                self.assertEqual(green(name, output, code), "failed")
            for state in ("skipped", "assertion", "error"):
                self.assertEqual(green(name, output, 0, state), "failed", state)
            self.assertEqual(green(name, ""), "no line with its result")
            self.assertEqual(green(name, output.replace("a launch", "another", 1).replace("0.012 seconds).", "")), "no line with its result" if name == OLD else None)
        self.assertEqual(green(OLD, RESULT), "no line with its result")
        self.assertEqual(green(NEW, END), "no line with its result")
        self.assertEqual(green(NEW, GREEN_NEW.replace("with 1 test", "with 0 tests")), "no line with its result")


class Reports(unittest.TestCase):
    """How a test went, from what swift test prints and from the file Swift Testing writes."""

    def states(self, inside, output=""):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "one.xml")
            with open(path, "w", encoding="utf-8") as out:
                out.write('<testsuites><testsuite><testcase classname="T" name="a()">%s</testcase></testsuite></testsuites>' % inside)
            return evidence.cases(output, path)

    def test_a_case_goes_one_way_only(self):
        for inside, state in (
            ("", "passed"), ("<skipped/>", "skipped"), ("<error/>", "error"),
            ('<failure message="Expectation failed: a == b (error)"/>', "assertion"),
            ('<failure message="Caught error: x: Expectation failed: b (error)"/>', "error"),
            ('<failure message="Expectation failed: a"/><error/>', "error"),
            ('<failure message="Caught error: gone"/><failure message="Expectation failed: a"/>', "assertion"),
        ):
            self.assertEqual(self.states(inside), [["T/a()", state]], inside)

    def test_an_old_test_that_was_skipped_did_not_pass(self):
        lines = GREEN_OLD + GREEN_OLD.replace("passed", "skipped").replace("testAn", "testNo") + RESULT.replace("testAn", "testBad")
        self.assertEqual([state for _, state in evidence.cases(lines, "/not/there")], ["passed", "skipped", "assertion"])

    def test_what_is_printed_has_the_result_whole_and_how_the_run_ended(self):
        long = ISSUE.replace("a == b", "x" * 5000)
        lines = evidence.shown({"exit": 1, "output": long * 9 + END})
        for line in END.splitlines() + ["exit 1"]:
            self.assertIn(line, lines)
        self.assertEqual(len([line for line in lines if "recorded an issue" in line]), 9)
        self.assertTrue(all(len(line) < 400 for line in lines))
        self.assertIn("more characters", lines[0])


class WholeRuns(unittest.TestCase):
    """The tool chain is a stand-in that says what the test has it say."""

    def run_with(self, what, outputs):
        said = []
        with tempfile.TemporaryDirectory() as folder:
            tree = SimpleNamespace(path=folder, commit="c" * 40, build=lambda: None)
            os.mkdir(os.path.join(folder, ".build"))

            def run(cmd, cwd=None, env=None, timeout=0):
                if "--xunit-output" in cmd:
                    path = cmd[cmd.index("--xunit-output") + 1]
                    for name, count in zip((path, path[:-4] + "-swift-testing.xml"), outputs["reports"]):
                        if count is not None:
                            with open(name, "w", encoding="utf-8") as out:
                                out.write("<testsuites><testsuite>%s</testsuite></testsuites>" % ('<testcase classname="T" name="a"/>' * count))
                return next((out for key, out in outputs.items() if key in cmd), (0, outputs["first"]))

            saved = {name: getattr(evidence, name) for name in ("Tree", "run", "must", "header", "say")}
            evidence.Tree, evidence.run = lambda *a: tree, run
            evidence.must, evidence.header, evidence.say = lambda *a, **k: "", lambda *a: ["head"], said.append
            try:
                code = getattr(evidence, what)(SimpleNamespace(commit="c", out=folder, line=""))
                log = {"full": "swift-full.log", "tsan": "tsan.log"}[what]
                with open(os.path.join(folder, log), encoding="utf-8") as text:
                    return code, text.read().splitlines()[-1]
            finally:
                for name, value in saved.items():
                    setattr(evidence, name, value)

    def test_the_second_time_through_has_to_find_the_tests_too(self):
        first = "Executed 650 tests, with 0 failures\nTest run with 511 tests in 9 suites passed after 1.0 seconds.\n"
        self.assertEqual(self.run_with("full", {"first": first, "reports": (650, 511)}), (0, "exit 0"))
        for reports in ((0, 511), (650, 0), (0, 0), (None, 511), (650, None)):
            self.assertEqual(self.run_with("full", {"first": first, "reports": reports})[0], 1, reports)
        self.assertEqual(self.run_with("full", {"first": first, "reports": (650, 511), "--parallel": (3, "")})[0], 3)

    def test_the_log_of_a_race_ends_the_way_the_run_did(self):
        fine = "Executed 90 tests, with 0 failures\n"
        self.assertEqual(self.run_with("tsan", {"first": fine, "reports": ()}), (0, "exit 0"))
        self.assertEqual(self.run_with("tsan", {"first": fine + "WARNING: ThreadSanitizer: data race (pid=1)\n", "reports": ()}), (1, "exit 1"))
        self.assertEqual(self.run_with("tsan", {"first": "", "reports": ()}), (1, "exit 1"))


class Selections(unittest.TestCase):
    def test_one_that_finds_nothing_is_an_error_before_anything_is_built(self):
        with tempfile.TemporaryDirectory() as folder:
            with open(os.path.join(folder, "items.json"), "w", encoding="utf-8") as out:
                json.dump([{"name": "more-alarm-loop"}], out)
            here, evidence.HERE = evidence.HERE, folder
            try:
                with self.assertRaises(SystemExit) as stopped, contextlib.redirect_stdout(io.StringIO()):
                    evidence.items(SimpleNamespace(only="^mroe-"))
            finally:
                evidence.HERE = here
        self.assertEqual(stopped.exception.code, "no entry is called anything like ^mroe-")

    def test_a_run_that_found_no_test_is_a_failure(self):
        self.assertEqual([evidence.nothing(n) for n in (0, 1, 1159)], [1, 0, 0])


if __name__ == "__main__":
    unittest.main()
