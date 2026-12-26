//! `winimectl`: what it prints, and its exit code.

use super::profiles::{Profiles, tag_of};
use super::{desktop, files, pipe};
use crate::plan::{listing_text, plan};
use crate::sources::{self, Listing};
use crate::{settings, shared};

const HELP: &str = "winimectl list            the enabled input sources, their layouts and slots
winimectl current         what the window in front has
winimectl switch <slot>   select the source of a slot in the window in front; WinIME has to be running
winimectl status          what every key does, what is off, and how the keyboard hook is doing
winimectl times           how long the keyboard hook took for each of the last thousand keys, in microseconds
";

pub fn command(words: &[String]) -> i32 {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (is_done, text) = match words.as_slice() {
        ["list"] => list(),
        ["current"] => current(),
        ["switch", slot] => from_program(&format!("switch {slot}")),
        ["status"] => from_program("status"),
        ["times"] => from_program("times"),
        #[cfg(feature = "stall")]
        ["take-away"] => from_program("take-away"),
        #[cfg(feature = "stall")]
        ["stall", callbacks, milliseconds] => from_program(&format!("stall {callbacks} {milliseconds}")),
        ["help" | "--help" | "-h"] => (true, HELP.into()),
        _ => (false, HELP.into()),
    };
    if is_done {
        print!("{}", with_end(text));
        0
    } else {
        eprint!("{}", with_end(text));
        1
    }
}

fn with_end(text: String) -> String {
    if text.is_empty() || text.ends_with('\n') { text } else { text + "\n" }
}

fn listing() -> Listing {
    Profiles::open().map_err(|error| error.to_string())?.list()
}

fn list() -> (bool, String) {
    let listing = listing();
    // Without a file, what the program would write.
    let config = match files::settings() {
        None => Ok(settings::first()),
        Some(file) => file.and_then(|file| shared::read(&file)).map(|(config, _)| config),
    };
    match config {
        Ok(config) => (listing.is_ok(), listing_text(&plan(&config, &listing), &listing)),
        Err(reason) => (false, format!("settings file: {reason}\n")),
    }
}

fn current() -> (bool, String) {
    match desktop::front().and_then(desktop::layout_in) {
        None => (false, "no window in front says what it has".into()),
        Some(layout) => {
            let name = sources::name_of(layout, &listing());
            (true, format!("{}  {name}  {}", sources::layout_text(layout), tag_of(layout as u16)))
        }
    }
}

fn from_program(request: &str) -> (bool, String) {
    // A second way to switch would be a second thing to test.
    pipe::ask(request).unwrap_or_else(|| (false, "WinIME is not running".into()))
}
