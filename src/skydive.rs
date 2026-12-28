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
            Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, GetWindowRgnBox, PtInRegion},
        },
        UI::WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    hwnd: HWND,
    pid: u32,
    bounds: RECT,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Align {
    Left,
    Right,
    Center,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    align: Align,
    // The last (lowest) control in Z order must still be in front of us.
    behind: HWND,
    pid: u32,
    pub center: i32,
    pub top: i32,
    pub width: f32,
    pub height: f32,
    pub row_y: f32,
}

impl Dock {
    pub fn slots(self, width: f32) -> (f32, f32) {
        match self.align {
            Align::Left => (width - 101., width - 37.),
            Align::Right => (37., 101.),
            Align::Center => (37., width - 37.),
        }
    }

    pub fn hit(self, width: f32, x: f32, y: f32) -> bool {
        let (clock, status) = self.slots(width);
        (y - self.row_y).abs() < 23. && ((x - clock).abs() < 33. || (x - status).abs() < 33.)
    }

    fn layout(desk: Desktop, main: Part, parts: &[Part]) -> Option<Self> {
        let scale = desk.scale;
        let px = |d: f32| (d * scale).round() as i32;
        let b = main.bounds;
        let cx = b.left + (b.right - b.left) / 2;
        let cy = b.top + (b.bottom - b.top) / 2;
        let display = desk.bounds;
        if !desk.contains(POINT { x: cx, y: cy }) || (cy - display.top).abs() > px(160.) {
            return None;
        }
        let voice = b.right - b.left <= px(104.);
        let mut top = b.top;
        let mut bottom = b.bottom;
        let mut left = b.left;
        let mut right = b.right;
        let mut behind = None;
        for part in parts {
            let r = part.bounds;
            if (r.left + r.right - 2 * cx).abs() > px(160.)
                || r.top < b.top - px(36.)
                || r.bottom > b.top + px(280.)
                || !desk.contains(POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                })
            {
                continue;
            }
            left = left.min(r.left);
            right = right.max(r.right);
            top = top.min(r.top);
            bottom = bottom.max(r.bottom);
            behind = Some(part.hwnd);
        }
        let slot = if voice {
            px(44.)
        } else {
            (b.right - b.left + 1) / 2
        };
        let half = (slot + px(72.)).max((cx - left).max(right - cx) + px(7.));
        if half * 2 > display.right - display.left {
            return None;
        }
        // At either edge, move both readouts to the free side. Leave the
        // native field exactly where the user put it, including its mic.
        let (center, align) = if cx - half < display.left {
            ((left - px(5.)).max(display.left) + half, Align::Left)
        } else if cx + half > display.right {
            ((right + px(5.)).min(display.right) - half, Align::Right)
        } else {
            (cx, Align::Center)
        };
        let center = center.clamp(display.left + half, display.right - half);
        let top = (top - px(5.)).max(display.top);
        let bottom = bottom + px(5.);
        if bottom <= top || bottom > display.bottom {
            return None;
        }
        Some(Self {
            behind: behind?,
            pid: main.pid,
            align,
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
            let mut pid = 0;
            if GetWindowThreadProcessId(self.behind, Some(&mut pid)) == 0
                || pid != self.pid
                || !IsWindowVisible(self.behind).as_bool()
                || !topmost(self.behind)
            {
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

// A floating close affordance enlarges the input region equally above
// and to the right. Measure the top at the horizontal middle of the field
// to remove just that protrusion, independent of its position and DPI.
fn body(hwnd: HWND, mut r: RECT) -> RECT {
    unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_invalid() {
            return r;
        }
        if GetWindowRgn(hwnd, region).0 > 1 {
            r = field_bounds(r, |x, y| PtInRegion(region, x, y).as_bool());
        }
        let _ = DeleteObject(region);
    }
    r
}

fn field_bounds(mut r: RECT, includes: impl Fn(i32, i32) -> bool) -> RECT {
    let mid = (r.left + r.right) / 2;
    let inner = r.left + 2 * (r.right - r.left) / 5;
    let max = ((r.bottom - r.top) / 2).min(96);
    if let Some(extra) =
        (0..=max).find(|&dy| includes(mid, r.top + dy) || includes(inner, r.top + dy))
    {
        if extra > 0 && extra * 2 < r.right - r.left {
            r.top += extra;
            r.right -= extra;
        }
    }
    r
}

fn control(hwnd: HWND, pid: u32, anchor: bool) -> Option<Part> {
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
        if anchor {
            r = body(hwnd, r);
        }
        Some(Part {
            hwnd,
            pid,
            bounds: RECT {
                left: window.left + r.left,
                top: window.top + r.top,
                right: window.left + r.right,
                bottom: window.top + r.bottom,
            },
        })
    }
}

/// While dragging, WinUI briefly expands its input region across the
/// monitor. Keep the last real control size and the pointer's grab offset
/// until Skydive supplies the final position.
#[derive(Default)]
pub struct Follow {
    last: Option<Anchor>,
}
struct Anchor {
    part: Part,
    window_top: i32,
    grab: i32,
}
impl Follow {
    pub fn read(&mut self) -> Controls {
        let controls = Controls::read();
        let geometry = controls.main.and_then(|main| {
            let mut cursor = POINT::default();
            let mut window = RECT::default();
            unsafe {
                GetCursorPos(&mut cursor).ok()?;
                GetWindowRect(main.hwnd, &mut window).ok()?;
            }
            Some((cursor.x, window))
        });
        self.follow(controls, geometry)
    }

    fn follow(&mut self, mut controls: Controls, geometry: Option<(i32, RECT)>) -> Controls {
        let last = self.last.take();
        let (Some(main), Some((cursor_x, window))) = (controls.main, geometry) else {
            return Controls::default();
        };
        let b = main.bounds;
        let width = b.right - b.left;
        if width <= 0
            || window.left >= window.right
            || !controls.identified
            || !controls.parts.contains(&main)
        {
            return Controls::default();
        }
        if width < (window.right - window.left) * 9 / 10 {
            let grab = cursor_x - b.left;
            self.last = Some(Anchor {
                part: main,
                window_top: window.top,
                grab: if (0..width).contains(&grab) {
                    grab
                } else {
                    width / 2
                },
            });
            return controls;
        }
        let Some(anchor) = last.filter(|a| a.part.hwnd == main.hwnd && a.part.pid == main.pid)
        else {
            // A newly opened or recycled full-width window has no known field yet.
            return Controls::default();
        };
        let mut new = anchor.part;
        let width = new.bounds.right - new.bounds.left;
        let left =
            (cursor_x - anchor.grab).clamp(window.left, (window.right - width).max(window.left));
        new.bounds.left = left;
        new.bounds.right = left + width;
        // Offset monitors may have different virtual Y origins.
        let dy = window.top - anchor.window_top;
        new.bounds.top += dy;
        new.bounds.bottom += dy;
        controls.main = Some(new);
        for part in &mut controls.parts {
            if part.hwnd == main.hwnd {
                *part = new;
            }
        }
        self.last = Some(anchor);
        controls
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
            let mut pid = 0;
            if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) } == 0 {
                continue;
            }
            let Some(main) = control(hwnd, pid, true) else {
                continue;
            };
            let mut controls = Self {
                pid,
                main: Some(main),
                ..Self::default()
            };
            unsafe {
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
            if let Some(part) = control(hwnd, pid, controls.main.is_some_and(|p| p.hwnd == hwnd)) {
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
            pid: 42,
            bounds: RECT {
                left,
                top,
                right,
                bottom,
            },
        }
    }

    fn controls(main: Part) -> Controls {
        Controls {
            pid: main.pid,
            identified: true,
            main: Some(main),
            parts: vec![main],
        }
    }

    #[test]
    fn drag_tracks_grab_offset_and_accepts_final_native_geometry() {
        let mut tracker = Follow::default();
        let desk = display(0, 1920, 96);
        let field = part(1, 520, 18, 760, 54);
        let wide = part(1, 0, 18, 1920, 54);
        let sample =
            |tracker: &mut Follow, part, x| tracker.follow(controls(part), Some((x, desk.bounds)));
        sample(&mut tracker, field, 550);
        let moved = sample(&mut tracker, wide, 900);
        assert_eq!(moved.main, Some(part(1, 870, 18, 1110, 54)));
        assert_eq!(moved.dock(desk).unwrap().center, 990);
        let clamped = sample(&mut tracker, wide, 1920);
        assert_eq!(clamped.main.unwrap().bounds.right, 1920);
        let released = part(1, 300, 20, 540, 56);
        assert_eq!(sample(&mut tracker, released, 1300).main, Some(released));
        assert_eq!(
            sample(&mut tracker, wide, 600).dock(desk).unwrap().center,
            600
        );
    }

    #[test]
    fn drag_between_offset_displays_tracks_native_y_origin_without_drift() {
        let mut tracker = Follow::default();
        let desk = display(0, 1920, 96);
        let other = RECT {
            left: -1920,
            top: -420,
            right: 0,
            bottom: 660,
        };
        let field = part(1, 520, 18, 760, 54);
        tracker.follow(controls(field), Some((540, desk.bounds)));
        let wide = part(1, -1920, -402, 0, -366);
        for x in [-960, -850] {
            let moved = tracker.follow(controls(wide), Some((x, other)));
            assert!(moved.dock(desk).is_none());
            let dock = moved.dock(Desktop::from_area(other, other, 96)).unwrap();
            assert_eq!((dock.center, dock.top), (x + 100, -407));
        }
    }

    #[test]
    fn disappearance_missing_geometry_or_changed_owner_invalidates_drag() {
        let desk = display(0, 1920, 96);
        let field = part(1, 520, 18, 760, 54);
        let wide = part(1, 0, 18, 1920, 54);
        let geometry = Some((630, desk.bounds));
        for (next, sample) in [
            (Controls::default(), None),
            (controls(wide), None),
            (controls(part(2, 0, 18, 1920, 54)), geometry),
            (controls(Part { pid: 99, ..wide }), geometry),
            (
                Controls {
                    parts: vec![],
                    ..controls(wide)
                },
                geometry,
            ),
        ] {
            let mut tracker = Follow::default();
            tracker.follow(controls(field), geometry);
            assert!(tracker.follow(next, sample).dock(desk).is_none());
            assert!(tracker
                .follow(controls(wide), geometry)
                .dock(desk)
                .is_none());
            assert!(tracker
                .follow(controls(field), geometry)
                .dock(desk)
                .is_some());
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
        assert!((dock.width - 384.).abs() < 2.);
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
        let mut hover = part(1, 1081, -3, 1176, 92);
        hover.bounds = field_bounds(hover.bounds, |x, y| y >= 14 || x >= 1142);
        assert_eq!(hover, orb);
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
            part(1, -800, 18, -560, 54),
            part(2, 520, 230, 760, 280),
            part(3, 0, 18, 1280, 54),
        ] {
            assert!(Dock::layout(desk, part, &[part]).is_none());
        }
    }

    #[test]
    fn both_ends_of_the_screen_keep_the_native_controls_free() {
        let desk = display(-1920, 1920, 134);
        let a = part(1, -1892, 25, -1557, 75);
        let b = part(1, -363, 25, -28, 75);
        for (p, align) in [(a, Align::Left), (b, Align::Right)] {
            let d = Dock::layout(desk, p, &[p]).unwrap();
            assert_eq!(d.align, align);
            let x = d.center - (d.width * desk.scale / 2.).round() as i32;
            let (clock, activity) = d.slots(d.width);
            for slot in [clock, activity] {
                let sx = x + (slot * desk.scale).round() as i32;
                assert!(sx < p.bounds.left - 40 || sx > p.bounds.right + 40);
                assert!(d.hit(d.width, slot, d.row_y));
            }
            assert!(x >= -1920 && x + (d.width * desk.scale).round() as i32 <= 0);
            assert!(!d.hit(
                d.width,
                ((p.bounds.left + p.bounds.right) / 2 - x) as f32 / desk.scale,
                d.row_y
            ));
        }
    }
    #[test]
    fn close_button_does_not_reposition_the_field() {
        let screen = display(-1920, 1920, 134);
        for left in [-1892, -1127, -362] {
            let resting = part(1, left, 25, left + 335, 75);
            let mut hover = part(1, left, 8, left + 352, 75);
            hover.bounds = field_bounds(hover.bounds, |x, y| y >= 25 || x >= left + 310);
            let normal = Dock::layout(screen, resting, &[resting]).unwrap();
            let adjusted = Dock::layout(screen, hover, &[hover]).unwrap();
            assert_eq!(normal, adjusted);
            assert_eq!(
                normal.top + (normal.row_y * screen.scale).round() as i32,
                50
            );
        }
    }
}
