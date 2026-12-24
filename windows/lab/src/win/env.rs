//! Looks at the machine without typing, switching or opening a window.

use std::collections::BTreeMap;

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
use crate::clock::Stamp;
use crate::model::{SourceKind, UNREAD};
use crate::protocol::{HOSTS, OWN};

/// When the machine was started, to within a few milliseconds.
pub fn boot() -> Stamp {
    // SAFETY: no arguments.
    Stamp(Stamp::now().0 - unsafe { GetTickCount64() } as i64 * 1000)
}

/// What the acceptance check asks for comes first. Nothing in here names the user or the computer;
/// "machine" is its model.
pub fn survey() -> Result<Value, String> {
    let sources = Sources::open()?;
    let list = sources.list()?;
    let described = list.iter().map(|profile| {
        json!({
            "language": format!("{:04x}", profile.langid),
            "kind": if profile.is_tip { SourceKind::Tip } else { SourceKind::Layout },
            "clsid": profile.class_text(),
            "guid": profile.profile_text(),
            "hkl": profile.hkl.map_or_else(|| UNREAD.into(), hkl_text),
            "id": profile.id,
            "name": profile.name,
            "enabled": profile.enabled,
        })
    });
    let bios = |value: &str| registry_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", value);
    let windows = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let system = |value: &str| registry_text(HKEY_LOCAL_MACHINE, windows, value);
    let toggle = |value: &str| registry_text(HKEY_CURRENT_USER, r"Keyboard Layout\Toggle", value);
    let words = |parts: [Option<String>; 2]| {
        let known = parts.into_iter().flatten().collect::<Vec<_>>();
        if known.is_empty() { UNREAD.to_string() } else { known.join(" ") }
    };
    let build = system("CurrentBuildNumber").and_then(|build| build.parse::<u32>().ok());
    Ok(json!({
        "time": Stamp::now(),
        "machine": words([bios("SystemManufacturer"), bios("SystemProductName")]),
        "windows": words([system("ProductName"), system("DisplayVersion")]),
        "build": build.ok_or("the build of Windows cannot be read")?,
        "per_app": per_window().ok_or("Windows does not say whether each window keeps its own input source")?,
        "interactive": interactive(),
        "unelevated": !tool_elevated(),
        "boot": boot(),
        "revision": registry_number(HKEY_LOCAL_MACHINE, windows, "UBR"),
        "session": session_id(),
        "low_level_hooks_timeout_ms":
            registry_number(HKEY_CURRENT_USER, r"Control Panel\Desktop", "LowLevelHooksTimeout"),
        "switching_keys": {
            "hotkey": toggle("Hotkey"), "language": toggle("Language Hotkey"), "layout": toggle("Layout Hotkey")
        },
        "active": sources.active(),
        "loaded_layouts": loaded_layouts().into_iter().map(hkl_text).collect::<Vec<_>>(),
        "sources": described.collect::<Vec<_>>(),
        "hosts": HOSTS.iter().map(|host| (host, version_of(host))).collect::<BTreeMap<_, _>>(),
    }))
}

/// What the acceptance check calls a host that is not on the machine.
const NOT_INSTALLED: &str = "没装";

fn version_of(host: &str) -> String {
    let Some(path) = installed(host) else { return NOT_INSTALLED.into() };
    let program = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let package = match host {
        "notepad" => package_version("Microsoft.WindowsNotepad_"),
        "terminal" => package_version("Microsoft.WindowsTerminal_"),
        OWN => Some(env!("CARGO_PKG_VERSION").to_string()),
        _ => None,
    };
    let version = package.or_else(|| file_version(&path.to_string_lossy()));
    format!("{program} {}", version.as_deref().unwrap_or(UNREAD))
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
