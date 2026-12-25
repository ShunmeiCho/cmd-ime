use lab::cli::Args;

fn parse(command: &str, args: &[&str]) -> Result<Args, String> {
    Args::parse(command, args.iter().map(|arg| arg.to_string()))
}

#[test]
fn j04_an_option_of_another_command_is_refused() {
    for (command, args) in [
        ("report", &["--out", "x", "--json", "cases"][..]),
        ("env", &["--out", "x"]),
        ("selftest", &["--machine", "m", "--protocol", "p", "--folder", "f", "--host", "lab", "--pair", "a>b"]),
        ("run", &["--machine", "m", "--protocol", "p", "--selftests", "s", "--attempts", "a", "--group", "main"]),
        ("run", &["--host", "lab", "--cell", "A-lab", "--minutes", "5", "--expand", "--resume"]),
        ("restore", &["--protocol", "p"]),
        ("interrupted", &["--protocol", "p", "--host", "lab", "--pair", "a>b", "--dir", "d", "--second", "t"]),
    ] {
        assert!(parse(command, args).is_ok(), "{command} {args:?}");
    }
    for (command, args, unknown) in [
        ("selftest", &["--cell", "missing"][..], "--cell"),
        ("selftest", &["--group", "main"], "--group"),
        ("selftest", &["--resume"], "--resume"),
        ("run", &["--pair", "bogus"], "--pair"),
        ("run", &["--folder", "f"], "--folder"),
        ("run", &["--json"], "--json"),
        ("report", &["--host", "lab"], "--host"),
        ("env", &["--machine", "m"], "--machine"),
        ("restore", &["--host", "lab"], "--host"),
        ("interrupted", &["--minutes", "5"], "--minutes"),
        ("run", &["--machin", "m"], "--machin"),
    ] {
        assert_eq!(parse(command, args).unwrap_err(), format!("{command} has no option {unknown}"));
    }
    assert_eq!(parse("rum", &["--machine", "m"]).unwrap_err(), "unknown command rum");
}

#[test]
fn an_option_needs_its_value_and_takes_it_once() {
    let args = parse("run", &["--host", "lab,notepad", "word", "--host", "vscode", "--minutes", "5", "--minutes", "6"]);
    let args = args.unwrap();
    assert_eq!(args.list("--host"), ["lab", "notepad", "vscode"]);
    assert_eq!(args.words, ["word"]);
    assert_eq!(args.optional("--minutes").unwrap_err(), "--minutes is given twice");
    assert_eq!(args.one("--machine").unwrap_err(), "--machine is missing");
    assert!(!args.has("--resume"));
    for args in [&["--attempts"][..], &["--attempts", "--resume"], &["--attempts", ""], &["--attempts", " "]] {
        assert_eq!(parse("run", args).unwrap_err(), "--attempts needs a value", "{args:?}");
    }
}
