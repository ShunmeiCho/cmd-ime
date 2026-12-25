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
    Before, ask_for_the_front, child_of, close, dialog_of, exists, focused_control, foreground, text_of_control,
    title_of, visible, wait, wait_for, window_titled,
};
use super::{handle, input, registry, say, sink};
use crate::batch::Blocked;
use crate::care::{Front, Held, Purpose, RUN, RunFolder, added_at_the_end, bring_to_front};
use crate::clock::Stamp;
use crate::engine::{Focus, Unread};
use crate::judge::lost_focus;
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

    /// The test documents that Notepad may have kept as tabs.
    pub fn tabs(&self) -> Vec<String> {
        self.folder.tabs()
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

/// What has to be asked before a document is brought forward or gets the shortcut.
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

    /// Brings a test window to the front. The own one, where it is going to be typed in, also tells what it noted
    /// on the way.
    pub fn bring_to_front(&mut self, top: HWND, own: Option<&mut Own>, purpose: Purpose) -> Result<(), Blocked> {
        bring_to_front(&mut OnItsWay { guard: self, top, own }, purpose)
    }

    /// Polls until the closure returns something. It ends early when somebody is at the machine or
    /// this window is no longer in front, if only for a moment.
    pub fn wait_for<T>(
        &mut self,
        top: HWND,
        limit: Duration,
        mut ready: impl FnMut(&Uia) -> Option<T>,
    ) -> Result<Option<T>, Blocked> {
        let found = wait_for(limit, || match self.alone() {
            Ok(()) if foreground() == top => ready(self.uia).map(Ok),
            Ok(()) => Some(Err(Blocked::Focus("another window came to the front".into()))),
            Err(blocked) => Some(Err(blocked)),
        });
        found.transpose()
    }

    /// Waits, and ends early like that.
    pub fn stay(&mut self, top: HWND, time: Duration) -> Result<(), Blocked> {
        self.wait_for(top, time, |_| None::<()>).map(|_| ())
    }
}

/// A test window on its way to the front, and what is asked on the way.
struct OnItsWay<'a, 'g> {
    guard: &'a mut Guard<'g>,
    top: HWND,
    own: Option<&'a mut Own>,
}

impl Front for OnItsWay<'_, '_> {
    fn forget(&mut self) {
        self.lost_it();
    }

    fn lost_it(&mut self) -> bool {
        self.own.as_mut().is_some_and(|own| lost_focus(&own.events()))
    }

    fn in_front(&mut self) -> bool {
        foreground() == self.top
    }

    fn alone(&mut self) -> Result<(), Blocked> {
        self.guard.alone()
    }

    fn nudge(&mut self) {
        input::nudge();
    }

    fn ask(&mut self) {
        ask_for_the_front(self.top);
    }

    fn wait(&mut self, time: Duration) {
        wait(time);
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

/// How a test document is opened, and the class of the window it shows up in.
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
        let mut document = Document::launch(host, role, place, before, guard.uia)?;
        let text = if role == Role::Main { FIRST_TEXT } else { DECOY_TEXT };
        if let Err(blocked) = document.settle(text, guard) {
            if let Err(left) = document.close(guard.uia) {
                say(left);
            }
            return Err(blocked);
        }
        Ok(document)
    }

    pub fn launch(host: &str, role: Role, place: &Place, before: &Before, uia: &Uia) -> Result<Document, String> {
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
            "notepad" => notepad(program, place, &mark, text),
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

        let class = launch.class;
        let top = wait_for(Duration::from_secs(40), || before.new_window(uia, class, &mark)).ok_or_else(|| {
            format!("no window showed the test document; new ones of the class {class}: {}", before.count(class))
        })?;
        let reader = match host {
            "vscode" => Reader::File(file),
            "terminal" => Reader::Sink(file),
            _ => Reader::Element(Pattern::Value, String::new()),
        };
        Ok(Document::new(top, host, role, HWND::default(), &mark, reader))
    }

    /// Waits for the text field to have the focus and remembers which one it is.
    pub fn settle(&mut self, text: &str, guard: &mut Guard) -> Result<(), Blocked> {
        guard.alone()?;
        guard.bring_to_front(self.top, None, Purpose::Typing)?;
        guard.stay(self.top, Duration::from_millis(1500))?;
        if let Reader::Element(..) = self.reader {
            self.reader = guard
                .wait_for(self.top, Duration::from_secs(15), |uia| self.find_text(text, uia))?
                .ok_or_else(|| self.lacks("its text field cannot be read back"))?;
        }
        self.control = focused_control(self.top).ok_or_else(|| self.lacks("no control in its window has the focus"))?;
        self.element =
            Some(self.lasting_field(guard)?.ok_or_else(|| self.lacks("no field in its window keeps the focus"))?);
        if self.role == Role::Main && matches!(self.host.as_str(), "notepad" | "vscode") {
            self.go_to_the_end(guard)?;
            guard.stay(self.top, Duration::from_millis(300))?;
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

    /// The text field of this document, as long as it has the focus.
    fn field(&self, uia: &Uia) -> Option<IUIAutomationElement> {
        uia.focused().filter(|element| self.element.is_some() && runtime_id(element) == self.element)
    }

    /// The focused field, once it has been the same one for a while. Programs that build their
    /// accessibility tree only when they are asked for it replace the first answer.
    fn lasting_field(&self, guard: &mut Guard) -> Result<Option<Vec<i32>>, Blocked> {
        let (mut last, mut since) = (None, Instant::now());
        guard.wait_for(self.top, Duration::from_secs(20), |uia| {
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
        if !self.shows_it(uia) {
            return None;
        }
        let element = self.focused_element(uia)?;
        [Pattern::Value, Pattern::Text].into_iter().find_map(|pattern| {
            let shown = read_element(&element, pattern).ok()?;
            let excess = added_at_the_end(&shown, text, self.role == Role::Decoy)?;
            Some(Reader::Element(pattern, excess))
        })
    }

    /// Where the next key would go. Of a window that is not ours only the handles are recorded. The own
    /// window has a single field, which its handle tells from everything else; in the other programs
    /// one control may hold many fields.
    pub fn focus(&self, uia: &Uia) -> Focus {
        // The other program takes milliseconds to answer, so what can be seen at once is seen after it. While
        // another window is in front, nothing is asked.
        let in_front = foreground() == self.top;
        let field = (in_front && self.element.is_some()).then(|| self.field(uia).is_some());
        let shows_it = in_front && self.shows_it(uia);
        let window = foreground();
        let control = focused_control(window);
        let held =
            Held { window: window == self.top, control: control == Some(self.control), document: shows_it, field };
        let problem = held.problem();
        let number = |hwnd: HWND| format!("0x{:x}", handle(hwnd));
        Focus {
            window: number(window),
            control: control.map_or_else(|| "none".into(), number),
            document: if shows_it { self.mark.clone() } else { "not ours".into() },
            problem: problem.map(str::to_string),
        }
    }

    /// The window shows this document and not another tab. A window of Notepad may hold a document of the user
    /// as well, so its title is compared by the system and never read. The other windows hold only ours.
    fn shows_it(&self, uia: &Uia) -> bool {
        if self.host == "notepad" {
            return uia.is_named(self.top, &self.mark);
        }
        title_of(self.top).contains(&self.mark)
    }

    /// The keys would go into this document.
    fn focused(&self, uia: &Uia) -> Result<(), Blocked> {
        self.focus(uia).problem.map_or(Ok(()), |why| Err(Blocked::Focus(why)))
    }

    /// Ctrl and End, the only shortcut. Like every key, only when nobody is there and this document has the focus.
    fn go_to_the_end(&self, guard: &mut Guard) -> Result<(), Blocked> {
        guard.alone()?;
        self.focused(guard.uia)?;
        // The other program may have taken its time to answer.
        guard.alone()?;
        input::chord(&[LEFT_CONTROL, KEY_END]);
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
    pub fn read(&mut self, uia: &Uia) -> Result<String, Unread> {
        match &mut self.reader {
            Reader::Own(own) => own.read().map_err(Unread::Failed),
            Reader::Edit(control) => {
                text_of_control(*control).ok_or_else(|| Unread::Failed("the window did not answer".into()))
            }
            Reader::File(path) | Reader::Sink(path) => {
                fs::read_to_string(path).map_err(|error| Unread::Failed(error.to_string()))
            }
            Reader::Element(pattern, excess) => {
                let (pattern, excess) = (*pattern, excess.clone());
                let field = self.field(uia).ok_or_else(|| Unread::Focus("another field has the focus".into()))?;
                read_element(&field, pattern)
                    .map(|text| text.strip_suffix(excess.as_str()).map(str::to_string).unwrap_or(text))
                    .map_err(Unread::Failed)
            }
        }
    }

    /// Whether the text is no longer being composed, and what says so. None when the application
    /// does not say.
    pub fn commit(&mut self) -> Result<Option<(bool, &'static str)>, Unread> {
        if let Reader::Own(own) = &mut self.reader {
            return Ok(Some((own.committed(), "composition messages of the own window")));
        }
        Ok(match self.host.as_str() {
            "terminal" => Some((true, "the terminal delivered it to the program")),
            "chromium" => Some((!self.page_composes()?, "composition events of the page")),
            _ => None,
        })
    }

    /// The page shows in its title whether something is being composed.
    fn page_composes(&self) -> Result<bool, Unread> {
        let title = title_of(self.top);
        let shown = title.split_once(&self.mark);
        let (_, state) = shown.ok_or_else(|| Unread::Focus("the window shows another document".into()))?;
        Ok(!state.starts_with("c0"))
    }

    pub fn is_open(&self) -> bool {
        exists(self.top)
    }

    pub fn close(self, uia: &Uia) -> Result<(), String> {
        self.ask_to_close(uia)?;
        self.wait_until_gone(uia)
    }

    /// Asks the window to close, as long as it shows this document. Never by a key: one that closes a tab would
    /// close somebody else's if it went astray.
    pub fn ask_to_close(&self, uia: &Uia) -> Result<(), String> {
        match &self.reader {
            // The own windows go with their processes.
            Reader::Own(_) | Reader::Edit(_) => {}
            Reader::Sink(path) => fs::write(sink::stop_file(path), "").map_err(|error| error.to_string())?,
            Reader::Element(..) | Reader::File(_) => {
                if self.is_open() && self.shows_it(uia) {
                    close(self.top);
                }
            }
        }
        Ok(())
    }

    pub fn wait_until_gone(&self, uia: &Uia) -> Result<(), String> {
        if let Reader::Own(_) | Reader::Edit(_) = self.reader {
            return Ok(());
        }
        let gone = || {
            if self.host == "notepad" && self.is_open() && self.shows_it(uia) {
                // What was typed is in the record; the file goes with the folder.
                let window = dialog_of(self.top).unwrap_or(self.top);
                uia.press_button(window, &DO_NOT_SAVE);
            }
            (!visible(self.top)).then_some(())
        };
        wait_for(Duration::from_secs(8), gone).ok_or_else(|| {
            let shows = if self.shows_it(uia) { "" } else { ", and shows something else than its test document" };
            format!("a test window of {} is still open{shows}", self.host)
        })
    }
}

fn text_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn notepad(program: PathBuf, place: &Place, mark: &str, text: &str) -> std::io::Result<Launch> {
    let folder = place.folder.for_notepad();
    fs::create_dir_all(&folder)?;
    let file = folder.join(format!("{mark}.txt"));
    fs::write(&file, text)?;
    Ok(Launch { program, args: vec![text_arg(&file)], class: NOTEPAD })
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
    Ok(Launch { program, args, class: "Chrome_WidgetWin_1" })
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
