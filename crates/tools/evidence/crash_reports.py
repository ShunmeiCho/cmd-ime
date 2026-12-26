"""Prints the crash reports macOS wrote: the exception and the threads that matter."""
import glob
import json
import os
import time

time.sleep(20)
found = sorted(glob.glob(os.path.expanduser("~/Library/Logs/DiagnosticReports/*.ips")), key=os.path.getmtime)
print(len(found), "reports")
for path in found[-3:]:
    print("==", os.path.basename(path))
    with open(path, encoding="utf-8") as text:
        text.readline()
        report = json.load(text)
    images = [i.get("name", "?") for i in report["usedImages"]]
    print(json.dumps(report.get("exception")), json.dumps(report.get("termination")), json.dumps(report.get("asi")))
    for index, thread in enumerate(report["threads"]):
        if index != report.get("faultingThread") and index > 12:
            continue
        mark = "FAULT" if index == report.get("faultingThread") else "     "
        print(mark, index, thread.get("name", ""), thread.get("queue", ""))
        for frame in thread["frames"][:22]:
            print("       ", images[frame["imageIndex"]], frame.get("symbol", hex(frame["imageOffset"])), frame.get("sourceFile", ""), frame.get("sourceLine", ""))
