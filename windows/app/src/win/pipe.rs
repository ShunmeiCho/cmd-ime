//! The commands that need the running program: a named pipe, one line of text in each direction.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientSessionId, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_MESSAGE, PIPE_WAIT, PeekNamedPipe,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::core::{PCWSTR, w};

use super::{ToWorker, files, hook, wide};
use crate::worker::{Caller, Input};

/// Longer than any request takes. A caller gets as long to say what it wants, and again to take the answer.
const PATIENCE: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_millis(5);
/// So many callers at a time. The others wait, and hold up nobody but each other.
const CALLERS: u32 = 16;
/// Longer than any answer, so that writing one never waits.
const LONGEST: usize = 1 << 16;

const SILENT: &str = "the running program did not answer";

/// Whether it went well, and what to print.
type Reply = (bool, String);

static WAITING: Mutex<Option<HashMap<Caller, Sender<Reply>>>> = Mutex::new(None);

fn own_session() -> u32 {
    let mut session = 0;
    // SAFETY: session is valid for writes.
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    session
}

/// One for each session: two people on one machine each have their own program.
fn name() -> String {
    format!(r"\\.\pipe\WinIME-{}", own_session())
}

/// Hands the answer of the worker to whoever asked.
pub fn answer(caller: Caller, is_done: bool, text: String) {
    let waiting = WAITING.lock().ok().and_then(|mut waiting| waiting.as_mut()?.remove(&caller));
    if let Some(waiting) = waiting {
        let _ = waiting.send((is_done, text));
    }
}

pub fn start(to_worker: ToWorker) {
    std::thread::spawn(move || {
        if let Err(error) = listen(&to_worker) {
            files::log(&format!("commands are not answered: {error}"));
        }
    });
}

fn listen(to_worker: &ToWorker) -> windows::core::Result<()> {
    let name = wide(&name());
    let mut rights = PSECURITY_DESCRIPTOR::default();
    // Only the user the program runs as, and nobody else on the machine, not even to read. SAFETY: the text is a
    // constant, and rights is valid for writes. What it points to is never freed.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;GA;;;OW)"),
            SDDL_REVISION_1,
            &mut rights,
            None,
        )?;
    }
    let rights = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: rights.0,
        bInheritHandle: false.into(),
    };
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        // SAFETY: the name ends in zero, and it and the rights outlive the call.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | first,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                CALLERS,
                LONGEST as u32,
                LONGEST as u32,
                0,
                Some(&rights),
            )
        };
        if pipe.is_invalid() {
            let error = windows::core::Error::from_thread();
            if error.code() == ERROR_PIPE_BUSY.to_hresult() {
                // All of them are taken. The slowest one is sent away before long.
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            return Err(error);
        }
        first = FILE_FLAGS_AND_ATTRIBUTES(0);
        // SAFETY: the pipe is open. Somebody may have come before this was called.
        let is_connected = unsafe { ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED };
        let mut session = 0;
        // SAFETY: the pipe is open, and session is valid for writes.
        let is_known = unsafe { GetNamedPipeClientSessionId(pipe, &mut session) }.is_ok() && session == own_session();
        // SAFETY: nobody else has this handle. The file closes it.
        let connection = unsafe { File::from_raw_handle(pipe.0) };
        if is_connected && is_known {
            let to_worker = to_worker.clone();
            std::thread::spawn(move || serve(connection, &to_worker));
        }
    }
}

fn serve(mut connection: File, to_worker: &ToWorker) {
    let mut buffer = vec![0; LONGEST];
    if !gets_text(&connection) {
        return;
    }
    let Ok(length) = connection.read(&mut buffer) else { return };
    let (is_done, text) = reply(&String::from_utf8_lossy(&buffer[..length]), to_worker);
    // Four bytes at most for each letter.
    let text: String = text.chars().take(LONGEST / 4 - 1).collect();
    let _ = connection.write_all(format!("{}{text}", if is_done { '0' } else { '1' }).as_bytes());
    // Closing the pipe before the caller has read the answer would throw it away, so the caller goes first.
    let until = Instant::now() + PATIENCE;
    while has_text(&connection).is_ok() && Instant::now() < until {
        std::thread::sleep(STEP);
    }
}

/// Waits for text from the other end, which may never come: reading at once would wait for as long as it likes.
fn gets_text(connection: &File) -> bool {
    let until = Instant::now() + PATIENCE;
    while has_text(connection) == Ok(false) && Instant::now() < until {
        std::thread::sleep(STEP);
    }
    has_text(connection) == Ok(true)
}

/// An error when the other end has gone.
fn has_text(connection: &File) -> windows::core::Result<bool> {
    let mut length = 0;
    // SAFETY: the pipe is open, and length is valid for writes.
    unsafe { PeekNamedPipe(HANDLE(connection.as_raw_handle()), None, 0, None, Some(&mut length), None) }?;
    Ok(length > 0)
}

fn reply(request: &str, to_worker: &ToWorker) -> (bool, String) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let caller = NEXT.fetch_add(1, Ordering::Relaxed);
    let input = match request.split_once(' ').unwrap_or((request, "")) {
        ("switch", slot) => Input::Switch { slot: slot.into(), caller },
        ("status", _) => Input::Status { caller },
        ("times", _) => return (true, hook::times()),
        #[cfg(feature = "stall")]
        ("take-away", _) => {
            hook::stall::take_away();
            return (true, "the hook is gone".into());
        }
        #[cfg(feature = "stall")]
        ("stall", numbers) => {
            let numbers: Vec<u32> = numbers.split(' ').filter_map(|number| number.parse().ok()).collect();
            let [callbacks, milliseconds] = numbers[..] else { return (false, "stall takes two numbers".into()) };
            hook::stall::begin(callbacks, milliseconds.into());
            return (true, format!("the next {callbacks} callbacks take {milliseconds} ms"));
        }
        _ => return (false, "the running program does not know this command".into()),
    };
    let is_status = matches!(input, Input::Status { .. });
    let (sender, answers) = channel();
    if let Ok(mut waiting) = WAITING.lock() {
        waiting.get_or_insert_default().insert(caller, sender);
    }
    to_worker.send(input);
    match answers.recv_timeout(PATIENCE) {
        Ok((is_done, text)) if is_status => (is_done, text + &hook::status()),
        Ok(answer) => answer,
        Err(_) => {
            WAITING.lock().ok().and_then(|mut waiting| waiting.as_mut()?.remove(&caller));
            (false, SILENT.into())
        }
    }
}

/// Asks the running program, from another one. None when there is none.
pub fn ask(request: &str) -> Option<(bool, String)> {
    // Whoever has taken the name of this pipe may learn who asks, and not act in their name.
    let connect =
        || OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name());
    // Every place may be taken by somebody who is only sent away after a while. When all of them go at once there is no
    // place at all for a moment.
    let until = Instant::now() + PATIENCE * 2;
    let mut is_running = false;
    let mut connection = loop {
        match connect() {
            Ok(connection) => break connection,
            Err(error) => is_running |= error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32),
        }
        if !is_running {
            return None;
        }
        if Instant::now() >= until {
            return Some((false, SILENT.into()));
        }
        std::thread::sleep(STEP);
    };
    let mut buffer = vec![0; LONGEST];
    let length = match connection.write_all(request.as_bytes()) {
        Ok(()) if gets_text(&connection) => connection.read(&mut buffer).unwrap_or(0),
        _ => 0,
    };
    let mut text = String::from_utf8_lossy(&buffer[..length]).into_owned();
    if text.is_empty() {
        return Some((false, SILENT.into()));
    }
    text.retain(|letter| letter == '\n' || !letter.is_control());
    Some((text.starts_with('0'), text.get(1..).unwrap_or_default().to_owned()))
}
