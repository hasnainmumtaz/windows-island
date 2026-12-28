//! Locate ChatGPT desktop windows by executable name, without reading titles.
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::{CloseHandle, BOOL, HWND, LPARAM},
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::WindowsAndMessaging::*,
    },
};

fn is_chat_path(path: &[u16]) -> bool {
    let name = path
        .rsplit(|&c| c == b'\\' as u16)
        .next()
        .unwrap_or_default();
    name.len() == b"ChatGPT.exe".len()
        && String::from_utf16_lossy(name).eq_ignore_ascii_case("ChatGPT.exe")
}

fn is_chat_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0
        {
            return false;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.is_ok() && is_chat_path(&path[..len as usize])
    }
}

/// Minimized windows still have WS_VISIBLE and remain eligible for monitoring.
pub fn chat_windows() -> Vec<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        if is_chat_window(hwnd) {
            // EnumWindows is synchronous, so this pointer lives for every callback.
            unsafe { (*(data.0 as *mut Vec<HWND>)).push(hwnd) };
        }
        BOOL(1)
    }
    let mut windows = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(visit),
            LPARAM((&mut windows as *mut Vec<HWND>) as isize),
        );
    }
    windows
}

/// A stale handle can be reused by an unrelated app. Check the owner again.
pub fn focus(hwnd: HWND) -> bool {
    if !is_chat_window(hwnd) {
        return false;
    }
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd).as_bool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_the_chatgpt_desktop_executable() {
        let matches = |s: &str| is_chat_path(&s.encode_utf16().collect::<Vec<_>>());
        assert!(matches(r"C:\Program Files\WindowsApps\OpenAI\CHATGPT.EXE"));
        assert!(!matches(r"C:\ChatGPT.exe\chrome.exe"));
        assert!(!matches(r"C:\OtherChatGPT.exe"));
        assert!(!matches("ChatGPT Helper.exe"));
        assert!(!matches("Codex.exe"));
    }
}
