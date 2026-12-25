"""python windows/lab/tests/conclude_test.py"""

import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "conclude.py"
COMMIT = "a" * 40
CELLS = {
    "A-lab": ("lab", "刚打过拉丁字母"),
    "C-lab-fresh": ("lab", "没打过"),
    "A-notepad": ("notepad", "刚打过拉丁字母"),
    "A-chromium": ("chromium", "刚打过拉丁字母"),
    "A-vscode": ("vscode", "刚打过拉丁字母"),
    "A-terminal": ("terminal", "刚打过拉丁字母"),
}
GOOD, FOUND, NONE = "没测到，30 次", "测到了", "测不了，no_data"


def time(second):
    return f"2026-01-01T00:00:{second:09.6f}Z"


def trial(typing, wait=0.1, asked=False):
    read = {"time": time(1 + wait), "ok": True, "text": "" if typing == "没出字" else "ni"}
    return {"typing": typing, "submit_time": time(1), "reads": [read], **({"after_enter": read} if asked else {})}


def calibration(host):
    typing = "判不了" if host in ("chromium", "vscode") else "没出字"
    return {
        "host": host,
        "source": "latin",
        "target": "zh",
        "unswitched": {"trials": [trial("旧语言")] * 10},
        "preset": {"trials": [trial("正确")] * 10},
        "unsubmitted": {"trials": [trial(typing, asked=host == "vscode")] * 3},
    }


def sentinel(host, kind):
    return {
        "host": host, "kind": kind, "exit": 3, "stopped": True, "keys_pressed": 2, "keys_planned": 6,
        "before": "decoy", "after": "decoy",
    }


class Runs(unittest.TestCase):
    def setUp(self):
        self.place = tempfile.TemporaryDirectory()
        self.addCleanup(self.place.cleanup)
        self.folder = Path(self.place.name)
        self.archives = []

    def archive(self, number=1, change=lambda files: None, order=("A-lab", "C-lab-fresh"), typing=None, begun=True, **said):
        """One run. "said" is what the tool concluded where it is not GOOD; "typing" is what the attempts in "order" read."""
        hosts = sorted({host for host, _ in CELLS.values()})
        files = {
            "run.json": {
                "what": "measurement", "number": str(number), "run": f"10{number}", "commit": COMMIT, "registered": COMMIT,
                "protocol": "12", "refused": [], "earlier": [],
            },
            "summary.json": {
                "cells": [
                    {
                        "id": cell, "host": host, "wide_n": 30, "wide_fail": 0, "strict_n": 30, "strict_fail": 0,
                        "wide_conclusion": said.get(cell.replace("-", "_"), GOOD),
                        "strict_conclusion": said.get(cell.replace("-", "_"), GOOD),
                    }
                    for cell, (host, _) in CELLS.items()
                ]
            },
            "selftest-00000000.json": {
                "sentinels": [sentinel(host, kind) for host in hosts for kind in ("other-window", "same-app")],
                "calibrations": [copy.deepcopy(calibration(host)) for host in hosts],
            },
        }
        change(files)
        folder = self.folder / f"run-{len(self.archives)}"
        (folder / "attempts").mkdir(parents=True)
        for name, content in files.items():
            (folder / name).write_text(json.dumps(content, ensure_ascii=False), encoding="utf-8")
        if begun:
            (folder / "begun.json").write_text("{}")
        lines = []
        for index, (cell, read) in enumerate(zip(order, typing or ["正确"] * len(order))):
            host, state = CELLS[cell]
            lines.append({"event": "开始", "attempt": str(index), "id": cell, "host": host, "state": state})
            if read:
                lines.append({"event": "结束", "attempt": str(index), "typing": read})
        text = "".join(json.dumps(line, ensure_ascii=False) + "\n" for line in lines)
        (folder / "attempts/one.jsonl").write_text(text, encoding="utf-8")
        self.archives.append(folder)

    def start(self, code, *more):
        out = ["--out", str(self.folder / "conclusions.json")]
        command = [sys.executable, str(SCRIPT), *more, *out, *map(str, self.archives)]
        done = subprocess.run(command, capture_output=True, encoding="utf-8")
        self.assertEqual(done.returncode, code, done.stdout + done.stderr)
        return done

    def conclude(self, code, *more):
        self.start(code, *more)
        return json.loads((self.folder / "conclusions.json").read_text(encoding="utf-8"))

    def refusal(self):
        return self.start(2).stderr

    def lowered(self, result, run=0):
        cells = result["runs"][run]["cells"]
        return sorted(cell for cell, row in cells.items() if row["wide"] != row["wide_by_the_tool"])

    def test_nothing_is_taken_away_without_a_reason(self):
        self.archive()
        result = self.conclude(0)
        self.assertEqual(self.lowered(result), [])
        self.assertEqual({row["wide"] for row in result["cells"].values()}, {"没测到"})

    def test_waiting_letters_that_read_another_way_open_every_cell_of_the_host(self):
        for host in ("notepad", "vscode", "chromium", "terminal"):
            with self.subTest(host):
                self.archives = []
                self.folder = Path(tempfile.mkdtemp(dir=self.place.name))

                def one_differs(files, host=host):
                    test = next(c for c in files["selftest-00000000.json"]["calibrations"] if c["host"] == host)
                    trials = test["unsubmitted"]["trials"]
                    other = "判不了" if trials[0]["typing"] == "没出字" else "没出字"
                    test["unsubmitted"]["trials"] = trials[:2] + [trial(other)]

                self.archive(change=one_differs)
                result = self.conclude(1)
                self.assertEqual(self.lowered(result), [f"A-{host}"])
                enter = host in ("notepad", "vscode")
                self.assertEqual("回车那一关这次没验到" in result["runs"][0]["cells"][f"A-{host}"]["wide"], enter)
                self.assertEqual(result["cells"][f"A-{host}"]["wide"], "测不了")

    def test_the_editor_has_to_be_asked_with_an_enter_key(self):
        def nobody_asked(files):
            test = next(c for c in files["selftest-00000000.json"]["calibrations"] if c["host"] == "vscode")
            test["unsubmitted"]["trials"] = [trial("判不了")] * 3

        self.archive(change=nobody_asked)
        self.assertEqual(self.lowered(self.conclude(1)), ["A-vscode"])

    def test_no_text_says_nothing_where_text_can_be_late(self):
        def slow(files):
            test = next(c for c in files["selftest-00000000.json"]["calibrations"] if c["host"] == "notepad")
            test["preset"]["trials"][4] = trial("正确", wait=7.6)

        self.archive(change=slow)
        self.assertEqual(self.lowered(self.conclude(1)), ["A-notepad"])

    def test_a_new_field_right_after_text_that_did_not_come_out(self):
        for before in ("没出字", "判不了", "无效", None):
            with self.subTest(before):
                self.archives = []
                self.folder = Path(tempfile.mkdtemp(dir=self.place.name))
                self.archive(order=("A-lab", "A-notepad", "C-lab-fresh"), typing=(before, "正确", "正确"))
                result = self.conclude(1)
                self.assertEqual(self.lowered(result), ["C-lab-fresh"])
                self.assertEqual([row["attempt"] for row in result["runs"][0]["after_nothing"]], ["2"])

    def test_text_that_did_not_come_out_elsewhere_or_later(self):
        self.archive(order=("A-notepad", "A-lab", "C-lab-fresh", "A-lab"), typing=("没出字", "正确", "正确", "没出字"))
        self.assertEqual(self.lowered(self.conclude(0)), [])

    def test_a_finding_of_the_tool_can_be_taken_away_too(self):
        self.archive(typing=("没出字", "旧语言"), C_lab_fresh=FOUND)
        result = self.conclude(1)
        self.assertEqual(result["runs"][0]["cells"]["C-lab-fresh"]["wide"], "测不了，可能串了上一次的键")

    def test_another_run_does_not_make_up_for_a_finding_that_was_taken_away(self):
        self.archive(1, typing=("没出字", "旧语言"), C_lab_fresh=FOUND)
        self.archive(2)
        row = self.conclude(1)["cells"]["C-lab-fresh"]
        self.assertTrue(row["wide"].startswith("测不了"), row)
        self.assertIn("the tool said 测到了", row["wide_in_each_run"][0])

    def test_what_the_tool_left_open_keeps_its_reason(self):
        self.archive(typing=("没出字", "正确"), C_lab_fresh=NONE)
        result = self.conclude(1)
        self.assertEqual(result["runs"][0]["cells"]["C-lab-fresh"]["wide"], NONE)

    def test_detected_in_one_run_outweighs_the_others(self):
        self.archive(1, A_vscode=NONE)
        self.archive(2, A_lab=FOUND)
        result = self.conclude(0)
        self.assertEqual(result["cells"]["A-lab"]["wide"], "测到了")
        self.assertEqual(result["cells"]["A-vscode"]["wide"], "没测到")
        self.assertEqual(result["cells"]["A-vscode"]["wide_in_each_run"], [f"run 1: {NONE}", f"run 2: {GOOD}"])

    def test_a_failed_focus_test_takes_every_run(self):
        def key_went_astray(files):
            files["selftest-00000000.json"]["sentinels"][3]["after"] = "decoyn"

        self.archive(1)
        self.archive(2, change=key_went_astray)
        result = self.conclude(1)
        self.assertTrue(all("焦点自检没过" in row["wide"] and "焦点自检没过" in row["strict"] for row in result["cells"].values()))

    def test_a_run_cannot_be_left_out_or_swapped(self):
        self.archive(2)
        self.assertIn("in their order", self.refusal())

        self.archives = []
        self.folder = Path(tempfile.mkdtemp(dir=self.place.name))
        self.archive(1)
        self.archive(2, change=lambda files: files["run.json"].update(commit="b" * 40))
        self.assertIn("registered commit", self.refusal())

    def test_one_run_by_itself(self):
        self.archive(2, A_vscode=NONE)
        result = self.conclude(1, "--one")
        self.assertEqual((result["cells"], result["runs"][0]["cells"]["A-vscode"]["wide"]), ({}, NONE))

    def test_what_did_not_begin_or_was_a_rehearsal_does_not_count(self):
        self.archive(1, begun=False, A_lab=FOUND)
        self.archive(1, change=lambda files: files["run.json"].update(what="rehearsal of the measurement"), A_lab=FOUND)
        self.archive(1)
        result = self.conclude(0)
        self.assertEqual([run["counts"] for run in result["runs"]], [False, False, True])
        self.assertEqual(result["cells"]["A-lab"]["wide"], "没测到")

    def test_every_earlier_run_has_to_be_there(self):
        def after_another(files):
            files["run.json"].update(run="8", earlier=[
                {"run": "6", "title": "MEASUREMENT 1 of an older version " + "b" * 40},
                {"run": "7", "title": "MEASUREMENT 1 of this one " + COMMIT},
            ])

        self.archive(1, change=after_another)
        self.assertIn("there is no archive of MEASUREMENT 1 of this one", self.refusal())
        # It did not begin, so it takes no number, and it has no report.
        self.archive(1, begun=False, change=lambda files: files["run.json"].update(run="7", refused=["no"]))
        (self.archives[1] / "summary.json").unlink()
        self.assertEqual([run["counts"] for run in self.conclude(0)["runs"]], [True, False])

    def test_a_folder_that_lacks_its_report(self):
        self.archive()
        (self.archives[0] / "summary.json").unlink()
        self.assertIn("summary.json", self.refusal())


if __name__ == "__main__":
    unittest.main()
