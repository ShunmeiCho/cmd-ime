//! The browsers, launchers and terminals CmdIME knows, by bundle id. These lists are macOS data; a
//! Windows build matches executable names with lists of its own.

use crate::json_choice;
use crate::text;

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
/// read does not end a panel that is showing; a second in a row does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherPresence {
    pub launcher: Option<i64>,
    pub failed_in_a_row: i64,
}

impl LauncherPresence {
    /// Takes one read; true when the launcher changed.
    pub fn record(&mut self, read: LauncherRead) -> bool {
        let before = self.launcher;
        match read {
            LauncherRead::Launcher(pid) => {
                self.failed_in_a_row = 0;
                self.launcher = Some(pid);
            }
            LauncherRead::Other => {
                self.failed_in_a_row = 0;
                self.launcher = None;
            }
            LauncherRead::Failed => {
                self.failed_in_a_row += 1;
                if self.failed_in_a_row >= 2 {
                    self.launcher = None;
                }
            }
        }
        self.launcher != before
    }
}
