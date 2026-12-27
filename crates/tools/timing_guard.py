"""Keeps timing rounds on a shared Mac clean.

A round holds a lock file whose two lines are its start and expected end, so other workers wait.
Before and after each run in a round it lists the builds that are not its own (by executable name,
never by matching the command line) and the load average. Used by mac_baseline.py; on its own,
`python3 timing_guard.py check` prints what is running now.
"""

import datetime
import os
import subprocess
import sys
import time

BUILD_NAMES = {"swift-build", "swift-frontend", "swiftc", "cargo", "rustc", "xcodebuild"}
JST = datetime.timezone(datetime.timedelta(hours=9))
# Another worker's lock counts as abandoned this long after the end it announced.
STALE_AFTER = datetime.timedelta(minutes=30)
RECHECK_SECONDS = 300
GIVE_UP_SECONDS = 3600


def now_jst():
    return datetime.datetime.now(JST)


def stamp(moment=None):
    return (moment or now_jst()).isoformat(timespec="seconds")


def load_average():
    return "%.2f %.2f %.2f" % os.getloadavg()


def _process_table():
    out = subprocess.run(
        ["/bin/ps", "-axo", "pid=,ppid=,comm="], check=True, capture_output=True, text=True
    ).stdout
    table = {}
    for line in out.splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3:
            table[int(parts[0])] = (int(parts[1]), os.path.basename(parts[2].strip()))
    return table


def foreign_builds(own_pid=None):
    """Build processes that are neither `own_pid` nor descend from it."""
    own_pid = own_pid or os.getpid()
    table = _process_table()
    if own_pid not in table:
        raise RuntimeError("ps does not list this process, so what it leaves out may be a build")
    found = []
    for pid, (_, name) in table.items():
        if name not in BUILD_NAMES:
            continue
        ancestor, seen = pid, set()
        while ancestor in table and ancestor not in seen and ancestor != own_pid:
            seen.add(ancestor)
            ancestor = table[ancestor][0]
        if ancestor != own_pid:
            found.append("%d:%s" % (pid, name))
    return sorted(found)


def describe(label):
    builds = foreign_builds()
    return builds, "check %s at=%s load=%s other_builds=%s" % (
        label, stamp(), load_average(), ",".join(builds) if builds else "none"
    )


class Lock:
    """The round's lock file: created only if absent, removed only by the round that made it."""

    def __init__(self, path):
        self.path = path
        self.held = False

    def other_holder(self):
        """None when free; else why it is taken (an abandoned lock does not count)."""
        try:
            with open(self.path, encoding="utf-8") as handle:
                lines = handle.read().splitlines()
        except FileNotFoundError:
            return None
        try:
            end = datetime.datetime.fromisoformat(lines[1].strip())
        except (IndexError, ValueError):
            return "lock present, end unreadable"
        if now_jst() > end + STALE_AFTER:
            return None
        return "lock present until %s" % stamp(end)

    def take(self, expected_seconds):
        start = now_jst()
        end = start + datetime.timedelta(seconds=expected_seconds)
        fd = os.open(self.path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write("%s\n%s\n" % (stamp(start), stamp(end)))
        self.held = True

    def release(self):
        if self.held:
            os.remove(self.path)
            self.held = False


def wait_until_clear(lock, log, deadline=None):
    """Waits for another lock and other builds to go away, rechecking every 5 minutes.

    Returns True when it gave up after an hour (the round then runs marked disturbed), or None when
    `deadline` would pass while waiting.
    """
    waited = 0
    while True:
        holder = lock.other_holder() if lock else None
        builds, line = describe("before-round")
        log(line + (" lock=" + holder if holder else ""))
        if not holder and not builds:
            return False
        if waited >= GIVE_UP_SECONDS:
            log("waited %d s; measuring anyway, marked disturbed" % waited)
            return True
        if deadline and now_jst() + datetime.timedelta(seconds=RECHECK_SECONDS) > deadline:
            return None
        time.sleep(RECHECK_SECONDS)
        waited += RECHECK_SECONDS


if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        sys.exit("usage: timing_guard.py check")
    print(describe("now")[1])
