//! Input sources: listing them, reading the active one, and the two calls that switch.

use std::sync::LazyLock;

use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, WIN32_ERROR, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
    TF_INPUTPROCESSORPROFILE, TF_IPP_FLAG_ENABLED, TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE, TF_IPPMF_FORSESSION,
    TF_PROFILETYPE_INPUTPROCESSOR, TF_PROFILETYPE_KEYBOARDLAYOUT,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_INPUTLANGCHANGEREQUEST};
use windows::core::{GUID, HRESULT, Interface};

use super::registry;
use crate::care::Source;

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
        self.is_tip.then(|| braced(&self.clsid))
    }

    pub fn profile_text(&self) -> Option<String> {
        self.is_tip.then(|| braced(&self.guid))
    }
}

impl Source for Profile {
    fn id(&self) -> &str {
        &self.id
    }
    fn hkl(&self) -> Option<String> {
        self.hkl.map(hkl_text)
    }
    fn is_service(&self) -> bool {
        self.is_tip
    }
}

pub struct Sources {
    manager: ITfInputProcessorProfileMgr,
    profiles: ITfInputProcessorProfiles,
}

pub fn hkl_text(hkl: HKL) -> String {
    format!("0x{:08x}", hkl.0 as usize as u32)
}

fn braced(id: &GUID) -> String {
    format!("{{{id:?}}}").to_ascii_lowercase()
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
            layout_name(id.split_once(':').map_or("", |(_, klid)| klid))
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
    keyboard.then(|| format!("{langid:04x}:{}{}", braced(&entry.clsid), braced(&entry.guidProfile)))
}

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";

/// Layout ids and registry names of the layouts that are variants of another one.
static VARIANTS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let named = |name: String| layout_value(&name, "Layout Id").map(|id| (id, name.to_ascii_lowercase()));
    registry::subkeys(HKEY_LOCAL_MACHINE, LAYOUTS).into_iter().filter_map(named).collect()
});

/// The registry name of a layout. Variants carry a layout id in the high word instead.
fn klid(hkl: HKL) -> String {
    let high = (hkl.0 as usize as u32) >> 16;
    let id = format!("{:04x}", high & 0x0fff);
    let variant = || VARIANTS.iter().find(|(known, _)| known.eq_ignore_ascii_case(&id)).map(|(_, name)| name.clone());
    let name = if high & 0xf000 == 0xf000 { variant() } else { None };
    name.unwrap_or_else(|| format!("{high:08x}"))
}

fn layout_value(klid: &str, value: &str) -> Option<String> {
    registry::text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{klid}"), value)
}

fn layout_name(klid: &str) -> String {
    layout_value(klid, "Layout Text").unwrap_or_default()
}
