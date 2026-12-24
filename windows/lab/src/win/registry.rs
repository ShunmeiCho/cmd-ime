//! Reading the registry. Nothing in this tool writes to it.

use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::Registry::{
    HKEY, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::core::{PCWSTR, PWSTR};

use super::wide;

pub fn text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (wide(key), wide(value));
    let mut buffer = [0u16; 512];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: size is the size of the buffer in bytes, and the strings end in NUL.
    let result = unsafe {
        RegGetValueW(
            root,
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

pub fn subkeys(root: HKEY, key: &str) -> Vec<String> {
    let path = wide(key);
    let mut names = Vec::new();
    let mut opened = HKEY::default();
    // SAFETY: the key is closed below; each name is read into a buffer whose length is passed.
    unsafe {
        if RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, KEY_READ, &mut opened) != WIN32_ERROR(0) {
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

pub fn number(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let (key, value) = (wide(key), wide(value));
    let mut number = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the value is written only when it is a 32-bit number, as the flag demands.
    let result = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut number).cast()),
            Some(&mut size),
        )
    };
    result.is_ok().then_some(number)
}
