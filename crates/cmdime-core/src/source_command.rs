//! keyboardctl source: what its arguments ask for and what has to happen before a source is selected.
//!
//! Editor plugins written for im-select and macism call it unchanged: reading prints one source id,
//! writing takes one and prints nothing.

use crate::json_choice;
use crate::model::InputSource;
use crate::recipe::{self, Recipe};
use crate::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Read,
    /// The wait limits how long the confirmation may retry; none is the usual ladder.
    Select {
        source: String,
        wait_ms: Option<i64>,
    },
}

json_choice! {
    /// Why an id cannot be selected. Each has its own next step: install it, turn it on, or take another id.
    pub enum Rejection {
        Unknown = "unknown",
        InstalledButNotEnabled = "installedButNotEnabled",
        NotAKeyboardSource = "notAKeyboardSource",
    }
}

impl Rejection {
    pub fn message(self, source: &str) -> String {
        match self {
            Rejection::Unknown => format!("no input source with id \"{source}\". Run \"keyboardctl scan\" to list ids."),
            Rejection::InstalledButNotEnabled => {
                format!("input source \"{source}\" is installed but not enabled. Enable it in System Settings > Keyboard > Input Sources.")
            }
            Rejection::NotAKeyboardSource => {
                format!("\"{source}\" is not a keyboard input source, so it cannot be selected for typing.")
            }
        }
    }
}

/// Every other word after source is an id: real ids are reverse domain names and never one of these.
pub const VERBS: [&str; 2] = ["current", "select"];

/// Selects and sends no key at all, not even the Kana key an input method may need first. For a caller
/// that sends that key itself after its own checks, as the lab does.
pub const SELECT_ONLY: &str = "--select-only";
pub const FLAGS: [&str; 3] = ["--json", "--quiet", SELECT_ONLY];

/// The arguments of a child process that must only select.
pub fn select_only_arguments(source: &str) -> [String; 4] {
    ["source", source, "--quiet", SELECT_ONLY].map(str::to_owned)
}

pub fn parse(arguments: &[String]) -> Request {
    let mut words = arguments.iter().filter(|a| !text::starts_with(a, "--")).peekable();
    if let Some(verb) = words.next_if(|word| VERBS.iter().any(|verb| text::same(verb, word)))
        && text::same(verb, "current")
    {
        return Request::Read;
    }
    let Some(source) = words.next() else { return Request::Read };
    // A wait that does not read is ignored, not refused, the way macism treats it.
    let wait_ms = words.next().and_then(|wait| wait.parse::<i64>().ok()).map(|ms| ms.max(0));
    Request::Select { source: source.clone(), wait_ms }
}

/// Whether a first argument is a source id and not a mistyped command: ids are reverse domain names, so
/// the dot tells them apart.
pub fn looks_like_source(word: &str, commands: &[String]) -> bool {
    !commands.iter().any(|command| text::same(command, word)) && !text::starts_with(word, "-") && text::contains(word, ".")
}

/// The list of selectable sources alone cannot tell one that is turned off from one that is not there.
pub fn rejection(source: &str, selectable: &[String], keyboard_sources: &[String], is_installed: bool) -> Option<Rejection> {
    let is_in = |ids: &[String]| ids.iter().any(|id| text::same(id, source));
    match (is_in(selectable), is_in(keyboard_sources)) {
        (true, true) => None,
        (true, false) => Some(Rejection::NotAKeyboardSource),
        (false, _) if is_installed => Some(Rejection::InstalledButNotEnabled),
        (false, _) => Some(Rejection::Unknown),
    }
}

/// What a selection needs once the id itself is fine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    AlreadyCurrent,
    /// The Kana key goes first, and this process may not post one.
    NeedsAccessibility,
    Select {
        posts_kana: bool,
    },
}

pub fn step(target: &InputSource, current: Option<&InputSource>, recipes: &[Recipe], can_post_keys: bool, arguments: &[String]) -> Step {
    if current.is_some_and(|c| text::same(&c.id, &target.id)) {
        return Step::AlreadyCurrent;
    }
    let only_selects = arguments.iter().any(|a| text::same(a, SELECT_ONLY));
    match !only_selects && recipe::needs_kana(target, current, recipes) {
        false => Step::Select { posts_kana: false },
        true if can_post_keys => Step::Select { posts_kana: true },
        true => Step::NeedsAccessibility,
    }
}

/// A selection is tried again only while nothing else has moved the source: an editor that fires on every
/// Esc and i can start a second switch in between, and pushing the first target back would leave the user
/// typing the wrong language.
pub fn should_retry(current: Option<&str>, target: &str, previous: Option<&str>) -> bool {
    match current {
        None => true,
        Some(current) => !text::same(current, target) && previous.is_some_and(|previous| text::same(previous, current)),
    }
}
