//! The commands that need the running program: a named pipe, one line of text in each direction.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::FromRawHandle;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::core::PCWSTR;

use super::{ToWorker, files, hook, wide};
use crate::worker::{Caller, Input};

/// Longer than any request takes.
const PATIENCE: Duration = Duration::from_secs(5);
const LONGEST: usize = 4096;

/// Whether it went well, and what to print.
type Reply = (bool, String);

static WAITING: Mutex<Option<HashMap<Caller, Sender<Reply>>>> = Mutex::new(None);

/// One for each session: two people on one machine each have their own program.
fn name() -> String {
    let mut session = 0;
    // SAFETY: session is valid for writes.
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    format!(r"\\.\pipe\WinIME-{session}")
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
    let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
    loop {
        // Only this user can write to it, by the rights a pipe has when none are given.
        // SAFETY: the name ends in zero and outlives the call.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | first,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                LONGEST as u32,
                LONGEST as u32,
                0,
                None,
            )
        };
        if pipe.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        first = FILE_FLAGS_AND_ATTRIBUTES(0);
        // SAFETY: the pipe is open. Somebody may have come before this was called.
        let is_connected = unsafe { ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED };
        // SAFETY: nobody else has this handle. The file closes it.
        let connection = unsafe { File::from_raw_handle(pipe.0) };
        if is_connected {
            // A caller that says nothing only holds up itself.
            let to_worker = to_worker.clone();
            std::thread::spawn(move || serve(connection, &to_worker));
        }
    }
}

fn serve(mut connection: File, to_worker: &ToWorker) {
    let mut buffer = [0; LONGEST];
    let Ok(length) = connection.read(&mut buffer) else { return };
    let (is_done, text) = reply(&String::from_utf8_lossy(&buffer[..length]), to_worker);
    let _ = connection.write_all(format!("{}{text}", if is_done { '0' } else { '1' }).as_bytes());
    // Waits until it was read; closing the pipe before that would throw it away.
    let _ = connection.sync_all();
}

fn reply(request: &str, to_worker: &ToWorker) -> (bool, String) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let caller = NEXT.fetch_add(1, Ordering::Relaxed);
    let input = match request.split_once(' ').unwrap_or((request, "")) {
        ("switch", slot) => Input::Switch { slot: slot.into(), caller },
        ("status", _) => Input::Status { caller },
        ("times", _) => return (true, hook::times()),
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
            (false, "the running program did not answer".into())
        }
    }
}

/// Asks the running program, from another one. None when there is none.
pub fn ask(request: &str) -> Option<(bool, String)> {
    // Whoever has taken the name of this pipe may learn who asks, and not act in their name.
    let connect =
        || OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name());
    let mut connection = connect();
    for _ in 0..50 {
        // Somebody else is being answered.
        if connection.as_ref().is_err_and(|error| error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)) {
            std::thread::sleep(Duration::from_millis(20));
            connection = connect();
        }
    }
    let mut connection = connection.ok()?;
    connection.write_all(request.as_bytes()).ok()?;
    let mut text = String::new();
    connection.take(1 << 16).read_to_string(&mut text).ok()?;
    text.retain(|letter| letter == '\n' || !letter.is_control());
    Some((text.starts_with('0'), text.get(1..).unwrap_or_default().to_owned()))
}
