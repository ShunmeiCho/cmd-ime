//! Whether somebody could type here at all: the desktop is ours and unlocked, and the target does
//! not run above the tool.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TokenIntegrityLevel,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
};
use windows::Win32::System::SystemServices::SECURITY_MANDATORY_HIGH_RID;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Integrity level at which a process counts as elevated.
const HIGH: u32 = SECURITY_MANDATORY_HIGH_RID as u32;

/// The desktop that receives input is the user's own, not the lock or consent screen.
pub fn interactive() -> bool {
    let mut name = [0u16; 64];
    // SAFETY: the desktop is closed after use and the length of the buffer is passed in bytes.
    unsafe {
        let Ok(desktop) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) else {
            return false;
        };
        let bytes = size_of_val(&name) as u32;
        let read = GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(name.as_mut_ptr().cast()), bytes, None);
        let _ = CloseDesktop(desktop);
        read.is_ok() && String::from_utf16_lossy(&name).trim_end_matches('\0') == "Default"
    }
}

pub fn session_id() -> Option<u32> {
    let mut session = 0;
    // SAFETY: session is valid for writes.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.ok()?;
    Some(session)
}

fn integrity_of(process: HANDLE) -> Option<u32> {
    let mut token = HANDLE::default();
    let mut buffer = [0u64; 16];
    let mut length = 0;
    // SAFETY: the buffer is aligned for the label and large enough for it and its SID; the SID
    // pointer inside refers to the same buffer.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let read = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read.ok()?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        Some(*GetSidSubAuthority(label.Label.Sid, u32::from(count).checked_sub(1)?))
    }
}

pub fn own_integrity() -> Option<u32> {
    // SAFETY: the pseudo handle needs no closing.
    integrity_of(unsafe { GetCurrentProcess() })
}

pub fn tool_elevated() -> bool {
    own_integrity().is_none_or(|level| level >= HIGH)
}

/// A process that cannot be asked is taken to be above the tool.
pub fn runs_above_tool(process_id: u32) -> bool {
    // SAFETY: the handle is closed after use.
    let level = unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) else {
            return true;
        };
        let level = integrity_of(process);
        let _ = CloseHandle(process);
        level
    };
    match (level, own_integrity()) {
        (Some(target), Some(own)) => target > own,
        _ => true,
    }
}
