//! The commands that type: the self test and the measurement.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::apps::Place;
use super::bench::{Ends, Machine, Snapshot};
use super::selftest::{SentinelJob, Stop, calibrate, sentinel, wanted};
use super::session::{interactive, tool_elevated};
use super::uia::Uia;
use super::windows_on_screen::wait;
use super::{EXIT_HUMAN, EXIT_NOT_RESTORED};
use crate::batch::{self, Calibrations, Choice, Ended, Identity, Journal, plan};
use crate::calibration::{Committed, EXIT_FOCUS, SelfTest, SentinelKind, calibrated};
use crate::clock::Stamp;
use crate::engine::Desk;
use crate::protocol::Protocol;
use crate::{files, report};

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

/// What the own window saw committed in the self tests that passed.
fn learned(tests: &[SelfTest], exe: &str, protocol: &Protocol) -> BTreeMap<Ends, Committed> {
    let mut committed: BTreeMap<Ends, Committed> = BTreeMap::new();
    for calibration in tests.iter().filter(|test| test.lab == exe).flat_map(|test| &test.calibrations) {
        if calibration.evaluate(protocol).is_ok() {
            let ends = (calibration.source.clone(), calibration.target.clone());
            committed.entry(ends).or_default().learn(calibration, protocol);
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
    pub machine: String,
    pub protocol: PathBuf,
    /// Where selftest-<digits>.json is kept.
    pub folder: PathBuf,
    pub hosts: Vec<String>,
    pub pairs: Vec<Ends>,
    pub trial: bool,
}

pub fn self_test(options: &SelfTestOptions) -> Result<i32, String> {
    if !options.trial {
        may_type()?;
    }
    let protocol = files::protocol(&options.protocol)?;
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
            trial: options.trial,
            sentinels: Vec::new(),
            calibrations: Vec::new(),
        }
    };
    if (&test.lab, &test.machine, test.trial) != (&exe, &options.machine, options.trial) {
        return Err("the self test file belongs to another exe, machine or kind of run".into());
    }
    if let Some(failed) = test.sentinels.iter().find(|sentinel| !sentinel.passed()) {
        return Err(format!("this exe failed the {:?} focus test in {}; it needs a fix", failed.kind, failed.host));
    }

    let mut machine = Machine::open(protocol.clone(), Place::new()?)?;
    machine.committed = learned(std::slice::from_ref(&test), &exe, &protocol);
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

/// Whether everything passed. What passed in an earlier run of the same exe is not done again. A
/// focus test that fails ends it: nothing may be measured then.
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
        let ends = (pairs[0].source.clone(), pairs[0].target.clone());
        let job = SentinelJob { protocol: options.protocol.clone(), host: host.into(), pair: ends };
        let mut ready = true;
        for kind in [SentinelKind::OtherWindow, SentinelKind::SameApp] {
            if test.sentinels.iter().any(|sentinel| sentinel.host == host && sentinel.kind == kind) {
                println!("{host}, focus taken by {kind:?}: passed before");
                continue;
            }
            if let Some(why) = machine.human() {
                return Ok(Err(Stop::Human(why)));
            }
            match sentinel(protocol, &job, kind, &uia) {
                Ok(sentinel) => {
                    let passed = sentinel.passed();
                    println!("{host}, focus taken by {kind:?}: {}", if passed { "passed" } else { "FAILED" });
                    test.sentinels.push(sentinel);
                    store(test, path)?;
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
                Err(stop) => return Ok(Err(stop)),
                Ok(Err(why)) => {
                    println!("{name}: not tested: {why}");
                    all_passed = false;
                }
                Ok(Ok(calibration)) => {
                    let result = calibration.evaluate(protocol);
                    println!("{name}: {}", result.as_ref().map_or_else(String::clone, |_| "passed".into()));
                    if result.is_ok() {
                        let ends = (pair.source.clone(), pair.target.clone());
                        machine.committed.entry(ends).or_default().learn(&calibration, protocol);
                    } else {
                        all_passed = false;
                    }
                    test.calibrations.push(calibration);
                    store(test, path)?;
                }
            }
        }
    }
    Ok(Ok(all_passed))
}

fn store(test: &SelfTest, path: &Path) -> Result<(), String> {
    files::replace(path, &serde_json::to_vec(test).map_err(|error| error.to_string())?)
}

pub struct MeasureOptions {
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
    let protocol = files::protocol(&options.protocol)?;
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
    let jobs = plan(&protocol, &summary, &options.choice);
    for job in &jobs {
        println!("{}: {} more", job.cell, job.missing);
    }
    if jobs.is_empty() {
        println!("nothing is missing");
        return Ok(0);
    }
    let started = summary.cells.iter().any(|cell| cell.started > 0);
    if started && !options.resume {
        println!("there are attempts already; add --resume to go on with the cells above");
        return Ok(0);
    }

    let now = Stamp::now();
    let mut calibrations = Calibrations::new();
    for cell in jobs.iter().filter_map(|job| protocol.cell(&job.cell)) {
        let (host, source, target) = (&cell.dims.host, &cell.dims.source, &cell.dims.target);
        match calibrated(&protocol, &tests, &exe, (host, source, target), None, now) {
            Ok((calibration, values)) => {
                let key = (host.clone(), source.clone(), target.clone());
                calibrations.insert(key, (calibration.id.clone(), values));
            }
            Err(why) => println!("{}: {why}", cell.dims.id),
        }
    }

    // The computed boot time moves a little; every attempt of one boot carries the same one.
    let boot = options.choice.boot;
    let known_boot = intake.attempts.iter().map(|attempt| attempt.start.boot).find(|known| known.same_boot(boot));
    let identity = Identity {
        batch: now.to_string().replace([':', '.'], "-"),
        boot: known_boot.unwrap_or(boot),
        lab: exe.clone(),
    };
    let file = |ending: &str| options.attempts.join(format!("{}.{ending}", identity.batch));
    let mut journal = RawFiles { attempts: file("jsonl"), log: file("log") };

    let mut machine = Machine::open(protocol.clone(), Place::new()?)?;
    machine.committed = learned(&tests, &exe, &protocol);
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
    journal.note(&json!({
        "kind": "batch", "time": Stamp::now(), "batch": identity.batch, "boot": identity.boot, "lab": exe,
        "version": protocol.version, "minutes": options.minutes, "expand": options.choice.expand,
        "jobs": jobs.iter().map(|job| json!({"cell": job.cell, "missing": job.missing})).collect::<Vec<_>>(),
    }))?;
    let deadline = machine.now().after(u64::from(options.minutes.min(MAX_MINUTES)) * 60_000_000);
    let ended = batch::run(&mut machine, &mut journal, &protocol, &calibrations, &jobs, &identity, deadline);
    let (undisturbed, code) = match &ended {
        Ended::Done | Ended::OutOfTime => (true, 0),
        Ended::Focus(why) => (false, exit_code(&Stop::Focus(why.clone()))),
        Ended::Human(why) => (false, exit_code(&Stop::Human(why.clone()))),
        Ended::Fault(why) => {
            eprintln!("{why}");
            (true, 1)
        }
    };
    println!("{ended:?}; raw attempts are in {}", journal.attempts.display());
    let (code, restored) = leave(machine, Some(&snapshot), undisturbed, code);
    journal.note(&json!({
        "kind": "end", "time": Stamp::now(), "ended": format!("{ended:?}"), "exit": code,
        "restored": restored.is_ok(), "why": restored.err()
    }))?;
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
