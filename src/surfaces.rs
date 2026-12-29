//! One native drawing surface per display. Data and the expanded panel are
//! shared by the app, while geometry, animation and hit testing are local.
use crate::{
    desktop::Desktop,
    draw::TextCache,
    host::Window,
    hub::Hub,
    model::{Button, Mode, Motion},
};
use std::time::Instant;
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

pub struct Surface {
    // Drop the owned strip before its owner when a display is removed.
    pub drift: crate::winter::Drift,
    pub window: Window,
    pub desk: Desktop,
    pub dock: Option<crate::skydive::Dock>,
    pub fullscreen: bool,
    pub chat_icon: Option<tiny_skia::Pixmap>,
    pub motion: Motion,
    pub moving: bool,
    pub winter: crate::winter::Scene,
    pub hover: Button,
    pub cache: TextCache,
}

impl Surface {
    pub fn new(window: Window, desk: Desktop) -> Self {
        Self {
            drift: crate::winter::Drift::default(),
            window,
            desk,
            dock: None,
            fullscreen: false,
            chat_icon: None,
            motion: Motion::new(Mode::Idle, Instant::now()),
            moving: false,
            winter: crate::winter::Scene::default(),
            hover: Button::None,
            cache: TextCache::default(),
        }
    }

    pub fn panel_x(&self, x: f32) -> f32 {
        if self.dock.is_some() && matches!(self.motion.to, Mode::Panel(_)) {
            x - (self.window.width - self.motion.to.size().0) * 0.5
        } else {
            x
        }
    }

    pub fn refresh_icon(&mut self, hub: &Hub) {
        // Preserve the old mark during the outgoing animation.
        if let Some(icon) = hub.chat_icon(self.desk.scale) {
            self.chat_icon = Some(icon);
        }
    }

    pub fn under_pointer(screens: &[Surface]) -> usize {
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_ok() {
            if let Some(i) = screens
                .iter()
                .position(|s| !s.fullscreen && s.desk.contains(p))
            {
                return i;
            }
        }
        screens.iter().position(|s| !s.fullscreen).unwrap_or(0)
    }
}

// Slot zero is the permanent tray/SDK host. Only mirrors are created or
// destroyed when displays are rearranged, disconnected or disabled.
pub fn reconcile(screens: &mut Vec<Surface>, all: bool, hub: &Hub) -> bool {
    let desks = if all {
        Desktop::all()
    } else {
        vec![Desktop::read()]
    };
    if desks.is_empty() {
        return false;
    }
    let mut changed = screens.len() != desks.len();
    screens.truncate(desks.len());
    for (i, desk) in desks.into_iter().enumerate() {
        if let Some(screen) = screens.get_mut(i) {
            if screen.desk != desk {
                if screen.desk.scale != desk.scale {
                    screen.chat_icon = hub.chat_icon(desk.scale);
                    screen.cache = TextCache::default();
                }
                screen.desk = desk;
                changed = true;
            }
        } else {
            // Keep the primary working if the display driver is still starting.
            // Polling will retry any missing display on the next layout update.
            let Ok(window) = screens[0].window.mirror() else {
                break;
            };
            let mut screen = Surface::new(window, desk);
            screen.refresh_icon(hub);
            screens.push(screen);
        }
    }
    changed
}
