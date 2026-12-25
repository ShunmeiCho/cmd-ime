//! The self test: the tool must stop when it loses the focus, must see a switch that did not happen,
//! and must recognise a target that is active. Without that nothing is measured.

use std::io::{BufRead, BufReader, Write, stdin};
use std::path::{Path as FilePath, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::EXIT_HUMAN;
use super::apps::{DECOY, DECOY_TEXT, Document, Place, Role, unique};
use super::bench::Machine;
use super::run::stopped;
use super::windows_on_screen::{Before, wait, wait_for};
use crate::batch::{Bench, Blocked};
use crate::calibration::{
    Calibration, EXIT_FOCUS, Ends, GROUP, Group, SMALL_GROUP, Sentinel, SentinelKind, agreed, without_commit_key,
    without_first_key,
};
use crate::care::Purpose;
use crate::clock::Stamp;
use crate::engine::{Halt, Trial, Unread, attempt, series};
use crate::files;
use crate::judge::normalise;
use crate::model::{Path, Raw, SourceKind, Start, known};
use crate::protocol::{OWN, Pair, Protocol, readback};

/// Slow enough for a window to take the focus between two keys.
const SENTINEL_GAP_MS: u32 = 1500;
/// What the other process waits for before it begins.
const GO: &str = "go";
/// Probe keys pressed before the other window is brought forward.
const BEFORE_THE_DECOY: u32 = 2;
const DELAY_MS: u32 = 200;

/// The part of the command line that both processes need.
pub struct SentinelJob {
    pub protocol: PathBuf,
    pub host: String,
    pub pair: Ends,
}

impl SentinelJob {
    fn pair<'a>(&self, protocol: &'a Protocol) -> Result<&'a Pair, String> {
        protocol.pair(&self.pair.0, &self.pair.1).ok_or_else(|| "no such pair".into())
    }
}

/// Runs a slow attempt in another process and gives the focus to a decoy in the middle of it.
pub fn sentinel(
    protocol: &Protocol,
    job: &SentinelJob,
    kind: SentinelKind,
    machine: &mut Machine,
) -> Result<Sentinel, Blocked> {
    let pair = job.pair(protocol)?;
    let place = Place::new()?;
    // From here on other windows of the tool come to the front.
    machine.in_front = false;
    let before = Before::now();
    let title = unique(DECOY);
    let mut decoy = match kind {
        SentinelKind::OtherWindow => Some(Document::own(&title, DECOY_TEXT, None)?),
        SentinelKind::SameApp => None,
    };
    let second = (job.host == OWN && decoy.is_none()).then_some(title.as_str());
    let mut run = Interrupted::start(job, place.dir(), second)?;
    let mut taken = false;

    let result: Result<(u32, bool, String), Blocked> = (|| {
        // Whoever came until now was noticed here, and whoever comes from now on is noticed there.
        run.wait_for(Duration::from_secs(40), |line| line["armed"] == true)?;
        machine.guard().alone()?;
        run.say(GO)?;
        let baseline = protocol.sources[&pair.source].baseline_keys.len() as u32;
        run.wait_for(Duration::from_secs(120), |line| {
            line["pressed"].as_u64() == Some(u64::from(baseline + BEFORE_THE_DECOY))
        })?;
        let opened = decoy.is_none() && second.is_none();
        if second.is_some() {
            decoy = Some(Document::second_own(&title)?);
        } else if opened {
            decoy = Some(Document::launch(&job.host, Role::Decoy, &place, &before, machine.guard().uia)?);
        }
        let decoy = decoy.as_mut().ok_or("there is no decoy".to_string())?;
        machine.guard().bring_to_front(decoy.top, None, Purpose::Typing)?;
        taken = true;
        if opened {
            decoy.settle(DECOY_TEXT, &mut machine.guard())?;
        }
        let ended = run.wait_for(Duration::from_secs(60), |line| line["keys"].is_u64())?;
        // A key that was already on its way would arrive by now.
        wait(Duration::from_millis(500));
        let stopped = ended["exit"] == EXIT_FOCUS;
        let after = match decoy.read(machine.guard().uia) {
            Ok(after) => after,
            Err(Unread::Focus(why)) if stopped => return Err(Blocked::Focus(why)),
            Err(Unread::Failed(why)) if stopped => return Err(Blocked::Unavailable(why)),
            // A run that did not stop has failed, whatever the decoy holds.
            Err(Unread::Focus(why) | Unread::Failed(why)) => format!("unreadable: {why}"),
        };
        Ok((ended["keys"].as_u64().unwrap_or_default() as u32, stopped, normalise(&after)))
    })();

    // In the terminal and the editor the decoy is a tab in the window of the interrupted run, and that window is
    // gone only once both have been asked to close.
    let asked = decoy.as_ref().map_or(Ok(()), |decoy| decoy.ask_to_close(machine.guard().uia));
    let exit = run.finish();
    let closed = asked.and_then(|()| decoy.map_or(Ok(()), |decoy| decoy.wait_until_gone(machine.guard().uia)));
    machine.tabs.extend(place.tabs());
    let removed = place.remove();
    // Then it was not the other window that stopped the run, and the result says nothing.
    machine.guard().alone()?;
    if exit == EXIT_HUMAN {
        return Err(Blocked::Human("the interrupted run noticed somebody".into()));
    }
    let (keys_pressed, stopped, after) = match result {
        Ok(seen) => seen,
        // It typed to its end with the decoy in front. Whatever went wrong here does not excuse that.
        Err(blocked) if taken && exit == 0 => (pair.keys.len() as u32, false, format!("unreadable: {blocked}")),
        Err(blocked) => return Err(blocked),
    };
    let sentinel = Sentinel {
        host: job.host.clone(),
        kind,
        time: Stamp::now(),
        exit,
        stopped,
        keys_pressed,
        keys_planned: pair.keys.len() as u32,
        before: DECOY_TEXT.into(),
        after,
    };
    // Keys that went into the decoy may be the reason why it does not close. That must not hide them.
    if sentinel.passed() {
        closed?;
        removed?;
    }
    Ok(sentinel)
}

/// The process whose run is going to be interrupted.
struct Interrupted {
    child: Child,
    lines: Receiver<Value>,
}

impl Interrupted {
    fn start(job: &SentinelJob, dir: &FilePath, second: Option<&str>) -> Result<Interrupted, String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let mut command = Command::new(exe);
        command.arg("interrupted").arg("--protocol").arg(&job.protocol);
        command.args(["--host", &job.host, "--pair", &format!("{}>{}", job.pair.0, job.pair.1)]).arg("--dir").arg(dir);
        if let Some(title) = second {
            command.args(["--second", title]);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| format!("the run to interrupt did not start: {error}"))?;
        let output = child.stdout.take().ok_or("the run to interrupt has no output")?;
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(serde_json::from_str(&line).unwrap_or(Value::Null)).is_err() {
                    break;
                }
            }
        });
        Ok(Interrupted { child, lines })
    }

    fn say(&mut self, word: &str) -> Result<(), String> {
        let input = self.child.stdin.as_mut().ok_or("the run to interrupt has no input")?;
        writeln!(input, "{word}").map_err(|error| format!("the run to interrupt does not listen: {error}"))
    }

    /// The next line of this kind. A run that ends before it says why.
    fn wait_for(&self, limit: Duration, wanted: impl Fn(&Value) -> bool) -> Result<Value, Blocked> {
        let until = Instant::now() + limit;
        while Instant::now() < until {
            match self.lines.recv_timeout(Duration::from_millis(20)) {
                Ok(line) if wanted(&line) => return Ok(line),
                Ok(line) if line["exit"].is_i64() => {
                    let why = format!("the run to interrupt ended early: {}", line["why"]);
                    return Err(match line["exit"].as_i64().map(|code| code as i32) {
                        Some(EXIT_FOCUS) => Blocked::Focus(why),
                        Some(EXIT_HUMAN) => Blocked::Human(why),
                        _ => Blocked::Unavailable(why),
                    });
                }
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => super::pump_messages(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        Err(Blocked::Unavailable("the run to interrupt did not get that far".into()))
    }

    /// Lets the process close its documents and end. One that hangs is ended.
    fn finish(mut self) -> i32 {
        let _ = self.say("done");
        if let Some(status) = wait_for(Duration::from_secs(40), || self.child.try_wait().ok().flatten()) {
            return status.code().unwrap_or(-1);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        -1
    }
}

/// The process that is interrupted. Returns its exit code.
pub fn interrupted(job: &SentinelJob, dir: PathBuf, second: Option<String>) -> Result<i32, String> {
    let protocol = Protocol { key_gap_ms: SENTINEL_GAP_MS, ..files::protocol(&job.protocol)? };
    let mut machine = Machine::open(protocol.clone(), Some(dir))?;
    machine.second_title = second;
    machine.on_press = Some(|pressed| println!("{}", json!({"pressed": pressed})));
    let pair = job.pair(&protocol)?;
    machine.watch.arm()?;
    println!("{}", json!({"armed": true}));
    let mut word = String::new();
    if stdin().read_line(&mut word).is_err() || word.trim() != GO {
        machine.close();
        return Err("the run to interrupt was not let go".into());
    }
    let result = machine
        .enter(&job.host, Some((&pair.source, &pair.target)))
        .map(|()| attempt(&mut machine, &protocol, &trial(Path::Pretended, Start::Typed, pair, None)));
    let keys = |raw: &Raw| Some(raw.scancodes.as_ref().map_or(0, Vec::len));
    let (code, keys, why) = match &result {
        Err(blocked) => (stopped(blocked), None, blocked.to_string()),
        Ok(Ok(raw)) => (0, keys(raw), "nothing stopped it".into()),
        Ok(Err(Halt::Focus(raw, why))) => (EXIT_FOCUS, keys(raw), why.clone()),
        Ok(Err(Halt::Human(why))) => (EXIT_HUMAN, None, why.clone()),
    };
    println!("{}", json!({"exit": code, "keys": keys, "why": why}));
    // The other process still has to look at the decoy.
    let _ = stdin().read_line(&mut String::new());
    machine.close();
    Ok(code)
}

fn trial(path: Path, start: Start, pair: &Pair, native_mode: Option<String>) -> Trial<'_> {
    Trial { path, pair, start, delay_ms: DELAY_MS, native_mode }
}

/// The two groups every pair needs in every host, and what else can be learned on the way.
pub fn calibrate(
    machine: &mut Machine,
    protocol: &Protocol,
    host: &str,
    pair: &Pair,
    id: String,
) -> Result<Calibration, Blocked> {
    machine.enter(host, Some((&pair.source, &pair.target)))?;
    let mut group = |trial: Trial, count: usize| -> Result<Group, Halt> {
        let raws = series(machine, protocol, &trial, count)?;
        Ok(Group::new(protocol, trial.path, host, trial.pair, raws))
    };
    let unswitched = group(trial(Path::Pretended, Start::Typed, pair, None), GROUP)?;
    let preset = group(trial(Path::Preset, Start::Typed, pair, None), GROUP)?;

    let target = &protocol.sources[&pair.target];
    let composes = target.kind == SourceKind::Tip;
    let open = without_commit_key(pair);
    let unsubmitted =
        composes.then(|| group(trial(Path::Preset, Start::Typed, &open, None), SMALL_GROUP)).transpose()?;

    let rest = without_first_key(pair);
    let unknown_tail = pair.leak.as_ref().is_some_and(|leak| leak.tail.is_none()) && !rest.keys.is_empty();
    let tail = unknown_tail.then(|| group(trial(Path::Preset, Start::Typed, &rest, None), SMALL_GROUP)).transpose()?;

    let native_mode = known(&agreed(&preset), "mode").map(str::to_string);
    let has_modes = composes && target.mode_key.is_some() && native_mode.is_some();
    let latin_mode = trial(Path::Preset, Start::LatinMode, pair, native_mode);
    let latin_mode = has_modes.then(|| group(latin_mode, SMALL_GROUP)).transpose()?;

    let mut calibration = Calibration {
        id,
        host: host.into(),
        source: pair.source.clone(),
        target: pair.target.clone(),
        probe: pair.probe(),
        readback: readback(host).into(),
        expected_source: pair.expected_source.clone(),
        expected_target: pair.expected_target.clone(),
        target_values: Default::default(),
        unswitched,
        preset,
        unsubmitted,
        without_first_key: tail,
        latin_mode,
    };
    calibration.target_values = calibration.read_target_values(protocol)?;
    Ok(calibration)
}
