//! Reading the registry. Nothing in this program writes to it.

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET,
    REG_NOTIFY_CHANGE_NAME, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegNotifyChangeKeyValue,
    RegOpenKeyExW,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{PCWSTR, PWSTR};

use super::{close, wide};

/// A text below HKEY_LOCAL_MACHINE.
pub fn text(key: &str, value: &str) -> Option<String> {
    let (key, value) = (wide(key), wide(value));
    let mut buffer = [0u16; 512];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: size is the size of the buffer in bytes, and the texts end in zero.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let length = (size as usize / 2).saturating_sub(1).min(buffer.len());
    (result == WIN32_ERROR(0)).then(|| String::from_utf16_lossy(&buffer[..length]))
}

/// The names of the keys inside one below HKEY_LOCAL_MACHINE.
pub fn inside(key: &str) -> Vec<String> {
    let path = wide(key);
    let mut names = Vec::new();
    let mut opened = HKEY::default();
    // SAFETY: the key is closed below; each name is read into a buffer whose length is passed.
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr()), None, KEY_READ, &mut opened) != WIN32_ERROR(0) {
            return names;
        }
        for index in 0.. {
            let mut buffer = [0u16; 256];
            let mut length = buffer.len() as u32;
            let name = Some(PWSTR(buffer.as_mut_ptr()));
            if RegEnumKeyExW(opened, index, name, &mut length, None, None, None, None) != WIN32_ERROR(0) {
                break;
            }
            names.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
        let _ = RegCloseKey(opened);
    }
    names
}

/// Hears of every change inside a key below HKEY_CURRENT_USER, for as long as the program runs.
pub struct Watch {
    key: HKEY,
    changed: HANDLE,
}

impl Watch {
    /// The thread that makes it has to stay.
    pub fn new(key: &str) -> windows::core::Result<Watch> {
        let path = wide(key);
        // SAFETY: an event without a name and without a security descriptor.
        let mut watch = Watch { key: HKEY::default(), changed: unsafe { CreateEventW(None, false, false, None) }? };
        // SAFETY: the path ends in zero, and the key is valid for writes.
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), None, KEY_NOTIFY, &mut watch.key) }.ok()?;
        watch.ask()?;
        Ok(watch)
    }

    /// Whether something changed since this was asked. What changes from now on is for the next time.
    pub fn has_changed(&self) -> bool {
        // SAFETY: the event stays open.
        let has_changed = unsafe { WaitForSingleObject(self.changed, 0) } == WAIT_OBJECT_0;
        if has_changed {
            // Without an answer nothing more is heard, and the sources are still listed at every change of the window.
            let _ = self.ask();
        }
        has_changed
    }

    /// Windows says it once for each time it is asked.
    fn ask(&self) -> windows::core::Result<()> {
        let what = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET;
        // SAFETY: both handles stay open.
        unsafe { RegNotifyChangeKeyValue(self.key, true, what, Some(self.changed), true) }.ok()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if !self.key.is_invalid() {
            // SAFETY: nobody else has the key.
            let _ = unsafe { RegCloseKey(self.key) };
        }
        close(self.changed);
    }
}
