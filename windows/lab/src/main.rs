use std::path::PathBuf;
use std::process::ExitCode;

use lab::cli::Args;
use lab::files;
use lab::protocol::table;
use lab::report::{Summary, Verdict, build};

const USAGE: &str = "\
lab report   --protocol FILE... --selftest FILE... --attempts FILE|FOLDER... [--json] [--out FILE]
lab protocol FILE                  the tables of a protocol, as Markdown

On Windows:
lab env      [--out FILE]          looks at the machine; types nothing and switches nothing
lab selftest --protocol FILE --folder FOLDER [--host NAMES] [--pair NAMES] [--trial]
lab run      --protocol FILE --selftest FILE... --attempts FOLDER [--tier NAMES] [--host NAMES]
             [--cell NAMES] [--expand] [--minutes N] [--resume] [--earlier FILE]
lab restore  --protocol FILE --snapshot FILE

NAMES are separated by commas. Exit codes: 0 done, 1 failed, 2 wrong arguments, 3 the focus was lost,
4 somebody used the machine, 5 the input source could not be put back.
";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let args = args.collect::<Vec<_>>();
    let result = match command.as_str() {
        "report" => report(args),
        "protocol" => protocol(args),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(0)
        }
        _ => on_windows(&command, args),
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

fn protocol(args: Vec<String>) -> Result<i32, Failure> {
    let args = Args::parse(args, &[], &[]).map_err(Failure::Usage)?;
    let [path] = args.words.as_slice() else { return Err(Failure::Usage("one file is needed".into())) };
    print!("{}", table(&files::protocol(&PathBuf::from(path)).map_err(Failure::Work)?));
    Ok(0)
}

fn report(args: Vec<String>) -> Result<i32, Failure> {
    let args =
        Args::parse(args, &["--protocol", "--selftest", "--attempts", "--out"], &["--json"]).map_err(Failure::Usage)?;
    let paths = args.paths("--protocol");
    if paths.is_empty() || !args.words.is_empty() {
        return Err(Failure::Usage("report needs --protocol and no plain words".into()));
    }
    let out = args.optional("--out").map_err(Failure::Usage)?;
    let load = || {
        let protocols = paths.iter().map(|path| files::protocol(path)).collect::<Result<Vec<_>, _>>()?;
        let tests =
            args.paths("--selftest").iter().map(|path| files::self_test(path)).collect::<Result<Vec<_>, _>>()?;
        let intake = files::attempts(&args.paths("--attempts"))?;
        let summary = build(&protocols, &intake, &tests).map_err(|errors| errors.join("\n"))?;
        let text = if args.has("--json") {
            serde_json::to_string_pretty(&summary).map_err(|error| error.to_string())? + "\n"
        } else {
            overview(&summary)
        };
        match &out {
            Some(path) => files::replace(&PathBuf::from(path), text.as_bytes()),
            None => {
                print!("{text}");
                Ok(())
            }
        }
    };
    load().map_err(Failure::Work)?;
    Ok(0)
}

fn overview(summary: &Summary) -> String {
    let mut lines = vec!["cell | launched | decidable | wide | strict | why not".to_string()];
    for cell in &summary.cells {
        let scope = |scope: &lab::report::Scope| match scope.verdict {
            Verdict::Detected => format!("detected, {} of {}", scope.failures, scope.n),
            Verdict::NotDetected => format!("not detected, {} attempts", scope.n),
            Verdict::Unmeasurable => "unmeasurable".into(),
        };
        lines.push(format!(
            "v{} {} | {} | {} | {} | {} | {}",
            cell.protocol,
            cell.cell,
            cell.launched,
            cell.decidable,
            scope(&cell.wide),
            scope(&cell.strict),
            cell.wide.reasons.iter().chain(&cell.notes).cloned().collect::<Vec<_>>().join("; ")
        ));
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

    use lab::batch::Choice;
    use lab::cli::Args;
    use lab::files;
    use lab::protocol::Tier;
    use lab::win::run::{MAX_MINUTES, MeasureOptions, SelfTestOptions, measure, restore, self_test};
    use lab::win::selftest::{SentinelJob, interrupted};
    use lab::win::{env, own, sink, start_com};

    use super::Failure;

    const VALUES: [&str; 14] = [
        "--protocol",
        "--earlier",
        "--selftest",
        "--attempts",
        "--out",
        "--folder",
        "--host",
        "--pair",
        "--tier",
        "--cell",
        "--minutes",
        "--snapshot",
        "--dir",
        "--second",
    ];
    const SWITCHES: [&str; 3] = ["--trial", "--expand", "--resume"];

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
                    protocol: path(&args, "--protocol")?,
                    folder: path(&args, "--folder")?,
                    hosts: args.list("--host"),
                    pairs: args.list("--pair"),
                    trial: args.has("--trial"),
                };
                self_test(&options).map_err(Failure::Work)
            }
            "run" => measure(&measure_options(&args)?).map_err(Failure::Work),
            "restore" => restore(&path(&args, "--snapshot")?, &path(&args, "--protocol")?).map_err(Failure::Work),
            "interrupted" => {
                let job = SentinelJob {
                    protocol: path(&args, "--protocol")?,
                    host: args.one("--host").map_err(Failure::Usage)?,
                    pair: args.one("--pair").map_err(Failure::Usage)?,
                };
                let second = args.optional("--second").map_err(Failure::Usage)?;
                interrupted(&job, path(&args, "--dir")?, second).map_err(Failure::Work)
            }
            "" => Err(Failure::Usage("a command is needed".into())),
            _ => Err(Failure::Usage(format!("unknown command {command}"))),
        }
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
        let tiers = args.list("--tier");
        let tiers = tiers.iter().map(|name| {
            serde_json::from_value::<Tier>(name.as_str().into())
                .map_err(|_| Failure::Usage(format!("unknown tier {name}")))
        });
        let mut tiers = tiers.collect::<Result<Vec<_>, _>>()?;
        if tiers.is_empty() {
            tiers.push(Tier::Main);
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
            protocol: path(args, "--protocol")?,
            earlier: args.paths("--earlier"),
            selftests: args.paths("--selftest"),
            attempts: path(args, "--attempts")?,
            choice: Choice {
                tiers,
                hosts: args.list("--host"),
                cells: args.list("--cell"),
                expand: args.has("--expand"),
                boot_ms: env::boot_ms(),
            },
            minutes,
            resume: args.has("--resume"),
        })
    }
}
