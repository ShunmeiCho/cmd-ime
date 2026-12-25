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

    def test_a_crash_is_none(self):
        self.assertIn("crashed", red(OLD, ASSERTION + RESULT + "error: Exited with unexpected signal code 11\n"))

    def test_a_test_that_passed_or_did_not_run_is_none(self):
        self.assertEqual(red(OLD, RESULT, 1, "passed"), "did not fail")
        self.assertEqual(red(OLD, ASSERTION + RESULT, 0), "did not fail")
        self.assertIn("did not run once", evidence.trouble({"cases": [], "exit": 1, "output": ASSERTION + RESULT}, OLD, True))


class GreenRuns(unittest.TestCase):
    def test_only_one_that_ended_well_is_one(self):
        def green(code):
            return evidence.trouble({"cases": [[OLD, "passed"]], "exit": code, "output": ""}, OLD, False)
        self.assertIsNone(green(0))
        for code in (1, 124, -9):
            self.assertEqual(green(code), "failed")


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
