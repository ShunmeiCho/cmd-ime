//! The commands that type: the self test and the measurement.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::bench::Machine;
use super::selftest::{SentinelJob, calibrate, sentinel};
use super::session::{interactive, tool_elevated};
use super::windows_on_screen::wait;
use super::{EXIT_HUMAN, EXIT_NOT_RESTORED, say};
use crate::batch::{self, Blocked, Calibrations, Choice, Ended, Identity, Journal, Plan, plan};
use crate::calibration::{EXIT_FOCUS, Ends, SelfTest, SentinelKind, Wanted, calibrated, wanted};
use crate::care::{Kept, Purpose, Snapshot};
use crate::clock::Stamp;
use crate::engine::Desk;
use crate::judge::Calibrated;
use crate::model::known;
use crate::protocol::Protocol;
use crate::{files, report};

const COUNTDOWN_S: u32 = 5;
/// No batch types longer than this. Starting and putting everything back takes a few minutes more, and
/// nobody should have to leave the machine alone for more than an hour.
pub const MAX_MINUTES: u32 = 55;

fn exe_sha256() -> Result<String, String> {
    files::sha256(&std::env::current_exe().map_err(|error| error.to_string())?)
}

fn may_type() -> Result<(), String> {
    if !interactive() {
        return Err("nobody could type here: the desktop is locked or not ours".into());
    }
    if tool_elevated() {
        return Err("the tool runs elevated, unlike the programs it measures".into());
    }
    Ok(())
}

/// The one thing that is not put back. The tool neither reads nor changes it, so it is said before a run and after it.
fn say_what_stays() {
    say("not put back: in your other windows, an input method like Microsoft Pinyin that was left in its English mode");
    say("may come back in its Chinese mode; press Shift once in such a window to have the English mode again");
}

/// Somebody at the machine can stop the run before the first key.
fn count_down(machine: &mut Machine) -> Result<(), Blocked> {
    machine.watch.arm()?;
    say_what_stays();
    for left in (1..=COUNTDOWN_S).rev() {
        say(format!("typing starts in {left} s; press a key or move the mouse to stop it"));
        wait(Duration::from_secs(1));
        machine.guard().alone()?;
    }
    Ok(())
}

/// Says why the run ends, and gives the exit code for it.
pub fn stopped(blocked: &Blocked) -> i32 {
    match blocked {
        Blocked::Unavailable(why) => {
            say(why);
            1
        }
        Blocked::Focus(why) => {
            say(format!("stopped, the focus was lost: {why}"));
            EXIT_FOCUS
        }
        Blocked::Human(why) => {
            say(format!("stopped, somebody is at the machine: {why}"));
            EXIT_HUMAN
        }
    }
}

fn kept() -> Kept {
    Kept::new(&std::env::temp_dir())
}

/// Gives a person time to stop it, records the input state, works, and puts the state back, however the
/// work ends. The work gives its exit code, or why it had to stop. Returns the code to end with, and whether the
/// state is the one from before.
fn session(
    protocol: &Protocol,
    work: impl FnOnce(&mut Machine, &Snapshot) -> Result<i32, Blocked>,
) -> (i32, Result<(), String>) {
    let kept = kept();
    let mut machine = match kept.check().and_then(|()| Machine::open(protocol.clone(), None)) {
        Ok(machine) => machine,
        Err(why) => return (stopped(&why.into()), Ok(())),
    };
    let recorded = count_down(&mut machine).and_then(|()| {
        let snapshot = machine.record_source()?;
        // On disk before anything is switched, so that a run that is killed can be undone.
        kept.keep(&snapshot)?;
        Ok(snapshot)
    });
    let mut snapshot = match recorded {
        Ok(snapshot) => snapshot,
        Err(blocked) => {
            // Nothing has been switched yet, and there is a reason for the exit code already.
            machine.close();
            return (stopped(&blocked), Ok(()));
        }
    };
    let whole = AssertUnwindSafe(|| {
        machine.record_modes(&mut snapshot)?;
        kept.keep(&snapshot)?;
        work(&mut machine, &snapshot)
    });
    let ended = catch_unwind(whole);
    let purpose = Purpose::after(&ended);
    let code = ended.map_or(1, |ended| ended.unwrap_or_else(|blocked| stopped(&blocked)));
    leave(machine, &snapshot, &kept, code, purpose)
}

/// Puts the input source back and closes what was opened. What could not be done shows in the exit code.
fn leave(
    mut machine: Machine,
    snapshot: &Snapshot,
    kept: &Kept,
    code: i32,
    purpose: Purpose,
) -> (i32, Result<(), String>) {
    let restored = machine.restore(snapshot, purpose).and_then(|()| kept.done());
    let closed = machine.close();
    say_what_stays();
    if let Err(why) = &restored {
        say(format!("not put back, lab restore tries again: {why}"));
        return (EXIT_NOT_RESTORED, restored);
    }
    (if closed { code } else { code.max(1) }, restored)
}

pub struct SelfTestOptions {
    pub machine: String,
    pub protocol: PathBuf,
    /// Where selftest-<digits>.json is kept.
    pub folder: PathBuf,
    pub hosts: Vec<String>,
    pub pairs: Vec<Ends>,
}

pub fn self_test(options: &SelfTestOptions) -> Result<i32, String> {
    may_type()?;
    let protocol = files::protocol(&options.protocol)?;
    let tests = wanted(&protocol, &options.hosts, &options.pairs)?;
    let exe = exe_sha256()?;
    fs::create_dir_all(&options.folder).map_err(|error| error.to_string())?;
    let path = files::self_test_path(&options.folder, &exe);
    let mut test = if path.exists() {
        files::self_test(&path)?
    } else {
        SelfTest {
            machine: options.machine.clone(),
            lab: exe.clone(),
            interactive: interactive(),
            sentinels: Vec::new(),
            calibrations: Vec::new(),
        }
    };
    if (&test.lab, &test.machine) != (&exe, &options.machine) {
        return Err("the self test file belongs to another exe or machine".into());
    }
    if let Some(failed) = test.sentinels.iter().find(|sentinel| !sentinel.passed()) {
        return Err(format!("this exe failed the {:?} focus test in {}; it needs a fix", failed.kind, failed.host));
    }

    let work = |machine: &mut Machine, _: &Snapshot| {
        let all_passed = test_all(machine, &protocol, &options.protocol, tests, &mut test, &path)?;
        Ok(i32::from(!all_passed))
    };
    Ok(session(&protocol, work).0)
}

/// Whether everything passed. What passed in an earlier run of the same exe is not done again. A
/// focus test that fails ends it: nothing may be measured then.
fn test_all(
    machine: &mut Machine,
    protocol: &Protocol,
    protocol_file: &Path,
    tests: Vec<Wanted>,
    test: &mut SelfTest,
    path: &Path,
) -> Result<bool, Blocked> {
    let mut all_passed = true;
    for (host, pairs) in tests {
        let ends = (pairs[0].source.clone(), pairs[0].target.clone());
        let job = SentinelJob { protocol: protocol_file.into(), host: host.into(), pair: ends };
        let mut ready = true;
        for kind in [SentinelKind::OtherWindow, SentinelKind::SameApp] {
            if test.sentinels.iter().any(|sentinel| sentinel.host == host && sentinel.kind == kind) {
                println!("{host}, focus taken by {kind:?}: passed before");
                continue;
            }
            machine.guard().alone()?;
            match sentinel(protocol, &job, kind, machine) {
                Ok(sentinel) => {
                    let passed = sentinel.passed();
                    println!("{host}, focus taken by {kind:?}: {}", if passed { "passed" } else { "FAILED" });
                    test.sentinels.push(sentinel);
                    store(test, path)?;
                    if !passed {
                        return Err(Blocked::Unavailable("nothing more is typed with this exe".into()));
                    }
                }
                Err(Blocked::Unavailable(why)) => {
                    println!("{host}, focus taken by {kind:?}: not tested: {why}");
                    (all_passed, ready) = (false, false);
                    break;
                }
                Err(blocked) => return Err(blocked),
            }
        }
        for pair in pairs.into_iter().filter(|_| ready) {
            let name = format!("{host}, {} to {}", pair.source, pair.target);
            let tested = test
                .calibrations
                .iter()
                .filter(|done| (done.host.as_str(), &done.source, &done.target) == (host, &pair.source, &pair.target));
            if tested.into_iter().any(|calibration| calibration.evaluate(protocol).is_ok()) {
                println!("{name}: passed before");
                continue;
            }
            let id = format!("c{}", test.calibrations.len() + 1);
            match calibrate(machine, protocol, host, pair, id) {
                Err(Blocked::Unavailable(why)) => {
                    println!("{name}: not tested: {why}");
                    all_passed = false;
                }
                Err(blocked) => return Err(blocked),
                Ok(calibration) => {
                    let result = calibration.evaluate(protocol);
                    println!("{name}: {}", outcome(&result));
                    all_passed &= result.is_ok();
                    test.calibrations.push(calibration);
                    store(test, path)?;
                }
            }
        }
    }
    Ok(all_passed)
}

fn outcome(result: &Result<Calibrated, String>) -> String {
    match result {
        Err(why) => why.clone(),
        Ok(Calibrated { target_state, .. }) if known(target_state, "mode").is_some() => "passed".into(),
        Ok(_) => "passed; the internal mode of the target cannot be read".into(),
    }
}

fn store(test: &SelfTest, path: &Path) -> Result<(), String> {
    files::replace(path, &serde_json::to_vec(test).map_err(|error| error.to_string())?)
}

pub struct MeasureOptions {
    pub machine: String,
    pub protocol: PathBuf,
    /// The folder with the self tests.
    pub selftests: PathBuf,
    /// Where the raw attempts are kept, one file per batch.
    pub attempts: PathBuf,
    pub choice: Choice,
    pub minutes: u32,
    pub resume: bool,
}

/// The files of one batch. They come into being with their first line.
struct RawFiles {
    attempts: PathBuf,
    log: PathBuf,
}

fn append(path: &Path, row: &Value) -> Result<(), String> {
    let written = OpenOptions::new().create(true).append(true).open(path).and_then(|mut file| {
        file.write_all(files::line_of(row).as_bytes())?;
        file.sync_data()
    });
    written.map_err(|error| format!("{}: {error}", path.display()))
}

impl Journal for RawFiles {
    fn write(&mut self, row: &Value) -> Result<(), String> {
        append(&self.attempts, row)
    }

    fn note(&mut self, note: &Value) -> Result<(), String> {
        append(&self.log, note)
    }
}

pub fn measure(options: &MeasureOptions) -> Result<i32, String> {
    may_type()?;
    kept().check()?;
    let protocol = files::protocol(&options.protocol)?;
    options.choice.check(&protocol)?;
    let tests = files::self_tests(&options.selftests)?;
    let exe = exe_sha256()?;
    fs::create_dir_all(&options.attempts).map_err(|error| error.to_string())?;
    if options.resume {
        for place in files::quarantine(&options.attempts)? {
            println!("{place}: a torn line was moved aside");
        }
    }
    let intake = files::attempts(&options.attempts)?;
    let summary = report::build(&protocol, &intake, &tests).map_err(|errors| errors.join("\n"))?;
    if !summary.unattributed_bad_lines.is_empty() {
        return Err(format!("these lines cannot be read: {}", summary.unattributed_bad_lines.join(", ")));
    }
    if let Some(other) = summary.machine.as_ref().filter(|machine| **machine != options.machine) {
        return Err(format!("the attempts there were made on {other}"));
    }
    let Plan { jobs, given_up, waiting } = plan(&protocol, &summary, &options.choice);
    for job in &jobs {
        println!("{}: {} more", job.cell, job.missing);
    }
    for job in &given_up {
        println!("{}: given up, {} short", job.cell, job.missing);
    }
    for (cell, what) in &waiting {
        println!("{cell}: {what}");
    }
    let not_all = !given_up.is_empty() || !waiting.is_empty();
    if jobs.is_empty() {
        println!("{}", if not_all { "nothing more can be done now" } else { "nothing is left to do" });
        return Ok(i32::from(not_all));
    }
    let started = summary.cells.iter().any(|cell| cell.started > 0);
    if started && !options.resume {
        return Err("there are attempts already; add --resume to go on with the cells above".into());
    }

    let now = Stamp::now();
    let mut calibrations = Calibrations::new();
    for cell in jobs.iter().filter_map(|job| protocol.cell(&job.cell)) {
        let (host, source, target) = (&cell.dims.host, &cell.dims.source, &cell.dims.target);
        match calibrated(&protocol, &tests, (&options.machine, &exe), (host, source, target), None, now) {
            Ok((calibration, values)) => {
                calibrations.insert(cell.dims.id.clone(), (calibration.id.clone(), values));
            }
            Err(why) => println!("{}: {why}", cell.dims.id),
        }
    }

    // The computed boot time moves a little; every attempt of one boot carries the same one.
    let boot = options.choice.boot;
    let known_boot = intake.attempts.iter().map(|attempt| attempt.start.boot).find(|known| known.same_boot(boot));
    let identity = Identity {
        batch: now.to_string().replace([':', '.'], "-"),
        machine: options.machine.clone(),
        boot: known_boot.unwrap_or(boot),
        lab: exe.clone(),
    };
    let file = |ending: &str| options.attempts.join(format!("{}.{ending}", identity.batch));
    let mut journal = RawFiles { attempts: file("jsonl"), log: file("log") };

    journal.note(&json!({
        "kind": "batch", "time": Stamp::now(), "batch": identity.batch, "boot": identity.boot,
        "machine": identity.machine, "lab": exe,
        "version": protocol.version, "minutes": options.minutes, "expand": options.choice.expand,
        "jobs": jobs.iter().map(|job| json!({"cell": job.cell, "missing": job.missing})).collect::<Vec<_>>(),
    }))?;
    let mut how = "broken off".to_string();
    let work = |machine: &mut Machine, snapshot: &Snapshot| {
        let before =
            json!({"kind": "before", "time": Stamp::now(), "source": snapshot.source, "modes": snapshot.modes});
        journal.note(&before)?;
        let deadline = machine.now().after(u64::from(options.minutes.min(MAX_MINUTES)) * 60_000_000);
        let ended = batch::run(machine, &mut journal, &protocol, &calibrations, &jobs, &identity, deadline);
        how = format!("{ended:?}");
        match ended {
            Ended::Done | Ended::OutOfTime => Ok(i32::from(not_all)),
            Ended::Incomplete(_) => Ok(1),
            Ended::Focus(why) => Err(Blocked::Focus(why)),
            Ended::Human(why) => Err(Blocked::Human(why)),
            Ended::Fault(why) => Err(Blocked::Unavailable(why)),
        }
    };
    let (code, restored) = session(&protocol, work);
    say(format!("{how}; raw attempts are in {}", journal.attempts.display()));
    let end = json!({
        "kind": "end", "time": Stamp::now(), "ended": how, "exit": code,
        "restored": restored.is_ok(), "why": restored.err()
    });
    Ok(match journal.note(&end) {
        Ok(()) => code,
        Err(why) => {
            say(why);
            code.max(1)
        }
    })
}

/// Puts back what a run that was killed could not.
pub fn restore(protocol: &Path) -> Result<i32, String> {
    let kept = kept();
    let Some(snapshot) = kept.left()? else {
        println!("nothing is left to put back");
        return Ok(0);
    };
    let mut machine = Machine::open(files::protocol(protocol)?, None)?;
    // Whoever started this may still hold the key that did it.
    wait(Duration::from_secs(1));
    machine.watch.arm()?;
    Ok(leave(machine, &snapshot, &kept, 0, Purpose::PuttingBack { by_itself: true }).0)
}
