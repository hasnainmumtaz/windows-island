//! Screen geometry and the live information displayed by the island.
use sha2::{Digest, Sha256};
use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT, SYSTEMTIME},
    Graphics::Gdi::{
        ClientToScreen, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW,
        MonitorFromPoint, DISPLAY_DEVICEW, DISPLAY_DEVICE_ACTIVE, HDC, HMONITOR, MONITORINFOEXW,
        MONITOR_DEFAULTTOPRIMARY,
    },
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::GetLocalTime,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GetClassNameW, GetClientRect, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
            GetSystemMetrics, IsIconic, IsWindowVisible, EDD_GET_DEVICE_INTERFACE_NAME,
            SM_CXSCREEN, SM_CYSCREEN,
        },
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desktop {
    pub identity: Option<u128>,
    pub center: i32,
    pub top: i32,
    pub scale: f32,
    // Full monitor in signed virtual-screen coordinates, including reserved strips.
    pub bounds: RECT,
    work: RECT,
}

impl Desktop {
    pub fn read() -> Self {
        let primary = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        Self::monitor(primary).unwrap_or_else(|| {
            let bounds = RECT {
                right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
                bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) },
                ..Default::default()
            };
            Self::from_area(bounds, bounds, unsafe { GetDpiForSystem() })
        })
    }

    /// The primary display owns the origin. Use geometry for the remaining
    /// order because the enumeration order can change on a dock or wake.
    pub fn all() -> Vec<Self> {
        unsafe extern "system" fn visit(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            if let Some(desktop) = Desktop::monitor(monitor) {
                // EnumDisplayMonitors calls us synchronously on this thread.
                unsafe { (*(data.0 as *mut Vec<Desktop>)).push(desktop) };
            }
            BOOL(1)
        }
        let mut screens = Vec::<Desktop>::new();
        let ok = unsafe {
            EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(visit),
                LPARAM((&mut screens as *mut Vec<Self>) as isize),
            )
        };
        if !ok.as_bool() || !screens.iter().any(|d| d.contains(POINT::default())) {
            return vec![Self::read()];
        }
        screens
            .sort_unstable_by_key(|d| (!d.contains(POINT::default()), d.bounds.left, d.bounds.top));
        screens.dedup_by_key(|d| d.bounds);
        screens
    }

    fn monitor(handle: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // GetMonitorInfoW fills the full extended structure when cbSize
        // includes szDevice. Pass the allocation, not just the leading field.
        if !unsafe { GetMonitorInfoW(handle, std::ptr::from_mut(&mut info).cast()) }.as_bool() {
            return None; // Disconnected during enumeration.
        }
        let monitor = info.monitorInfo;
        let bounds = monitor.rcMonitor;
        if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
            return None;
        }
        let (mut x, mut y) = (0, 0);
        if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_err() || x == 0
        {
            x = unsafe { GetDpiForSystem() };
        }
        let mut desktop = Self::from_area(bounds, monitor.rcWork, x);
        desktop.identity = display_identity(&info.szDevice);
        Some(desktop)
    }

    pub(crate) fn from_area(bounds: RECT, area: RECT, dpi: u32) -> Self {
        let area = if area.right > area.left && area.bottom > area.top {
            area
        } else {
            bounds
        };
        let width = area.right - area.left;
        let max_scale = (width as f32 / 400.0).clamp(1.0, 4.0);
        Self {
            identity: None,
            center: area.left + width / 2,
            top: area.top,
            scale: (dpi as f32 / 96.0).clamp(1.0, max_scale),
            bounds,
            work: area,
        }
    }

    /// Store a proportional center and top, not absolute virtual-screen pixels.
    pub fn position(&self, center: i32, top: i32) -> (f32, f32) {
        let area = self.work;
        let snap = (10. * self.scale).round() as i32;
        let x = if (center - self.center).abs() <= snap {
            self.center
        } else {
            center
        };
        let y = if top <= area.top + snap {
            area.top + (9. * self.scale).round() as i32
        } else {
            top
        };
        (
            ((x - area.left) as f32 / (area.right - area.left) as f32).clamp(0., 1.),
            ((y - area.top) as f32 / (area.bottom - area.top) as f32).clamp(0., 1.),
        )
    }

    pub fn origin(
        &self,
        size: (i32, i32),
        preferred: Option<(f32, f32)>,
        dock: Option<crate::skydive::Dock>,
    ) -> (i32, i32) {
        let (w, h) = size;
        let area = self.work;
        if let Some(d) = dock {
            let x = (d.center - w / 2).clamp(
                self.bounds.left,
                (self.bounds.right - w).max(self.bounds.left),
            );
            return (x, d.top);
        }
        let (center, top) = preferred.map_or(
            (self.center, area.top + (9. * self.scale).round() as i32),
            |(x, y)| {
                (
                    area.left + (x * (area.right - area.left) as f32).round() as i32,
                    area.top + (y * (area.bottom - area.top) as f32).round() as i32,
                )
            },
        );
        let inset = (5. * self.scale).round() as i32;
        let limit = |value: i32, lo: i32, hi: i32| {
            let n = inset.min(((hi - lo) / 2).max(0));
            value.clamp(lo + n, (hi - n).max(lo + n))
        };
        (
            limit(center - w / 2, area.left, area.right - w),
            limit(top, area.top, area.bottom - h),
        )
    }

    pub fn contains(&self, point: POINT) -> bool {
        (self.bounds.left..self.bounds.right).contains(&point.x)
            && (self.bounds.top..self.bounds.bottom).contains(&point.y)
    }

    fn covered_by(&self, client: RECT) -> bool {
        client.left <= self.bounds.left
            && client.top <= self.bounds.top
            && client.right >= self.bounds.right
            && client.bottom >= self.bounds.bottom
    }

    pub fn fullscreen(&self, island: HWND) -> bool {
        unsafe {
            let front = GetForegroundWindow();
            if front.0.is_null()
                || front == island
                || front == GetDesktopWindow()
                || front == GetShellWindow()
                || IsIconic(front).as_bool()
                || !IsWindowVisible(front).as_bool()
            {
                return false;
            }

            // Test the client area against the whole display, including the taskbar.
            // Maximized windows often have invisible resize borders beyond the screen.
            let mut rect = RECT::default();
            let mut origin = POINT::default();
            if GetClientRect(front, &mut rect).is_err()
                || !ClientToScreen(front, &mut origin).as_bool()
            {
                return false;
            }
            let client = RECT {
                left: origin.x,
                top: origin.y,
                right: origin.x + rect.right,
                bottom: origin.y + rect.bottom,
            };
            if !self.covered_by(client) {
                return false;
            }
            let mut class = [0u16; 256];
            let len = GetClassNameW(front, &mut class);
            len > 0
                && !matches!(
                    String::from_utf16_lossy(&class[..len as usize]).as_str(),
                    "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                )
        }
    }
}

// A GDI display name (DISPLAY1 etc.) may be reassigned on a primary swap.
// Store only an opaque fingerprint of the monitor's device interface path.
fn display_identity(name: &[u16; 32]) -> Option<u128> {
    if !name.contains(&0) || name[0] == 0 {
        return None;
    }
    for index in 0..16 {
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // The null-terminated adapter name lives through the synchronous call.
        if !unsafe {
            EnumDisplayDevicesW(
                PCWSTR(name.as_ptr()),
                index,
                &mut device,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
        }
        .as_bool()
        {
            break;
        }
        if device.StateFlags & DISPLAY_DEVICE_ACTIVE != 0 && device.DeviceID[0] != 0 {
            let end = device.DeviceID.iter().position(|&c| c == 0)?;
            let path = String::from_utf16(&device.DeviceID[..end]).ok()?;
            let hash = Sha256::digest(path.to_ascii_lowercase());
            return Some(u128::from_be_bytes(hash[..16].try_into().unwrap()));
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub month: u16,
    pub time: String,
    pub date: String,
    pub short_date: String,
    /// Charge percentage and whether AC power is connected.
    pub battery: Option<(u8, bool)>,
}

impl Info {
    pub fn read() -> Self {
        let mut status = SYSTEM_POWER_STATUS::default();
        let battery = unsafe { GetSystemPowerStatus(&mut status) }
            .ok()
            .and_then(|()| battery_status(&status));
        Self::from_local_time(unsafe { GetLocalTime() }, battery)
    }

    fn from_local_time(local: SYSTEMTIME, battery: Option<(u8, bool)>) -> Self {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let weekday = DAYS[local.wDayOfWeek as usize];
        let month = MONTHS[local.wMonth as usize - 1];
        let day = local.wDay;
        let hour = (local.wHour + 11) % 12 + 1;
        let suffix = if local.wHour < 12 { "AM" } else { "PM" };
        Self {
            month: local.wMonth,
            time: format!("{hour}:{:02} {suffix}", local.wMinute),
            date: format!("{weekday}, {month} {day}"),
            short_date: format!("{weekday} {day}"),
            battery,
        }
    }
}

fn battery_status(status: &SYSTEM_POWER_STATUS) -> Option<(u8, bool)> {
    // Flag 128 means no system battery. Windows uses 255 for unknown values.
    (status.BatteryFlag & 0x80 == 0 && status.BatteryLifePercent <= 100)
        .then_some((status.BatteryLifePercent, status.ACLineStatus == 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_position_scales_and_keeps_the_panel_accessible() {
        let a = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1020,
        };
        let d = Desktop::from_area(a, a, 144);
        let pos = d.position(-1560, 510);
        assert_eq!(d.origin((260, 60), Some(pos), None), (-1690, 510));
        let p = d.origin((558, 441), Some(d.position(-10, 990)), None);
        assert!(p.0 + 558 <= 0 && p.1 + 441 <= 1020);
        assert_eq!(
            d.origin((260, 60), Some(d.position(-953, 5)), None),
            d.origin((260, 60), None, None)
        );
        let a = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let bigger = Desktop::from_area(a, a, 96);
        assert_eq!(bigger.origin((200, 40), Some(pos), None), (380, 720));
    }

    #[test]
    fn work_area_respects_offsets_and_caps_scale() {
        let area = RECT {
            left: 40,
            top: 30,
            right: 840,
            bottom: 600,
        };
        let desktop = Desktop::from_area(area, area, 288);
        assert_eq!((desktop.center, desktop.top, desktop.scale), (440, 30, 2.0));
        assert_eq!(Desktop::from_area(area, area, 120).scale, 1.25);
    }

    #[test]
    fn left_display_has_its_own_work_area_dpi_and_fullscreen_boundary() {
        let bounds = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let area = RECT {
            left: -1880,
            bottom: 1014,
            ..bounds
        };
        let left = Desktop::from_area(bounds, area, 120);
        let other = RECT {
            left: 0,
            top: 0,
            right: 2240,
            bottom: 1400,
        };
        let primary = Desktop::from_area(other, other, 144);
        assert_eq!((left.center, left.scale), (-940, 1.25));
        assert_eq!((primary.center, primary.scale), (1120, 1.5));
        assert!(left.contains(POINT { x: -1, y: 0 }));
        assert!(!left.contains(POINT::default()));
        assert!(left.covered_by(bounds));
        assert!(!left.covered_by(area));
        assert!(!primary.covered_by(bounds));
        assert!(!left.covered_by(other));
        let span = RECT {
            left: bounds.left,
            ..other
        };
        assert!(left.covered_by(span) && primary.covered_by(span));
    }

    #[test]
    fn monitor_above_primary_with_top_taskbar() {
        let bounds = RECT {
            left: 320,
            top: -1080,
            right: 2240,
            bottom: 0,
        };
        let area = RECT {
            top: -1020,
            ..bounds
        };
        let upper = Desktop::from_area(bounds, area, 192);
        assert_eq!((upper.center, upper.top, upper.scale), (1280, -1020, 2.0));
        assert!(upper.contains(POINT { x: 320, y: -1080 }));
        assert!(!upper.contains(POINT { x: 320, y: 0 }));
        assert!(!upper.covered_by(area));
        assert!(upper.covered_by(bounds));
    }

    #[test]
    fn local_clock_formats_midnight_noon_and_evening() {
        let mut clock = SYSTEMTIME {
            wMonth: 12,
            wDay: 27,
            wDayOfWeek: 0,
            wMinute: 7,
            ..Default::default()
        };
        let info = Info::from_local_time(clock, None);
        assert_eq!(info.time, "12:07 AM");
        assert_eq!(info.date, "Sun, Dec 27");
        assert_eq!(info.short_date, "Sun 27");
        clock.wHour = 12;
        assert_eq!(Info::from_local_time(clock, None).time, "12:07 PM");
        clock.wHour = 18;
        clock.wMinute = 47;
        assert_eq!(Info::from_local_time(clock, None).time, "6:47 PM");
    }

    #[test]
    fn battery_distinguishes_missing_unknown_and_plugged_in() {
        let mut status = SYSTEM_POWER_STATUS {
            BatteryFlag: 128,
            BatteryLifePercent: 100,
            ACLineStatus: 1,
            ..Default::default()
        };
        assert_eq!(battery_status(&status), None);
        status.BatteryFlag = 1;
        status.BatteryLifePercent = 255;
        assert_eq!(battery_status(&status), None);
        status.BatteryLifePercent = 48;
        assert_eq!(battery_status(&status), Some((48, true)));
        status.ACLineStatus = 0;
        assert_eq!(battery_status(&status), Some((48, false)));
    }
}
