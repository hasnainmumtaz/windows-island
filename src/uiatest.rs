use super::{Detector, Reply, Tracker};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HINSTANCE, HWND},
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::*,
    },
};

#[test]
#[ignore = "creates a temporary non-activating native window on the desktop"]
fn native_stop_to_send() -> Result<()> {
    exercise_composers(1)
}

#[test]
#[ignore = "creates two temporary non-activating native windows on the desktop"]
fn native_two_chats() -> Result<()> {
    exercise_composers(2)
}

fn exercise_composers(count: usize) -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let mut handles = Vec::new();
        for i in 0..count {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Island UIA test"),
                WS_POPUP | WS_BORDER,
                20,
                100 + i as i32 * 72,
                440,
                62,
                None,
                None,
                instance,
                None,
            )?;
            let button = |label, x| {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("BUTTON"),
                    label,
                    WS_VISIBLE | WS_CHILD | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                    x,
                    10,
                    136,
                    40,
                    window,
                    None,
                    instance,
                    None,
                )
            };
            button(w!("Dictate"), 8)?;
            button(w!("Add files and more"), 150)?;
            let stop = button(w!("Stop"), 292)?;
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            handles.push((window.0 as isize, stop.0 as isize));
        }
        // Keep the owner thread pumping messages while UIA queries the controls.
        let controls = handles.clone();
        let worker = thread::spawn(move || -> Result<_> {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let result = (|| -> Result<_> {
                let mut detector = Detector::new()?;
                let mut tracker = Tracker::default();
                let mut scan = || {
                    for &(window, _) in &controls {
                        let reading = detector.read(HWND(window as _));
                        tracker.record(window, reading, Instant::now());
                    }
                    tracker.snapshot(Instant::now())
                };
                let before = scan();
                SetWindowTextW(HWND(controls[0].1 as _), w!("Send"))?;
                let first_idle = scan();
                let after = scan();
                Ok((before, first_idle, after))
            })();
            CoUninitialize();
            result
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut msg = MSG::default();
        while !worker.is_finished() && Instant::now() < deadline {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            thread::sleep(Duration::from_millis(4));
        }
        for &(window, _) in &handles {
            DestroyWindow(HWND(window as _))?;
        }
        assert!(worker.is_finished(), "UIA test timed out");
        let (before, first_idle, after) = worker.join().unwrap()?;
        assert_eq!(before.len(), count);
        assert!(before.iter().all(|s| s.reply == Reply::Generating));
        assert_eq!(before, first_idle);
        assert_eq!(after.len(), count);
        assert_eq!(after[0].reply, Reply::Finished);
        assert_eq!(after[0].window, handles[0].0);
        assert_eq!(after[1..], before[1..]);
        Ok(())
    }
}
