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
fn click(hwnd: HWND, x: i32, y: i32) {
    let point = LPARAM((x | (y << 16)) as isize);
    unsafe {
        PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), point).unwrap();
        PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), point).unwrap();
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
#[ignore = "opens a real topmost window, close any running island first"]
fn native_window_lifecycle() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        assert!(
            locate().is_none(),
            "Close the existing Windows Island before testing"
        );
        let exe = std::env::var_os("ISLAND_TEST_EXE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_windows-island").into());
        let mut app = Process(Command::new(&exe).spawn().unwrap());
        let hwnd = wait(|| locate().filter(|h| IsWindowVisible(*h).as_bool()));
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        assert_eq!(pid, app.0.id());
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
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        let px = |n: f32| (n * scale).round() as i32;
        sleep(Duration::from_millis(620));
        let compact = rect(hwnd);
        let width = compact.right - compact.left;
        let height = compact.bottom - compact.top;
        assert!(width >= px(152.) && width <= px(280.));
        assert!((px(37.)..=px(41.)).contains(&height));
        assert!(((compact.left + compact.right) - GetSystemMetrics(SM_CXSCREEN)).abs() < 3);
        println!(
            "Compact {width} x {height}, scale {scale}, top {}",
            compact.top
        );
        click(hwnd, width / 2, height / 2);
        let panel = || {
            let r = rect(hwnd);
            let h = r.bottom - r.top;
            let w = r.right - r.left;
            (w == px(372.) && (h == px(194.) || h == px(294.))).then_some((w, h))
        };
        let (pw, ph) = wait(panel);
        println!("Expanded {pw} x {ph}");
        sleep(Duration::from_millis(180));
        assert_ne!(GetForegroundWindow(), hwnd);
        click(hwnd, px(341.), px(26.));
        wait(|| {
            let r = rect(hwnd);
            (r.bottom - r.top <= px(41.)).then_some(())
        });
        sleep(Duration::from_millis(250));
        println!("Collapsed successfully");
        // Exercise both sides of the actual process boundary on this desktop.
        use island_sdk::{Activity, Kind, State};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let grouped = || {
            let r = rect(hwnd);
            (r.right - r.left == px(280.) && r.bottom - r.top == px(40.)).then_some(())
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
        click(hwnd, px(258.), px(20.));
        wait(|| panel().filter(|(_, h)| *h == px(294.)));
        sleep(Duration::from_millis(330));
        assert_ne!(GetForegroundWindow(), hwnd);
        click(hwnd, px(112.), px(72.)); // Highest priority failure, open details.
        sleep(Duration::from_millis(350));
        click(hwnd, px(280.), px(270.)); // Dismiss the result.
        sleep(Duration::from_millis(350));
        // A fresh result must take the list back to the compact server or
        // built-in view after removal, regardless of media on this desktop.
        island_sdk::remove("smoke.web").unwrap();
        click(hwnd, px(341.), px(26.));
        wait(|| {
            let r = rect(hwnd);
            (r.bottom - r.top <= px(41.)
                && r.right - r.left < px(280.)
                && r.right - r.left != px(238.))
            .then_some(())
        });
        sleep(Duration::from_millis(320));
        let r = rect(hwnd);
        assert_ne!(r.right - r.left, px(238.), "failure was not dismissed");
        assert_ne!(r.right - r.left, px(280.), "failure was not dismissed");
        println!("Published tasks, opened the activities panel and dismissed a failure");
        let mut second = Process(Command::new(&exe).spawn().unwrap());
        let status = wait(|| second.0.try_wait().unwrap());
        assert!(status.success());
        wait(panel);
        assert_eq!(locate(), Some(hwnd));
        println!("Relaunch reached the original instance");
        PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert!(wait(|| app.0.try_wait().unwrap()).success());
        assert!(locate().is_none());
        println!("Clean exit verified");
    }
}
