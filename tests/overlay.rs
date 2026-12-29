//! Interactive smoke test for an unlocked Windows desktop. Never generates
//! system input or sends messages to a window it didn't launch.
use std::{
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONULL,
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

fn locate() -> Option<HWND> {
    unsafe { FindWindowW(w!("WindowsIsland.Rust.Overlay.1"), None).ok() }
}
fn wait<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "Timed out waiting for the overlay");
        sleep(Duration::from_millis(35));
    }
}
fn rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r).unwrap();
    }
    r
}
fn belongs_to(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
    }
    owner == pid
}

fn mirrors(pid: u32) -> Vec<HWND> {
    let mut views = Vec::new();
    let mut after = HWND::default();
    while let Ok(hwnd) =
        unsafe { FindWindowExW(None, after, w!("WindowsIsland.Rust.Mirror.1"), None) }
    {
        if hwnd == after {
            break;
        }
        after = hwnd;
        if belongs_to(hwnd, pid) && unsafe { IsWindowVisible(hwnd).as_bool() } {
            views.push(hwnd);
        }
    }
    views
}

#[derive(Clone, Copy)]
struct Surface {
    hwnd: HWND,
    pid: u32,
    scale: f32,
    work: RECT,
}
impl Surface {
    fn inspect(hwnd: HWND, pid: u32, primary: bool, monitors: &mut Vec<HMONITOR>) -> Self {
        assert!(belongs_to(hwnd, pid));
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            for flag in [
                WS_EX_LAYERED,
                WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST,
            ] {
                assert_eq!(ex & flag.0, flag.0);
            }
            assert_ne!(GetForegroundWindow(), hwnd);
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert!(GetMonitorInfoW(monitor, &mut info).as_bool());
            assert_eq!(info.dwFlags & MONITORINFOF_PRIMARY != 0, primary);
            assert!(
                !monitors.contains(&monitor),
                "two islands on the same monitor"
            );
            monitors.push(monitor);
            let work = info.rcWork;
            let max_scale = ((work.right - work.left) as f32 / 400.).clamp(1., 4.);
            let scale = (GetDpiForWindow(hwnd) as f32 / 96.).clamp(1., max_scale);
            Self {
                hwnd,
                pid,
                scale,
                work,
            }
        }
    }
    fn px(self, n: f32) -> i32 {
        (n * self.scale).round() as i32
    }
    fn centered(self, r: RECT) {
        assert!(
            (r.left + r.right - self.work.left - self.work.right).abs() < 3,
            "island should be centered in its own work area"
        );
        assert!(
            (r.top - self.work.top - self.px(9.)).abs() <= 1,
            "island top inset should scale with its display"
        );
        assert!(unsafe { IsWindowVisible(self.hwnd).as_bool() });
    }
    fn compact(self) -> bool {
        let r = rect(self.hwnd);
        (self.px(37.)..=self.px(41.)).contains(&(r.bottom - r.top))
            && (self.px(132.)..=self.px(280.)).contains(&(r.right - r.left))
    }
    fn panel(self) -> Option<(i32, i32)> {
        let r = rect(self.hwnd);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        (w == self.px(372.)
            && [194., 282., 294.]
                .iter()
                .any(|&height| h == self.px(height)))
        .then_some((w, h))
    }
    fn click(self, x: f32, y: f32) {
        assert!(belongs_to(self.hwnd, self.pid));
        let point = LPARAM((self.px(x) | (self.px(y) << 16)) as isize);
        unsafe {
            PostMessageW(self.hwnd, WM_LBUTTONDOWN, WPARAM(1), point).unwrap();
            PostMessageW(self.hwnd, WM_LBUTTONUP, WPARAM(0), point).unwrap();
        }
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
#[test]
#[ignore = "opens real topmost windows, close any running island first"]
fn native_window_lifecycle() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        assert!(
            locate().is_none(),
            "Close the existing Windows Island before testing"
        );
        let exe = std::env::var_os("ISLAND_TEST_EXE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_windows-island").into());
        // Use an isolated, writable copy. Never save a test drag into the
        // installation or depend on the user's own Skydive/monitor settings.
        let temp = tempfile::tempdir().unwrap();
        let binary = temp.path().join("windows-island.exe");
        std::fs::copy(&exe, &binary).unwrap();
        std::fs::write(temp.path().join("island-settings.ini"),
            "dock_skydive=false\ntrack_chat=false\nall_displays=true\nshow_volume=false\nshow_microphone=false\nshow_brightness=false\nhide_fullscreen=false\n").unwrap();
        let exe = binary;
        let mut app = Process(Command::new(&exe).spawn().unwrap());
        let hwnd = wait(|| locate().filter(|h| IsWindowVisible(*h).as_bool()));
        let pid = app.0.id();
        assert!(belongs_to(hwnd, pid));
        let count = GetSystemMetrics(SM_CMONITORS) as usize;
        let secondary = wait(|| {
            let found = mirrors(pid);
            (found.len() + 1 == count).then_some(found)
        });
        sleep(Duration::from_millis(620));
        let mut monitors = Vec::new();
        // Test mirrors first. The primary is the sole receiver for the SDK.
        let views: Vec<_> = secondary
            .into_iter()
            .chain([hwnd])
            .map(|handle| Surface::inspect(handle, pid, handle == hwnd, &mut monitors))
            .collect();
        assert_eq!(monitors.len(), count);
        let primary = *views.last().unwrap();
        let px = |n| primary.px(n);
        for &view in &views {
            // A live reply can start an animation during the initial survey.
            // Allow the transition to finish before checking the resting size.
            if !view.compact() {
                wait(|| view.compact().then_some(()));
                sleep(Duration::from_millis(260));
            }
            let r = rect(view.hwnd);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            assert!(view.compact());
            view.centered(r);
            println!(
                "Compact {w} x {h}, scale {}, position ({}, {})",
                view.scale, r.left, r.top
            );
            view.click(60., 20.);
            let (pw, ph) = wait(|| view.panel());
            println!("Expanded {pw} x {ph}");
            sleep(Duration::from_millis(240));
            assert_ne!(GetForegroundWindow(), view.hwnd);
            view.centered(rect(view.hwnd));
            for other in views.iter().filter(|other| other.hwnd != view.hwnd) {
                assert!(other.compact(), "unselected display expanded too");
                other.centered(rect(other.hwnd));
            }
            view.click(341., 26.);
            wait(|| view.compact().then_some(()));
            sleep(Duration::from_millis(260));
        }
        println!("Verified independent panels on {count} display(s)");
        // Exercise both sides of the actual process boundary on this desktop.
        use island_sdk::{Activity, Kind, State};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let grouped = || {
            views
                .iter()
                .all(|v| {
                    let r = rect(v.hwnd);
                    r.right - r.left == v.px(280.)
                        && r.bottom - r.top == v.px(40.)
                        && IsWindowVisible(v.hwnd).as_bool()
                })
                .then_some(())
        };
        if let Some(dev) = std::env::var_os("ISLAND_TEST_DEV") {
            let probe = || {
                Command::new(&dev)
                    .args(["serve", &port.to_string(), "--id", "smoke.web", "--once"])
                    .status()
                    .unwrap()
                    .code()
            };
            assert_eq!(probe(), Some(0));
            drop(listener);
            assert_eq!(probe(), Some(1));
            let test = Command::new(&dev)
                .args([
                    "test",
                    "--id",
                    "smoke.cli",
                    "--",
                    "cmd.exe",
                    "/d",
                    "/c",
                    "exit",
                    "7",
                ])
                .status()
                .unwrap();
            assert_eq!(test.code(), Some(7));
            wait(grouped);
            island_sdk::remove("smoke.cli").unwrap();
            println!("Observed live port transitions and preserved failing child exit code 7");
        } else {
            Activity::new("smoke.web", "Local preview", Kind::Server)
                .port(port)
                .state(State::Ready)
                .publish()
                .unwrap();
        }
        let tests = Activity::new("smoke.tests", "Integration tests", Kind::Test);
        tests.clone().progress(45).publish().unwrap();
        tests
            .state(State::Failed)
            .detail("Test failure")
            .publish()
            .unwrap();
        wait(grouped);
        sleep(Duration::from_millis(350));
        println!("SDK activity visible on all {count} displays");
        primary.click(258., 20.);
        wait(|| primary.panel().filter(|(_, h)| *h == px(294.)));
        sleep(Duration::from_millis(330));
        assert_ne!(GetForegroundWindow(), hwnd);
        primary.click(112., 72.); // Highest priority failure, open details.
        sleep(Duration::from_millis(350));
        primary.click(280., 270.); // Dismiss the result.
        sleep(Duration::from_millis(350));
        // A fresh result must take the list back to the compact server or
        // built-in view after removal, regardless of media on this desktop.
        island_sdk::remove("smoke.web").unwrap();
        primary.click(341., 26.);
        wait(|| {
            let r = rect(hwnd);
            (r.bottom - r.top <= px(41.)
                && r.right - r.left < px(280.)
                && r.right - r.left != px(238.))
            .then_some(())
        });
        sleep(Duration::from_millis(320));
        for view in &views {
            let r = rect(view.hwnd);
            assert!(view.compact());
            assert_ne!(r.right - r.left, view.px(238.), "failure was not dismissed");
            assert_ne!(r.right - r.left, view.px(280.), "failure was not dismissed");
        }
        println!("Published tasks, opened the activities panel and dismissed a failure");
        // A real drag is relative to the moving client area. Move the
        // primary and verify secondary windows are unaffected.
        let start = rect(hwnd);
        let before: Vec<_> = views.iter().map(|v| rect(v.hwnd)).collect();
        let dx = px(60.);
        let dy = px(50.);
        let point = |x: i32, y: i32| LPARAM((x | (y << 16)) as isize);
        let down = point(px(45.), px(19.));
        PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), down).unwrap();
        PostMessageW(
            hwnd,
            WM_MOUSEMOVE,
            WPARAM(1),
            point(px(45.) + dx, px(19.) + dy),
        )
        .unwrap();
        wait(|| {
            let r = rect(hwnd);
            ((r.left - start.left - dx).abs() <= 1 && (r.top - start.top - dy).abs() <= 1)
                .then_some(())
        });
        PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), down).unwrap();
        sleep(Duration::from_millis(280));
        assert!(primary.compact(), "drag became a click");
        let moved = rect(hwnd);
        for (i, view) in views.iter().enumerate() {
            if view.hwnd != hwnd {
                assert_eq!(before[i], rect(view.hwnd));
            }
        }
        let mut second = Process(Command::new(&exe).spawn().unwrap());
        let status = wait(|| second.0.try_wait().unwrap());
        assert!(status.success());
        wait(|| views.iter().find_map(|view| view.panel()));
        assert_eq!(mirrors(pid).len() + 1, count);
        assert_eq!(locate(), Some(hwnd));
        println!("Relaunch reached the original instance");
        assert!(belongs_to(hwnd, pid));
        PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert!(wait(|| app.0.try_wait().unwrap()).success());
        assert!(locate().is_none());
        assert!(mirrors(pid).is_empty());
        println!("Clean exit verified");
        let mut reopened = Process(Command::new(&exe).spawn().unwrap());
        let hwnd = wait(|| {
            locate().filter(|h| belongs_to(*h, reopened.0.id()) && IsWindowVisible(*h).as_bool())
        });
        wait(|| {
            let r = rect(hwnd);
            ((r.left - moved.left).abs() <= 1 && (r.top - moved.top).abs() <= 1).then_some(())
        });
        PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert!(wait(|| reopened.0.try_wait().unwrap()).success());
        println!("Standalone drag persisted after restart without moving the other displays");
    }
}
