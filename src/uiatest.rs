use super::{Detector, Reading};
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
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("Island UIA test"),
            WS_POPUP | WS_BORDER,
            20,
            100,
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
        // Keep the owner thread pumping messages while UIA queries the controls.
        let (parent, target) = (window.0 as isize, stop.0 as isize);
        let worker = thread::spawn(move || -> Result<_> {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let result = (|| -> Result<_> {
                let mut detector = Detector::new()?;
                let window = HWND(parent as _);
                let busy = detector.read(window);
                SetWindowTextW(HWND(target as _), w!("Send"))?;
                Ok((busy, detector.read(window)))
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
        DestroyWindow(window)?;
        assert!(worker.is_finished(), "UIA test timed out");
        assert_eq!(worker.join().unwrap()?, (Reading::Busy, Reading::Idle));
        Ok(())
    }
}
