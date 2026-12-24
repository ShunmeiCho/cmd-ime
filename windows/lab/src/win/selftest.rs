//! The self test: the tool must stop when it loses the focus, must see a switch that did not happen,
//! and must recognise a target that is active. Without that nothing is measured.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path as FilePath, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::apps::{DECOY_TEXT, Document, Place, Role, unique};
use super::bench::Machine;
use super::uia::Uia;
use super::windows_on_screen::{bring_to_front, visible_windows, wait};
use crate::batch::Bench;
use crate::calibration::{Calibration, EXIT_FOCUS, GROUP, SelfRun, Sentinel, SentinelKind, TAIL_GROUP};
use crate::clock;
use crate::engine::{Halt, Trial, attempt};
use crate::judge::normalise;
use crate::model::{Path, Raw};
use crate::protocol::{Pair, Protocol, SourceKind, Start};

/// Slow enough for a window to take the focus between two keys.
const SENTINEL_GAP_MS: u32 = 1500;
/// Probe keys pressed before the other window is brought forward.
const BEFORE_THE_DECOY: u32 = 2;
const INTERVAL_MS: u32 = 200;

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
    pub pair: String,
}

/// Runs a slow attempt in another process and gives the focus to a decoy in the middle of it.
pub fn sentinel(protocol: &Protocol, job: &SentinelJob, kind: SentinelKind, uia: &Uia) -> Result<Sentinel, String> {
    let place = Place::new()?;
    let before = visible_windows();
    let title = unique("b");
    let mut decoy = match kind {
        SentinelKind::OtherWindow => Some(Document::own(&title, DECOY_TEXT, None)?),
        SentinelKind::SameApp => None,
    };
    let second = (job.host == "own" && decoy.is_none()).then_some(title.as_str());
    let run = Interrupted::start(job, &place.dir, second)?;

    let result: Result<(u32, String), String> = (|| {
        let pair = &protocol.pairs[&job.pair];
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
        let text_after = decoy.read(uia).unwrap_or_else(|error| format!("unreadable: {error}"));
        Ok((halted["keys"].as_u64().unwrap_or_default() as u32, normalise(&text_after)))
    })();

    let closed = decoy.map_or(Ok(()), |decoy| decoy.close(uia, true));
    let exit_code = run.finish();
    place.remove();
    let (keys_pressed, text_after) = result?;
    closed?;
    Ok(Sentinel {
        host: job.host.clone(),
        kind,
        finished: clock::format_ms(clock::now_ms()),
        exit_code,
        keys_pressed,
        keys_planned: protocol.pairs[&job.pair].keys.len() as u32,
        text_before: DECOY_TEXT.into(),
        text_after,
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
        command.args(["--host", &job.host, "--pair", &job.pair]).arg("--dir").arg(dir);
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
        let until = Instant::now() + Duration::from_secs(40);
        while Instant::now() < until {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.code().unwrap_or(-1);
            }
            wait(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        -1
    }
}

/// The process that is interrupted. Returns its exit code.
pub fn interrupted(job: &SentinelJob, dir: PathBuf, second: Option<String>) -> Result<i32, String> {
    let text = std::fs::read_to_string(&job.protocol).map_err(|error| error.to_string())?;
    let protocol = Protocol { key_gap_ms: SENTINEL_GAP_MS, ..Protocol::parse(&text)? };
    let mut machine = Machine::open(protocol.clone(), Place { dir })?;
    machine.second_title = second;
    machine.on_press = Some(|pressed| println!("{}", json!({"pressed": pressed})));
    machine.watch.arm();
    let pair = protocol.pairs.get(&job.pair).ok_or("no such pair")?;
    let result = machine
        .enter(&job.host, &job.pair)
        .map(|()| attempt(&mut machine, &protocol, &trial(Path::NotSwitched, Start::Typed, pair, None)));
    let keys = |raw: &Raw| raw.keys.as_ref().map_or(0, |keys| keys.len() / 2);
    let (code, line) = match &result {
        Err(why) => (1, json!({"failed": why})),
        Ok(Ok(raw)) => (0, json!({"halted": false, "keys": keys(raw)})),
        Ok(Err(Halt::Focus(raw, why))) => (EXIT_FOCUS, json!({"halted": true, "keys": keys(raw), "why": why})),
        Ok(Err(Halt::Human(why))) => (super::EXIT_HUMAN, json!({"halted": true, "keys": 0, "why": why})),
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
    Trial { path, pair, start, interval_ms: INTERVAL_MS, native_mode }
}

/// The two groups every pair needs in every host, and what else can be learned on the way.
pub fn calibrate(
    machine: &mut Machine,
    protocol: &Protocol,
    host: &str,
    name: &str,
) -> Result<Result<Calibration, String>, Stop> {
    if let Err(why) = machine.enter(host, name) {
        return Ok(Err(why));
    }
    let pair = &protocol.pairs[name];
    let mut group = |trial: Trial, count: usize| -> Result<Vec<Raw>, Halt> {
        (0..count).map(|_| attempt(machine, protocol, &trial)).collect()
    };
    let not_switched = group(trial(Path::NotSwitched, Start::Typed, pair, None), GROUP)?;
    let held = group(trial(Path::Held, Start::Typed, pair, None), GROUP)?;

    let unknown_tail = pair.leak.as_ref().is_some_and(|leak| leak.tail.is_none());
    let rest = Pair { keys: pair.keys[1..].to_vec(), ..pair.clone() };
    let tail = if unknown_tail && !rest.keys.is_empty() {
        group(trial(Path::Held, Start::Typed, &rest, None), TAIL_GROUP)?
    } else {
        Vec::new()
    };

    let target = &protocol.sources[&pair.target];
    let modes = held.iter().map(|raw| raw.state_before.as_ref().and_then(|state| state.mode.clone()));
    let modes = modes.collect::<BTreeSet<_>>();
    let native_mode = if modes.len() == 1 { modes.into_iter().next().flatten() } else { None };
    let has_modes = target.kind == SourceKind::Tip && target.mode_key.is_some();
    let latin_mode = if has_modes && native_mode.is_some() {
        group(trial(Path::Held, Start::LatinMode, pair, native_mode), TAIL_GROUP)?
    } else {
        Vec::new()
    };
    Ok(Ok(Calibration {
        host: host.into(),
        pair: name.into(),
        probe: pair.clone(),
        finished: clock::format_ms(clock::now_ms()),
        not_switched,
        held,
        tail,
        latin_mode,
    }))
}

/// What to test: every host with the pairs that are going to be measured in it. The own window comes
/// first, because the others rely on what it saw committed.
pub fn wanted(protocol: &Protocol, hosts: &[String], pairs: &[String]) -> Vec<(String, Vec<String>)> {
    let chosen = |list: &[String], name: &String| list.is_empty() || list.contains(name);
    crate::protocol::HOSTS
        .iter()
        .map(|host| host.to_string())
        .filter(|host| chosen(hosts, host))
        .filter_map(|host| {
            let mut used = Vec::new();
            for cell in protocol.cells.iter().filter(|cell| cell.host == host && chosen(pairs, &cell.pair)) {
                if !used.contains(&cell.pair) {
                    used.push(cell.pair.clone());
                }
            }
            (!used.is_empty()).then_some((host, used))
        })
        .collect()
}

pub fn new_run(protocol: &Protocol, trial: bool) -> SelfRun {
    SelfRun {
        at: clock::format_ms(clock::now_ms()),
        protocol: protocol.version,
        trial,
        sentinels: Vec::new(),
        calibrations: Vec::new(),
    }
}
