//! Native layered tool window. Keep Windows callbacks free of Rust App borrows:
//! Win32 can synchronously call the window procedure during another API call.
use crate::{desktop::Desktop, draw::Dib};
use std::cell::{Cell, RefCell};
use tiny_skia::Pixmap;
use windows::{
    core::{w, Error, Result, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            Power::{
                PowerSettingRegisterNotification, PowerSettingUnregisterNotification,
                DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING,
            },
            SystemServices::GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
            Threading::CreateMutexW,
        },
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

// The primary is the only SDK endpoint, hotkey owner, timer and tray host.
const CLASS: PCWSTR = w!("WindowsIsland.Rust.Overlay.1");
const MIRROR: PCWSTR = w!("WindowsIsland.Rust.Mirror.1");
const SNOW: PCWSTR = w!("WindowsIsland.Rust.Snow.1");
pub const RAISE: u32 = WM_APP + 2;
pub const ACTIVITY: u32 = WM_APP + 3;
pub const BRIGHTNESS: u32 = WM_APP + 4;
use island_sdk::{wire, Activity};
#[derive(Clone, Copy)]
pub struct Event {
    pub hwnd: HWND,
    pub msg: u32,
    pub w: WPARAM,
    pub l: LPARAM,
}
thread_local! {
    static EVENTS:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};
    static HAND:Cell<bool>=const{Cell::new(false)};
    static ACCEPT:Cell<bool>=const{Cell::new(false)};
    static INBOX:RefCell<Vec<Activity>>=const{RefCell::new(Vec::new())};
}

pub fn accept(enable: bool) {
    ACCEPT.set(enable);
    if !enable {
        INBOX.with(|q| q.borrow_mut().clear());
    }
}
pub fn drain() -> Vec<Activity> {
    INBOX.with(|q| q.take())
}

// The power manager supplies a DWORD percentage, including the current
// value on registration. Only post the value, never the callback's pointer.
unsafe extern "system" fn brightness_changed(
    context: *const std::ffi::c_void,
    event: u32,
    data: *const std::ffi::c_void,
) -> u32 {
    if event == PBT_POWERSETTINGCHANGE && !data.is_null() {
        let setting = data.cast::<POWERBROADCAST_SETTING>();
        if (*setting).PowerSetting == GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS
            && (*setting).DataLength == size_of::<u32>() as u32
        {
            let percent = std::ptr::addr_of!((*setting).Data)
                .cast::<u32>()
                .read_unaligned();
            let _ = PostMessageW(
                HWND(context.cast_mut()),
                BRIGHTNESS,
                WPARAM(percent as usize),
                LPARAM(0),
            );
        }
    }
    0
}

fn watch_brightness(hwnd: HWND) -> Option<HPOWERNOTIFY> {
    let mut recipient = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(brightness_changed),
        Context: hwnd.0,
    };
    let mut handle = std::ptr::null_mut();
    let status = unsafe {
        PowerSettingRegisterNotification(
            &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
            DEVICE_NOTIFY_CALLBACK,
            HANDLE(std::ptr::from_mut(&mut recipient).cast()),
            &mut handle,
        )
    };
    status.is_ok().then_some(HPOWERNOTIFY(handle as isize))
}

// WM_COPYDATA is synchronous. Decode the bounded copy while it is valid,
// store only owned Rust values, and wake the non-reentrant application loop.
unsafe fn receive(hwnd: HWND, l: LPARAM) -> bool {
    if !ACCEPT.get() || l.0 == 0 {
        return false;
    }
    let data = &*(l.0 as *const COPYDATASTRUCT);
    let len = data.cbData as usize;
    if data.dwData != wire::TAG || len == 0 || len > wire::MAX_BYTES || data.lpData.is_null() {
        return false;
    }
    let bytes = std::slice::from_raw_parts(data.lpData.cast::<u8>(), len);
    let Ok(activity) = wire::decode(bytes) else {
        return false;
    };
    enqueue(activity, || {
        PostMessageW(hwnd, ACTIVITY, WPARAM(0), LPARAM(0)).is_ok()
    })
}

fn enqueue(activity: Activity, wake: impl FnOnce() -> bool) -> bool {
    if !ACCEPT.get() {
        return false;
    }
    INBOX.with(|q| {
        let mut queue = q.borrow_mut();
        if queue.len() >= 128 || (queue.is_empty() && !wake()) {
            return false;
        }
        queue.push(activity);
        true
    })
}

#[cfg(test)]
mod inbox_tests {
    use super::*;

    fn job() -> Activity {
        Activity::new("tests", "Run tests", island_sdk::Kind::Test)
    }

    #[test]
    #[ignore = "requires a display that reports Windows brightness"]
    fn native_brightness_posts_the_initial_percentage() {
        // Receive the initial reading on a private message-only window without
        // changing the user's display or interacting with a running island.
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                None,
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .unwrap();
            let handle = watch_brightness(hwnd).expect("brightness subscription");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            let mut msg = MSG::default();
            while !PeekMessageW(&mut msg, hwnd, BRIGHTNESS, BRIGHTNESS, PM_REMOVE).as_bool()
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            PowerSettingUnregisterNotification(handle).ok().unwrap();
            DestroyWindow(hwnd).unwrap();
            assert_eq!(msg.message, BRIGHTNESS);
            assert!(msg.wParam.0 <= 100);
        }
    }

    #[test]
    fn disabling_discards_pending_events_and_rejects_new_ones() {
        accept(true);
        assert!(enqueue(job(), || true));
        accept(false);
        assert!(drain().is_empty());
        assert!(!enqueue(job(), || panic!("disabled receiver was woken")));
        assert!(drain().is_empty());
    }

    #[test]
    fn a_failed_wakeup_never_strands_an_event_and_capacity_is_bounded() {
        accept(true);
        assert!(!enqueue(job(), || false));
        assert!(drain().is_empty());
        assert!(enqueue(job(), || true));
        for _ in 1..128 {
            assert!(enqueue(job(), || panic!("duplicate wakeup")));
        }
        assert!(!enqueue(job(), || panic!("queue full")));
        assert_eq!(drain().len(), 128);
        assert!(!enqueue(job(), || false));
        assert!(drain().is_empty());
        accept(false);
    }
}

pub fn hand(enabled: bool) {
    if HAND.replace(enabled) != enabled {
        unsafe {
            if let Ok(cursor) = LoadCursorW(None, if enabled { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(cursor);
            }
        }
    }
}

/// The overlay normally leaves keyboard focus alone. Only an explicit click
/// on the time asks for keys, and selecting another app always takes priority.
pub struct EditFocus {
    owner: HWND,
    previous: HWND,
}

impl EditFocus {
    pub fn begin(owner: HWND) -> Self {
        unsafe {
            let previous = GetForegroundWindow();
            if SetForegroundWindow(owner).as_bool() {
                let _ = SetFocus(owner);
            }
            Self { owner, previous }
        }
    }
}

impl Drop for EditFocus {
    fn drop(&mut self) {
        unsafe {
            if GetForegroundWindow() == self.owner && IsWindow(self.previous).as_bool() {
                let _ = SetForegroundWindow(self.previous);
            }
        }
    }
}

// Destroying a secondary display during hot-plug must never quit the app.
unsafe extern "system" fn mirror_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY | WM_COPYDATA | WM_CLOSE => LRESULT(0),
        _ => window_proc(hwnd, msg, w, l),
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => return LRESULT(receive(hwnd, l) as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if let Ok(cursor) = LoadCursorW(None, if HAND.get() { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(cursor);
            }
            return LRESULT(1);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_TIMER
        | WM_KEYDOWN
        | WM_KILLFOCUS
        | WM_CLOSE
        | WM_HOTKEY
        | WM_LBUTTONDOWN
        | WM_LBUTTONUP
        | WM_RBUTTONUP
        | WM_MOUSEWHEEL
        | WM_MOUSEMOVE
        | WM_CAPTURECHANGED
        | WM_DISPLAYCHANGE
        | WM_DPICHANGED
        | WM_SETTINGCHANGE
        | WM_POWERBROADCAST
        | WM_APP..=0xffff => {
            EVENTS.with(|events| {
                let mut events = events.borrow_mut();
                let duplicate = matches!(msg, WM_TIMER | WM_MOUSEMOVE)
                    && events
                        .last()
                        .is_some_and(|last| last.msg == msg && last.hwnd == hwnd);
                if duplicate {
                    events.pop();
                }
                events.push(Event { hwnd, msg, w, l });
            });
            if msg == WM_POWERBROADCAST {
                return LRESULT(1);
            }
            if matches!(msg, WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_KILLFOCUS) {
                return DefWindowProcW(hwnd, msg, w, l);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, w, l)
}

pub fn events(out: &mut Vec<Event>) -> Result<bool> {
    unsafe {
        let mut msg = MSG::default();
        let r = GetMessageW(&mut msg, None, 0, 0).0;
        if r == 0 {
            return Ok(false);
        }
        if r < 0 {
            return Err(Error::from_win32());
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    EVENTS.with(|q| std::mem::swap(&mut *q.borrow_mut(), out));
    Ok(true)
}

unsafe extern "system" fn snow_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE | WM_COPYDATA => LRESULT(0),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

pub struct Window {
    pub hwnd: HWND,
    pub icon: HICON,
    pub hotkey: bool,
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    interval: u32,
    dib: Option<Dib>,
    brightness: Option<HPOWERNOTIFY>,
    lock: Option<HANDLE>,
}

impl Window {
    pub fn create() -> Result<Option<Self>> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let lock = CreateMutexW(None, false, w!("Local\\WindowsIsland.Rust.Single.1"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Ok(existing) = FindWindowW(CLASS, None) {
                    let _ = PostMessageW(existing, RAISE, WPARAM(0), LPARAM(0));
                }
                let _ = CloseHandle(lock);
                return Ok(None);
            }
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let icon = LoadIconW(instance, PCWSTR(1usize as *const u16))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: Some(window_proc),
                hIcon: icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_win32());
            }
            let mirror_class = WNDCLASSW {
                lpszClassName: MIRROR,
                lpfnWndProc: Some(mirror_proc),
                ..class
            };
            if RegisterClassW(&mirror_class) == 0 {
                return Err(Error::from_win32());
            }
            // The decorative strip skips the event queue, hotkey and SDK endpoint.
            // Failing to register this optional class must not block startup.
            let snow_class = WNDCLASSW {
                lpszClassName: SNOW,
                lpfnWndProc: Some(snow_proc),
                ..class
            };
            let _ = RegisterClassW(&snow_class);
            Ok(Some(Self::open(instance, icon, Some(lock), None)?))
        }
    }

    pub fn mirror(&self) -> Result<Self> {
        Self::open(
            unsafe { GetModuleHandleW(None)? }.into(),
            self.icon,
            None,
            None,
        )
    }

    pub fn snow_layer(&self) -> Result<Self> {
        Self::open(
            unsafe { GetModuleHandleW(None)? }.into(),
            self.icon,
            None,
            Some(self.hwnd),
        )
    }

    fn open(
        instance: HINSTANCE,
        icon: HICON,
        lock: Option<HANDLE>,
        owner: Option<HWND>,
    ) -> Result<Self> {
        unsafe {
            let mut style = WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            let class = if owner.is_some() {
                // Pass clicks through the entire layered window, including opaque snow.
                style |= WS_EX_TRANSPARENT;
                SNOW
            } else if lock.is_some() {
                CLASS
            } else {
                MIRROR
            };
            let hwnd = CreateWindowExW(
                style,
                class,
                if owner.is_some() {
                    w!("")
                } else {
                    w!("Windows Island")
                },
                WS_POPUP,
                0,
                0,
                1,
                1,
                owner.unwrap_or_default(),
                None,
                instance,
                None,
            )?;
            let hotkey = lock.is_some()
                && RegisterHotKey(
                    hwnd,
                    1,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_SPACE.0.into(),
                )
                .is_ok();
            Ok(Self {
                hwnd,
                icon,
                hotkey,
                visible: false,
                x: 0,
                y: 0,
                width: 0.,
                height: 0.,
                scale: 1.,
                dib: None,
                interval: 0,
                brightness: lock.and_then(|_| watch_brightness(hwnd)),
                lock,
            })
        }
    }

    pub fn timer(&mut self, ms: u32) -> Result<()> {
        if self.interval != ms {
            if unsafe { SetTimer(self.hwnd, 1, ms, None) } == 0 {
                return Err(Error::from_win32());
            }
            self.interval = ms;
        }
        Ok(())
    }
    pub fn show(&mut self, show: bool) {
        if self.visible != show {
            unsafe {
                let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
            self.visible = show;
        }
    }
    pub fn render(&mut self, desk: Desktop, origin: (i32, i32), pix: &Pixmap) -> Result<()> {
        let w = pix.width();
        let h = pix.height();
        if self
            .dib
            .as_ref()
            .is_none_or(|d| d.width != w || d.height != h)
        {
            self.dib = Some(Dib::new(w, h)?);
        }
        let dib = self.dib.as_mut().unwrap();
        // The DIB and tiny-skia both store premultiplied alpha, with opposite RGB order.
        for (target, src) in dib
            .bytes()
            .chunks_exact_mut(4)
            .zip(pix.data().chunks_exact(4))
        {
            target.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
        }
        (self.x, self.y) = origin;
        self.scale = desk.scale;
        self.width = w as f32 / self.scale;
        self.height = h as f32 / self.scale;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&POINT {
                    x: self.x,
                    y: self.y,
                }),
                Some(&SIZE {
                    cx: w as i32,
                    cy: h as i32,
                }),
                dib.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
        }
        Ok(())
    }
    pub fn cursor(&self) -> (f32, f32) {
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            return (-1., -1.);
        }
        (
            (p.x - self.x) as f32 / self.scale,
            (p.y - self.y) as f32 / self.scale,
        )
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if !self.visible || !(0.0..self.width).contains(&x) || !(0.0..self.height).contains(&y) {
            return false;
        }
        let r = (self.height / 2.).min(30.).min(self.width / 2.);
        let dx = x - x.clamp(r, self.width - r);
        let dy = y - y.clamp(r, self.height - r);
        dx * dx + dy * dy <= r * r
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if let Some(handle) = self.brightness {
                let _ = PowerSettingUnregisterNotification(handle);
            }
            if self.hotkey {
                let _ = UnregisterHotKey(self.hwnd, 1);
            }
            let _ = KillTimer(self.hwnd, 1);
            let _ = DestroyWindow(self.hwnd);
            if let Some(lock) = self.lock {
                let _ = CloseHandle(lock);
            }
        }
    }
}

#[test]
fn snow_layer_lifecycle() -> Result<()> {
    use crate::{draw::TextCache, winter::Drift};

    unsafe {
        // Process-local classes only. Window::create would signal an installed island.
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let mirror = WNDCLASSW {
            hInstance: instance,
            lpszClassName: MIRROR,
            lpfnWndProc: Some(mirror_proc),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&mirror), 0);
        assert_ne!(
            RegisterClassW(&WNDCLASSW {
                lpszClassName: SNOW,
                lpfnWndProc: Some(snow_proc),
                ..mirror
            }),
            0
        );
        let mut owner = Window::open(instance, HICON::default(), None, None)?;
        let desk = Desktop::read();
        let origin = (GetSystemMetrics(SM_XVIRTUALSCREEN) - 1024, desk.top + 48);
        owner.render(desk, origin, &Pixmap::new(172, 38).unwrap())?;
        owner.show(true);
        let mut before = RECT::default();
        GetWindowRect(owner.hwnd, &mut before)?;

        let mut drift = Drift::default();
        let mut cache = TextCache::default();
        let now = std::time::Instant::now();
        drift.update(&owner, desk, now, false, &mut cache);
        let snow = GetWindow(owner.hwnd, GW_ENABLEDPOPUP)?;
        assert_ne!(snow, owner.hwnd);
        assert_eq!(GetWindow(snow, GW_OWNER)?, owner.hwnd);
        assert!(IsWindowVisible(snow).as_bool());
        assert_ne!(GetForegroundWindow(), snow);
        let flags = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        assert_eq!(GetWindowLongW(snow, GWL_EXSTYLE) as u32 & flags.0, flags.0);
        let send = |msg| SendMessageW(snow, msg, WPARAM(0), LPARAM(0)).0;
        assert_eq!(send(WM_NCHITTEST), HTTRANSPARENT as isize);
        assert_eq!(send(WM_MOUSEACTIVATE), MA_NOACTIVATE as isize);
        let mut strip = RECT::default();
        GetWindowRect(snow, &mut strip)?;
        assert_eq!((strip.left, strip.right), (before.left, before.right));
        assert!(strip.top < before.top && strip.bottom >= before.top);

        drift.pause();
        assert!(!IsWindowVisible(snow).as_bool());
        drift.update(&owner, desk, now, false, &mut cache);
        assert!(IsWindowVisible(snow).as_bool());
        let mut after = RECT::default();
        GetWindowRect(owner.hwnd, &mut after)?;
        assert_eq!(after, before);

        // A settled bank still follows a drag and an activity width change.
        let moved = (origin.0 + 60, origin.1 + 45);
        owner.render(desk, moved, &Pixmap::new(222, 40).unwrap())?;
        drift.update(&owner, desk, now, false, &mut cache);
        GetWindowRect(snow, &mut strip)?;
        GetWindowRect(owner.hwnd, &mut after)?;
        assert_eq!((strip.left, strip.right), (after.left, after.right));
        assert!(strip.top < after.top && strip.bottom >= after.top);
        drop(drift);
        assert!(!IsWindow(snow).as_bool());
        drop(owner);
        UnregisterClassW(SNOW, instance)?;
        UnregisterClassW(MIRROR, instance)
    }
}
