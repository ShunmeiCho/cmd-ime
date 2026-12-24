//! The commands that type: the self test and the measurement.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::apps::Place;
use super::bench::{Machine, Snapshot};
use super::selftest::{SentinelJob, Stop, calibrate, new_run, sentinel, wanted};
use super::session::{interactive, tool_elevated};
use super::uia::Uia;
use super::windows_on_screen::wait;
use super::{EXIT_HUMAN, EXIT_NOT_RESTORED, env};
use crate::batch::{self, Choice, Ended, Identity, Job, Journal, plan};
use crate::calibration::{Committed, EXIT_FOCUS, SelfTest, SentinelKind};
use crate::engine::Desk;
use crate::protocol::Protocol;
use crate::{clock, files, report};

const COUNTDOWN_S: u32 = 5;
/// No batch runs longer than this.
pub const MAX_MINUTES: u32 = 60;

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

/// Somebody at the machine can stop the run before the first key.
fn count_down(machine: &mut Machine) -> Result<(), Stop> {
    machine.watch.arm();
    for left in (1..=COUNTDOWN_S).rev() {
        eprintln!("typing starts in {left} s; press a key or move the mouse to stop it");
        wait(Duration::from_secs(1));
        if let Some(why) = machine.human() {
            return Err(Stop::Human(why));
        }
    }
    Ok(())
}

fn learned(tests: &[SelfTest], exe: &str, protocol: &Protocol, trial: bool) -> BTreeMap<String, Committed> {
    let mut committed: BTreeMap<String, Committed> = BTreeMap::new();
    let runs = tests.iter().filter(|test| test.exe_sha256 == exe).flat_map(|test| &test.runs);
    for calibration in runs.filter(|run| run.trial == trial).flat_map(|run| &run.calibrations) {
        if calibration.evaluate(protocol).is_ok() {
            committed.entry(calibration.pair.clone()).or_default().learn(calibration, protocol);
        }
    }
    committed
}

fn exit_code(stop: &Stop) -> i32 {
    match stop {
        Stop::Focus(why) => {
            eprintln!("stopped, the focus was lost: {why}");
            EXIT_FOCUS
        }
        Stop::Human(why) => {
            eprintln!("stopped, somebody is at the machine: {why}");
            EXIT_HUMAN
        }
    }
}

/// Puts the input source back and closes what was opened. Returns the exit code to end with.
fn leave(mut machine: Machine, snapshot: Option<&Snapshot>, undisturbed: bool, code: i32) -> (i32, Result<(), String>) {
    let restored = snapshot.map_or(Ok(()), |snapshot| machine.restore(snapshot, undisturbed));
    for left in machine.close(undisturbed) {
        eprintln!("{left}");
    }
    if let Err(why) = &restored {
        eprintln!("not restored: {why}");
        return (EXIT_NOT_RESTORED, restored);
    }
    (code, restored)
}

fn keep_snapshot(folder: &Path, snapshot: &Snapshot) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(snapshot).map_err(|error| error.to_string())?;
    files::replace(&folder.join("before-run.json"), &text)
}

pub struct SelfTestOptions {
    pub protocol: PathBuf,
    /// Where selftest-<digits>.json is kept.
    pub folder: PathBuf,
    pub hosts: Vec<String>,
    pub pairs: Vec<String>,
    pub trial: bool,
}

pub fn self_test(options: &SelfTestOptions) -> Result<i32, String> {
    if !options.trial {
        may_type()?;
    }
    let protocol = files::protocol(&options.protocol)?;
    let exe = exe_sha256()?;
    fs::create_dir_all(&options.folder).map_err(|error| error.to_string())?;
    let path = options.folder.join(format!("selftest-{}.json", &exe[..8]));
    let mut test = if path.exists() {
        files::self_test(&path)?
    } else {
        SelfTest { schema: 1, exe_sha256: exe.clone(), runs: Vec::new() }
    };
    if test.exe_sha256 != exe {
        return Err("the self test file belongs to another exe".into());
    }

    let mut machine = Machine::open(protocol.clone(), Place::new()?)?;
    machine.committed = learned(std::slice::from_ref(&test), &exe, &protocol, options.trial);
    if let Err(stop) = count_down(&mut machine) {
        machine.close(false);
        return Ok(exit_code(&stop));
    }
    let snapshot = match machine.snapshot() {
        Ok(snapshot) => snapshot,
        Err(why) => {
            machine.close(true);
            return Err(format!("the input state could not be recorded: {why}"));
        }
    };
    keep_snapshot(&options.folder, &snapshot)?;

    test.runs.push(new_run(&protocol, options.trial));
    let result = test_all(&mut machine, &protocol, options, &mut test, &path);
    let (undisturbed, code) = match &result {
        Ok(Ok(true)) => (true, 0),
        Ok(Ok(false)) => (true, 1),
        Ok(Err(stop)) => (false, exit_code(stop)),
        Err(why) => {
            eprintln!("{why}");
            (true, 1)
        }
    };
    Ok(leave(machine, Some(&snapshot), undisturbed, code).0)
}

/// Whether everything passed. A focus test that fails ends it: nothing may be measured then.
fn test_all(
    machine: &mut Machine,
    protocol: &Protocol,
    options: &SelfTestOptions,
    test: &mut SelfTest,
    path: &Path,
) -> Result<Result<bool, Stop>, String> {
    let uia = Uia::open()?;
    let mut all_passed = true;
    for (host, pairs) in wanted(protocol, &options.hosts, &options.pairs) {
        let job = SentinelJob { protocol: options.protocol.clone(), host: host.clone(), pair: pairs[0].clone() };
        let mut ready = true;
        for kind in [SentinelKind::OtherWindow, SentinelKind::SameApp] {
            if let Some(why) = machine.human() {
                return Ok(Err(Stop::Human(why)));
            }
            match sentinel(protocol, &job, kind, &uia) {
                Ok(sentinel) => {
                    let passed = sentinel.passed();
                    println!("{host}, focus taken by {kind:?}: {}", if passed { "passed" } else { "FAILED" });
                    add(test, path, |run| run.sentinels.push(sentinel))?;
                    if !passed {
                        return Ok(Ok(false));
                    }
                }
                Err(why) => {
                    println!("{host}, focus taken by {kind:?}: not tested: {why}");
                    (all_passed, ready) = (false, false);
                    break;
                }
            }
        }
        for pair in pairs.iter().filter(|_| ready) {
            match calibrate(machine, protocol, &host, pair) {
                Err(stop) => return Ok(Err(stop)),
                Ok(Err(why)) => {
                    println!("{host}, {pair}: not tested: {why}");
                    all_passed = false;
                }
                Ok(Ok(calibration)) => {
                    let result = calibration.evaluate(protocol);
                    println!("{host}, {pair}: {}", result.as_ref().map_or_else(String::clone, |_| "passed".into()));
                    if result.is_ok() {
                        machine.committed.entry(pair.clone()).or_default().learn(&calibration, protocol);
                    } else {
                        all_passed = false;
                    }
                    add(test, path, |run| run.calibrations.push(calibration))?;
                }
            }
        }
    }
    Ok(Ok(all_passed))
}

fn add(test: &mut SelfTest, path: &Path, change: impl FnOnce(&mut crate::calibration::SelfRun)) -> Result<(), String> {
    let run = test.runs.last_mut().ok_or("no self test is running")?;
    change(run);
    let text = serde_json::to_vec(test).map_err(|error| error.to_string())?;
    files::replace(path, &text)
}

pub struct MeasureOptions {
    pub protocol: PathBuf,
    /// Older versions that attempts in the same folder were made with.
    pub earlier: Vec<PathBuf>,
    pub selftests: Vec<PathBuf>,
    /// Where the raw attempts are kept, one file per batch.
    pub attempts: PathBuf,
    pub choice: Choice,
    pub minutes: u32,
    pub resume: bool,
}

struct RawFile(File);

impl Journal for RawFile {
    fn write(&mut self, row: &Value) -> Result<(), String> {
        writeln!(self.0, "{row}")
            .and_then(|()| self.0.sync_data())
            .map_err(|error| format!("the raw file cannot be written: {error}"))
    }
}

pub fn measure(options: &MeasureOptions) -> Result<i32, String> {
    may_type()?;
    let protocol = files::protocol(&options.protocol)?;
    let tests = options.selftests.iter().map(|path| files::self_test(path)).collect::<Result<Vec<_>, _>>()?;
    let exe = exe_sha256()?;
    fs::create_dir_all(&options.attempts).map_err(|error| error.to_string())?;
    let intake = files::attempts(std::slice::from_ref(&options.attempts))?;
    let mut protocols = options.earlier.iter().map(|path| files::protocol(path)).collect::<Result<Vec<_>, _>>()?;
    protocols.push(protocol.clone());
    let summary = report::build(&protocols, &intake, &tests).map_err(|errors| errors.join("\n"))?;
    let jobs = plan(&protocol, &summary, &options.choice);
    for Job { cell, missing } in &jobs {
        println!("{cell}: {missing} more");
    }
    if jobs.is_empty() {
        println!("nothing is missing");
        return Ok(0);
    }
    let started = summary.cells.iter().any(|cell| cell.launched > 0);
    if started && !options.resume {
        println!("there are attempts already; add --resume to go on with the cells above");
        return Ok(0);
    }

    let now = clock::now_ms();
    let mut calibrated = BTreeMap::new();
    for cell in jobs.iter().filter_map(|job| protocol.cell(&job.cell)) {
        let key = (cell.host.clone(), cell.pair.clone());
        if calibrated.contains_key(&key) {
            continue;
        }
        match report::calibrated_before(&protocol, &tests, &exe, (&cell.host, &cell.pair), now) {
            Ok(result) => {
                calibrated.insert(key, result);
            }
            Err(why) => println!("{}: {why}", cell.id),
        }
    }

    let identity = Identity {
        batch: clock::format_ms(now).replace([':', '.'], "-"),
        boot: clock::format_ms(env::boot_ms()),
        exe_sha256: exe.clone(),
    };
    let path = options.attempts.join(format!("{}.jsonl", identity.batch));
    let file = OpenOptions::new().create_new(true).append(true).open(&path);
    let mut journal = RawFile(file.map_err(|error| format!("{}: {error}", path.display()))?);

    let mut machine = Machine::open(protocol.clone(), Place::new()?)?;
    machine.committed = learned(&tests, &exe, &protocol, false);
    if let Err(stop) = count_down(&mut machine) {
        machine.close(false);
        return Ok(exit_code(&stop));
    }
    let snapshot = match machine.snapshot() {
        Ok(snapshot) => snapshot,
        Err(why) => {
            machine.close(true);
            return Err(format!("the input state could not be recorded: {why}"));
        }
    };
    keep_snapshot(&options.attempts, &snapshot)?;
    journal.write(&json!({
        "kind": "batch", "batch": identity.batch, "at": clock::format_ms(clock::now_ms()), "boot": identity.boot,
        "exe_sha256": exe, "protocol": protocol.version, "minutes": options.minutes,
        "jobs": jobs.iter().map(|job| json!({"cell": job.cell, "missing": job.missing})).collect::<Vec<_>>(),
    }))?;
    let deadline_us = machine.now_us() + u64::from(options.minutes.min(MAX_MINUTES)) * 60_000_000;
    let ended = batch::run(&mut machine, &mut journal, &protocol, &calibrated, &jobs, &identity, deadline_us);
    let (undisturbed, code) = match &ended {
        Ended::Done | Ended::OutOfTime => (true, 0),
        Ended::Focus(why) => (false, exit_code(&Stop::Focus(why.clone()))),
        Ended::Human(why) => (false, exit_code(&Stop::Human(why.clone()))),
        Ended::Fault(why) => {
            eprintln!("{why}");
            (true, 1)
        }
    };
    println!("{ended:?}; raw attempts are in {}", path.display());
    let (code, restored) = leave(machine, Some(&snapshot), undisturbed, code);
    journal.write(&json!({"kind": "restore", "ok": restored.is_ok(), "why": restored.err()}))?;
    Ok(code)
}

/// Puts back what a run that was killed could not.
pub fn restore(snapshot: &Path, protocol: &Path) -> Result<i32, String> {
    let text = fs::read(snapshot).map_err(|error| error.to_string())?;
    let snapshot: Snapshot = serde_json::from_slice(&text).map_err(|error| error.to_string())?;
    let mut machine = Machine::open(files::protocol(protocol)?, Place::new()?)?;
    machine.watch.arm();
    Ok(leave(machine, Some(&snapshot), true, 0).0)
}
