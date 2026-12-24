//! The applications under test. Every document is a new file in a folder of our own, in a window that
//! was not there before. Windows and profiles of the user are never used.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

use super::own::{CLASS, Own};
use super::session::tool_elevated;
use super::uia::{Pattern, Uia, read as read_element, runtime_id};
use super::windows_on_screen::{
    bring_to_front, child_of, class_of, close, exists, focused_control, foreground, text_of_control, title_of,
    visible_windows, wait, wait_for,
};
use super::{handle, input, registry, sink};
use crate::clock::Stamp;
use crate::engine::{Depth, Focus};
use crate::protocol::OWN;

/// What the window that takes the focus away contains, before and after.
pub const DECOY_TEXT: &str = "do not touch";
/// What a document starts with, so that reading it back proves it is ours.
const FIRST_TEXT: &str = "lab";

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
    pub dir: PathBuf,
}

impl Place {
    pub fn new() -> Result<Place, String> {
        let dir = std::env::temp_dir().join(unique("run"));
        fs::create_dir_all(&dir).map_err(|error| format!("no folder for the test documents: {error}"))?;
        Ok(Place { dir })
    }

    /// Browsers and editors go on writing for a moment after their window is gone.
    pub fn remove(&self) {
        let _ = wait_for(Duration::from_secs(10), || fs::remove_dir_all(&self.dir).ok());
    }

    fn name(&self) -> String {
        self.dir.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// A name nothing else on the machine has. It never is the beginning of another one.
pub fn unique(kind: &str) -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("cmdime-{kind}-{}-{}-{count}-", Stamp::now().0, std::process::id())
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

/// The program and its arguments, and the class of its windows.
struct Launch {
    program: PathBuf,
    args: Vec<String>,
    class: &'static str,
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
        let shown = || visible_windows().into_iter().find(|top| class_of(*top) == CLASS && title_of(*top) == title);
        let top = wait_for(Duration::from_secs(5), shown).ok_or("the second test window did not show up")?;
        let control = child_of(top).ok_or("the second test window has no text field")?;
        Ok(Document::new(top, OWN, Role::Decoy, control, title, Reader::Edit(control)))
    }

    /// Opens a document in another application. Only windows that were not there before are looked at.
    pub fn open(host: &str, role: Role, place: &Place, before: &[HWND], uia: &Uia) -> Result<Document, String> {
        // Where a program is found depends on entries and folders the user can write to. Nothing
        // from there is started with more rights than the user has.
        if tool_elevated() {
            return Err("the tool runs elevated and starts no other program".into());
        }
        let program = installed(host).ok_or("not installed")?;
        if host == "notepad" && before.iter().any(|top| class_of(*top) == "Notepad") {
            return Err("Notepad is already running, and its windows are not ours to use".into());
        }
        let mark = unique(if role == Role::Main { "a" } else { "b" });
        let text = if role == Role::Main { FIRST_TEXT } else { DECOY_TEXT };
        let file = place.dir.join(format!("{mark}.txt"));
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

        let shown = || {
            let new = visible_windows().into_iter().filter(|top| !before.contains(top));
            new.filter(|top| class_of(*top) == launch.class).find(|top| title_of(*top).contains(&mark))
        };
        let top = wait_for(Duration::from_secs(40), shown).ok_or_else(|| {
            let new = visible_windows().into_iter().filter(|top| !before.contains(top));
            let classes = new.map(class_of).collect::<Vec<_>>().join(", ");
            format!("no {} window showed the test document; new windows: [{classes}]", launch.class)
        })?;
        let reader = match host {
            "vscode" => Reader::File(file),
            "terminal" => Reader::Sink(file),
            _ => Reader::Element(Pattern::Value, String::new()),
        };
        let mut document = Document::new(top, host, role, HWND::default(), &mark, reader);
        if let Err(why) = document.settle(text, uia) {
            // Nothing was typed into it, so nothing asks whether to save.
            document.close(uia, false).map_err(|left| format!("{why}; {left}"))?;
            return Err(why);
        }
        Ok(document)
    }

    /// Waits for the text field to have the focus and remembers which one it is.
    fn settle(&mut self, text: &str, uia: &Uia) -> Result<(), String> {
        bring_to_front(self.top)?;
        wait(Duration::from_millis(1500));
        if let Reader::Element(..) = self.reader {
            self.reader = wait_for(Duration::from_secs(15), || self.find_text(text, uia))
                .ok_or("its text field cannot be read back")?;
        }
        self.control = focused_control(self.top).ok_or("no control in its window has the focus")?;
        if self.role == Role::Main && matches!(self.host.as_str(), "notepad" | "vscode") {
            self.focused(uia, Depth::Quick)?;
            input::chord(&[LEFT_CONTROL, KEY_END]);
            wait(Duration::from_millis(300));
        }
        self.element = Some(lasting_field(uia).ok_or("no field in its window keeps the focus")?);
        self.focused(uia, Depth::Full)
    }

    /// Which pattern reads the text the file was written with, and what it adds at the end.
    fn find_text(&self, text: &str, uia: &Uia) -> Option<Reader> {
        if foreground() != self.top || !self.shows_it() {
            return None;
        }
        let element = uia.focused()?;
        [Pattern::Value, Pattern::Text].into_iter().find_map(|pattern| {
            let whole = read_element(&element, pattern).ok()?;
            let rest = whole.strip_prefix(text)?;
            let only_space = rest.chars().all(|letter| letter.is_whitespace());
            // Somebody may have typed into a decoy by now; that must stay visible.
            let excess = if only_space { rest.to_string() } else { String::new() };
            (only_space || self.role == Role::Decoy).then_some(Reader::Element(pattern, excess))
        })
    }

    /// Where the next key would go. Of a window that is not ours only the handles are recorded.
    pub fn focus(&self, uia: &Uia, depth: Depth) -> Focus {
        let window = foreground();
        let control = focused_control(window);
        let is_ours = window == self.top;
        let shows_it = is_ours && self.shows_it();
        let another_field = || depth == Depth::Full && self.element.is_some() && focused_field(uia) != self.element;
        let problem = if !is_ours {
            Some("another window is in front")
        } else if control != Some(self.control) {
            Some("another control has the focus")
        } else if !shows_it {
            Some("the window shows another document")
        } else {
            another_field().then_some("another field has the focus")
        };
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
    fn focused(&self, uia: &Uia, depth: Depth) -> Result<(), String> {
        self.focus(uia, depth).problem.map_or(Ok(()), Err)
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
                if runtime_id(&element) != self.element {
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

    /// Closes the document, and the window when it is ours. With typing, the shortcuts of the
    /// application are used, so that nothing asks whether to save; without, somebody is at the
    /// machine and only a request to close is sent.
    pub fn close(self, uia: &Uia, typing: bool) -> Result<(), String> {
        if let Reader::Own(_) | Reader::Edit(_) = self.reader {
            return Ok(());
        }
        if let Reader::Sink(path) = &self.reader {
            fs::write(sink::stop_file(path), "").map_err(|error| error.to_string())?;
            return self.wait_until_gone();
        }
        let typed = if typing { self.close_by_keys(uia) } else { Ok(()) };
        if self.is_open() && (self.role == Role::Main || self.shows_it()) {
            close(self.top);
        }
        match (self.wait_until_gone(), typed) {
            (Err(left), Err(why)) => Err(format!("{left}: {why}")),
            (gone, _) => gone,
        }
    }

    fn close_by_keys(&self, uia: &Uia) -> Result<(), String> {
        bring_to_front(self.top)?;
        wait(Duration::from_millis(300));
        let save = (self.host == "notepad").then_some(KEY_S);
        for key in save.into_iter().chain(Some(KEY_W)) {
            self.focused(uia, Depth::Full)?;
            input::chord(&[LEFT_CONTROL, key]);
            wait(Duration::from_millis(700));
        }
        Ok(())
    }

    fn wait_until_gone(&self) -> Result<(), String> {
        let gone = || (!self.is_open() || !self.shows_it()).then_some(());
        wait_for(Duration::from_secs(8), gone).ok_or_else(|| format!("the test window of {} is still open", self.host))
    }
}

fn focused_field(uia: &Uia) -> Option<Vec<i32>> {
    runtime_id(&uia.focused()?)
}

/// The focused field, once it has been the same one for a while. Programs that build their
/// accessibility tree only when they are asked for it replace the first answer.
fn lasting_field(uia: &Uia) -> Option<Vec<i32>> {
    let until = Instant::now() + Duration::from_secs(20);
    let (mut last, mut since) = (focused_field(uia), Instant::now());
    while Instant::now() < until {
        if last.is_some() && since.elapsed() >= Duration::from_secs(2) {
            return last;
        }
        wait(Duration::from_millis(200));
        let now = focused_field(uia);
        if now != last {
            (last, since) = (now, Instant::now());
        }
    }
    None
}

fn text_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn notepad(program: PathBuf, file: &Path, text: &str) -> std::io::Result<Launch> {
    fs::write(file, text)?;
    Ok(Launch { program, args: vec![text_arg(file)], class: "Notepad" })
}

/// The page keeps the state of the composition in its title, right after the mark.
fn chromium(program: PathBuf, place: &Place, mark: &str, text: &str) -> std::io::Result<Launch> {
    let page = place.dir.join(format!("{mark}.html"));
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
        format!("--user-data-dir={}", text_arg(&place.dir.join("browser"))),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        "--disable-sync".into(),
        "--force-renderer-accessibility".into(),
        format!("file:///{}", text_arg(&page).replace('\\', "/")),
    ];
    Ok(Launch { program, args, class: "Chrome_WidgetWin_1" })
}

/// Read back from the file, which the editor saves a moment after every change.
fn vscode(program: PathBuf, place: &Place, file: &Path, text: &str, role: Role) -> std::io::Result<Launch> {
    fs::write(file, text)?;
    let profile = place.dir.join("editor");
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
        format!("--extensions-dir={}", text_arg(&place.dir.join("extensions"))),
        "--disable-extensions".into(),
        "--skip-welcome".into(),
        "--skip-release-notes".into(),
        "--force-renderer-accessibility".into(),
        if role == Role::Main { "--new-window" } else { "--reuse-window" }.into(),
        text_arg(file),
    ];
    Ok(Launch { program, args, class: "Chrome_WidgetWin_1" })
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
    Ok(Launch { program, args, class: "CASCADIA_HOSTING_WINDOW_CLASS" })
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
