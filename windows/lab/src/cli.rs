//! Command line arguments: "--name value", "--switch" and plain words. Unknown ones are refused.

/// The options of a command: those with a value, and the switches. One that belongs to another command
/// is as wrong as one that nobody knows; it would be ignored, and what was asked for not done.
fn options(command: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    Some(match command {
        "report" => (&["--out"], &["--json"]),
        "env" => (&["--out"], &[]),
        "selftest" => (&["--machine", "--protocol", "--folder", "--host", "--pair"], &[]),
        "run" => (
            &["--machine", "--protocol", "--selftests", "--attempts", "--group", "--host", "--cell", "--minutes"],
            &["--expand", "--resume"],
        ),
        "restore" => (&["--protocol"], &[]),
        "interrupted" => (&["--protocol", "--host", "--pair", "--dir", "--second"], &[]),
        _ => return None,
    })
}

#[derive(Debug, Default)]
pub struct Args {
    values: Vec<(String, String)>,
    switches: Vec<String>,
    pub words: Vec<String>,
}

impl Args {
    pub fn parse(command: &str, args: impl IntoIterator<Item = String>) -> Result<Args, String> {
        let (with_value, switches) = options(command).ok_or_else(|| format!("unknown command {command}"))?;
        let mut parsed = Args::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if with_value.contains(&arg.as_str()) {
                // An option in place of the value was meant as an option, and would be lost.
                let value = args.next().filter(|value| !value.trim().is_empty() && !value.starts_with("--"));
                let value = value.ok_or_else(|| format!("{arg} needs a value"))?;
                parsed.values.push((arg, value));
            } else if switches.contains(&arg.as_str()) {
                parsed.switches.push(arg);
            } else if arg.starts_with("--") {
                return Err(format!("{command} has no option {arg}"));
            } else {
                parsed.words.push(arg);
            }
        }
        Ok(parsed)
    }

    pub fn has(&self, switch: &str) -> bool {
        self.switches.iter().any(|given| given == switch)
    }

    /// Every value given for an option; one option may hold several, separated by commas.
    pub fn list(&self, name: &str) -> Vec<String> {
        let given = self.values.iter().filter(|(given, _)| given == name);
        given.flat_map(|(_, value)| value.split(',')).map(str::to_string).collect()
    }

    pub fn optional(&self, name: &str) -> Result<Option<String>, String> {
        let mut given = self.values.iter().filter(|(given, _)| given == name).map(|(_, value)| value.clone());
        let first = given.next();
        if given.next().is_some() { Err(format!("{name} is given twice")) } else { Ok(first) }
    }

    pub fn one(&self, name: &str) -> Result<String, String> {
        self.optional(name)?.ok_or_else(|| format!("{name} is missing"))
    }
}
