//! The settings file and the log.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windows::Win32::System::SystemInformation::GetSystemTime;

use crate::{settings, shared};

fn folder(variable: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os(variable)?).join("WinIME"))
}

pub fn settings_path() -> Option<PathBuf> {
    Some(folder("APPDATA")?.join("config.json"))
}

/// Writes the settings of a first run where there is no file. One that is there is left alone, whatever is in it.
pub fn write_first() -> std::io::Result<()> {
    let Some(path) = settings_path() else { return Err(ErrorKind::NotFound.into()) };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => {
            let written = file.write_all(shared::text_of(&settings::first()).as_bytes());
            drop(file);
            match &written {
                Ok(()) => log("wrote the settings of a first run"),
                // Half a file would stay for good, because the next start leaves it alone.
                Err(_) => _ = fs::remove_file(&path),
            }
            written
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// None when there is no file, which is so for a moment when an editor replaces it.
pub fn settings() -> Option<Result<Vec<u8>, String>> {
    let read = settings_path().map(fs::read)?;
    match read {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        read => Some(read.map_err(|error| error.to_string())),
    }
}

enum Entry {
    Line(String),
    /// Says when everything before it is written.
    End(Sender<()>),
}

/// A disk can take its time, and neither a key nor a switch may wait for it, so one thread writes for all.
static LOG: LazyLock<Sender<Entry>> = LazyLock::new(|| {
    let (log, entries) = channel();
    std::thread::spawn(move || {
        for entry in entries {
            match entry {
                Entry::Line(line) => write(&line),
                Entry::End(done) => _ = done.send(()),
            }
        }
    });
    log
});

/// One line with the time. It never holds a key, a text or the title of a window.
pub fn log(line: &str) {
    // SAFETY: takes nothing and returns numbers.
    let t = unsafe { GetSystemTime() };
    let _ = LOG.send(Entry::Line(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z {line}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )));
}

/// Before the program ends.
pub fn finish_log() {
    let (done, is_done) = channel();
    let _ = LOG.send(Entry::End(done));
    let _ = is_done.recv_timeout(Duration::from_secs(1));
}

fn write(line: &str) {
    const LARGEST: u64 = 1 << 20;
    let Some(folder) = folder("LOCALAPPDATA") else { return };
    let path = folder.join("log.txt");
    if fs::metadata(&path).is_ok_and(|about| about.len() > LARGEST) {
        let _ = fs::rename(&path, folder.join("log-before.txt"));
    }
    // Without a log the program still works.
    let _ = fs::create_dir_all(&folder);
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}
