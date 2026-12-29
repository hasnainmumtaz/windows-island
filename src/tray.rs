use crate::prefs::Winter;
use std::mem::size_of;
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

const CALLBACK: u32 = WM_APP + 34;
// The Windows SDK defines this as NIN_SELECT | NINF_KEY.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePanel,
    ShowActivities,
    Menu,
    ToggleVisible,
    TogglePin,
    ToggleFullscreen,
    ToggleDisplays,
    ResetPositions,
    ToggleVolume,
    ToggleMicrophone,
    ToggleBrightness,
    ToggleFocusRing,
    SetWinter(Winter),
    ToggleChat,
    ToggleSkydive,
    ToggleDev,
    SetStartup(bool),
    ToggleUpdates,
    CheckUpdates,
    Exit,
}

/// The caller owns the window and the icon. Keep both valid for this lifetime.
pub struct Tray {
    data: NOTIFYICONDATAW,
    taskbar_created: u32,
    version_four: bool,
}

impl Tray {
    pub fn new(hwnd: HWND, icon: HICON) -> Self {
        let mut tip = [0; 128];
        for (dst, unit) in tip.iter_mut().zip("Windows Island".encode_utf16()) {
            *dst = unit;
        }
        let mut tray = Self {
            data: NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                uCallbackMessage: CALLBACK,
                hIcon: icon,
                szTip: tip,
                ..Default::default()
            },
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            version_four: false,
        };
        tray.add();
        tray
    }

    fn add(&mut self) {
        // Explorer forgets the callback protocol as well as the icon on restart.
        unsafe {
            self.data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.version_four = Shell_NotifyIconW(NIM_ADD, &self.data).as_bool()
                && Shell_NotifyIconW(NIM_SETVERSION, &self.data).as_bool();
        }
    }

    pub fn handle(&mut self, msg: u32, lparam: LPARAM) -> Option<Action> {
        if msg == self.taskbar_created && msg != 0 {
            self.add();
        }
        if msg != CALLBACK {
            return None;
        }
        // Version 4 also supplies mouse messages. Only consume the semantic
        // notifications on that protocol to avoid toggling twice per click.
        match (self.version_four, lparam.0 as u32 & 0xffff) {
            (true, NIN_SELECT | NIN_KEYSELECT) | (false, WM_LBUTTONUP) => Some(Action::TogglePanel),
            (true, WM_CONTEXTMENU) | (false, WM_RBUTTONUP) => Some(Action::Menu),
            _ => None,
        }
    }

    pub fn notify(&self, text: &str) {
        let mut note = self.data;
        note.uFlags = NIF_INFO;
        note.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
        for (out, ch) in note
            .szInfoTitle
            .iter_mut()
            .take(63)
            .zip("Windows Island".encode_utf16())
        {
            *out = ch;
        }
        for (out, ch) in note.szInfo.iter_mut().take(255).zip(text.encode_utf16()) {
            *out = ch;
        }
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &note);
        }
    }

    pub fn menu(
        &self,
        visible: bool,
        prefs: &crate::prefs::Preferences,
        session_only: bool,
        hotkey: bool,
        updates: &crate::update::Updates,
    ) -> Option<Action> {
        let check = |on| if on { MF_CHECKED } else { MF_UNCHECKED };
        let visibility = if visible {
            w!("Hide &island")
        } else {
            w!("Show &island")
        };
        use crate::startup::{self, State};
        let startup_item = match startup::state() {
            State::On => (
                Action::SetStartup(false),
                MF_CHECKED,
                w!("Start with &Windows"),
            ),
            State::Off => (
                Action::SetStartup(true),
                MF_UNCHECKED,
                w!("Start with &Windows"),
            ),
            State::Other => (
                Action::Menu,
                MF_GRAYED,
                w!("Start with Windows (another copy)"),
            ),
            State::Unavailable => (
                Action::Menu,
                MF_GRAYED,
                w!("Start with Windows (unavailable)"),
            ),
        };
        let update_label = HSTRING::from(format!(
            "v{}  ·  {}",
            env!("CARGO_PKG_VERSION"),
            updates.status()
        ));
        let winter_items = [
            (Winter::Auto, w!("Automatic (December to February)")),
            (Winter::On, w!("Always on")),
            (Winter::Off, w!("Off")),
        ];
        let items = [
            (
                Action::TogglePanel,
                MF_STRING,
                if hotkey {
                    w!("Toggle &panel\tCtrl+Alt+Space")
                } else {
                    w!("Toggle &panel")
                },
            ),
            (Action::ShowActivities, MF_STRING, w!("Open &activities")),
            (Action::ToggleVisible, MF_STRING, visibility),
            (Action::Menu, MF_SEPARATOR, PCWSTR::null()),
            (
                Action::TogglePin,
                check(prefs.pinned),
                w!("&Keep panel open"),
            ),
            (
                Action::ToggleDisplays,
                check(prefs.all_displays),
                w!("Show on all &displays"),
            ),
            (
                Action::ResetPositions,
                MF_STRING,
                w!("&Reset island positions"),
            ),
            (
                Action::ToggleFullscreen,
                check(prefs.hide_fullscreen),
                w!("Hide in &full screen"),
            ),
            (
                Action::ToggleVolume,
                check(prefs.show_volume),
                w!("Show &volume changes"),
            ),
            (
                Action::ToggleMicrophone,
                check(prefs.show_microphone),
                w!("Show micr&ophone mute changes"),
            ),
            (
                Action::ToggleBrightness,
                check(prefs.show_brightness),
                w!("Show &brightness changes"),
            ),
            (
                Action::ToggleFocusRing,
                check(prefs.focus_ring),
                w!("Ring when focus e&nds"),
            ),
            (Action::Menu, MF_POPUP, w!("Winter scene")),
            (
                Action::ToggleChat,
                check(prefs.track_chat),
                w!("Track &ChatGPT replies"),
            ),
            (
                Action::ToggleSkydive,
                check(prefs.dock_skydive),
                w!("Dock &Skydive"),
            ),
            (
                Action::ToggleDev,
                check(prefs.track_dev),
                w!("Accept &developer activities"),
            ),
            (Action::Menu, MF_SEPARATOR, PCWSTR::null()),
            startup_item,
            (
                Action::Menu,
                MF_STRING | MF_GRAYED,
                PCWSTR(update_label.as_ptr()),
            ),
            (
                Action::CheckUpdates,
                if updates.can_check() {
                    MF_STRING
                } else {
                    MF_GRAYED
                },
                w!("Check for &updates"),
            ),
            (
                Action::ToggleUpdates,
                if updates.supported() {
                    check(prefs.auto_update)
                } else {
                    MF_GRAYED
                },
                w!("Update auto&matically"),
            ),
            (Action::Menu, MF_SEPARATOR, PCWSTR::null()),
            (Action::Exit, MF_STRING, w!("E&xit Windows Island")),
        ];
        unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor).ok()?;
            let popup = Popup(CreatePopupMenu().ok()?);
            if session_only {
                // Visible even if Windows suppresses balloon notifications.
                AppendMenuW(
                    popup.0,
                    MF_STRING | MF_GRAYED,
                    0,
                    w!("INI preferences apply to this session only"),
                )
                .ok()?;
                AppendMenuW(popup.0, MF_SEPARATOR, 0, PCWSTR::null()).ok()?;
            }
            for (index, &(_, flags, label)) in items.iter().enumerate() {
                if flags == MF_POPUP {
                    let submenu = Popup(CreatePopupMenu().ok()?);
                    for (i, &(setting, text)) in winter_items.iter().enumerate() {
                        AppendMenuW(
                            submenu.0,
                            check(prefs.winter == setting),
                            items.len() + i + 1,
                            text,
                        )
                        .ok()?;
                    }
                    AppendMenuW(popup.0, flags, submenu.0 .0 as usize, label).ok()?;
                    // DestroyMenu on the parent now owns the submenu as well.
                    std::mem::forget(submenu);
                    continue;
                }
                AppendMenuW(popup.0, flags, index + 1, label).ok()?;
            }
            let hwnd = self.data.hWnd;
            // Without this pair, clicking outside a notification-area popup
            // can leave it open or make the next invocation close immediately.
            let _ = SetForegroundWindow(hwnd);
            let id = TrackPopupMenu(
                popup.0,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                hwnd,
                None,
            );
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let index = (id.0 as usize).checked_sub(1)?;
            if index >= items.len() {
                return winter_items
                    .get(index - items.len())
                    .map(|item| Action::SetWinter(item.0));
            }
            items.get(index).map(|item| item.0)
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
        }
    }
}

struct Popup(HMENU);

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}
