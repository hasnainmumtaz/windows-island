//! Dock around Skydive's own WinUI controls. The top-level windows span an
//! entire display, but their window regions tightly bound the real buttons.
//! Nothing here sends input, reads the composer, or changes a Skydive window.
use crate::desktop::Desktop;
use windows::{
    core::w,
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
            Gdi::GetWindowRgnBox,
        },
        UI::WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    hwnd: HWND,
    bounds: RECT,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    // The last (lowest) control in Z order must still be in front of us.
    behind: HWND,
    pub center: i32,
    pub top: i32,
    pub width: f32,
    pub height: f32,
    pub row_y: f32,
}

impl Dock {
    fn layout(desk: Desktop, main: Part, parts: &[Part]) -> Option<Self> {
        let scale = desk.scale;
        let px = |d: f32| (d * scale).round() as i32;
        let b = main.bounds;
        let center = (b.left + b.right) / 2;
        let cy = (b.top + b.bottom) / 2;
        if !desk.contains(POINT { x: center, y: cy })
            || (center - desk.center).abs() > px(96.)
            || (cy - desk.top).abs() > px(140.)
        {
            return None;
        }

        // The voice orb sprouts a close button on hover. Keep its slot
        // centered and leave room for the hover target without a sideways jump.
        let voice = b.right - b.left <= px(104.);
        let center = if voice && (center - desk.center).abs() <= px(12.) {
            desk.center
        } else {
            center
        };
        let mut top = b.top;
        let mut bottom = b.bottom;
        let mut half = (center - b.left).max(b.right - center);
        let mut behind = None;
        for part in parts {
            let r = part.bounds;
            // A monitor transition can split the controls for one poll.
            // Ignore pointer trails, remote annotations and unrelated windows.
            if (r.left + r.right - 2 * center).abs() > px(160.)
                || r.top < b.top - px(36.)
                || r.bottom > b.top + px(280.)
                || !desk.contains(POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                })
            {
                continue;
            }
            half = half.max(center - r.left).max(r.right - center);
            top = top.min(r.top);
            bottom = bottom.max(r.bottom);
            behind = Some(part.hwnd);
        }
        let slot = if voice {
            px(44.)
        } else {
            (b.right - b.left + 1) / 2
        };
        let half = (slot + px(68.)).max(half + px(9.));
        let top = (top - px(5.)).max(desk.top);
        let bottom = bottom + px(5.);
        if bottom <= top
            || !desk.contains(POINT {
                x: center - half,
                y: top,
            })
            || !desk.contains(POINT {
                x: center + half - 1,
                y: bottom - 1,
            })
        {
            return None;
        }
        Some(Self {
            behind: behind?,
            center,
            top,
            width: (half * 2) as f32 / scale,
            height: (bottom - top) as f32 / scale,
            row_y: (cy - top) as f32 / scale,
        })
    }

    // Move only our non-activating, layered window in the topmost band.
    // Skydive retains focus, native hit-testing, accessibility and all shortcuts.
    pub fn place_behind(self, island: HWND) -> bool {
        unsafe {
            if !topmost(self.behind) {
                return false;
            }
            // UIAccess windows already sit above ordinary topmost windows.
            // Never ask Windows to put us in their privileged Z band.
            let mut cursor = island;
            for _ in 0..128 {
                let Ok(prev) = GetWindow(cursor, GW_HWNDPREV) else {
                    break;
                };
                if prev == self.behind {
                    return true;
                }
                cursor = prev;
            }
            SetWindowPos(
                island,
                self.behind,
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .is_ok()
        }
    }
}

fn topmost(hwnd: HWND) -> bool {
    unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

fn control(hwnd: HWND) -> Option<Part> {
    unsafe {
        let mut cloaked = 0u32;
        if !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || !topmost(hwnd)
            || (DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of_val(&cloaked) as u32,
            )
            .is_ok()
                && cloaked != 0)
        {
            return None;
        }
        let mut window = RECT::default();
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut window).ok()?;
        if GetWindowRgnBox(hwnd, &mut r).0 <= 1
            || r.left < 0
            || r.top < 0
            || r.right > window.right - window.left
            || r.bottom > window.bottom - window.top
        {
            return None;
        }
        Some(Part {
            hwnd,
            bounds: RECT {
                left: window.left + r.left,
                top: window.top + r.top,
                right: window.left + r.right,
                bottom: window.top + r.bottom,
            },
        })
    }
}

#[derive(Default)]
pub struct Controls {
    pid: u32,
    identified: bool,
    parts: Vec<Part>,
    main: Option<Part>,
}

impl Controls {
    pub fn read() -> Self {
        // Check the specific, fixed window identity before enumerating siblings.
        // The packaged process can deny image-path queries on some installations.
        // A minimized instance can appear before the active one in Z order.
        let mut after = HWND::default();
        for _ in 0..16 {
            let Ok(hwnd) = (unsafe {
                FindWindowExW(
                    None,
                    after,
                    w!("WinUIDesktopWin32WindowClass"),
                    w!("Skydive"),
                )
            }) else {
                break;
            };
            if hwnd == after {
                break;
            }
            after = hwnd;
            let Some(main) = control(hwnd) else {
                continue;
            };
            let mut controls = Self {
                main: Some(main),
                ..Self::default()
            };
            unsafe {
                if GetWindowThreadProcessId(hwnd, Some(&mut controls.pid)) == 0 {
                    continue;
                }
                if EnumWindows(Some(visit), LPARAM((&mut controls as *mut Self) as isize)).is_ok()
                    && controls.identified
                    && controls.parts.contains(&main)
                {
                    return controls;
                }
            }
        }
        Self::default()
    }

    pub fn dock(&self, desk: Desktop) -> Option<Dock> {
        if !self.identified {
            return None;
        }
        let main = self.main?;
        if !self.parts.contains(&main) {
            return None;
        }
        Dock::layout(desk, main, &self.parts)
    }
}

fn marker(class: &str) -> bool {
    class == "OpenAI.Skydive.Overlay" || class.starts_with("OpenAI.Skydive.Taskbar.")
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
    // Synchronous enumeration, on the calling thread.
    let controls = unsafe { &mut *(data.0 as *mut Controls) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == controls.pid {
        let mut buf = [0; 96];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if marker(&class) {
            controls.identified = true;
        } else if class == "WinUIDesktopWin32WindowClass" {
            if let Some(part) = control(hwnd) {
                controls.parts.push(part);
            }
        }
    }
    BOOL(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn display(left: i32, width: i32, dpi: u32) -> Desktop {
        let rect = RECT {
            left,
            right: left + width,
            top: 0,
            bottom: 1080,
        };
        Desktop::from_area(rect, rect, dpi)
    }
    fn part(id: usize, left: i32, top: i32, right: i32, bottom: i32) -> Part {
        Part {
            hwnd: HWND(id as *mut _),
            bounds: RECT {
                left,
                top,
                right,
                bottom,
            },
        }
    }

    #[test]
    fn type_bar_docks_only_on_its_own_monitor() {
        let main = part(1, -1127, 25, -792, 75);
        let left = display(-1920, 1920, 134);
        let other = display(0, 2240, 134);
        let dock = Dock::layout(left, main, &[main]).unwrap();
        assert!((dock.center + 960).abs() <= 1);
        assert_eq!(dock.top, 18);
        assert!((dock.width - 376.).abs() < 2.);
        assert!((dock.height - 46.).abs() < 1.);
        assert!(Dock::layout(other, main, &[main]).is_none());
    }

    #[test]
    fn voice_label_and_actions_follow_the_orb_across_monitors() {
        let orb = part(1, 1081, 14, 1159, 92);
        let label = part(2, 1061, 82, 1180, 121);
        let buttons = part(3, 1036, 129, 1205, 187);
        let stale = part(4, -1019, 82, -900, 121);
        let screen = display(0, 2240, 134);
        let dock = Dock::layout(screen, orb, &[buttons, orb, label, stale]).unwrap();
        assert_eq!((dock.center, dock.top, dock.behind), (1120, 7, label.hwnd));
        assert_eq!(dock.top + (dock.height * screen.scale).round() as i32, 194);
        let hover = part(1, 1081, -3, 1176, 92);
        let h = Dock::layout(screen, hover, &[buttons, hover, label]).unwrap();
        assert_eq!((h.center, h.width), (dock.center, dock.width));
        assert!(h.top >= 0);
        let small = Dock::layout(screen, orb, &[orb]).unwrap();
        assert!(small.height < dock.height);
        assert_eq!(small.width, dock.width);
    }

    #[test]
    fn require_identity_visible_anchor_and_valid_monitor() {
        let desk = display(0, 1280, 96);
        let main = part(1, 520, 18, 760, 54);
        let mut c = Controls {
            main: Some(main),
            parts: vec![main],
            ..Controls::default()
        };
        assert!(c.dock(desk).is_none());
        c.identified = marker("OpenAI.Skydive.Taskbar.guid");
        assert!(c.dock(desk).is_some());
        c.parts.clear();
        assert!(c.dock(desk).is_none());
        assert!(marker("OpenAI.Skydive.Overlay"));
        assert!(!marker("OpenAI.Skydive.OverlayFake"));
        assert!(!marker("WinUIDesktopWin32WindowClass"));
        for part in [
            part(1, 30, 18, 270, 54),
            part(2, 520, 230, 760, 280),
            part(3, 0, 18, 1280, 54),
        ] {
            assert!(Dock::layout(desk, part, &[part]).is_none());
        }
    }
}
