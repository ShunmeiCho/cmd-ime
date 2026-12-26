//! The settings file and the log.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::Mutex;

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
            file.write_all(shared::text_of(&settings::first(), None).as_bytes())?;
            log("wrote the settings of a first run");
            Ok(())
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

/// One line with the time. It never holds a key, a text or the title of a window.
pub fn log(line: &str) {
    static LOCK: Mutex<()> = Mutex::new(());
    const LARGEST: u64 = 1 << 20;
    let _guard = LOCK.lock();
    let Some(folder) = folder("LOCALAPPDATA") else { return };
    let path = folder.join("log.txt");
    if fs::metadata(&path).is_ok_and(|about| about.len() > LARGEST) {
        let _ = fs::rename(&path, folder.join("log-before.txt"));
    }
    // SAFETY: takes nothing and returns numbers.
    let t = unsafe { GetSystemTime() };
    let time = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    );
    // Without a log the program still works.
    let _ = fs::create_dir_all(&folder);
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(file, "{time} {line}");
    }
}
