//! The browsers, launchers and terminals CmdIME knows, by bundle id. These lists are macOS data; a
//! Windows build matches executable names with lists of its own.

use crate::clock;
use crate::json::{Fields, Json, ReadError, ReadResult, Writer};
use crate::json_choice;
use crate::text;
use serde_json::Value;

json_choice! {
    pub enum BrowserEngine {
        Webkit = "webkit",
        Chromium = "chromium",
        Gecko = "gecko",
    }
}

/// The browsers whose page address is read for website rules, and whether that read was measured on
/// the browser itself rather than on another one with the same engine.
pub const BROWSERS: [(&str, BrowserEngine, bool); 19] = [
    ("com.apple.Safari", BrowserEngine::Webkit, true),
    ("com.apple.SafariTechnologyPreview", BrowserEngine::Webkit, false),
    ("com.google.Chrome", BrowserEngine::Chromium, true),
    ("org.chromium.Chromium", BrowserEngine::Chromium, false),
    ("company.thebrowser.Browser", BrowserEngine::Chromium, false),
    ("com.microsoft.edgemac", BrowserEngine::Chromium, false),
    ("com.brave.Browser", BrowserEngine::Chromium, false),
    ("com.brave.Browser.beta", BrowserEngine::Chromium, false),
    ("com.brave.Browser.nightly", BrowserEngine::Chromium, false),
    ("com.vivaldi.Vivaldi", BrowserEngine::Chromium, false),
    ("com.operasoftware.Opera", BrowserEngine::Chromium, false),
    ("org.chromium.Thorium", BrowserEngine::Chromium, false),
    ("org.mozilla.firefox", BrowserEngine::Gecko, false),
    ("org.mozilla.firefoxdeveloperedition", BrowserEngine::Gecko, false),
    ("org.mozilla.nightly", BrowserEngine::Gecko, false),
    ("app.zen-browser.zen", BrowserEngine::Gecko, false),
    ("company.thebrowser.dia", BrowserEngine::Chromium, false),
    ("net.imput.helium", BrowserEngine::Chromium, false),
    // Not in Input Source Pro's list; added when its owner's read was measured (2026-10-02).
    ("at.studio.AsideBrowser", BrowserEngine::Chromium, true),
];

pub fn browser_engine(bundle: &str) -> Option<BrowserEngine> {
    BROWSERS.iter().find(|(id, _, _)| *id == bundle).map(|(_, engine, _)| *engine)
}

pub fn is_measured_browser(bundle: &str) -> bool {
    BROWSERS.iter().any(|(id, _, measured)| *id == bundle && *measured)
}

/// Whether the URL schemes an app registers include http or https. That is how macOS decides what
/// may be the default browser, so a browser not listed above is still read.
pub fn declares_web_schemes(schemes: &[String]) -> bool {
    schemes.iter().any(|s| matches!(text::lower(s).as_str(), "http" | "https"))
}

/// Whether the pages of an app are read for website rules. A terminal may register the web schemes
/// too, as iTerm2 does; what it shows is a program, not a page.
pub fn reads_as_browser(bundle: &str, schemes: &[String]) -> bool {
    !is_terminal(bundle) && (browser_engine(bundle).is_some() || declares_web_schemes(schemes))
}

/// Launchers whose panel takes the keyboard without becoming the frontmost app. Raycast and
/// Spotlight (com.apple.campo) were measured on macOS 27; Alfred is listed unmeasured, and
/// com.apple.Spotlight is the Spotlight process on releases before 27.
pub const LAUNCHERS: [&str; 4] = ["com.raycast.macos", "com.apple.campo", "com.apple.Spotlight", "com.runningwithcrayons.Alfred"];

pub fn is_launcher(bundle: &str) -> bool {
    LAUNCHERS.contains(&bundle)
}

/// The name to show for a launcher whose app name hides it: on macOS 27 Spotlight is the Siri AI app.
pub fn launcher_display_name(app: &str) -> Option<&'static str> {
    (app == "com.apple.campo").then_some("Spotlight (Siri AI)")
}

/// Whether an app is somewhere the user types: a regular app, or a launcher, which is an accessory
/// app but has a text field of its own.
pub fn counts_as_app(bundle: Option<&str>, is_regular: bool) -> bool {
    is_regular || bundle.is_some_and(is_launcher)
}

/// Apps that show terminal panes: the only ones asked which program is in front.
pub const TERMINALS: [&str; 7] = [
    "com.mitchellh.ghostty",
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.github.wez.wezterm",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "dev.warp.Warp-Stable",
];

pub fn is_terminal(bundle: &str) -> bool {
    TERMINALS.contains(&bundle)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherRead {
    /// The focused application is a listed launcher with this process id.
    Launcher(i64),
    Other,
    Failed,
}

/// Which launcher panel has the keyboard, from repeated reads of the focused application. One failed
/// read does not end a panel that is showing; a second in a row does. Times are seconds on the
/// platform's monotonic clock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherPresence {
    pub launcher: Option<i64>,
    /// The last change of the launcher came after this read, the last one to find things as they were
    /// before it; none when no read had.
    pub changed_after: Option<f64>,
    last_read_at: Option<f64>,
    failed_in_a_row: i64,
}

/// A read that takes longer cannot say when what it found was so, and a look made for a trigger tells
/// which side of a change the press was on only when it comes right after the press.
pub const MAXIMUM_LOOK_DELAY: f64 = 0.02;

/// Whether something took longer than that, or nobody can say how long it took.
fn is_slow(from: f64, to: f64) -> bool {
    clock::known(to - from).is_none_or(|took| took > MAXIMUM_LOOK_DELAY)
}

impl LauncherPresence {
    /// Takes the extra read made for a trigger pressed at that time. After a failed or late one nobody can
    /// say whether the press came before the next change or after it, so that change gets no
    /// changed_after. A failed one does not count towards hiding a panel: enough of those in a row stand
    /// for a time only between timed reads.
    pub fn record_look(&mut self, read: LauncherRead, pressed_at: f64, begun_at: f64, ended_at: f64) -> bool {
        if read == LauncherRead::Failed || is_slow(pressed_at, ended_at) {
            self.last_read_at = None;
        }
        read != LauncherRead::Failed && self.record(read, begun_at, None)
    }

    /// Takes one read, begun at that time; true when the launcher changed.
    pub fn record(&mut self, read: LauncherRead, at: f64, ended_at: Option<f64>) -> bool {
        if ended_at.is_some_and(|ended_at| is_slow(at, ended_at)) {
            self.last_read_at = None;
        }
        let before = self.launcher;
        if read == LauncherRead::Failed {
            self.failed_in_a_row += 1;
        } else {
            self.failed_in_a_row = 0;
        }
        match read {
            LauncherRead::Launcher(pid) => self.launcher = Some(pid),
            LauncherRead::Other => self.launcher = None,
            LauncherRead::Failed if self.failed_in_a_row >= 2 => self.launcher = None,
            LauncherRead::Failed => {}
        }
        let has_changed = self.launcher != before;
        if has_changed {
            self.changed_after = self.last_read_at;
        }
        if read != LauncherRead::Failed {
            self.last_read_at = clock::known(at);
        }
        has_changed
    }
}

impl Json for LauncherRead {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind: String = f.need("kind")?;
        match kind.as_str() {
            "launcher" => Ok(LauncherRead::Launcher(f.need("pid")?)),
            "other" => Ok(LauncherRead::Other),
            "failed" => Ok(LauncherRead::Failed),
            _ => Err(ReadError::new(format!("unknown value \"{kind}\"")).within("kind")),
        }
    }
    fn write(&self) -> Value {
        let (kind, pid) = match self {
            LauncherRead::Launcher(pid) => ("launcher", Some(*pid)),
            LauncherRead::Other => ("other", None),
            LauncherRead::Failed => ("failed", None),
        };
        Writer::default().put("kind", &kind.to_owned()).put_some("pid", &pid).done()
    }
}

impl Json for LauncherPresence {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(LauncherPresence {
            launcher: f.maybe("launcher")?,
            changed_after: f.maybe("changedAfter")?,
            last_read_at: f.maybe("lastReadAt")?,
            failed_in_a_row: f.or("failedInARow", 0)?,
        })
    }
    fn write(&self) -> Value {
        Writer::default()
            .put_some("launcher", &self.launcher)
            .put_some("changedAfter", &self.changed_after)
            .put_some("lastReadAt", &self.last_read_at)
            .put("failedInARow", &self.failed_in_a_row)
            .done()
    }
}
