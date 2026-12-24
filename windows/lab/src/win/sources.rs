//! Input sources: listing them, reading the active one, and the two calls that switch.

use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, WIN32_ERROR, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
    TF_INPUTPROCESSORPROFILE, TF_IPP_FLAG_ENABLED, TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE, TF_IPPMF_FORSESSION,
    TF_PROFILETYPE_INPUTPROCESSOR, TF_PROFILETYPE_KEYBOARDLAYOUT,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_INPUTLANGCHANGEREQUEST};
use windows::core::{GUID, HRESULT, Interface, PCWSTR, PWSTR};

use super::wide;

/// All threads of the desktop, whatever language is active now. Never the flags that enable or
/// disable a profile: those write to the registry.
pub const ACTIVATE_FLAGS: u32 = TF_IPPMF_FORSESSION | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE;

#[derive(Clone, Debug)]
pub struct Profile {
    /// "0409:00000409" or "0804:{clsid}{profile}", in lower case.
    pub id: String,
    pub name: String,
    pub is_tip: bool,
    pub enabled: bool,
    pub langid: u16,
    clsid: GUID,
    guid: GUID,
    /// The layout itself, or the loaded layout a text service of this language runs on.
    pub hkl: Option<HKL>,
}

impl Profile {
    /// None for a layout, which has no class.
    pub fn class_text(&self) -> Option<String> {
        self.is_tip.then(|| format!("{{{:?}}}", self.clsid).to_ascii_lowercase())
    }

    pub fn profile_text(&self) -> Option<String> {
        self.is_tip.then(|| format!("{{{:?}}}", self.guid).to_ascii_lowercase())
    }
}

pub struct Sources {
    manager: ITfInputProcessorProfileMgr,
    profiles: ITfInputProcessorProfiles,
}

pub fn hkl_text(hkl: HKL) -> String {
    format!("0x{:08x}", hkl.0 as usize as u32)
}

fn low_word(hkl: HKL) -> u16 {
    hkl.0 as usize as u16
}

/// The layout active in a thread; None when the system does not say.
pub fn layout_of(thread: u32) -> Option<HKL> {
    // SAFETY: takes a thread id by value.
    let hkl = unsafe { GetKeyboardLayout(thread) };
    (!hkl.0.is_null()).then_some(hkl)
}

pub fn loaded_layouts() -> Vec<HKL> {
    // SAFETY: the second call gets a buffer of the length the first one asked for.
    unsafe {
        let count = GetKeyboardLayoutList(None).max(0) as usize;
        let mut layouts = vec![HKL::default(); count];
        let filled = GetKeyboardLayoutList(Some(&mut layouts)).max(0) as usize;
        layouts.truncate(filled);
        layouts
    }
}

impl Sources {
    pub fn open() -> Result<Sources, String> {
        // SAFETY: COM was initialised on this thread; both interfaces belong to this class.
        let profiles: ITfInputProcessorProfiles =
            unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER) }
                .map_err(|error| format!("the text services framework is not available: {error}"))?;
        let manager = profiles.cast().map_err(|error| error.to_string())?;
        Ok(Sources { manager, profiles })
    }

    /// Every keyboard layout and keyboard text service the user has, enabled or not.
    pub fn list(&self) -> Result<Vec<Profile>, String> {
        let layouts = loaded_layouts();
        let mut found = Vec::new();
        // SAFETY: the buffer holds one profile and fetched says whether it was written.
        unsafe {
            let entries = self.manager.EnumProfiles(0).map_err(|error| error.to_string())?;
            loop {
                let mut entry = [TF_INPUTPROCESSORPROFILE::default()];
                let mut fetched = 0;
                if entries.Next(&mut entry, &mut fetched).is_err() || fetched == 0 {
                    break;
                }
                found.extend(self.describe(&entry[0], &layouts));
            }
        }
        Ok(found)
    }

    fn describe(&self, entry: &TF_INPUTPROCESSORPROFILE, layouts: &[HKL]) -> Option<Profile> {
        let id = profile_id(entry)?;
        let is_tip = entry.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR;
        let hkl = if is_tip {
            let substitute = Some(entry.hklSubstitute).filter(|hkl| !hkl.0.is_null());
            substitute.or_else(|| layouts.iter().copied().find(|hkl| low_word(*hkl) == entry.langid))
        } else {
            Some(entry.hkl)
        };
        let name = if is_tip {
            // SAFETY: the pointers refer to fields of entry, which outlives the call.
            unsafe { self.profiles.GetLanguageProfileDescription(&entry.clsid, entry.langid, &entry.guidProfile) }
                .map(|name| String::from_utf16_lossy(&name))
                .unwrap_or_default()
        } else {
            layout_name(&klid(entry.hkl))
        };
        Some(Profile {
            id,
            name,
            is_tip,
            enabled: entry.dwFlags & TF_IPP_FLAG_ENABLED != 0,
            langid: entry.langid,
            clsid: entry.clsid,
            guid: entry.guidProfile,
            hkl,
        })
    }

    /// The profile active for the calling thread. S_FALSE means there is none.
    pub fn active(&self) -> Option<String> {
        let mut entry = TF_INPUTPROCESSORPROFILE::default();
        // SAFETY: the raw method is used because the safe one turns S_FALSE into success.
        let result = unsafe {
            (self.manager.vtable().GetActiveProfile)(self.manager.as_raw(), &GUID_TFCAT_TIP_KEYBOARD, &mut entry)
        };
        if result == HRESULT(0) { profile_id(&entry) } else { None }
    }

    /// Returns the HRESULT as it came: S_FALSE says the profile is not enabled.
    pub fn activate(&self, profile: &Profile) -> HRESULT {
        let nothing = GUID::zeroed();
        let (kind, clsid, guid, hkl) = if profile.is_tip {
            (TF_PROFILETYPE_INPUTPROCESSOR, &profile.clsid, &profile.guid, HKL::default())
        } else {
            (TF_PROFILETYPE_KEYBOARDLAYOUT, &nothing, &nothing, profile.hkl.unwrap_or_default())
        };
        // SAFETY: the raw method is used because the safe one turns S_FALSE into success.
        unsafe {
            (self.manager.vtable().ActivateProfile)(
                self.manager.as_raw(),
                kind,
                profile.langid,
                clsid,
                guid,
                hkl,
                ACTIVATE_FLAGS,
            )
        }
    }
}

/// Asks a window to change its thread's layout. Success only means the message was queued.
pub fn post_request(hwnd: HWND, hkl: HKL) -> Result<(), WIN32_ERROR> {
    let layout = LPARAM(hkl.0 as isize);
    // SAFETY: the message carries no pointer.
    unsafe { PostMessageW(Some(hwnd), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), layout).map_err(|_| GetLastError()) }
}

fn profile_id(entry: &TF_INPUTPROCESSORPROFILE) -> Option<String> {
    let langid = entry.langid;
    if entry.dwProfileType == TF_PROFILETYPE_KEYBOARDLAYOUT {
        return Some(format!("{langid:04x}:{}", klid(entry.hkl)));
    }
    let keyboard = entry.catid == GUID_TFCAT_TIP_KEYBOARD;
    let id = format!("{langid:04x}:{{{:?}}}{{{:?}}}", entry.clsid, entry.guidProfile);
    keyboard.then(|| id.to_ascii_lowercase())
}

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";

/// The registry name of a layout. Variants carry a layout id in the high word instead.
fn klid(hkl: HKL) -> String {
    let high = (hkl.0 as usize as u32) >> 16;
    if high & 0xf000 != 0xf000 {
        return format!("{high:08x}");
    }
    let id = format!("{:04x}", high & 0x0fff);
    subkeys(HKEY_LOCAL_MACHINE, LAYOUTS)
        .into_iter()
        .find(|name| {
            registry_text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{name}"), "Layout Id")
                .is_some_and(|value| value.eq_ignore_ascii_case(&id))
        })
        .map_or_else(|| format!("{high:08x}"), |name| name.to_ascii_lowercase())
}

fn layout_name(klid: &str) -> String {
    registry_text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{klid}"), "Layout Text").unwrap_or_default()
}

pub fn registry_text(root: HKEY, key: &str, value: &str) -> Option<String> {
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
