//! Reading a text field of another process through UI Automation.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY};
use windows::Win32::System::Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetUBound};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationInvokePattern,
    IUIAutomationTextPattern, IUIAutomationValuePattern, PropertyConditionFlags_MatchSubstring, TreeScope_Descendants,
    TreeScope_Element, UIA_AutomationIdPropertyId, UIA_InvokePatternId, UIA_NamePropertyId, UIA_TextPatternId,
    UIA_ValuePatternId,
};
use windows::core::{BSTR, Interface};

use super::windows_on_screen::top_of;

/// No text field lies deeper inside its window than this.
const DEEPEST: usize = 100;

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

    /// The focused element of the whole desktop. Whose it is has to be found out before it is read.
    pub fn focused(&self) -> Option<IUIAutomationElement> {
        // SAFETY: no arguments.
        unsafe { self.automation.GetFocusedElement() }.ok()
    }

    /// The top-level window an element is in: that of its nearest ancestor with a window handle.
    pub fn window_of(&self, element: &IUIAutomationElement) -> Option<HWND> {
        // SAFETY: the elements are alive for as long as they are used.
        unsafe {
            let walker = self.automation.RawViewWalker().ok()?;
            let mut element = element.clone();
            for _ in 0..DEEPEST {
                match element.CurrentNativeWindowHandle() {
                    Ok(hwnd) if !hwnd.is_invalid() => return Some(top_of(hwnd)),
                    _ => element = walker.GetParentElement(&element).ok()?,
                }
            }
        }
        None
    }

    /// Whether the title of a window contains this text. The system compares and says yes or no; the
    /// title of a window that is not ours never comes into this program.
    pub fn is_named(&self, window: HWND, part: &str) -> bool {
        let part = VARIANT::from(BSTR::from(part));
        // SAFETY: the handle may be stale, which only makes this fail.
        unsafe {
            let condition = self.automation.CreatePropertyConditionEx(
                UIA_NamePropertyId,
                &part,
                PropertyConditionFlags_MatchSubstring,
            );
            let found = condition
                .and_then(|named| self.automation.ElementFromHandle(window)?.FindFirst(TreeScope_Element, &named));
            found.is_ok()
        }
    }

    /// Presses the first button with one of these ids inside a window of ours.
    pub fn press_button(&self, window: HWND, ids: &[&str]) -> Option<()> {
        // SAFETY: the handle may be stale, which only makes this fail; the interface matches the id of
        // the pattern.
        unsafe {
            let window = self.automation.ElementFromHandle(window).ok()?;
            let button = ids.iter().find_map(|id| {
                let id = VARIANT::from(BSTR::from(*id));
                let wanted = self.automation.CreatePropertyCondition(UIA_AutomationIdPropertyId, &id).ok()?;
                window.FindFirst(TreeScope_Descendants, &wanted).ok()
            })?;
            let pattern = button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?;
            pattern.Invoke().ok()
        }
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
