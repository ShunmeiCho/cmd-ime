//! Looks at the machine without typing, switching or opening a window.

use serde_json::{Value, json};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETTHREADLOCALINPUTSETTINGS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, PCWSTR, w};

use super::apps::installed;
use super::session::{interactive, session_id, tool_elevated};
use super::sources::{Sources, hkl_text, loaded_layouts, registry_text, subkeys};
use super::wide;
use crate::clock;
use crate::protocol::HOSTS;

pub fn boot_ms() -> i64 {
    // SAFETY: no arguments.
    clock::now_ms() - unsafe { GetTickCount64() } as i64
}

/// Nothing in here names the user or the computer.
pub fn survey() -> Result<Value, String> {
    let sources = Sources::open()?;
    let list = sources.list()?;
    let described = list.iter().map(|profile| {
        json!({
            "id": profile.id,
            "name": profile.name,
            "kind": if profile.is_tip { "tip" } else { "layout" },
            "enabled": profile.enabled,
            "language": format!("{:04x}", profile.langid),
            "hkl": profile.hkl.map(hkl_text),
        })
    });
    let bios = |value: &str| registry_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", value);
    let windows = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let system = |value: &str| registry_text(HKEY_LOCAL_MACHINE, windows, value);
    let toggle = |value: &str| registry_text(HKEY_CURRENT_USER, r"Keyboard Layout\Toggle", value);
    Ok(json!({
        "schema": 1,
        "at": clock::format_ms(clock::now_ms()),
        "boot": clock::format_ms(boot_ms()),
        "machine": {"maker": bios("SystemManufacturer"), "model": bios("SystemProductName")},
        "windows": {
            "product": system("ProductName"),
            "version": system("DisplayVersion"),
            "build": system("CurrentBuildNumber"),
            "revision": registry_number(HKEY_LOCAL_MACHINE, windows, "UBR"),
        },
        "session": {"interactive": interactive(), "id": session_id(), "tool_elevated": tool_elevated()},
        "input_source_per_window": per_window(),
        "low_level_hooks_timeout_ms":
            registry_number(HKEY_CURRENT_USER, r"Control Panel\Desktop", "LowLevelHooksTimeout"),
        "switching_keys": {
            "hotkey": toggle("Hotkey"), "language": toggle("Language Hotkey"), "layout": toggle("Layout Hotkey")
        },
        "active": sources.active(),
        "loaded_layouts": loaded_layouts().into_iter().map(hkl_text).collect::<Vec<_>>(),
        "sources": described.collect::<Vec<_>>(),
        "hosts": HOSTS.iter().map(|host| (host.to_string(), version_of(host))).collect::<serde_json::Map<_, _>>(),
    }))
}

/// null when the host is not on the machine.
fn version_of(host: &str) -> Value {
    let Some(path) = installed(host) else { return Value::Null };
    let program = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let package = match host {
        "notepad" => package_version("Microsoft.WindowsNotepad_"),
        "terminal" => package_version("Microsoft.WindowsTerminal_"),
        "own" => Some(env!("CARGO_PKG_VERSION").to_string()),
        _ => None,
    };
    json!({"program": program, "version": package.or_else(|| file_version(&path.to_string_lossy()))})
}

/// The version inside the full name of an installed package.
fn package_version(prefix: &str) -> Option<String> {
    let packages =
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let name = subkeys(HKEY_CURRENT_USER, packages).into_iter().find(|name| name.starts_with(prefix))?;
    name[prefix.len()..].split('_').next().map(str::to_string)
}

fn file_version(path: &str) -> Option<String> {
    let path = wide(path);
    // SAFETY: the buffer has the size the first call asked for, and the version is read from inside
    // it while it is alive.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        let mut buffer = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, buffer.as_mut_ptr().cast()).ok()?;
        let mut found = std::ptr::null_mut();
        let mut length = 0;
        if !VerQueryValueW(buffer.as_ptr().cast(), w!("\\"), &mut found, &mut length).as_bool() {
            return None;
        }
        if (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let version = found.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (high, low) = (version.dwFileVersionMS, version.dwFileVersionLS);
        Some(format!("{}.{}.{}.{}", high >> 16, high & 0xffff, low >> 16, low & 0xffff))
    }
}

fn per_window() -> Option<bool> {
    let mut each = BOOL(0);
    // SAFETY: this query writes one BOOL.
    unsafe {
        SystemParametersInfoW(
            SPI_GETTHREADLOCALINPUTSETTINGS,
            0,
            Some((&raw mut each).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    Some(each.as_bool())
}

fn registry_number(root: HKEY, key: &str, value: &str) -> Option<u32> {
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
