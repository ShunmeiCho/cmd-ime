//! Draws the conclusions of the measurement from the archive of the one run that counts, as PROTOCOL.md says in "Which
//! run counts" and "What the archive may take away". It judges every attempt again with the tool's own rules, begins
//! with what lab report concludes, and can only turn a conclusion into 测不了.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use lab::calibration::{Calibration, Group, SelfTest, SentinelKind, TrialRow, without_commit_key};
use lab::files;
use lab::ingest::{Intake, Line, parse_line};
use lab::judge::{Calibrated, Expect, judge, waits_for_commit};
use lab::model::{Path as Way, ReadBack, Start, TextResult};
use lab::protocol::{OWN, Protocol};
use lab::report::{DETECTED, Summary, build};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const USAGE: &str = "\
conclude [--out FILE] PROTOCOL ARCHIVE

PROTOCOL  the PROTOCOL.md that the run was made under
ARCHIVE   what the run uploaded. There is one run that counts, so there is one archive. A rehearsal can be looked at as
          well; what is printed says that it counts for nothing.
--out     writes everything to a file as well, as JSON. Its name is conclusions.json, whatever the folder, so that a slip
          cannot take a file of the archive away

Exit codes: 0 every cell has a wide conclusion and all its attempts; 1 something is lacking;
2 the archive cannot be used.
";

const OPEN: &str = "测不了";

/// What a run writes down about itself before anything else.
#[derive(Debug, Deserialize, Serialize)]
struct About {
    what: String,
    run: String,
    attempt: String,
    machine: String,
    commit: String,
    registered: String,
    protocol: String,
    earlier: Vec<Earlier>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Earlier {
    run: String,
    title: String,
    /// None when nobody can tell.
    began: Option<bool>,
}

#[derive(Deserialize)]
struct Begun {
    exe: String,
}

#[derive(Deserialize)]
struct Command {
    did: String,
    /// None when the program did not even start.
    exit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Run {
    about: About,
    /// Only what was started as the measurement does.
    counts: bool,
    /// Focus tests that failed, or that nobody knows the end of.
    focus: Vec<String>,
    /// Where letters that wait for the commit key did not read the usual way.
    unlike: BTreeMap<String, Vec<String>>,
    after_nothing: Vec<AfterNothing>,
    cells: Vec<Row>,
    found_but_taken_away: Vec<TakenAway>,
}

/// An attempt in a new field, right after one in the same window whose keys may still have been on their way.
#[derive(Debug, Serialize)]
struct AfterNothing {
    cell: String,
    attempt: String,
    after: String,
}

#[derive(Debug, Serialize)]
struct Row {
    cell: String,
    /// Attempts that the wide N lacks, and why. There is no second round.
    missing: u32,
    why_missing: Option<String>,
    wide: Scope,
    strict: Scope,
}

#[derive(Debug, Serialize)]
struct Scope {
    fail: u32,
    n: u32,
    by_the_tool: String,
    conclusion: String,
}

/// The tool said 测到了, and it does not stand. It may have happened: what failed is the proof.
#[derive(Debug, Serialize)]
struct TakenAway {
    cell: String,
    scope: &'static str,
    fail: u32,
    n: u32,
    why: String,
}

fn main() -> ExitCode {
    match work(env::args().skip(1).collect()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}

/// Whether nothing is lacking.
fn work(mut args: Vec<String>) -> Result<bool, String> {
    let to_file = args.first().is_some_and(|arg| arg == "--out") && args.len() > 1;
    let out = to_file.then(|| args.drain(..2).next_back()).flatten();
    if out.as_ref().is_some_and(|out| !Path::new(out).ends_with("conclusions.json")) {
        return Err(USAGE.into());
    }
    // What an earlier call said must not be taken for what this one says.
    out.as_ref().map(fs::remove_file);
    let [protocol, archive] = args.as_slice() else { return Err(USAGE.into()) };
    let run = look_at(Path::new(archive), &files::protocol(Path::new(protocol))?)?;
    if let Some(out) = out {
        let text = serde_json::to_string_pretty(&run).map_err(|error| error.to_string())? + "\n";
        files::replace(Path::new(&out), text.as_bytes())?;
    }
    print!("{}", table(&run));
    let open = run.cells.iter().filter(|row| open(&row.wide.conclusion)).map(|row| format!("{}: {OPEN}", row.cell));
    let short = run.cells.iter().filter(|row| row.missing > 0).map(|row| format!("{}: attempts", row.cell));
    let lacking = open.chain(short).collect::<Vec<_>>();
    println!("lacking: {}", if lacking.is_empty() { "nothing".into() } else { lacking.join(", ") });
    Ok(lacking.is_empty())
}

fn open(conclusion: &str) -> bool {
    conclusion.starts_with(OPEN)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", name(path)))
}

fn json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_str(&read(path)?).map_err(|error| format!("{}: {error}", name(path)))
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn raw_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let folder = folder.join("attempts");
    // An artifact keeps no empty folder.
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(folder).map_err(|error| format!("attempts: {error}"))?;
    let paths = entries.map(|entry| entry.map(|entry| entry.path()).map_err(|error| error.to_string()));
    let mut paths = paths.collect::<Result<Vec<_>, _>>()?;
    paths.retain(|path| path.extension().is_some_and(|ending| ending == "jsonl"));
    paths.sort();
    Ok(paths)
}

/// Judges the run again, and takes away what its archive does not carry.
fn look_at(folder: &Path, protocol: &Protocol) -> Result<Run, String> {
    let about = json::<About>(&folder.join("run.json"))?;
    if about.protocol != protocol.version {
        return Err(format!("it is of protocol {}, not {}", about.protocol, protocol.version));
    }
    if about.attempt != "1" {
        return Err(format!("run {} is a re-run, and does not stand in for the run that it repeats", about.run));
    }
    if !folder.join("begun.json").exists() {
        return Err("it does not say that it began, and then it does not count".into());
    }
    let counts = about.what == "measurement";
    if counts && about.commit != about.registered {
        return Err(format!("run {} is not of the registered commit", about.run));
    }
    let of_commit = |earlier: &&Earlier| earlier.title.ends_with(&about.registered);
    for Earlier { run, began, .. } in about.earlier.iter().filter(of_commit).filter(|_| counts) {
        match began {
            Some(false) => {}
            Some(true) => return Err(format!("run {run} of this commit began before it, and is the one that counts")),
            None => return Err(format!("nobody knows whether run {run} of this commit began")),
        }
    }
    let tests = files::self_tests(folder)?;
    let exe = json::<Begun>(&folder.join("begun.json"))?.exe;
    if tests.iter().any(|test| test.machine != about.machine || !test.lab.eq_ignore_ascii_case(&exe)) {
        return Err("a self test is of another machine or exe".into());
    }
    let typed = folder.join("attempts");
    let attempts = if typed.exists() { files::attempts(&typed)? } else { Intake::default() };
    let summary = build(protocol, &attempts, &tests).map_err(|why| why.join("\n"))?;
    let again = serde_json::to_string_pretty(&summary).map_err(|error| error.to_string())? + "\n";
    if read(&folder.join("summary.json"))? != again {
        return Err("its raw files do not give the report that is kept with them".into());
    }
    if summary.cells.iter().any(|cell| cell.cell.version != protocol.version) {
        return Err("it has attempts of an earlier version".into());
    }

    let focus = focus_tests(folder, protocol, &tests)?;
    let calibrations = tests.iter().flat_map(|test| &test.calibrations).collect::<Vec<_>>();
    let mut unlike = BTreeMap::new();
    for host in hosts(protocol) {
        let why = unlike_usual(protocol, host, &calibrations);
        if !why.is_empty() {
            unlike.insert(host.to_string(), why);
        }
    }
    let after_nothing = after_nothing(folder, &summary)?;

    let cells = summary.cells.iter().map(|cell| {
        let mut why = Vec::new();
        if !focus.is_empty() {
            why.push(format!("焦点自检没过（{}）", focus.join("; ")));
        }
        if let Some(unlike) = unlike.get(&cell.cell.host) {
            let asked = matches!(cell.cell.host.as_str(), "notepad" | "vscode");
            let what = if asked { "回车那一关这次没验到" } else { "没提交的字怎样读这次没验到" };
            why.push(format!("{what}（{}）", unlike.join("; ")));
        }
        if after_nothing.iter().any(|row| row.cell == cell.cell.id) {
            why.push("可能串了上一次的键".into());
        }
        let scope = |fail, n, said: &str| {
            let stands = why.is_empty() || open(said);
            let conclusion = if stands { said.into() } else { format!("{OPEN}，{}", why.join("；")) };
            Scope { fail, n, by_the_tool: said.into(), conclusion }
        };
        let asked = protocol.cells.iter().find(|asked| asked.dims.id == cell.cell.id).map_or(0, |asked| asked.n);
        let missing = asked.saturating_sub(cell.wide_n);
        Row {
            cell: cell.cell.id.clone(),
            missing,
            why_missing: cell.reason.clone().filter(|_| missing > 0),
            wide: scope(cell.wide_fail, cell.wide_n, &cell.wide_conclusion),
            strict: scope(cell.strict_fail, cell.strict_n, &cell.strict_conclusion),
        }
    });
    let cells = cells.collect::<Vec<_>>();
    let found_but_taken_away = taken_away(&cells);
    Ok(Run { about, counts, focus, unlike, after_nothing, cells, found_but_taken_away })
}

fn taken_away(cells: &[Row]) -> Vec<TakenAway> {
    let scopes = cells.iter().flat_map(|row| [(row, "wide", &row.wide), (row, "strict", &row.strict)]);
    let found = |scope: &Scope| scope.by_the_tool.starts_with(DETECTED) && scope.conclusion != scope.by_the_tool;
    let lost = scopes.filter(|(.., scope)| found(scope)).map(|(row, name, scope)| TakenAway {
        cell: row.cell.clone(),
        scope: name,
        fail: scope.fail,
        n: scope.n,
        why: scope.conclusion.clone(),
    });
    lost.collect()
}

fn hosts(protocol: &Protocol) -> BTreeSet<&str> {
    protocol.cells.iter().map(|cell| cell.dims.host.as_str()).collect()
}

/// What speaks against the focus tests. One that broke off has said nothing, and the tool measures nothing in that host.
/// But when the command did not come to an end of its own, a failure may have been lost with it.
fn focus_tests(folder: &Path, protocol: &Protocol, tests: &[SelfTest]) -> Result<Vec<String>, String> {
    let sentinels = tests.iter().flat_map(|test| &test.sentinels).filter(|sentinel| !sentinel.passed());
    let mut why = sentinels.map(|sentinel| format!("{} {:?}", sentinel.host, sentinel.kind)).collect::<Vec<_>>();
    let commands = fs::read_to_string(folder.join("commands.jsonl")).unwrap_or_default();
    let commands = commands.lines().map(serde_json::from_str::<Command>).collect::<Result<Vec<_>, _>>();
    let commands = commands.map_err(|error| format!("commands.jsonl: {error}"))?;
    if tests.is_empty() {
        why.push("no self test was kept".into());
    }
    // The tool replaces its file in one step. What a step that broke off left behind may say that a test failed.
    for entry in fs::read_dir(folder).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().is_some_and(|ending| ending == "next") {
            why.push(format!("{} was not stored", name(&path)));
        }
    }
    for host in hosts(protocol) {
        let kept = |kind| tests.iter().flat_map(|test| &test.sentinels).any(|row| row.host == host && row.kind == kind);
        // The exit codes of the tool, without the one for wrong arguments. After 0 both focus tests were made.
        let known = |exit| match exit {
            Some(0) => kept(SentinelKind::OtherWindow) && kept(SentinelKind::SameApp),
            Some(code) => matches!(code, 1 | 3 | 4 | 5),
            None => false,
        };
        let did = format!("selftest {host}");
        let mut ends = commands.iter().filter(|command| command.did == did).map(|command| command.exit).peekable();
        if ends.peek().is_none() || !ends.all(known) {
            why.push(format!("nobody knows how the self test in {host} ended"));
        }
    }
    Ok(why)
}

/// Why the letters without the commit key do not show in this host what they are there for.
fn unlike_usual(protocol: &Protocol, host: &str, calibrations: &[&Calibration]) -> Vec<String> {
    let of_host = calibrations.iter().filter(|calibration| calibration.host == host);
    let mut why = Vec::new();
    for calibration in of_host.clone() {
        let Some(group) = &calibration.unsubmitted else { continue };
        let ways = group.trials.iter().map(|trial| way_of(protocol, calibration, trial)).collect::<Vec<_>>();
        if ways.len() != 3 || ways.iter().any(|way| way != usual(host)) {
            why.push(format!("{} to {}: {}", calibration.source, calibration.target, ways.join(", ")));
        }
    }
    if usual(host) == NO_TEXT {
        // Text that may come that late cannot be told from no text, whichever pair it was seen with.
        let limit = u64::from(protocol.settle.timeout_ms) * 1000;
        let slow = |group: &Group| group.trials.iter().any(|trial| is_late(trial, limit));
        for calibration in of_host.filter(|calibration| slow(&calibration.unswitched) || slow(&calibration.preset)) {
            let pair = format!("{} to {}", calibration.source, calibration.target);
            why.push(format!("{pair}: text came after more than half of the time limit, or never"));
        }
    }
    why
}

const NO_TEXT: &str = "没出字";
const PAGE_COMPOSES: &str = "判不了, the page says that it composes";
const KEPT_ENTER: &str = "判不了, an Enter key began no line";

/// How letters that wait for the commit key read in each host. PROTOCOL.md says what that rests on.
fn usual(host: &str) -> &'static str {
    match host {
        "chromium" => PAGE_COMPOSES,
        "vscode" => KEPT_ENTER,
        _ => NO_TEXT,
    }
}

fn way_of(protocol: &Protocol, calibration: &Calibration, trial: &TrialRow) -> String {
    let Some(pair) = protocol.pair(&calibration.source, &calibration.target) else { return "no such pair".into() };
    let open = without_commit_key(pair);
    let calibrated = Calibrated::default();
    let expect = Expect::new(protocol, Way::Preset, Start::Typed, &calibration.host, &open, calibrated);
    let (raw, text) = (&trial.raw, judge(&trial.raw, &expect).text);
    let evidence = raw.commit_evidence.as_deref().unwrap_or_default();
    // An application that could not be asked leaves the attempt undecided as well, and has said nothing.
    let waits = text == TextResult::Undecided && waits_for_commit(raw, &expect);
    match (text, raw.enter_time) {
        (TextResult::Empty, None) => NO_TEXT.into(),
        (_, None) if waits && evidence == "composition events of the page" => PAGE_COMPOSES.into(),
        (_, Some(_)) if waits => KEPT_ENTER.into(),
        _ => format!("{}, {evidence}", said(text)),
    }
}

/// The name in the files.
fn said(text: TextResult) -> String {
    serde_json::to_value(text).ok().and_then(|name| name.as_str().map(str::to_string)).unwrap_or_default()
}

/// Text came to stay after more than half of so many microseconds, or never. Without the keys there is none to wait for.
fn is_late(trial: &TrialRow, limit: u64) -> bool {
    let Some(submitted) = trial.raw.submit_time else { return false };
    // The first read of the last unbroken row that says the same.
    let mut stays: Option<&ReadBack> = None;
    for read in trial.raw.reads.iter().flatten().filter(|read| read.time >= submitted) {
        stays = stays.filter(|first| read.ok && first.text == read.text).or(read.ok.then_some(read));
    }
    stays.filter(|read| !read.text.trim().is_empty()).is_none_or(|read| read.time.since(submitted) * 2 > limit)
}

/// Attempts that typed no baseline and directly follow, in the test window of the same batch, one whose text did not come
/// out or settle.
fn after_nothing(folder: &Path, summary: &Summary) -> Result<Vec<AfterNothing>, String> {
    let typing = summary.attempts.iter().map(|attempt| (attempt.id.as_str(), attempt.typing));
    let typing = typing.collect::<BTreeMap<_, _>>();
    let mut found = Vec::new();
    for path in raw_files(folder)? {
        let mut before: Option<String> = None;
        let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", name(&path)))?;
        for line in bytes.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
            match parse_line(line) {
                Line::Start(start) if start.cell.host == OWN => {
                    if let Some(after) = before.filter(|_| start.cell.state == Start::Fresh) {
                        found.push(AfterNothing { cell: start.cell.id, attempt: start.attempt.clone(), after });
                    }
                    before = match typing.get(start.attempt.as_str()) {
                        None => Some(format!("{}, no end", start.attempt)),
                        Some(text @ (TextResult::Empty | TextResult::Undecided | TextResult::Invalid)) => {
                            Some(format!("{}, {}", start.attempt, said(*text)))
                        }
                        Some(_) => None,
                    };
                }
                // It may have been an attempt in that window.
                Line::Unreadable => before = Some("a line that cannot be read".into()),
                _ => {}
            }
        }
    }
    Ok(found)
}

fn table(run: &Run) -> String {
    let mut text = String::new();
    let mut say = |line: String| writeln!(text, "{line}").unwrap_or_default();
    let about = &run.about;
    say(format!("{}, run {}, commit {}", about.what, about.run, about.commit));
    say(if run.counts { "one machine in the cloud, one run" } else { "NOT A MEASUREMENT, it counts for nothing" }
        .into());
    for Earlier { run, title, began } in &about.earlier {
        let began = match began {
            Some(true) => "began",
            Some(false) => "did not begin",
            None => "nobody knows whether it began",
        };
        say(format!("  before it, run {run}: {title}; {began}"));
    }
    let none = |list: Vec<String>| if list.is_empty() { "none".into() } else { list.join(" | ") };
    say(format!("  against the focus tests: {}", none(run.focus.clone())));
    let unlike = run.unlike.iter().map(|(host, why)| format!("{host}: {}", why.join("; ")));
    say(format!("  letters that waited, not the usual way: {}", none(unlike.collect())));
    let after = run.after_nothing.iter().map(|row| format!("{} {} after {}", row.cell, row.attempt, row.after));
    say(format!("  a new field right after nothing: {}", none(after.collect())));
    for row in &run.cells {
        let (wide, strict) = (&row.wide, &row.strict);
        let mut line = format!("  {}: wide {} ({} of {})", row.cell, wide.conclusion, wide.fail, wide.n);
        line += &format!("; strict {} ({} of {})", strict.conclusion, strict.fail, strict.n);
        if (&wide.conclusion, &strict.conclusion) != (&wide.by_the_tool, &strict.by_the_tool) {
            line += &format!("; the tool said {} and {}", wide.by_the_tool, strict.by_the_tool);
        }
        if row.missing > 0 {
            let why = row.why_missing.as_deref().unwrap_or_default();
            line += &format!("; NOT COMPLETE, {} attempts are missing: {why}", row.missing);
        }
        say(line);
    }
    let lost = run.found_but_taken_away.iter();
    let lost = lost.map(|row| format!("{}, {}: {} of {}; {}", row.cell, row.scope, row.fail, row.n, row.why));
    say(format!("the tool said 测到了, and it was taken away: {}", none(lost.collect())));
    text
}
