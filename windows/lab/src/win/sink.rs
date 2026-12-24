//! The program that runs inside the terminal under test: it stores every character it is given, so
//! what it stores is what the terminal delivered, never something still being composed.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Console::{
    CONSOLE_MODE, GetStdHandle, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW, STD_INPUT_HANDLE, SetConsoleMode,
};
use windows::Win32::System::Threading::WaitForSingleObject;

/// The file whose appearance ends the program.
pub fn stop_file(out: &Path) -> PathBuf {
    out.with_extension("stop")
}

/// Runs until the stop file appears.
pub fn serve(out: &Path) -> Result<(), String> {
    let say = |error: windows::core::Error| error.to_string();
    let mut file = OpenOptions::new().create(true).append(true).open(out).map_err(|error| error.to_string())?;
    let stop = stop_file(out);
    // SAFETY: the handle belongs to the process; the records are valid for writes.
    unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE).map_err(say)?;
        SetConsoleMode(input, CONSOLE_MODE(0)).map_err(say)?;
        let mut half = None;
        while !stop.exists() {
            if WaitForSingleObject(input, 100) != WAIT_OBJECT_0 {
                continue;
            }
            let mut records = [INPUT_RECORD::default(); 64];
            let mut count = 0;
            ReadConsoleInputW(input, &mut records, &mut count).map_err(say)?;
            let units = records[..count as usize]
                .iter()
                .filter(|record| u32::from(record.EventType) == KEY_EVENT)
                .map(|record| record.Event.KeyEvent)
                .filter(|key| key.bKeyDown.as_bool())
                .map(|key| key.uChar.UnicodeChar)
                .filter(|unit| *unit >= 0x20 || *unit == 0x0d);
            // A character outside the basic plane arrives as two records.
            let units = half.take().into_iter().chain(units).collect::<Vec<u16>>();
            let split = units.last().is_some_and(|unit| (0xd800..0xdc00).contains(unit));
            let whole = &units[..units.len() - usize::from(split)];
            half = units.last().copied().filter(|_| split);
            let text = String::from_utf16_lossy(whole);
            file.write_all(text.as_bytes()).map_err(|error| error.to_string())?;
            print!("{}", text.replace('\r', "\r\n"));
            let _ = std::io::stdout().flush();
        }
    }
    Ok(())
}
