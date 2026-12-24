//! The self test: the tool must stop when it loses the focus, must see a switch that did not happen,
//! and must recognise a target that is active. Without that nothing is measured.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path as FilePath, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::EXIT_HUMAN;
use super::apps::{DECOY_TEXT, Document, Place, Role, unique};
use super::bench::{Ends, Machine};
use super::uia::Uia;
use super::windows_on_screen::{bring_to_front, visible_windows, wait, wait_for};
use crate::batch::Bench;
use crate::calibration::{
    Calibration, EXIT_FOCUS, GROUP, Group, SMALL_GROUP, Sentinel, SentinelKind, agreed, without_commit_key,
    without_first_key,
};
use crate::clock::Stamp;
use crate::engine::{Desk, Halt, Trial, attempt};
use crate::files;
use crate::judge::normalise;
use crate::model::{Path, Raw, SourceKind, Start, known};
use crate::protocol::{HOSTS, OWN, Pair, Protocol, readback};

/// Slow enough for a window to take the focus between two keys.
const SENTINEL_GAP_MS: u32 = 1500;
/// Probe keys pressed before the other window is brought forward.
const BEFORE_THE_DECOY: u32 = 2;
const DELAY_MS: u32 = 200;

/// Why the self test ended early.
pub enum Stop {
    Focus(String),
    Human(String),
}

impl From<Halt> for Stop {
    fn from(halt: Halt) -> Stop {
        match halt {
            Halt::Focus(_, why) => Stop::Focus(why),
            Halt::Human(why) => Stop::Human(why),
        }
    }
}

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
    uia: &Uia,
    machine: &mut Machine,
) -> Result<Sentinel, String> {
    let pair = job.pair(protocol)?;
    let place = Place::new()?;
    let before = visible_windows();
    let title = unique("b");
    let mut decoy = match kind {
        SentinelKind::OtherWindow => Some(Document::own(&title, DECOY_TEXT, None)?),
        SentinelKind::SameApp => None,
    };
    let second = (job.host == OWN && decoy.is_none()).then_some(title.as_str());
    let run = Interrupted::start(job, &place.dir, second)?;

    let result: Result<(u32, bool, String), String> = (|| {
        let baseline = protocol.sources[&pair.source].baseline_keys.len() as u32;
        run.wait_for(Duration::from_secs(120), |line| {
            line["pressed"].as_u64() == Some(u64::from(baseline + BEFORE_THE_DECOY))
        })?;
        match &decoy {
            Some(decoy) => bring_to_front(decoy.top)?,
            None if second.is_some() => {
                let window = Document::second_own(&title)?;
                bring_to_front(window.top)?;
                decoy = Some(window);
            }
            None => decoy = Some(Document::open(&job.host, Role::Decoy, &place, &before, uia)?),
        }
        let halted = run.wait_for(Duration::from_secs(60), |line| line["halted"].is_boolean())?;
        // A key that was already on its way would arrive by now.
        wait(Duration::from_millis(500));
        let decoy = decoy.as_mut().ok_or("there is no decoy")?;
        let after = decoy.read(uia).unwrap_or_else(|error| format!("unreadable: {error}"));
        Ok((halted["keys"].as_u64().unwrap_or_default() as u32, halted["halted"] == true, normalise(&after)))
    })();

    let closed = decoy.map_or(Ok(()), |decoy| decoy.close(uia, machine.human().is_none()));
    let exit = run.finish();
    place.remove();
    let (keys_pressed, stopped, after) = result?;
    closed?;
    if exit == EXIT_HUMAN {
        return Err("somebody was at the machine".into());
    }
    Ok(Sentinel {
        host: job.host.clone(),
        kind,
        time: Stamp::now(),
        exit,
        stopped,
        keys_pressed,
        keys_planned: pair.keys.len() as u32,
        before: DECOY_TEXT.into(),
        after,
    })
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

    fn wait_for(&self, limit: Duration, wanted: impl Fn(&Value) -> bool) -> Result<Value, String> {
        let until = Instant::now() + limit;
        while Instant::now() < until {
            match self.lines.recv_timeout(Duration::from_millis(20)) {
                Ok(line) if wanted(&line) => return Ok(line),
                Ok(line) if line["failed"].is_string() => {
                    return Err(format!("the run to interrupt: {}", line["failed"]));
                }
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => super::pump_messages(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        Err("the run to interrupt did not get that far".into())
    }

    /// Lets the process close its documents and end. One that hangs is ended.
    fn finish(mut self) -> i32 {
        if let Some(mut input) = self.child.stdin.take() {
            let _ = writeln!(input, "done");
        }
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
    let mut machine = Machine::open(protocol.clone(), Place { dir })?;
    machine.second_title = second;
    machine.on_press = Some(|pressed| println!("{}", json!({"pressed": pressed})));
    machine.watch.arm();
    let pair = job.pair(&protocol)?;
    let result = machine
        .enter(&job.host, Some((&pair.source, &pair.target)))
        .map(|()| attempt(&mut machine, &protocol, &trial(Path::Pretended, Start::Typed, pair, None)));
    let keys = |raw: &Raw| raw.scancodes.as_ref().map_or(0, Vec::len);
    let (code, line) = match &result {
        Err(why) => (1, json!({"failed": why})),
        Ok(Ok(raw)) => (0, json!({"halted": false, "keys": keys(raw)})),
        Ok(Err(Halt::Focus(raw, why))) => (EXIT_FOCUS, json!({"halted": true, "keys": keys(raw), "why": why})),
        Ok(Err(Halt::Human(why))) => (EXIT_HUMAN, json!({"halted": true, "keys": 0, "why": why})),
    };
    println!("{line}");
    // The other process still has to look at the decoy.
    let _ = std::io::stdin().read_line(&mut String::new());
    for left in machine.close(true) {
        eprintln!("{left}");
    }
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
) -> Result<Result<Calibration, String>, Stop> {
    if let Err(why) = machine.enter(host, Some((&pair.source, &pair.target))) {
        return Ok(Err(why));
    }
    let mut group = |trial: Trial, count: usize| -> Result<Group, Halt> {
        let raws = (0..count).map(|_| attempt(machine, protocol, &trial)).collect::<Result<_, _>>()?;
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
    Ok(calibration.read_target_values(protocol).map(|values| {
        calibration.target_values = values;
        calibration
    }))
}

/// What to test: every host with the pairs that are going to be measured in it. The own window comes
/// first, because the others rely on what it saw committed.
pub fn wanted<'a>(protocol: &'a Protocol, hosts: &[String], pairs: &[Ends]) -> Vec<(&'static str, Vec<&'a Pair>)> {
    let chosen = |pair: &Pair| pairs.is_empty() || pairs.contains(&(pair.source.clone(), pair.target.clone()));
    let used = |host: &str, pair: &Pair| {
        let mut cells = protocol.cells.iter().map(|cell| &cell.dims);
        cells.any(|cell| cell.host == host && cell.source == pair.source && cell.target == pair.target)
    };
    HOSTS
        .into_iter()
        .filter(|host| hosts.is_empty() || hosts.iter().any(|chosen| chosen == host))
        .map(|host| (host, protocol.pairs.iter().filter(|pair| chosen(pair) && used(host, pair)).collect::<Vec<_>>()))
        .filter(|(_, pairs)| !pairs.is_empty())
        .collect()
}
