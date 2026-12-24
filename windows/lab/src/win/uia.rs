//! Reading a text field of another process through UI Automation.

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY};
use windows::Win32::System::Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetUBound};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationValuePattern, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::core::Interface;

/// A hung application must not hang the tool.
const TIMEOUT_MS: u32 = 2000;

pub struct Uia {
    automation: IUIAutomation,
}

/// Which of the two patterns gives the field's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Value,
    Text,
}

impl Uia {
    pub fn open() -> Result<Uia, String> {
        // SAFETY: COM was initialised on this thread; the class implements the interface.
        let automation: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("UI Automation is not available: {error}"))?;
        if let Ok(newer) = automation.cast::<IUIAutomation2>() {
            // SAFETY: values only.
            unsafe {
                let _ = newer.SetConnectionTimeout(TIMEOUT_MS);
                let _ = newer.SetTransactionTimeout(TIMEOUT_MS);
            }
        }
        Ok(Uia { automation })
    }

    pub fn focused(&self) -> Option<IUIAutomationElement> {
        // SAFETY: no arguments.
        unsafe { self.automation.GetFocusedElement() }.ok()
    }
}

/// Identifies an element for as long as it exists.
pub fn runtime_id(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    // SAFETY: the array belongs to the caller and holds 32-bit integers.
    unsafe {
        let array = element.GetRuntimeId().ok()?;
        let id = integers(array);
        let _ = SafeArrayDestroy(array);
        id
    }
}

/// # Safety
/// The array must be valid and hold 32-bit integers in one dimension.
unsafe fn integers(array: *const SAFEARRAY) -> Option<Vec<i32>> {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let last = SafeArrayGetUBound(array, 1).ok()?;
        let mut values = Vec::new();
        for index in 0..=last {
            let mut value = 0i32;
            SafeArrayGetElement(array, &index, (&raw mut value).cast()).ok()?;
            values.push(value);
        }
        Some(values)
    }
}

pub fn process_of(element: &IUIAutomationElement) -> Option<u32> {
    // SAFETY: no arguments.
    unsafe { element.CurrentProcessId() }.ok().map(|process| process as u32)
}

pub fn read(element: &IUIAutomationElement, pattern: Pattern) -> Result<String, String> {
    // SAFETY: -1 asks for the whole text; the interfaces match the pattern ids.
    let text = unsafe {
        match pattern {
            Pattern::Value => element
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|value| value.CurrentValue()),
            Pattern::Text => element
                .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .and_then(|text| text.DocumentRange())
                .and_then(|range| range.GetText(-1)),
        }
    };
    text.map(|text| String::from_utf16_lossy(&text)).map_err(|error| error.to_string())
}
