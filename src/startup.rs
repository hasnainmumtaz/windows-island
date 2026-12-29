//! Optional per-user sign-in launch. Windows owns this setting, not the INI.
//! Reading the menu never creates a key or repairs an opt-out.
use std::{env, mem::size_of_val, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    },
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: PCWSTR = w!("Windows Island");
const MAX_COMMAND: usize = 260;
const UNAVAILABLE: &str = "Could not change startup. Check Windows Settings > Apps > Startup.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    Other,
    Unavailable,
}

fn command(path: &Path) -> Option<Vec<u16>> {
    let parent = path.parent()?;
    let folder = parent.file_name().unwrap_or_default().to_string_lossy();
    if !path.is_absolute()
        || !path.file_name()?.eq_ignore_ascii_case("Windows Island.exe")
        || folder.eq_ignore_ascii_case(".island-previous")
        || folder.to_ascii_lowercase().starts_with(".island-update-")
        || parent
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(r"\target\dist\portable")
    {
        return None;
    }
    // Start the visible app. Never persist flags from an updater restart.
    let mut value = vec![b'"' as u16];
    value.extend(path.as_os_str().encode_wide());
    value.extend([b'"' as u16, 0]);
    (value.len() <= MAX_COMMAND + 1).then_some(value)
}

fn read(key: &str, expected: &[u16]) -> State {
    let mut data = [0u16; MAX_COMMAND + 1];
    let mut bytes = size_of_val(&data) as u32;
    // SAFETY: both key strings are terminated and the writable buffer size is in bytes.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND => State::Off,
        ERROR_SUCCESS
            if bytes as usize == size_of_val(expected)
                && data.get(..expected.len()) == Some(expected) =>
        {
            State::On
        }
        ERROR_SUCCESS => State::Other,
        _ => State::Unavailable,
    }
}

fn change(key: &str, expected: &[u16], enable: bool) -> Result<(), &'static str> {
    let desired = if enable { State::On } else { State::Off };
    // Recheck at click time. Never remove or replace another copy's command.
    match read(key, expected) {
        State::Other => return Err("Another Windows Island startup entry already exists."),
        State::Unavailable => return Err(UNAVAILABLE),
        current if current == desired => return Ok(()),
        _ => {}
    }
    // SAFETY: expected is a bounded, NUL-terminated UTF-16 command.
    let result = unsafe {
        if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                NAME,
                REG_SZ.0,
                Some(expected.as_ptr().cast()),
                size_of_val(expected) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), NAME)
        }
    };
    if result != ERROR_SUCCESS || read(key, expected) != desired {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

pub fn state() -> State {
    env::current_exe()
        .ok()
        .and_then(|path| command(&path))
        .map_or(State::Unavailable, |value| read(RUN, &value))
}

pub fn set(enable: bool) -> Result<(), &'static str> {
    let value = env::current_exe()
        .ok()
        .and_then(|path| command(&path))
        .ok_or(UNAVAILABLE)?;
    change(RUN, &value, enable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_only_the_portable_launcher() {
        let path = Path::new(r"D:\Tools & 工作\Windows Island.exe");
        let cmd = command(path).unwrap();
        assert_eq!(
            String::from_utf16(&cmd).unwrap(),
            "\"D:\\Tools & 工作\\Windows Island.exe\"\0"
        );
        for path in [
            r"Windows Island.exe",
            r"D:\target\debug\windows-island.exe",
            r"D:\target\dist\portable\Windows Island.exe",
            r"D:\App\.ISLAND-PREVIOUS\Windows Island.exe",
            r"D:\App\.island-update-mock\Windows Island.exe",
            r"D:\App\island-dev.exe",
        ] {
            assert!(command(Path::new(path)).is_none(), "{path}");
        }
        let long = format!(r"D:\{}\Windows Island.exe", "a".repeat(250));
        assert!(command(Path::new(&long)).is_none());
    }

    #[test]
    fn isolated_registration_is_idempotent_and_preserves_another_copy() {
        // Use a unique, non-startup key. This test never touches the user's Run list.
        let id = tempfile::tempdir().unwrap();
        let key = format!(
            r"Software\IslandTest-{}",
            id.path().file_name().unwrap().to_string_lossy()
        );
        let this = command(Path::new(r"D:\Apps\Windows Island.exe")).unwrap();
        let other = command(Path::new(r"D:\Other\Windows Island.exe")).unwrap();
        assert_eq!(read(&key, &this), State::Off);
        change(&key, &this, true).unwrap();
        change(&key, &this, true).unwrap();
        assert_eq!(read(&key, &this), State::On);
        assert_eq!(read(&key, &other), State::Other);
        for enable in [false, true] {
            assert!(change(&key, &other, enable).is_err());
            assert_eq!(read(&key, &this), State::On);
        }
        change(&key, &this, false).unwrap();
        change(&key, &this, false).unwrap();
        assert_eq!(read(&key, &this), State::Off);
        // SAFETY: the only key removed is the empty test key named above.
        unsafe {
            RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(&key))
                .ok()
                .unwrap()
        }
    }
}
