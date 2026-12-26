//! Listing the input sources Windows has for this user.

use std::sync::LazyLock;

use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
    TF_INPUTPROCESSORPROFILE, TF_IPP_FLAG_ENABLED, TF_PROFILETYPE_INPUTPROCESSOR, TF_PROFILETYPE_KEYBOARDLAYOUT,
};
use windows::core::{GUID, Interface};

use super::registry;
use crate::sources::{Layout, Listing, Source, layout_of_method, spelled};

pub struct Profiles {
    manager: ITfInputProcessorProfileMgr,
    names: ITfInputProcessorProfiles,
}

impl Profiles {
    /// The thread that opens them is the one that uses them.
    pub fn open() -> windows::core::Result<Profiles> {
        // SAFETY: both interfaces belong to this class, and COM stays initialised on this thread.
        let names: ITfInputProcessorProfiles = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?
        };
        Ok(Profiles { manager: names.cast()?, names })
    }

    /// Every keyboard layout and every input method, enabled or not. All of them or none: half a list would make a
    /// source look like the only one with its layout.
    pub fn list(&self) -> Listing {
        let mut found: Vec<Source> = Vec::new();
        let loaded = loaded();
        // SAFETY: the buffer holds one profile, and fetched says whether it was written.
        unsafe {
            let entries = self.manager.EnumProfiles(0).map_err(|error| error.to_string())?;
            loop {
                let mut entry = [TF_INPUTPROCESSORPROFILE::default()];
                let mut fetched = 0;
                entries.Next(&mut entry, &mut fetched).map_err(|error| error.to_string())?;
                if fetched == 0 {
                    return Ok(found);
                }
                let source = self.describe(&entry[0], &loaded);
                found.extend(source.filter(|source| !found.iter().any(|known| known.id == source.id)));
            }
        }
    }

    fn describe(&self, entry: &TF_INPUTPROCESSORPROFILE, loaded: &[Layout]) -> Option<Source> {
        let language = entry.langid;
        let (id, name, layout) = if entry.dwProfileType == TF_PROFILETYPE_KEYBOARDLAYOUT {
            let klid = klid(entry.hkl);
            let name = registry::text(&format!(r"{LAYOUTS}\{klid}"), "Layout Text").unwrap_or_else(|| klid.clone());
            (format!("{language:04x}:{klid}"), name, number(entry.hkl))
        } else if entry.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR && entry.catid == GUID_TFCAT_TIP_KEYBOARD {
            let id = format!("{language:04x}:{}{}", braced(&entry.clsid), braced(&entry.guidProfile));
            // SAFETY: the pointers refer to fields of entry, which outlives the call.
            let name = unsafe { self.names.GetLanguageProfileDescription(&entry.clsid, language, &entry.guidProfile) };
            let name = name.map(|name| String::from_utf16_lossy(&name)).unwrap_or_else(|_| id.clone());
            (id, name, layout_of_method(number(entry.hklSubstitute), language, loaded))
        } else {
            return None;
        };
        let is_enabled = entry.dwFlags & TF_IPP_FLAG_ENABLED != 0;
        Some(Source { id: spelled(&id), name, language: tag_of(language), layout, is_enabled })
    }
}

fn number(layout: HKL) -> Option<Layout> {
    (!layout.0.is_null()).then_some(layout.0 as usize as Layout)
}

/// The layouts of this session, as they are now. Empty when Windows does not say.
pub fn loaded() -> Vec<Layout> {
    // SAFETY: the second call gets a buffer of the length the first one asked for.
    unsafe {
        let mut layouts = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let filled = GetKeyboardLayoutList(Some(&mut layouts)).max(0) as usize;
        layouts.into_iter().take(filled).filter_map(number).collect()
    }
}

fn braced(id: &GUID) -> String {
    format!("{{{id:?}}}")
}

/// Such as en-US, for the language in the lower half of a layout.
pub fn tag_of(language: u16) -> String {
    let mut buffer = [0u16; 85];
    // SAFETY: the buffer goes with its length.
    let length = unsafe { LCIDToLocaleName(u32::from(language), Some(&mut buffer), 0) };
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}

const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";

/// The registry names of the layouts that are variants of another one, by the number a loaded one carries instead.
static VARIANTS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    let numbered =
        |name: String| registry::text(&format!(r"{LAYOUTS}\{name}"), "Layout Id").map(|number| (number, name));
    registry::inside(LAYOUTS).into_iter().filter_map(numbered).collect()
});

/// The registry name of a layout.
fn klid(layout: HKL) -> String {
    let high = (layout.0 as usize as u32) >> 16;
    let number = format!("{:04x}", high & 0x0fff);
    let variant =
        || VARIANTS.iter().find(|(known, _)| known.eq_ignore_ascii_case(&number)).map(|(_, name)| name.clone());
    let name = if high & 0xf000 == 0xf000 { variant() } else { None };
    name.unwrap_or_else(|| format!("{high:08x}"))
}
