//! Screen geometry and the live information displayed by the island.
use std::mem::size_of;
use windows::Win32::{
    Foundation::{HWND, POINT, RECT, SYSTEMTIME},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    },
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::GetLocalTime,
    },
    UI::{
        HiDpi::GetDpiForSystem,
        WindowsAndMessaging::{
            GetClassNameW, GetClientRect, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
            GetSystemMetrics, IsIconic, IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
        },
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desktop {
    pub center: i32,
    pub top: i32,
    pub scale: f32,
}

impl Desktop {
    pub fn read() -> Self {
        // The primary monitor always contains the origin. Its work area excludes
        // reserved strips such as a taskbar along the top or left.
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let primary = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        let area = if unsafe { GetMonitorInfoW(primary, &mut monitor) }.as_bool() {
            monitor.rcWork
        } else {
            RECT {
                right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
                ..Default::default()
            }
        };
        Self::from_area(area, unsafe { GetDpiForSystem() })
    }

    fn from_area(area: RECT, dpi: u32) -> Self {
        let width = area.right - area.left;
        let max_scale = (width as f32 / 400.0).clamp(1.0, 4.0);
        Self {
            center: area.left + width / 2,
            top: area.top,
            scale: (dpi as f32 / 96.0).clamp(1.0, max_scale),
        }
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
                || origin.x > 0
                || origin.y > 0
                || origin.x + rect.right < GetSystemMetrics(SM_CXSCREEN)
                || origin.y + rect.bottom < GetSystemMetrics(SM_CYSCREEN)
            {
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

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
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
    fn work_area_respects_offsets_and_caps_scale() {
        let area = RECT {
            left: 40,
            top: 30,
            right: 840,
            bottom: 600,
        };
        let desktop = Desktop::from_area(area, 288);
        assert_eq!((desktop.center, desktop.top, desktop.scale), (440, 30, 2.0));
        assert_eq!(Desktop::from_area(area, 120).scale, 1.25);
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
