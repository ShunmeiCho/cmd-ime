//! Draws the conclusions of the measurement from the archives of its runs, as PROTOCOL.md says in "Which runs count"
//! and "What the archive may take away". It judges every attempt again with the tool's own rules, begins with what
//! lab report concludes, and can only turn a conclusion into 测不了.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use lab::calibration::{Calibration, Group, SelfTest, SentinelKind, TrialRow, without_commit_key};
use lab::files;
use lab::ingest::{Intake, Line, parse_line};
use lab::judge::{Calibrated, Expect, judge, waits_for_commit};
use lab::model::{Path as Way, Start, TextResult};
use lab::protocol::{OWN, Protocol};
use lab::report::{DETECTED, Summary, build};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const USAGE: &str = "\
conclude [--one] [--out FILE] PROTOCOL ARCHIVE...

PROTOCOL  the PROTOCOL.md that the runs were made under
ARCHIVE   what one run uploaded. All runs of the registered commit that began are given, the first one first. One that
          is missing before another is noticed. One after the last is not: the public list of runs shows it.
--one     looks at a single run by itself, which may be a rehearsal, and draws no conclusion for the measurement
--out     writes everything to a file as well, as JSON

Exit codes: 0 every cell has a wide conclusion and all its attempts in some run; 1 something is lacking;
2 the archives cannot be used.
";

const OPEN: &str = "测不了";
const NOT_DETECTED: &str = "没测到";
const MOST: usize = 3;

/// What a run writes down about itself before anything else.
#[derive(Debug, Deserialize, Serialize)]
struct About {
    what: String,
    number: String,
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
    began: bool,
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
    /// Focus tests that failed, or that nobody knows the end of.
    focus: Vec<String>,
    /// Where letters that wait for the commit key did not read the usual way.
    unlike: BTreeMap<String, Vec<String>>,
    after_nothing: Vec<AfterNothing>,
    cells: Vec<Row>,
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

/// A cell over all runs that count.
#[derive(Debug, Serialize)]
struct Overall {
    cell: String,
    wide: String,
    strict: String,
    /// At least one run with a wide conclusion for it lacks no attempt.
    complete: bool,
}

/// The tool said 测到了, and it does not stand. It may have happened: what failed is the proof.
#[derive(Debug, Serialize)]
struct TakenAway {
    number: String,
    run: String,
    cell: String,
    scope: &'static str,
    fail: u32,
    n: u32,
    why: String,
}

#[derive(Serialize)]
struct Everything<'a> {
    cells: &'a [Overall],
    found_but_taken_away: &'a [TakenAway],
    next: &'a str,
    runs: &'a [Run],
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
    let one_run = args.first().is_some_and(|arg| arg == "--one");
    args.drain(..usize::from(one_run));
    let to_file = args.first().is_some_and(|arg| arg == "--out") && args.len() > 1;
    let out = to_file.then(|| args.drain(..2).next_back()).flatten();
    // What an earlier call said must not be taken for what this one says.
    out.as_ref().map(fs::remove_file);
    if args.len() < 2 || args.iter().any(|arg| arg.starts_with('-')) || (one_run && args.len() > 2) {
        return Err(USAGE.into());
    }
    let protocol = files::protocol(Path::new(&args[0]))?;
    let look = |folder: &String| look_at(Path::new(folder), &protocol).map_err(|why| format!("{folder}: {why}"));
    let runs = args[1..].iter().map(look).collect::<Result<Vec<_>, _>>()?;

    let cells = if one_run { Ok(Vec::new()) } else { over_all(&runs) };
    // Also when nothing is concluded from the runs, what each of them found is listed.
    let cells = cells.inspect_err(|_| print!("{}", table(&runs, &[], &taken_away(&runs, &[]))))?;
    let lost = taken_away(&runs, &cells);
    let next = if one_run { "one run by itself".into() } else { next(&runs, &cells) };
    if let Some(out) = out {
        let all = Everything { cells: &cells, found_but_taken_away: &lost, next: &next, runs: &runs };
        let text = serde_json::to_string_pretty(&all).map_err(|error| error.to_string())? + "\n";
        files::replace(Path::new(&out), text.as_bytes())?;
    }

    let mut lacking = Vec::new();
    if one_run {
        let rows = &runs[0].cells;
        lacking.extend(rows.iter().filter(|row| open(&row.wide.conclusion)).map(|row| format!("{}: {OPEN}", row.cell)));
        lacking.extend(rows.iter().filter(|row| row.missing > 0).map(|row| format!("{}: attempts", row.cell)));
    } else {
        lacking.extend(cells.iter().filter(|cell| open(&cell.wide)).map(|cell| format!("{}: {OPEN}", cell.cell)));
        lacking.extend(cells.iter().filter(|cell| !cell.complete).map(|cell| format!("{}: attempts", cell.cell)));
    }
    print!("{}", table(&runs, &cells, &lost));
    if !one_run {
        println!("all this holds only if no run began after the last one given");
    }
    println!("next: {next}");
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

/// Judges one run again, and takes away what its own archive does not carry.
fn look_at(folder: &Path, protocol: &Protocol) -> Result<Run, String> {
    let about = json::<About>(&folder.join("run.json"))?;
    if about.protocol != protocol.version {
        return Err(format!("it is of protocol {}, not {}", about.protocol, protocol.version));
    }
    if about.attempt != "1" {
        return Err(format!("run {} is a re-run, and does not stand in for the run that it repeats", about.run));
    }
    if !folder.join("begun.json").exists() {
        return Err("it does not say that it began, and then it takes no number and is not given".into());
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
    let cells = cells.collect();
    Ok(Run { about, focus, unlike, after_nothing, cells })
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
    let reads = trial.raw.reads.iter().flatten().filter(|read| read.ok && read.time >= submitted);
    let last = reads.clone().next_back().map(|read| &read.text).filter(|text| !text.trim().is_empty());
    let first = reads.clone().find(|read| Some(&read.text) == last);
    first.is_none_or(|read| read.time.since(submitted) * 2 > limit)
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

/// The conclusions over all runs that count, once it is certain that these are all of them, and no more than there may be.
fn over_all(runs: &[Run]) -> Result<Vec<Overall>, String> {
    let given = runs.iter().map(|run| run.about.run.as_str()).collect::<BTreeSet<_>>();
    for Run { about, .. } in runs {
        if about.what != "measurement" {
            return Err(format!("run {} is a {} and counts for nothing", about.run, about.what));
        }
        let of_this =
            about.earlier.iter().filter(|earlier| earlier.began && earlier.title.ends_with(&about.registered));
        if let Some(lacking) = of_this.into_iter().find(|earlier| !given.contains(earlier.run.as_str())) {
            return Err(format!("there is no archive of run {}, {}", lacking.run, lacking.title));
        }
    }
    for (index, run) in runs.iter().enumerate() {
        let about = &run.about;
        if about.commit != about.registered || about.commit != runs[0].about.commit {
            return Err(format!("run {} is not of the registered commit", about.run));
        }
        let before = |other: &Run| about.earlier.iter().any(|earlier| earlier.run == other.about.run);
        let in_order = runs.iter().enumerate().all(|(at, other)| before(other) == (at < index));
        if about.number != (index + 1).to_string() || index >= MOST || !in_order {
            return Err("the runs that began are not number 1, 2 and 3 in the order in which they were started".into());
        }
        if index > 0 && draw(&runs[..index]).iter().all(|cell| !open(&cell.wide)) {
            return Err(format!("run {} was started although every cell was concluded before it", about.run));
        }
    }
    Ok(draw(runs))
}

fn draw(counted: &[Run]) -> Vec<Overall> {
    let Some(first) = counted.first() else { return Vec::new() };
    let focus = counted.iter().flat_map(|run| run.focus.iter().map(|why| format!("run {}: {why}", run.about.number)));
    let focus = focus.collect::<Vec<_>>().join("; ");
    let cells = first.cells.iter().enumerate().map(|(index, cell)| {
        let of_cell = || counted.iter().map(|run| (&run.about.number, &run.cells[index]));
        let over = |scope: fn(&Row) -> &Scope| {
            let begins = |said: fn(&Scope) -> &String, with: &str| {
                let of_scope = of_cell().filter(|(_, row)| said(scope(row)).starts_with(with));
                of_scope.map(|(number, _)| number.as_str()).collect::<Vec<_>>()
            };
            let found = begins(|scope| &scope.by_the_tool, DETECTED);
            if !focus.is_empty() {
                format!("{OPEN}，焦点自检没过（{focus}）")
            } else if !begins(|scope| &scope.conclusion, DETECTED).is_empty() {
                DETECTED.into()
            } else if !found.is_empty() {
                // Another run without it does not make up for something that was seen, and may have been there.
                format!("{OPEN}，第 {} 次运行里工具说过测到了，核数时降掉了", found.join("、"))
            } else if !begins(|scope| &scope.conclusion, NOT_DETECTED).is_empty() {
                NOT_DETECTED.into()
            } else {
                OPEN.into()
            }
        };
        // The old language came out there, and whether the state said otherwise is not known: it may have.
        let unknown =
            of_cell().filter(|(_, row)| row.wide.by_the_tool.starts_with(DETECTED) && open(&row.strict.conclusion));
        let unknown = unknown.map(|(number, _)| number.as_str()).collect::<Vec<_>>().join("、");
        let mut strict = over(|row| &row.strict);
        if strict == NOT_DETECTED && !unknown.is_empty() {
            strict = format!("{OPEN}，第 {unknown} 次运行里宽测到了，严没有结论");
        }
        Overall {
            cell: cell.cell.clone(),
            wide: over(|row| &row.wide),
            strict,
            complete: of_cell().any(|(_, row)| row.missing == 0 && !open(&row.wide.conclusion)),
        }
    });
    cells.collect()
}

/// What PROTOCOL.md asks for after these runs. Nobody chooses that.
fn next(runs: &[Run], cells: &[Overall]) -> String {
    if runs.iter().any(|run| !run.focus.is_empty()) {
        return "no further run, a focus test did not pass".into();
    }
    match runs.len() {
        _ if cells.iter().all(|cell| !open(&cell.wide)) => "no further run, every cell is concluded".into(),
        MOST => format!("no further run, there were {MOST}"),
        count => format!("run {}", count + 1),
    }
}

fn taken_away(runs: &[Run], cells: &[Overall]) -> Vec<TakenAway> {
    let mut found = Vec::new();
    for run in runs {
        for (index, row) in run.cells.iter().enumerate() {
            let over = cells.get(index);
            let scopes = [
                ("wide", &row.wide, over.map(|cell| &cell.wide)),
                ("strict", &row.strict, over.map(|cell| &cell.strict)),
            ];
            for (name, scope, over) in scopes {
                let said = [Some(&scope.conclusion), over].into_iter().flatten();
                let why = said.into_iter().find(|said| !said.starts_with(DETECTED));
                if let Some(why) = why.filter(|_| scope.by_the_tool.starts_with(DETECTED)) {
                    found.push(TakenAway {
                        number: run.about.number.clone(),
                        run: run.about.run.clone(),
                        cell: row.cell.clone(),
                        scope: name,
                        fail: scope.fail,
                        n: scope.n,
                        why: why.clone(),
                    });
                }
            }
        }
    }
    found
}

fn table(runs: &[Run], cells: &[Overall], lost: &[TakenAway]) -> String {
    let mut text = String::new();
    let mut say = |line: String| writeln!(text, "{line}").unwrap_or_default();
    for run in runs {
        let about = &run.about;
        say(format!("{} {}, run {}", about.what, about.number, about.run));
        let none = |list: String| if list.is_empty() { "none".into() } else { list };
        for Earlier { run, title, began } in &about.earlier {
            say(format!(
                "  before it, run {run}: {title}{}",
                if *began { "" } else { "; did not begin and takes no number" }
            ));
        }
        say(format!("  against the focus tests: {}", none(run.focus.join("; "))));
        let unlike = run.unlike.iter().map(|(host, why)| format!("{host}: {}", why.join("; ")));
        say(format!("  letters that waited, not the usual way: {}", none(unlike.collect::<Vec<_>>().join(" | "))));
        let after = run.after_nothing.iter().map(|row| format!("{} {} after {}", row.cell, row.attempt, row.after));
        say(format!("  a new field right after nothing: {}", none(after.collect::<Vec<_>>().join(" | "))));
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
    }
    if !cells.is_empty() {
        say("over all runs that count".into());
        for cell in cells {
            say(format!("  {}: wide {}; strict {}", cell.cell, cell.wide, cell.strict));
        }
    }
    say("the tool said 测到了, and it was taken away".into());
    for row in lost {
        let of = format!("{} of {}", row.fail, row.n);
        say(format!("  run {} ({}), {}, {}: {of}; {}", row.number, row.run, row.cell, row.scope, row.why));
    }
    if lost.is_empty() {
        say("  none".into());
    }
    text
}
