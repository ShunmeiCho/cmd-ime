use std::path::PathBuf;
use std::process::ExitCode;

use lab::cli::Args;
use lab::files;
use lab::report::{Summary, build};

const USAGE: &str = "\
lab report   [--json] [--out FILE] ATTEMPTS PROTOCOL SELFTESTS
lab report   [--json] [--out FILE] CASES

On Windows:
lab env      [--out FILE]          looks at the machine; types nothing and switches nothing
lab selftest --machine NAME --protocol FILE --folder FOLDER [--host NAMES] [--pair NAMES]
lab run      --machine NAME --protocol FILE --selftests FOLDER --attempts FOLDER [--group NAMES]
             [--host NAMES] [--cell NAMES] [--expand] [--minutes N] [--resume]
lab restore  --protocol FILE --snapshot FILE

NAMES are separated by commas. A pair is written source>target. The groups are main (the default),
delay, state, direction and extra. Attempts count only with a self test of the same machine.

Exit codes: 0 done, or the time was up; 1 failed, or some cells are still short; 2 wrong arguments;
3 the focus was lost; 4 somebody used the machine; 5 the input source could not be put back.
";

const REPORT_USAGE: &str = "\
lab report [--json] [--out FILE] ATTEMPTS PROTOCOL SELFTESTS
lab report [--json] [--out FILE] CASES

ATTEMPTS   folder with the raw attempts, *.jsonl, and the remarks of the runs, *.log
PROTOCOL   PROTOCOL.md, or its block of JSON
SELFTESTS  folder with the self tests, selftest-*.json
CASES      one file with everything in it, a JSON object per line: the protocol in a line whose
           event is 协议, each self test in one whose event is 自检, and the lines of the attempts.
           Its end lines may leave out typing, call and pre_state.
--json     every number of every cell and the verdict on every attempt; otherwise a short table
--out      writes to a file instead of the screen

Every attempt is judged again from its raw fields. The report fails when a stored verdict is another
one, when an attempt is not what the protocol says, when no self test passed for it beforehand, or
when the attempts that were started are not all accounted for.
";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let args = args.collect::<Vec<_>>();
    let help = |arg: &str| matches!(arg, "help" | "--help" | "-h");
    let result = match command.as_str() {
        "report" if args.iter().any(|arg| help(arg)) => {
            print!("{REPORT_USAGE}");
            Ok(0)
        }
        command if help(command) || args.iter().any(|arg| arg == "--help") => {
            print!("{USAGE}");
            Ok(0)
        }
        "report" => report(args),
        command => on_windows(command, args),
    };
    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(Failure::Usage(why)) => {
            eprintln!("{why}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Work(why)) => {
            eprintln!("{why}");
            ExitCode::from(1)
        }
    }
}

enum Failure {
    Usage(String),
    Work(String),
}

fn report(args: Vec<String>) -> Result<i32, Failure> {
    let args = Args::parse(args, &["--out"], &["--json"]).map_err(Failure::Usage)?;
    let out = args.optional("--out").map_err(Failure::Usage)?;
    let paths = args.words.iter().map(PathBuf::from).collect::<Vec<_>>();
    let (protocol, tests, intake) = match paths.as_slice() {
        [cases] => files::cases(cases).map_err(Failure::Work)?,
        [attempts, protocol, tests] => {
            let load = || Ok((files::protocol(protocol)?, files::self_tests(tests)?, files::attempts(attempts)?));
            load().map_err(Failure::Work)?
        }
        _ => return Err(Failure::Usage("report takes one file, or two folders and the protocol".into())),
    };
    let summary = build(&protocol, &intake, &tests).map_err(|errors| Failure::Work(errors.join("\n")))?;
    let text = if args.has("--json") {
        serde_json::to_string_pretty(&summary).map_err(|error| Failure::Work(error.to_string()))? + "\n"
    } else {
        overview(&summary)
    };
    match out {
        Some(path) => files::replace(&PathBuf::from(path), text.as_bytes()).map_err(Failure::Work)?,
        None => print!("{text}"),
    }
    Ok(0)
}

fn overview(summary: &Summary) -> String {
    let mut lines = vec!["version cell | started | decidable | wide | strict | missing".to_string()];
    for cell in &summary.cells {
        let scope = |conclusion: &str, failures: u32, n: u32| format!("{conclusion} ({failures} of {n})");
        let short = [(cell.shortfall, "attempts"), (cell.boot_shortfall, "boots")];
        let short = short.into_iter().filter_map(|(count, what)| Some(format!("{} {what}", count?)));
        let short = short.chain(cell.reason.clone()).collect::<Vec<_>>();
        lines.push(format!(
            "{} {} | {} | {} | {} | {} | {}",
            cell.cell.version,
            cell.cell.id,
            cell.started,
            cell.decidable,
            scope(&cell.wide_conclusion, cell.wide_fail, cell.wide_n),
            scope(&cell.strict_conclusion, cell.strict_fail, cell.strict_n),
            short.join(", ")
        ));
    }
    lines.push(format!(
        "tested for clustered failures: {} cells wide, {} strict, each at 5%",
        summary.wide_clusters_tested, summary.strict_clusters_tested
    ));
    if !summary.unattributed_bad_lines.is_empty() {
        lines.push(format!("charged to every cell of its file: {}", summary.unattributed_bad_lines.join(", ")));
    }
    lines.join("\n") + "\n"
}

#[cfg(not(windows))]
fn on_windows(command: &str, _: Vec<String>) -> Result<i32, Failure> {
    Err(Failure::Usage(if command.is_empty() { "a command is needed".into() } else { format!("{command}: not here") }))
}

#[cfg(windows)]
fn on_windows(command: &str, args: Vec<String>) -> Result<i32, Failure> {
    windows_commands::dispatch(command, args)
}

#[cfg(windows)]
mod windows_commands {
    use std::path::PathBuf;

    use lab::batch::{Choice, MAIN};
    use lab::calibration::Ends;
    use lab::cli::Args;
    use lab::files;
    use lab::win::run::{MAX_MINUTES, MeasureOptions, SelfTestOptions, measure, restore, self_test};
    use lab::win::selftest::{SentinelJob, interrupted};
    use lab::win::{env, own, sink, start_com};

    use super::Failure;

    const VALUES: [&str; 14] = [
        "--machine",
        "--protocol",
        "--selftests",
        "--attempts",
        "--out",
        "--folder",
        "--host",
        "--pair",
        "--group",
        "--cell",
        "--minutes",
        "--snapshot",
        "--dir",
        "--second",
    ];
    const SWITCHES: [&str; 2] = ["--expand", "--resume"];

    pub fn dispatch(command: &str, args: Vec<String>) -> Result<i32, Failure> {
        // The two helpers take plain words, which may look like anything.
        match (command, args.as_slice()) {
            ("window", [title, text]) => return own::serve(title, text, None).map(|()| 0).map_err(Failure::Work),
            ("window", [title, text, other, its_text]) => {
                return own::serve(title, text, Some((other, its_text))).map(|()| 0).map_err(Failure::Work);
            }
            ("sink", [out]) => return sink::serve(&PathBuf::from(out)).map(|()| 0).map_err(Failure::Work),
            _ => {}
        }
        let args = Args::parse(args, &VALUES, &SWITCHES).map_err(Failure::Usage)?;
        if let Some(word) = args.words.first() {
            return Err(Failure::Usage(format!("unexpected word {word}")));
        }
        start_com().map_err(Failure::Work)?;
        match command {
            "env" => survey(&args),
            "selftest" => {
                let options = SelfTestOptions {
                    machine: args.one("--machine").map_err(Failure::Usage)?,
                    protocol: path(&args, "--protocol")?,
                    folder: path(&args, "--folder")?,
                    hosts: args.list("--host"),
                    pairs: args.list("--pair").iter().map(|pair| ends(pair)).collect::<Result<_, _>>()?,
                };
                self_test(&options).map_err(Failure::Work)
            }
            "run" => measure(&measure_options(&args)?).map_err(Failure::Work),
            "restore" => restore(&path(&args, "--snapshot")?, &path(&args, "--protocol")?).map_err(Failure::Work),
            "interrupted" => {
                let job = SentinelJob {
                    protocol: path(&args, "--protocol")?,
                    host: args.one("--host").map_err(Failure::Usage)?,
                    pair: ends(&args.one("--pair").map_err(Failure::Usage)?)?,
                };
                let second = args.optional("--second").map_err(Failure::Usage)?;
                interrupted(&job, path(&args, "--dir")?, second).map_err(Failure::Work)
            }
            "" => Err(Failure::Usage("a command is needed".into())),
            _ => Err(Failure::Usage(format!("unknown command {command}"))),
        }
    }

    fn ends(pair: &str) -> Result<Ends, Failure> {
        let ends = pair.split_once('>').ok_or_else(|| Failure::Usage(format!("{pair} is not source>target")))?;
        Ok((ends.0.into(), ends.1.into()))
    }

    fn path(args: &Args, name: &str) -> Result<PathBuf, Failure> {
        args.one(name).map(PathBuf::from).map_err(Failure::Usage)
    }

    fn survey(args: &Args) -> Result<i32, Failure> {
        let out = args.optional("--out").map_err(Failure::Usage)?;
        let found = env::survey().map_err(Failure::Work)?;
        let text = format!("{found:#}\n");
        match out {
            Some(path) => files::replace(&PathBuf::from(path), text.as_bytes()).map_err(Failure::Work)?,
            None => print!("{text}"),
        }
        Ok(0)
    }

    fn measure_options(args: &Args) -> Result<MeasureOptions, Failure> {
        let mut groups = args.list("--group");
        if groups.is_empty() {
            groups.push(MAIN.into());
        }
        let minutes = match args.optional("--minutes").map_err(Failure::Usage)? {
            None => MAX_MINUTES,
            Some(text) => text
                .parse()
                .ok()
                .filter(|minutes| (1..=MAX_MINUTES).contains(minutes))
                .ok_or_else(|| Failure::Usage(format!("--minutes takes 1 to {MAX_MINUTES}")))?,
        };
        Ok(MeasureOptions {
            machine: args.one("--machine").map_err(Failure::Usage)?,
            protocol: path(args, "--protocol")?,
            selftests: path(args, "--selftests")?,
            attempts: path(args, "--attempts")?,
            choice: Choice {
                groups,
                hosts: args.list("--host"),
                cells: args.list("--cell"),
                expand: args.has("--expand"),
                boot: env::boot(),
            },
            minutes,
            resume: args.has("--resume"),
        })
    }
}
