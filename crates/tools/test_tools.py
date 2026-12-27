#!/usr/bin/env python3
"""What the scripts beside this one answer when they were given nothing to look at. Runs them with a sw_vers, a swift
and a sysctl of its own, and standard library only.

  python3 crates/tools/test_tools.py
"""

import json
import os
import subprocess
import sys
import tempfile
import unittest

TOOLS = os.path.dirname(os.path.abspath(__file__))
COMMIT = "0" * 40
CASES = '<testsuites><testsuite><testcase classname="M.S" name="testA()"/></testsuite></testsuites>'
NO_CASES = "<testsuites><testsuite></testsuite></testsuites>"


class NothingToLookAt(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = folder.name
        self.programs = os.path.join(self.folder, "bin")
        os.mkdir(self.programs)
        for name in ("sw_vers", "swift", "sysctl"):
            self.program(name, "echo " + name)

    def program(self, name, text):
        path = os.path.join(self.programs, name)
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("#!/bin/sh\n%s\n" % text)
        os.chmod(path, 0o755)
        return path

    def file(self, name, text):
        path = os.path.join(self.folder, name)
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(text)
        return path

    def run_tool(self, name, *arguments):
        path = os.pathsep.join([self.programs, os.environ["PATH"]])
        done = subprocess.run([sys.executable, "-B", os.path.join(TOOLS, name)] + list(arguments), cwd=self.folder,
                              env=dict(os.environ, PATH=path), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
        return done.returncode, done.stdout

    def old_reads_new(self, samples, *more, shows=('{"slots":[]}', '{"slots":[]}')):
        old, new = (self.program("ctl-%d" % number, "echo '%s'" % text) for number, text in enumerate(shows))
        written = {str(number): {"status": status, "written": "{}"} for number, status in enumerate(samples)}
        number = len(os.listdir(self.folder))
        log = os.path.join(self.folder, "log-%d" % number)
        code, _ = self.run_tool("old_reads_new.py", "--old-ctl", old, "--new-ctl", new, "--old-commit", COMMIT, "--new-commit", COMMIT,
                                "--actual", self.file("actual.json", json.dumps(written)), "--work", os.path.join(self.folder, "work-%d" % number),
                                "--out", log, *more)
        with open(log, encoding="utf-8") as handle:
            self.assertEqual(handle.read().splitlines()[-1], "exit %d" % code)
        return code

    def test_a_config_file_that_was_never_read_proves_nothing(self):
        for samples in ([], ["refused"]):
            for more in ([], ["--expect", "0"], ["--expect", "1"]):
                self.assertNotEqual(self.old_reads_new(samples, *more), 0, (samples, more))
        self.assertEqual(self.old_reads_new(["ok", "refused"]), 0)
        self.assertEqual(self.old_reads_new(["ok"], "--expect", "1"), 0)
        self.assertNotEqual(self.old_reads_new(["ok"], "--expect", "2"), 0)

    def test_two_answers_that_are_no_settings_are_not_the_same_settings(self):
        for nothing in ("[]", "{}", '"slots"', "0", "null", '[{"slots":[]}]', ""):
            self.assertNotEqual(self.old_reads_new(["ok"], shows=(nothing, nothing)), 0, nothing)
        settings, others = '{"slots":[],"version":2}', '{"slots":[],"version":3}'
        self.assertEqual(self.old_reads_new(["ok"], shows=(settings, settings)), 0)
        self.assertNotEqual(self.old_reads_new(["ok"], shows=(settings, others)), 0)
        self.assertNotEqual(self.old_reads_new(["ok"], shows=("[]", settings)), 0)

    def test_a_run_of_no_tests_has_no_results(self):
        full, empty = self.file("full.xml", CASES), self.file("empty.xml", NO_CASES)
        table = os.path.join(self.folder, "results-0000000.tsv")
        for xctest, testing in ((empty, empty), (empty, full), (full, empty)):
            code, said = self.run_tool("export_test_results.py", "--commit", COMMIT, "--xctest", xctest, "--swift-testing", testing, "--out", self.folder)
            self.assertNotEqual(code, 0, said)
            self.assertFalse(os.path.exists(table), "it wrote a table of a run that is not whole")
        code, said = self.run_tool("export_test_results.py", "--commit", COMMIT, "--xctest", full, "--swift-testing", full, "--out", self.folder)
        self.assertEqual(code, 0, said)
        self.assertTrue(os.path.exists(table))

    def test_a_log_with_nothing_in_it_is_no_measurement(self):
        code, said = self.run_tool("mac_baseline.py", "summary", self.file("empty.log", ""))
        self.assertNotEqual(code, 0, said)

    def test_a_list_of_processes_without_this_one_does_not_say_the_machine_is_quiet(self):
        code, said = self.run_tool("timing_guard.py", "check")
        self.assertEqual((code, "other_builds=" in said), (0, True), said)
        script = "import sys; sys.path.insert(0, %r); import timing_guard as guard; guard._process_table = lambda: {}; print(guard.foreign_builds())" % TOOLS
        done = subprocess.run([sys.executable, "-B", "-c", script], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
        self.assertNotEqual(done.returncode, 0, done.stdout)


if __name__ == "__main__":
    unittest.main()
