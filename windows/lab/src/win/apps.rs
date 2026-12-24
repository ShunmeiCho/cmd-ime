//! The applications under test. Every document is a new file in a folder of our own, in a window that
//! was not there before, of a program that was not running before. Windows and profiles of the user are
//! never used.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Accessibility::IUIAutomationElement;

use super::own::{CLASS, Own};
use super::session::tool_elevated;
use super::uia::{Pattern, Uia, read as read_element, runtime_id};
use super::watch::Watch;
use super::windows_on_screen::{
    Before, bring_to_front, child_of, close, dialog_of, exists, focused_control, foreground, text_of_control, title_of,
    wait, wait_for, window_titled,
};
use super::{handle, input, registry, sink};
use crate::batch::Blocked;
use crate::care::{Held, RUN, RunFolder};
use crate::clock::Stamp;
use crate::engine::{Depth, Focus};
use crate::protocol::OWN;

/// What the window that takes the focus away contains, before and after.
pub const DECOY_TEXT: &str = "do not touch";
/// What a document starts with, so that reading it back proves it is ours.
const FIRST_TEXT: &str = "lab";

/// The class of the windows of Notepad.
const NOTEPAD: &str = "Notepad";
/// The button of Notepad that gives up what was typed: in its dialog, and inside its window since
/// Windows 11.
const DO_NOT_SAVE: [&str; 2] = ["CommandButton_7", "SecondaryButton"];

const LEFT_CONTROL: u16 = 0x1d;
const KEY_S: u16 = 0x1f;
const KEY_W: u16 = 0x11;
const KEY_END: u16 = 0xe04f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    Decoy,
}

/// A folder for the files and profiles of one run.
pub struct Place {
    folder: RunFolder,
}

impl Place {
    pub fn new() -> Result<Place, String> {
        let name = unique(RUN);
        Ok(Place { folder: RunFolder::create(&std::env::temp_dir(), &name)? })
    }

    /// The folder of the run that started this process.
    pub fn borrow(dir: PathBuf) -> Result<Place, String> {
        Ok(Place { folder: RunFolder::borrow(&std::env::temp_dir(), dir)? })
    }

    pub fn dir(&self) -> &Path {
        self.folder.path()
    }

    /// Browsers and editors go on writing for a moment after their window is gone.
    pub fn remove(&self) -> Result<(), String> {
        wait_for(Duration::from_secs(10), || self.folder.remove().ok())
            .ok_or_else(|| format!("the folder {} could not be deleted", self.name()))
    }

    fn name(&self) -> String {
        self.dir().file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// A name nothing else on the machine has. It never is the beginning of another one.
pub fn unique(kind: &str) -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("{kind}{}-{}-{count}-", Stamp::now().0, std::process::id())
}

/// What the titles of the test documents and of the decoys begin with.
pub const MAIN: &str = "cmdime-a-";
pub const DECOY: &str = "cmdime-b-";

/// What has to be asked before a document is brought forward or gets a shortcut.
pub struct Guard<'a> {
    pub uia: &'a Uia,
    pub watch: &'a mut Watch,
}

impl Guard<'_> {
    /// Nobody is at the machine.
    pub fn alone(&mut self) -> Result<(), Blocked> {
        let why = self.watch.interruption().or_else(|| input::blocked().map(str::to_string));
        why.map_or(Ok(()), |why| Err(Blocked::Human(why)))
    }

    /// Polls until the closure returns something or somebody is at the machine.
    fn wait_for<T>(&mut self, limit: Duration, mut ready: impl FnMut(&Uia) -> Option<T>) -> Result<Option<T>, Blocked> {
        let found = wait_for(limit, || match self.alone() {
            Ok(()) => ready(self.uia).map(Ok),
            Err(blocked) => Some(Err(blocked)),
        });
        found.transpose()
    }
}

enum Reader {
    Own(Box<Own>),
    /// An edit control of another process of this tool.
    Edit(HWND),
    /// A field read through UI Automation, and what that adds after the end of the text.
    Element(Pattern, String),
    /// The file the editor saves.
    File(PathBuf),
    /// The file the program inside the terminal writes.
    Sink(PathBuf),
}

pub struct Document {
    pub top: HWND,
    host: String,
    role: Role,
    control: HWND,
    element: Option<Vec<i32>>,
    /// Part of the window title as long as this document is the one shown.
    mark: String,
    reader: Reader,
}

/// How a test document is opened, and how its window is told from all others.
struct Launch {
    program: PathBuf,
    args: Vec<String>,
    /// The class of its windows, and the program they belong to when that is not the one started.
    class: &'static str,
    owner: Option<&'static str>,
    /// The whole title, where the application lets it be chosen.
    title: Option<String>,
}

impl Launch {
    fn find(&self, mark: &str, before: &Before) -> Option<HWND> {
        let titled = self.title.as_ref().and_then(|title| window_titled(self.class, title));
        titled.or_else(|| before.new_window(self.class, &self.owner(), mark))
    }

    fn owner(&self) -> String {
        let program = || self.program.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.owner.map_or_else(program, str::to_string)
    }
}

impl Document {
    fn new(top: HWND, host: &str, role: Role, control: HWND, mark: &str, reader: Reader) -> Document {
        Document { top, host: host.into(), role, control, element: None, mark: mark.into(), reader }
    }

    pub fn own(title: &str, text: &str, other: Option<(&str, &str)>) -> Result<Document, String> {
        let own = Own::start(title, text, other)?;
        Ok(Document::new(own.top, OWN, Role::Main, own.edit, title, Reader::Own(Box::new(own))))
    }

    /// The second window of a test window process, found by its title.
    pub fn second_own(title: &str) -> Result<Document, String> {
        let top = wait_for(Duration::from_secs(5), || window_titled(CLASS, title))
            .ok_or("the second test window did not show up")?;
        let control = child_of(top).ok_or("the second test window has no text field")?;
        Ok(Document::new(top, OWN, Role::Decoy, control, title, Reader::Edit(control)))
    }

    /// Opens a document in another application. Only windows that came later are looked at.
    pub fn open(
        host: &str,
        role: Role,
        place: &Place,
        before: &Before,
        guard: &mut Guard,
    ) -> Result<Document, Blocked> {
        let mut document = Document::launch(host, role, place, before)?;
        let text = if role == Role::Main { FIRST_TEXT } else { DECOY_TEXT };
        if let Err(blocked) = document.settle(text, guard) {
            if let Err(left) = document.close(guard, false) {
                eprintln!("{left}");
            }
            return Err(blocked);
        }
        Ok(document)
    }

    fn launch(host: &str, role: Role, place: &Place, before: &Before) -> Result<Document, String> {
        // Where a program is found depends on entries and folders the user can write to. Nothing
        // from there is started with more rights than the user has.
        if tool_elevated() {
            return Err("the tool runs elevated and starts no other program".into());
        }
        let program = installed(host).ok_or("not installed")?;
        if host == "notepad" && before.had(NOTEPAD) {
            return Err("Notepad is already running, and its windows are not ours to use".into());
        }
        let mark = unique(if role == Role::Main { MAIN } else { DECOY });
        let text = if role == Role::Main { FIRST_TEXT } else { DECOY_TEXT };
        let file = place.dir().join(format!("{mark}.txt"));
        let launch = match host {
            "notepad" => notepad(program, &file, text),
            "chromium" => chromium(program, place, &mark, text),
            "vscode" => vscode(program, place, &file, text, role),
            "terminal" => terminal(program, place, &mark, &file, role),
            _ => return Err(format!("no application is known as {host}")),
        }
        .map_err(|error| format!("the test document could not be written: {error}"))?;
        Command::new(&launch.program)
            .args(&launch.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("it did not start: {error}"))?;

        let top = wait_for(Duration::from_secs(40), || launch.find(&mark, before)).ok_or_else(|| {
            let (new, ours) = before.count(launch.class, &launch.owner());
            format!(
                "no window showed the test document; new ones of the class {}: {new}, of {}: {ours}",
                launch.class,
                launch.owner()
            )
        })?;
        let reader = match host {
            "vscode" => Reader::File(file),
            "terminal" => Reader::Sink(file),
            _ => Reader::Element(Pattern::Value, String::new()),
        };
        Ok(Document::new(top, host, role, HWND::default(), &mark, reader))
    }

    /// Waits for the text field to have the focus and remembers which one it is.
    fn settle(&mut self, text: &str, guard: &mut Guard) -> Result<(), Blocked> {
        guard.alone()?;
        bring_to_front(self.top).map_err(Blocked::Focus)?;
        wait(Duration::from_millis(1500));
        if let Reader::Element(..) = self.reader {
            self.reader = guard
                .wait_for(Duration::from_secs(15), |uia| self.find_text(text, uia))?
                .ok_or_else(|| self.lacks("its text field cannot be read back"))?;
        }
        self.control = focused_control(self.top).ok_or_else(|| self.lacks("no control in its window has the focus"))?;
        self.element =
            Some(self.lasting_field(guard)?.ok_or_else(|| self.lacks("no field in its window keeps the focus"))?);
        if self.role == Role::Main && matches!(self.host.as_str(), "notepad" | "vscode") {
            self.shortcut(guard, KEY_END)?;
            wait(Duration::from_millis(300));
        }
        self.focused(guard.uia)
    }

    /// An application that is in front and still not usable is at fault itself.
    fn lacks(&self, what: &str) -> Blocked {
        if foreground() == self.top { Blocked::Unavailable(what.into()) } else { Blocked::Focus(what.into()) }
    }

    /// The focused element, when it is in the window of this document.
    fn focused_element(&self, uia: &Uia) -> Option<IUIAutomationElement> {
        uia.focused().filter(|element| uia.window_of(element) == Some(self.top))
    }

    /// The focused field, once it has been the same one for a while. Programs that build their
    /// accessibility tree only when they are asked for it replace the first answer.
    fn lasting_field(&self, guard: &mut Guard) -> Result<Option<Vec<i32>>, Blocked> {
        let (mut last, mut since) = (None, Instant::now());
        guard.wait_for(Duration::from_secs(20), |uia| {
            let now = self.focused_element(uia).and_then(|element| runtime_id(&element));
            if now != last {
                (last, since) = (now, Instant::now());
            }
            last.clone().filter(|_| since.elapsed() >= Duration::from_secs(2))
        })
    }

    /// Which pattern reads the text the file was written with, and what it adds at the end. Nothing is
    /// read before it is clear that the element belongs to this window.
    fn find_text(&self, text: &str, uia: &Uia) -> Option<Reader> {
        if foreground() != self.top || !self.shows_it() {
            return None;
        }
        let element = self.focused_element(uia)?;
        [Pattern::Value, Pattern::Text].into_iter().find_map(|pattern| {
            let whole = read_element(&element, pattern).ok()?;
            let rest = whole.strip_prefix(text)?;
            let only_space = rest.chars().all(|letter| letter.is_whitespace());
            // Somebody may have typed into a decoy by now; that must stay visible.
            let excess = if only_space { rest.to_string() } else { String::new() };
            (only_space || self.role == Role::Decoy).then_some(Reader::Element(pattern, excess))
        })
    }

    /// Where the next key would go. Of a window that is not ours only the handles are recorded. The own
    /// window has a single field, which its handle tells from everything else; in the other programs
    /// one control may hold many fields.
    pub fn focus(&self, uia: &Uia, depth: Depth) -> Focus {
        let window = foreground();
        let control = focused_control(window);
        let shows_it = window == self.top && self.shows_it();
        let held = Held {
            window: window == self.top,
            control: control == Some(self.control),
            document: shows_it,
            field: None,
        };
        let look = depth == Depth::Full && self.element.is_some() && held.problem().is_none();
        let field = || uia.focused().and_then(|element| runtime_id(&element)) == self.element;
        let problem = Held { field: look.then(field), ..held }.problem();
        let number = |hwnd: HWND| format!("0x{:x}", handle(hwnd));
        Focus {
            window: number(window),
            control: control.map_or_else(|| "none".into(), number),
            document: if shows_it { self.mark.clone() } else { "not ours".into() },
            problem: problem.map(str::to_string),
        }
    }

    /// The window shows this document and not another tab.
    fn shows_it(&self) -> bool {
        title_of(self.top).contains(&self.mark)
    }

    /// The keys would go into this document.
    fn focused(&self, uia: &Uia) -> Result<(), Blocked> {
        self.focus(uia, Depth::Full).problem.map_or(Ok(()), |why| Err(Blocked::Focus(why)))
    }

    /// Ctrl and another key. Like every key, only when nobody is there and this document has the focus.
    fn shortcut(&self, guard: &mut Guard, key: u16) -> Result<(), Blocked> {
        guard.alone()?;
        self.focused(guard.uia)?;
        input::chord(&[LEFT_CONTROL, key]);
        Ok(())
    }

    pub fn thread_control(&self) -> HWND {
        self.control
    }

    pub fn own_window(&mut self) -> Option<&mut Own> {
        match &mut self.reader {
            Reader::Own(own) => Some(own),
            _ => None,
        }
    }

    pub fn renew(&mut self) -> Result<(), String> {
        let Reader::Own(own) = &mut self.reader else {
            return Err("only the own window can hand out an untouched field".into());
        };
        own.renew()?;
        self.control = own.edit;
        Ok(())
    }

    /// The whole document.
    pub fn read(&mut self, uia: &Uia) -> Result<String, String> {
        match &mut self.reader {
            Reader::Own(own) => own.read(),
            Reader::Edit(control) => text_of_control(*control).ok_or_else(|| "the window did not answer".into()),
            Reader::File(path) | Reader::Sink(path) => fs::read_to_string(path).map_err(|error| error.to_string()),
            Reader::Element(pattern, excess) => {
                let element = uia.focused().ok_or("nothing has the focus")?;
                if self.element.is_none() || runtime_id(&element) != self.element {
                    return Err("another field has the focus".into());
                }
                let text = read_element(&element, *pattern)?;
                Ok(text.strip_suffix(excess.as_str()).map(str::to_string).unwrap_or(text))
            }
        }
    }

    /// Whether the text is no longer being composed, and what says so. None when the application
    /// does not say.
    pub fn commit(&mut self) -> Option<(bool, &'static str)> {
        if let Reader::Own(own) = &mut self.reader {
            return Some((own.committed(), "composition messages of the own window"));
        }
        match self.host.as_str() {
            "terminal" => Some((true, "the terminal delivered it to the program")),
            "chromium" => Some((self.page_composes() == Some(false), "composition events of the page")),
            _ => None,
        }
    }

    /// The page shows in its title whether something is being composed.
    fn page_composes(&self) -> Option<bool> {
        let title = title_of(self.top);
        let state = title.split_once(&self.mark)?.1;
        if state.starts_with("c0") { Some(false) } else { state.starts_with("c1").then_some(true) }
    }

    pub fn is_open(&self) -> bool {
        exists(self.top)
    }

    /// Asks the window to close, as long as it shows this document. Shortcuts are used in Notepad only,
    /// where a tab would come back otherwise, and only after a run that nothing disturbed.
    pub fn close(self, guard: &mut Guard, undisturbed: bool) -> Result<(), String> {
        if let Reader::Own(_) | Reader::Edit(_) = self.reader {
            return Ok(());
        }
        if let Reader::Sink(path) = &self.reader {
            fs::write(sink::stop_file(path), "").map_err(|error| error.to_string())?;
            return self.wait_until_gone(guard.uia);
        }
        let saved = if undisturbed && self.host == "notepad" && self.role == Role::Main {
            self.save_and_close(guard)
        } else {
            Ok(())
        };
        if self.is_open() && self.shows_it() {
            close(self.top);
        }
        self.wait_until_gone(guard.uia).map_err(|left| match saved {
            Ok(()) => left,
            Err(why) => format!("{left}: {why}"),
        })
    }

    fn save_and_close(&self, guard: &mut Guard) -> Result<(), Blocked> {
        guard.alone()?;
        bring_to_front(self.top).map_err(Blocked::Focus)?;
        wait(Duration::from_millis(300));
        for key in [KEY_S, KEY_W] {
            self.shortcut(guard, key)?;
            wait(Duration::from_millis(700));
        }
        Ok(())
    }

    fn wait_until_gone(&self, uia: &Uia) -> Result<(), String> {
        let gone = || {
            let gone = !self.is_open() || !self.shows_it();
            if !gone && self.host == "notepad" {
                // What was typed is in the record; the file goes with the folder.
                let window = dialog_of(self.top).unwrap_or(self.top);
                uia.press_button(window, &DO_NOT_SAVE);
            }
            gone.then_some(())
        };
        wait_for(Duration::from_secs(8), gone).ok_or_else(|| format!("a test window of {} is still open", self.host))
    }
}

fn text_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn notepad(program: PathBuf, file: &Path, text: &str) -> std::io::Result<Launch> {
    fs::write(file, text)?;
    Ok(Launch { program, args: vec![text_arg(file)], class: NOTEPAD, owner: None, title: None })
}

/// The page keeps the state of the composition in its title, right after the mark.
fn chromium(program: PathBuf, place: &Place, mark: &str, text: &str) -> std::io::Result<Launch> {
    let page = place.dir().join(format!("{mark}.html"));
    let html = format!(
        r#"<!doctype html><meta charset="utf-8"><title>{mark}c0</title>
<textarea autofocus autocomplete="off" autocorrect="off" spellcheck="false" writingsuggestions="false"
 style="width:90%;height:80vh">{text}</textarea>
<script>
const field = document.querySelector("textarea");
const say = composing => {{ document.title = "{mark}" + (composing ? "c1" : "c0"); }};
field.addEventListener("compositionstart", () => say(true));
field.addEventListener("compositionend", () => say(false));
field.focus();
field.setSelectionRange(field.value.length, field.value.length);
</script>"#
    );
    fs::write(&page, html)?;
    let args = vec![
        format!("--user-data-dir={}", text_arg(&place.dir().join("browser"))),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        "--disable-sync".into(),
        "--force-renderer-accessibility".into(),
        format!("file:///{}", text_arg(&page).replace('\\', "/")),
    ];
    Ok(Launch { program, args, class: "Chrome_WidgetWin_1", owner: None, title: None })
}

/// Read back from the file, which the editor saves a moment after every change.
fn vscode(program: PathBuf, place: &Place, file: &Path, text: &str, role: Role) -> std::io::Result<Launch> {
    fs::write(file, text)?;
    let profile = place.dir().join("editor");
    let settings = json!({
        "window.title": "${activeEditorShort}",
        "files.autoSave": "afterDelay",
        "files.autoSaveDelay": 50,
        "files.hotExit": "off",
        "files.insertFinalNewline": false,
        "files.trimTrailingWhitespace": false,
        "editor.accessibilitySupport": "off",
        "editor.quickSuggestions": false,
        "editor.suggestOnTriggerCharacters": false,
        "editor.wordBasedSuggestions": "off",
        "editor.inlineSuggest.enabled": false,
        "editor.autoIndent": "none",
        "editor.formatOnType": false,
        "chat.disableAIFeatures": true,
        "security.workspace.trust.enabled": false,
        "workbench.startupEditor": "none",
        "workbench.enableExperiments": false,
        "telemetry.telemetryLevel": "off",
        "update.mode": "none"
    });
    fs::create_dir_all(profile.join("User"))?;
    fs::write(profile.join("User").join("settings.json"), settings.to_string())?;
    let args = vec![
        format!("--user-data-dir={}", text_arg(&profile)),
        format!("--extensions-dir={}", text_arg(&place.dir().join("extensions"))),
        "--disable-extensions".into(),
        "--skip-welcome".into(),
        "--skip-release-notes".into(),
        "--force-renderer-accessibility".into(),
        if role == Role::Main { "--new-window" } else { "--reuse-window" }.into(),
        text_arg(file),
    ];
    let title = file.file_name().map(|name| name.to_string_lossy().into_owned());
    Ok(Launch { program, args, class: "Chrome_WidgetWin_1", owner: None, title })
}

/// Runs this tool inside the terminal; it stores what the terminal hands to it.
fn terminal(program: PathBuf, place: &Place, mark: &str, file: &Path, role: Role) -> std::io::Result<Launch> {
    fs::write(file, if role == Role::Main { "" } else { DECOY_TEXT })?;
    let lab = std::env::current_exe()?;
    let args = ["-w", &place.name(), "new-tab", "--title", mark, "--suppressApplicationTitle"]
        .map(str::to_string)
        .into_iter()
        .chain([text_arg(&lab), "sink".into(), text_arg(file)])
        .collect();
    let (owner, title) = (Some("WindowsTerminal.exe"), Some(mark.to_string()));
    Ok(Launch { program, args, class: "CASCADIA_HOSTING_WINDOW_CLASS", owner, title })
}

/// The program of a host, when it is on the machine.
pub fn installed(host: &str) -> Option<PathBuf> {
    let under = |variable: &str, rest: &str| std::env::var_os(variable).map(|base| PathBuf::from(base).join(rest));
    // An execution alias cannot be opened, only looked at.
    let present = |path: &PathBuf| path.symlink_metadata().is_ok();
    match host {
        OWN => std::env::current_exe().ok(),
        "notepad" => under("SystemRoot", r"System32\notepad.exe").filter(present),
        "chromium" => ["msedge.exe", "chrome.exe"].into_iter().find_map(app_path).filter(present),
        "vscode" => [
            under("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
            under("ProgramFiles", r"Microsoft VS Code\Code.exe"),
        ]
        .into_iter()
        .flatten()
        .find(present),
        "terminal" => under("LOCALAPPDATA", r"Microsoft\WindowsApps\wt.exe").filter(present),
        _ => None,
    }
}

fn app_path(program: &str) -> Option<PathBuf> {
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{program}");
    // The entry only an administrator can change comes first.
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .find_map(|root| registry::text(root, &key, ""))
        .map(|path| PathBuf::from(path.trim_matches('"')))
}
