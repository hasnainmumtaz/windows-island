//! Use the installed app's own icon for its activity indicator.
use crate::draw::Dib;
use tiny_skia::Pixmap;
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND},
        Graphics::Gdi::GdiFlush,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
    },
};

pub fn load(hwnd: HWND, size: i32) -> Option<Pixmap> {
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;

        let side = size.clamp(1, 256);
        let mut dib = Dib::new(side as u32 * 2, side as u32).ok()?;
        let pitch = side as usize * 4;
        for row in dib.bytes().chunks_exact_mut(pitch * 2) {
            row[..pitch].fill(0);
            row[pitch..].fill(255);
        }
        let icon = ["chatgpt-tray-dark.ico", "chatgpt-app-dark.ico"]
            .iter()
            .find_map(|file| {
                let end = path[..len as usize]
                    .iter()
                    .rposition(|&c| c == b'\\' as u16)?;
                let mut name = path[..=end].to_vec();
                name.extend(format!(r"resources\{file}").encode_utf16());
                name.push(0);
                LoadImageW(
                    None,
                    PCWSTR(name.as_ptr()),
                    IMAGE_ICON,
                    side,
                    side,
                    LR_LOADFROMFILE,
                )
                .ok()
                .map(|handle| HICON(handle.0))
            })
            .or_else(|| {
                let mut icon = HICON::default();
                (ExtractIconExW(PCWSTR(path.as_ptr()), 0, Some(&mut icon), None, 1) == 1)
                    .then_some(icon)
            })?;
        let draw = |x| DrawIconEx(dib.dc, x, 0, icon, side, side, 0, None, DI_NORMAL);
        let result = draw(0).and_then(|_| draw(side));
        let _ = GdiFlush();
        let _ = DestroyIcon(icon);
        result.ok()?;

        // Black and white mattes recover coverage even for legacy mask icons
        // for which GDI leaves the alpha bytes undefined.
        let mut pix = Pixmap::new(side as u32, side as u32)?;
        let mut pixels = pix.data_mut().chunks_exact_mut(4);
        for row in dib.bytes().chunks_exact(pitch * 2) {
            let (black, white) = row.split_at(pitch);
            for (b, w) in black.chunks_exact(4).zip(white.chunks_exact(4)) {
                let a = 255 - w[0].saturating_sub(b[0]);
                pixels
                    .next()?
                    .copy_from_slice(&[b[2].min(a), b[1].min(a), b[0].min(a), a]);
            }
        }
        Some(pix)
    }
}
