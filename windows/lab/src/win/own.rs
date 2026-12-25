//! The tool's own test window: a separate process with one plain edit control, because a switch made
//! by the process that owns the focused window would prove nothing about a background program.
//!
//! The process answers one JSON request per line on its standard input.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Instant;

use serde_json::{Value, json};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Input::Ime::{
    GCS_COMPSTR, GCS_RESULTSTR, HIMC, IME_CMODE_KATAKANA, IME_CMODE_NATIVE, IME_COMPOSITION_STRING,
    IME_CONVERSION_MODE, IME_SENTENCE_MODE, ImmGetCompositionStringW, ImmGetContext, ImmGetConversionStatus,
    ImmGetOpenStatus, ImmReleaseContext, ImmSetConversionStatus, ImmSetOpenStatus,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{HKL, SetFocus};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::TextServices::{
    CLSID_TF_ThreadMgr, GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION, GUID_COMPARTMENT_KEYBOARD_OPENCLOSE,
    ITfCompartmentMgr,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, GetClientRect,
    GetWindowTextLengthW, GetWindowTextW, MoveWindow, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SendMessageW,
    ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CHAR, WM_DESTROY, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION, WM_INPUTLANGCHANGE, WM_INPUTLANGCHANGEREQUEST, WM_KEYDOWN, WM_KILLFOCUS, WM_SETFOCUS,
    WM_SIZE, WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

use super::sources::{Sources, hkl_text, layout_of};
use super::windows_on_screen::child_of;
use super::{handle, run_messages, start_com, wide, window};
use crate::model::{FOCUS_LOST, Reading, reading};

pub const CLASS: &str = "CmdImeLabWindow";
const REQUEST: u32 = WM_APP + 1;
const EM_SETLIMITTEXT: u32 = 0x00c5;

struct Request {
    question: Value,
    answer: Value,
}

struct Ui {
    top: HWND,
    edit: HWND,
    sources: Option<Sources>,
    compartments: Option<ITfCompartmentMgr>,
    composing: bool,
    log: Vec<Value>,
    since: Instant,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

/// Runs the borrow only when nothing else holds it: Windows calls the window procedure again from
/// inside many functions.
fn with_ui<T>(action: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|ui| ui.try_borrow_mut().ok()?.as_mut().map(action))
}

fn note(event: Value) {
    with_ui(|ui| {
        let mut event = event;
        event["at_us"] = json!(ui.since.elapsed().as_micros() as u64);
        ui.log.push(event);
    });
}

/// The process: "lab window <title> <text> [<title> <text>]". The second window is there to take the
/// focus away inside the same program.
pub fn serve(title: &str, text: &str, other: Option<(&str, &str)>) -> Result<(), String> {
    start_com()?;
    let (top, edit) = create_window(title, text)?;
    if let Some((title, text)) = other {
        create_window(title, text)?;
    }
    // SAFETY: COM was initialised; the thread manager implements the compartment interface.
    let compartments = unsafe { CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER) }.ok();
    UI.with(|ui| {
        *ui.borrow_mut() = Some(Ui {
            top,
            edit,
            sources: Sources::open().ok(),
            compartments,
            composing: false,
            log: Vec::new(),
            since: Instant::now(),
        });
    });

    let address = handle(top);
    std::thread::spawn(move || answer_requests(address));
    run_messages();
    Ok(())
}

fn create_window(title: &str, text: &str) -> Result<(HWND, HWND), String> {
    let name = wide(CLASS);
    let title = wide(title);
    // SAFETY: the strings outlive the calls that read them; the procedures match their types.
    let top = unsafe {
        let module = GetModuleHandleW(None).map_err(|error| error.to_string())?;
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(top_procedure),
            hInstance: instance,
            lpszClassName: PCWSTR(name.as_ptr()),
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
            ..WNDCLASSW::default()
        };
        // Fails for the second window, whose class is there already.
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            120,
            120,
            760,
            420,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|error| error.to_string())?
    };
    let edit = create_edit(top, text)?;
    // SAFETY: the window exists.
    let _ = unsafe { ShowWindow(top, SW_SHOWNOACTIVATE) };
    Ok((top, edit))
}

/// Every request is answered on the thread of the window, whose input state is asked about.
fn answer_requests(top: u64) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let question = serde_json::from_str(&line).unwrap_or(Value::Null);
        let mut request = Request { question, answer: Value::Null };
        let pointer = LPARAM(&raw mut request as isize);
        // SAFETY: SendMessageW returns only after the window handled the request.
        unsafe { SendMessageW(window(top), REQUEST, None, Some(pointer)) };
        let mut out = std::io::stdout().lock();
        if writeln!(out, "{}", request.answer).and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    // The controlling process is gone.
    std::process::exit(0);
}

fn create_edit(top: HWND, text: &str) -> Result<HWND, String> {
    let text = wide(&text.replace('\n', "\r\n"));
    let style = WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32);
    let mut area = RECT::default();
    // SAFETY: top exists; text outlives the call.
    unsafe {
        let _ = GetClientRect(top, &mut area);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            PCWSTR(text.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | style,
            0,
            0,
            area.right,
            area.bottom,
            Some(top),
            None,
            None,
            None,
        )
        .map_err(|error| error.to_string())?;
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(0)), Some(LPARAM(0)));
        let _ = SetWindowSubclass(edit, Some(edit_procedure), 1, 0);
        Ok(edit)
    }
}

unsafe extern "system" fn top_procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: REQUEST is only sent by answer_requests, with a pointer to a live Request.
    unsafe {
        match message {
            REQUEST => {
                let request = &mut *(lparam.0 as *mut Request);
                request.answer = answer(&request.question);
                LRESULT(0)
            }
            WM_SETFOCUS => {
                if let Some(edit) = child_of(hwnd) {
                    let _ = SetFocus(Some(edit));
                }
                LRESULT(0)
            }
            WM_SIZE => {
                let (width, height) = (lparam.0 & 0xffff, (lparam.0 >> 16) & 0xffff);
                if let Some(edit) = child_of(hwnd) {
                    let _ = MoveWindow(edit, 0, 0, width as i32, height as i32, true);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

unsafe extern "system" fn edit_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let hkl = || layout_of(0).map(hkl_text);
    match message {
        WM_IME_STARTCOMPOSITION => {
            with_ui(|ui| ui.composing = true);
            note(json!({"kind": "composition_start"}));
        }
        WM_IME_COMPOSITION => {
            let flags = lparam.0 as u32;
            let part =
                |which: IME_COMPOSITION_STRING| (flags & which.0 != 0).then(|| composition_text(hwnd, which)).flatten();
            note(json!({"kind": "composition", "preedit": part(GCS_COMPSTR), "result": part(GCS_RESULTSTR)}));
        }
        WM_IME_ENDCOMPOSITION => {
            with_ui(|ui| ui.composing = false);
            note(json!({"kind": "composition_end"}));
        }
        WM_INPUTLANGCHANGEREQUEST => {
            note(json!({"kind": "layout_request", "hkl": hkl_text(HKL(lparam.0 as *mut _))}));
        }
        WM_INPUTLANGCHANGE => {
            note(json!({"kind": "layout_changed", "hkl": hkl_text(HKL(lparam.0 as *mut _))}));
        }
        WM_KEYDOWN => note(json!({"kind": "key", "vk": format!("0x{:02x}", wparam.0), "hkl": hkl()})),
        WM_CHAR => note(json!({"kind": "char", "code": format!("0x{:04x}", wparam.0)})),
        WM_KILLFOCUS => note(json!({"kind": FOCUS_LOST})),
        WM_SETFOCUS => note(json!({"kind": "focus_gained"})),
        _ => {}
    }
    // SAFETY: passes on what it was given.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// Runs the action with the input context of the control, when it has one.
fn with_context<T>(edit: HWND, action: impl FnOnce(HIMC) -> T) -> Option<T> {
    // SAFETY: the context is released after its last use.
    unsafe {
        let context = ImmGetContext(edit);
        if context.0.is_null() {
            return None;
        }
        let result = action(context);
        let _ = ImmReleaseContext(edit, context);
        Some(result)
    }
}

fn composition_text(edit: HWND, which: IME_COMPOSITION_STRING) -> Option<String> {
    // SAFETY: the second call gets a buffer of the size the first asked for.
    with_context(edit, |context| unsafe {
        let bytes = ImmGetCompositionStringW(context, which, None, 0).max(0) as usize;
        let mut buffer = vec![0u16; bytes / 2];
        ImmGetCompositionStringW(context, which, Some(buffer.as_mut_ptr().cast()), bytes as u32);
        String::from_utf16_lossy(&buffer)
    })
}

fn answer(question: &Value) -> Value {
    let Some((top, edit)) = with_ui(|ui| (ui.top, ui.edit)) else { return json!({"error": "not ready"}) };
    match question["ask"].as_str() {
        Some("where") => json!({"top": handle(top), "edit": handle(edit)}),
        Some("read") => json!({"text": edit_text(edit)}),
        Some("state") => state(edit),
        Some("composing") => {
            let left = composition_text(edit, GCS_COMPSTR).unwrap_or_default();
            json!({"composing": with_ui(|ui| ui.composing), "preedit": left})
        }
        Some("events") => json!({"events": with_ui(|ui| std::mem::take(&mut ui.log))}),
        Some("renew") => renew(top, edit),
        Some("set_mode") => set_mode(edit, &question["mode"]),
        Some("native_mode") => native_mode(edit),
        Some("quit") => {
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { DestroyWindow(top) };
            json!({})
        }
        _ => json!({"error": "unknown question"}),
    }
}

fn edit_text(edit: HWND) -> String {
    // SAFETY: the buffer's length goes with it.
    unsafe {
        let length = GetWindowTextLengthW(edit).max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        let read = GetWindowTextW(edit, &mut buffer).max(0) as usize;
        String::from_utf16_lossy(&buffer[..read])
    }
}

fn renew(top: HWND, old: HWND) -> Value {
    let noted = with_ui(|ui| ui.log.len()).unwrap_or_default();
    // SAFETY: both windows belong to this thread.
    let _ = unsafe { DestroyWindow(old) };
    match create_edit(top, "") {
        Ok(edit) => {
            with_ui(|ui| {
                ui.edit = edit;
                ui.composing = false;
            });
            // SAFETY: the control was just created.
            let _ = unsafe { SetFocus(Some(edit)) };
            // The focus went from the old control to the new one, not away.
            with_ui(|ui| ui.log.truncate(noted));
            json!({"top": handle(top), "edit": handle(edit)})
        }
        Err(error) => json!({"error": error}),
    }
}

/// The input state of this window's thread, read from inside it.
fn state(edit: HWND) -> Value {
    let tsf = with_ui(|ui| ui.sources.as_ref().and_then(Sources::active)).flatten();
    let compartment = |id| {
        with_ui(|ui| {
            let manager = ui.compartments.as_ref()?;
            // SAFETY: id refers to a constant.
            let value = unsafe { manager.GetCompartment(id).and_then(|compartment| compartment.GetValue()) }.ok()?;
            i32::try_from(&value).ok()
        })
        .flatten()
    };
    let mode = internal_mode(edit);
    json!({
        "state": reading(
            layout_of(0).map(hkl_text),
            tsf,
            mode.map(|(open, conversion, _)| mode_text(open, conversion)),
        ),
        "numbers": {
            "open": mode.map(|mode| mode.0),
            "conversion": mode.map(|mode| mode.1),
            "sentence": mode.map(|mode| mode.2),
            "openclose_compartment": compartment(&GUID_COMPARTMENT_KEYBOARD_OPENCLOSE),
            "conversion_compartment": compartment(&GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION),
        },
    })
}

/// Open status, conversion mode and sentence mode of the input method.
fn internal_mode(edit: HWND) -> Option<(bool, u32, u32)> {
    let mut conversion = IME_CONVERSION_MODE(0);
    let mut sentence = IME_SENTENCE_MODE(0);
    // SAFETY: both values are valid for writes.
    let read = with_context(edit, |context| unsafe {
        let open = ImmGetOpenStatus(context).as_bool();
        ImmGetConversionStatus(context, Some(&mut conversion), Some(&mut sentence)).as_bool().then_some(open)
    });
    read.flatten().map(|open| (open, conversion.0, sentence.0))
}

fn mode_text(open: bool, conversion: u32) -> String {
    if !open {
        return "closed".into();
    }
    if conversion & IME_CMODE_NATIVE.0 == 0 {
        return "open,latin".into();
    }
    let katakana = conversion & IME_CMODE_KATAKANA.0 != 0;
    if katakana { "open,native,katakana".into() } else { "open,native".into() }
}

fn set_mode(edit: HWND, mode: &Value) -> Value {
    let number = |key: &str| mode[key].as_u64().map(|value| value as u32);
    match (mode["open"].as_bool(), number("conversion"), number("sentence")) {
        (Some(open), Some(conversion), Some(sentence)) => put_mode(edit, open, conversion, sentence),
        _ => json!({"error": "incomplete mode"}),
    }
}

/// Some input methods start out closed or in their internal latin mode.
fn native_mode(edit: HWND) -> Value {
    match internal_mode(edit) {
        Some((_, conversion, sentence)) => {
            put_mode(edit, true, (conversion | IME_CMODE_NATIVE.0) & !IME_CMODE_KATAKANA.0, sentence)
        }
        None => json!({"error": "the mode cannot be read"}),
    }
}

fn put_mode(edit: HWND, open: bool, conversion: u32, sentence: u32) -> Value {
    // SAFETY: values only.
    let done = with_context(edit, |context| unsafe {
        let opened = ImmSetOpenStatus(context, open).as_bool();
        let set = ImmSetConversionStatus(context, IME_CONVERSION_MODE(conversion), IME_SENTENCE_MODE(sentence));
        opened && set.as_bool()
    });
    done.map_or_else(|| json!({"error": "no input context"}), |done| json!({"done": done}))
}

/// The other end: starts the window process and asks it.
pub struct Own {
    child: Child,
    requests: ChildStdin,
    answers: BufReader<ChildStdout>,
    pub top: HWND,
    pub edit: HWND,
}

impl Own {
    pub fn start(title: &str, text: &str, other: Option<(&str, &str)>) -> Result<Own, String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let mut child = Command::new(exe)
            .args(["window", title, text])
            .args(other.into_iter().flat_map(|(title, text)| [title, text]))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(|error| format!("the test window did not start: {error}"))?;
        let (Some(requests), Some(answers)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("the test window has no pipes".into());
        };
        let answers = BufReader::new(answers);
        let mut own = Own { child, requests, answers, top: HWND::default(), edit: HWND::default() };
        let place = own.ask(json!({"ask": "where"}))?;
        own.moved(&place)?;
        Ok(own)
    }

    fn moved(&mut self, place: &Value) -> Result<(), String> {
        let (Some(top), Some(edit)) = (place["top"].as_u64(), place["edit"].as_u64()) else {
            return Err("the test window gave no handles".into());
        };
        (self.top, self.edit) = (window(top), window(edit));
        Ok(())
    }

    fn ask(&mut self, question: Value) -> Result<Value, String> {
        // In one piece: the pipe is not buffered, and this happens between the switch and the first key.
        let line = format!("{question}\n");
        self.requests
            .write_all(line.as_bytes())
            .and_then(|()| self.requests.flush())
            .map_err(|error| format!("the test window is gone: {error}"))?;
        let mut line = String::new();
        self.answers.read_line(&mut line).map_err(|error| error.to_string())?;
        let answer: Value = serde_json::from_str(&line).map_err(|_| "the test window is gone".to_string())?;
        match answer["error"].as_str() {
            Some(error) => Err(error.into()),
            None => Ok(answer),
        }
    }

    pub fn read(&mut self) -> Result<String, String> {
        let answer = self.ask(json!({"ask": "read"}))?;
        answer["text"].as_str().map(str::to_string).ok_or_else(|| "no text".into())
    }

    /// The state, and the numbers its mode was made of.
    pub fn state(&mut self) -> Result<(Reading, Value), String> {
        let mut answer = self.ask(json!({"ask": "state"}))?;
        let state = serde_json::from_value(answer["state"].take()).map_err(|error| error.to_string())?;
        Ok((state, answer["numbers"].take()))
    }

    /// Nothing is being composed any more.
    pub fn committed(&mut self) -> bool {
        let answer = self.ask(json!({"ask": "composing"}));
        answer.is_ok_and(|answer| answer["composing"] == false && answer["preedit"] == "")
    }

    /// What the control received since the last time.
    pub fn events(&mut self) -> Vec<Value> {
        let answer = self.ask(json!({"ask": "events"})).unwrap_or_default();
        answer["events"].as_array().cloned().unwrap_or_default()
    }

    /// Puts the input method into a mode that was read before. The next reading says whether it did.
    pub fn set_mode(&mut self, numbers: &Value) -> Result<(), String> {
        self.ask(json!({"ask": "set_mode", "mode": numbers})).map(|_| ())
    }

    pub fn native_mode(&mut self) -> Result<(), String> {
        self.ask(json!({"ask": "native_mode"})).map(|_| ())
    }

    pub fn renew(&mut self) -> Result<(), String> {
        let place = self.ask(json!({"ask": "renew"}))?;
        self.moved(&place)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = self.ask(json!({"ask": "quit"}));
        let _ = self.child.wait();
    }
}
