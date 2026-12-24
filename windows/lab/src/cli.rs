//! Command line arguments: "--name value", "--switch" and plain words. Unknown ones are refused.

use std::path::PathBuf;

#[derive(Debug, Default)]
pub struct Args {
    values: Vec<(String, String)>,
    switches: Vec<String>,
    pub words: Vec<String>,
}

impl Args {
    pub fn parse(
        args: impl IntoIterator<Item = String>,
        with_value: &[&str],
        switches: &[&str],
    ) -> Result<Args, String> {
        let mut parsed = Args::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if with_value.contains(&arg.as_str()) {
                let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
                parsed.values.push((arg, value));
            } else if switches.contains(&arg.as_str()) {
                parsed.switches.push(arg);
            } else if arg.starts_with("--") {
                return Err(format!("unknown option {arg}"));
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

    pub fn paths(&self, name: &str) -> Vec<PathBuf> {
        self.values.iter().filter(|(given, _)| given == name).map(|(_, value)| PathBuf::from(value)).collect()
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
