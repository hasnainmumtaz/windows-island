#![windows_subsystem = "windows"]

mod appicon;
mod board_ui;
mod hub;
mod prefs;
use hub::{Hub, CHAT, MUSIC, ROWS, TIMER};
use island_core::{Key, Kind, State};
use prefs::Preferences;
mod chat;
mod desktop;
mod draw;
mod host;
mod icons;
mod media;
mod model;
mod presence;
#[cfg(test)]
mod screenshots;
mod tray;
mod ui;
mod update;
mod volume;

use crate::{
    desktop::{Desktop, Info},
    draw::TextCache,
    host::{Event, Window},
    media::{Command, Media, Track},
    model::*,
    tray::{Action, Tray},
    ui::View,
    volume::{Volume, VolumeState},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Result, HSTRING},
    Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn main() {
    if let Err(err) = run() {
        if std::env::args_os().any(|a| a == "--after-update") {
            return;
        }
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(format!("Could not run the island.\n{err}")),
                w!("Windows Island"),
                MB_ICONERROR | MB_OK,
            );
        }
    }
}

fn run() -> Result<()> {
    let Some(mut window) = Window::create()? else {
        return Ok(());
    };
    let mut tray = Tray::new(window.hwnd, window.icon);
    let mut app = App::new();
    let flags: Vec<_> = std::env::args_os().skip(1).collect();
    let rolled_back = flags.iter().any(|a| a == "--update-rolled-back");
    if rolled_back {
        app.prefs.auto_update = false;
        let _ = app.prefs.save();
    }
    let mut updates = update::Updates::new(rolled_back);
    app.visible = !flags.iter().any(|a| a == "--start-hidden");
    app.update(&mut window)?;
    if flags.iter().any(|a| a == "--after-update") {
        use std::io::Write;
        let mut pipe = std::io::stdout().lock();
        let _ = pipe.write_all(b"READY").and_then(|_| pipe.flush());
    }
    let mut events = Vec::new();
    while host::events(&mut events)? {
        if events.is_empty() {
            continue;
        }
        for event in events.drain(..) {
            if let Some(action) = app
                .event(event, &mut window)
                .or_else(|| tray.handle(event.msg, event.l))
            {
                let action = if action == Action::Menu {
                    tray.menu(app.visible, &app.prefs, window.hotkey, &updates)
                } else {
                    Some(action)
                };
                if let Some(a) = action {
                    if a == Action::Exit {
                        return Ok(());
                    }
                    match a {
                        Action::CheckUpdates => updates.start(true),
                        Action::ToggleUpdates => {
                            app.prefs.auto_update = !app.prefs.auto_update;
                            if app.prefs.save().is_err() {
                                tray.notify("Cannot save update preferences in this folder.");
                            }
                            updates.toggle(app.prefs.auto_update);
                        }
                        _ => app.action(a),
                    }
                }
            }
        }
        app.update(&mut window)?;
        if let Some(update) = updates.tick(
            app.prefs.auto_update,
            app.open || app.fullscreen || app.dragging,
            app.focus.phase,
            &app.hub.board,
        ) {
            let hidden = !app.visible;
            drop(tray);
            drop(window);
            drop(app);
            if update.restart(hidden).is_err() {
                unsafe {
                    MessageBoxW(None,w!("Unable to restart Windows Island. Check .island-previous in the installation folder."),w!("Windows Island"),MB_ICONERROR|MB_OK);
                }
            }
            return Ok(());
        }
        if let Some(notice) = updates.notice.take() {
            tray.notify(&notice);
        }
    }
    Ok(())
}

// A queued event may arrive between painting an action and receiving its click.
#[derive(PartialEq, Debug)]
struct Displayed {
    key: Key,
    since: Instant,
    state: State,
    kind: Kind,
    port: Option<u16>,
}
impl From<&island_core::Entry> for Displayed {
    fn from(e: &island_core::Entry) -> Self {
        Self {
            key: e.key.clone(),
            since: e.since,
            state: e.event.state,
            kind: e.event.kind,
            port: e.event.port,
        }
    }
}

struct App {
    desk: Desktop,
    info: Info,
    focus: Focus,
    volume: Volume,
    sound: Option<VolumeState>,
    media: Media,
    track: Option<Arc<Track>>,
    watcher: Option<chat::Watcher>,
    chat_status: Option<chat::Status>,
    chat_icon: Option<tiny_skia::Pixmap>,
    page: Page,
    open: bool,
    prefs: Preferences,
    hub: Hub,
    last_chat: Option<chat::Status>,
    display_keys: Vec<Displayed>,
    display_detail: Option<Displayed>,
    rendered_lead: Option<Key>,
    visible: bool,
    fullscreen: bool,

    dragging: bool,
    wheel: i32,
    hover: Button,
    started: Instant,
    next_info: Instant,
    next_poll: Instant,
    next_draw: Instant,
    collapse: Instant,
    sound_until: Instant,
    charge_until: Instant,
    motion: Motion,
    dirty: bool,
    moving: bool,
    cache: TextCache,
}

fn ms(m: u64) -> Duration {
    Duration::from_millis(m)
}

impl App {
    fn new() -> Self {
        let now = Instant::now();
        let mut volume = Volume::new();
        let prefs = Preferences::load();
        host::accept(prefs.track_dev);
        Self {
            desk: Desktop::read(),
            info: Info::read(),
            focus: Focus::default(),
            sound: volume.poll(),
            volume,
            media: Media::new(),
            track: None,
            watcher: prefs.track_chat.then(chat::Watcher::start),
            chat_status: None,
            chat_icon: None,
            page: Page::Focus,
            open: false,
            prefs,
            hub: Hub::default(),
            last_chat: None,
            display_keys: Vec::new(),
            display_detail: None,
            rendered_lead: None,
            visible: true,
            fullscreen: false,

            dragging: false,
            wheel: 0,
            hover: Button::None,
            started: now,
            next_poll: now,
            next_info: now,
            next_draw: now,
            collapse: now,
            sound_until: now,
            charge_until: now,
            motion: Motion::new(Mode::Idle, now),
            dirty: true,
            moving: false,
            cache: TextCache::default(),
        }
    }

    fn mode(&self, now: Instant) -> Mode {
        if self.open {
            Mode::Panel(self.page)
        } else if self.prefs.show_volume && now < self.sound_until && self.sound.is_some() {
            Mode::Sound
        } else if now < self.charge_until && self.info.battery.is_some() {
            Mode::Charge
        } else {
            self.hub.mode(now)
        }
    }

    fn show_board(&mut self) {
        self.visible = true;
        self.open = true;
        self.page = Page::Activities;
        self.hub.offset = 0;
        self.hub.selected = None;
        self.collapse = Instant::now() + ms(5000);
        self.dirty = true;
    }

    fn expand(&mut self) {
        if !self.hub.board.is_empty()
            && (self.hub.board.len() > 1
                || self.hub.board.get(&CHAT).is_some()
                || matches!(self.hub.mode(Instant::now()), Mode::Work | Mode::Group(_)))
        {
            self.show_board();
            return;
        }
        self.visible = true;
        self.open = true;
        self.page = if self.focus.phase == Phase::Ready && self.track.is_some() {
            Page::Media
        } else {
            Page::Focus
        };
        self.collapse = Instant::now() + ms(4400);
        self.dirty = true;
    }

    fn close(&mut self) {
        self.open = false;
        self.dirty = true;
        if self.dragging {
            self.dragging = false;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    fn action(&mut self, a: Action) {
        self.dirty = true;
        let before = self.prefs;
        match a {
            Action::TogglePanel => {
                if self.open && self.visible {
                    self.close()
                } else {
                    self.expand()
                }
            }
            Action::ToggleVisible => {
                self.visible = !self.visible;
                if !self.visible {
                    self.close();
                }
            }
            Action::TogglePin => {
                self.prefs.pinned = !self.prefs.pinned;
                if self.prefs.pinned && !self.open {
                    self.expand();
                }
                self.collapse = Instant::now() + ms(1250);
            }
            Action::ToggleFullscreen => {
                self.prefs.hide_fullscreen = !self.prefs.hide_fullscreen;
                self.next_poll = Instant::now();
            }
            Action::ToggleVolume => self.prefs.show_volume = !self.prefs.show_volume,
            Action::ShowActivities => self.show_board(),
            Action::ToggleDev => {
                self.prefs.track_dev = !self.prefs.track_dev;
                host::accept(self.prefs.track_dev);
                if !self.prefs.track_dev {
                    self.hub.board.clear_tools();
                }
            }
            Action::ToggleChat => {
                self.prefs.track_chat = !self.prefs.track_chat;
                self.hub.clear_chat();
                self.last_chat = None;
                self.watcher = if self.watcher.is_some() {
                    None
                } else {
                    Some(chat::Watcher::start())
                };
                self.chat_status = None;
            }
            _ => {}
        }
        if before != self.prefs {
            let _ = self.prefs.save();
        }
    }

    fn changed_volume(&mut self, sound: Option<VolumeState>) {
        if self.sound != sound {
            if sound.is_some() && self.sound.is_some() && !self.open && self.visible {
                self.sound_until = Instant::now() + ms(1550);
            }
            self.sound = sound;
            self.dirty = true;
        }
    }
    fn move_slider(&mut self, x: f32) {
        let level = slider(x);
        if self.sound.is_some_and(|s| s.percent != level) {
            let sound = self.volume.set(level);
            self.changed_volume(sound);
        }
    }

    fn hit(&self, win: &Window, x: f32, y: f32) -> Button {
        if !win.contains(x, y) || self.moving {
            return Button::None;
        }
        if self.open
            && matches!(self.page, Page::Focus | Page::Media)
            && self.chat_status.is_some()
            && self.hub.board.get(&CHAT).is_some()
            && y < 47.
            && (10.0..209.0).contains(&x)
        {
            return Button::ShowChat;
        }
        if self.open && self.motion.to != Mode::Panel(self.page) {
            return Button::None;
        }
        let b = button(self.motion.to, self.focus.phase, x, y);
        if matches!(b, Button::OpenServer | Button::Acknowledge)
            && self.hub.detail().map(Displayed::from) != self.display_detail
        {
            return Button::None;
        }
        match b {
            Button::Row(i) | Button::Remove(i) => {
                let Some(row) = self.display_keys.get(i) else {
                    return Button::None;
                };
                let Some(entry) = self.hub.board.get(&row.key) else {
                    return Button::None;
                };
                if row != &Displayed::from(entry) {
                    return Button::None;
                }
                if matches!(b, Button::Remove(_)) && entry.dismissible() {
                    b
                } else {
                    Button::Row(i)
                }
            }
            Button::OpenServer
                if self.hub.detail().is_none_or(|e| {
                    e.event.kind != Kind::Server
                        || e.event.port.is_none()
                        || e.event.state != State::Ready
                }) =>
            {
                Button::None
            }
            Button::Acknowledge if self.hub.detail().is_none_or(|e| !e.dismissible()) => {
                Button::None
            }
            Button::More if self.hub.offset + ROWS >= self.hub.board.len() => Button::None,
            Button::Back if self.hub.offset == 0 => Button::None,
            Button::Clear
                if !self
                    .hub
                    .board
                    .ordered(Instant::now())
                    .iter()
                    .any(|e| matches!(e.event.state, State::Succeeded | State::Cancelled)) =>
            {
                Button::None
            }
            Button::Prev | Button::Next | Button::Play if self.track.is_none() => Button::None,
            Button::Slider | Button::Speaker if self.sound.is_none() => Button::None,
            _ => b,
        }
    }

    fn dismiss(&mut self, key: Key) {
        if key == TIMER {
            self.focus.reset();
        }
        if key == CHAT {
            self.last_chat = None;
        }
        self.hub.board.remove(&key);
        if self.page == Page::Detail {
            self.page = Page::Activities;
        }
    }

    fn choose(&mut self, key: Key) {
        match key {
            TIMER => self.page = Page::Focus,
            MUSIC => self.page = Page::Media,
            CHAT => {
                if self.last_chat.is_some_and(chat::Status::show) {
                    if self.hub.board.get(&CHAT).is_some_and(|e| e.finished()) {
                        self.dismiss(CHAT);
                    }
                    if !self.prefs.pinned {
                        self.close();
                    }
                }
            }
            _ => {
                self.hub.selected = Some(key);
                self.page = Page::Detail;
            }
        }
    }

    fn press(&mut self, win: &Window, b: Button, x: f32) {
        self.dirty = true;
        match b {
            Button::Expand => self.expand(),
            Button::Activities => self.show_board(),
            Button::MediaPage => self.page = Page::Media,
            Button::FocusPage => self.page = Page::Focus,
            Button::DetailBack => self.page = Page::Activities,
            Button::Clear => {
                if self.focus.phase == Phase::Done {
                    self.focus.reset();
                }
                self.hub.board.clear_completed();
            }
            Button::More => self.hub.offset += ROWS,
            Button::Back => self.hub.offset = self.hub.offset.saturating_sub(ROWS),
            Button::Row(i) | Button::Remove(i) => {
                if let Some(key) = self.display_keys.get(i).map(|r| r.key.clone()) {
                    if matches!(b, Button::Remove(_)) {
                        self.dismiss(key)
                    } else {
                        self.choose(key)
                    }
                }
            }
            Button::Acknowledge => {
                if let Some(k) = self.hub.selected.clone() {
                    self.dismiss(k)
                }
            }
            Button::OpenServer => {
                // Never execute a publisher-supplied command, URL or hostname.
                if let Some(port) = self
                    .hub
                    .detail()
                    .filter(|e| e.event.kind == Kind::Server && e.event.state == State::Ready)
                    .and_then(|e| e.event.port)
                {
                    let url = HSTRING::from(format!("http://127.0.0.1:{port}/"));
                    unsafe {
                        windows::Win32::UI::Shell::ShellExecuteW(
                            None,
                            w!("open"),
                            &url,
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                }
            }
            Button::ShowChat => self.choose(CHAT),
            Button::Close => self.close(),
            Button::Pin => self.action(Action::TogglePin),
            Button::Switch => {
                self.page = if self.page == Page::Media {
                    Page::Focus
                } else {
                    Page::Media
                }
            }
            Button::Earlier => self.focus.adjust(-5),
            Button::Later => self
                .focus
                .adjust(if self.focus.seconds() == 60 { 4 } else { 5 }),
            Button::Reset => self.focus.reset(),
            Button::TimerPlay => self.focus.toggle(Instant::now()),
            Button::Prev => self.media.send(Command::Previous),
            Button::Play => self.media.send(Command::Toggle),
            Button::Next => self.media.send(Command::Next),
            Button::Speaker => {
                let s = self.volume.toggle_mute();
                self.changed_volume(s);
            }
            Button::Slider => {
                self.dragging = true;
                unsafe {
                    SetCapture(win.hwnd);
                }
                self.move_slider(x);
            }
            Button::None => {}
        }
        if matches!(b, Button::Reset | Button::TimerPlay) {
            self.hub.set_timer(&self.focus, Instant::now());
        }
    }

    fn event(&mut self, e: Event, win: &mut Window) -> Option<Action> {
        let x = e.l.0 as i16 as f32 / win.scale;
        let y = (e.l.0 >> 16) as i16 as f32 / win.scale;
        match e.msg {
            WM_CLOSE => return Some(Action::Exit),
            WM_HOTKEY => return Some(Action::TogglePanel),
            host::RAISE => self.expand(),
            host::ACTIVITY => {
                for a in host::drain() {
                    if self.prefs.track_dev {
                        self.dirty |= self.hub.board.publish(a, Instant::now());
                    }
                }
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_POWERBROADCAST => {
                self.next_info = Instant::now();
                self.next_poll = Instant::now();
                self.dirty = true;
            }
            WM_RBUTTONUP => return Some(Action::Menu),
            WM_LBUTTONDOWN => self.press(win, self.hit(win, x, y), x),
            WM_MOUSEMOVE if self.dragging => self.move_slider(x),
            WM_LBUTTONUP if self.dragging => {
                self.move_slider(x);
                self.dragging = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            WM_CAPTURECHANGED => self.dragging = false,
            WM_MOUSEWHEEL if self.open && matches!(self.page, Page::Activities | Page::Detail) => {
                if self.page == Page::Activities {
                    let d = (e.w.0 >> 16) as i16;
                    if d > 0 {
                        self.hub.offset = self.hub.offset.saturating_sub(ROWS);
                    }
                    if d < 0 && self.hub.offset + ROWS < self.hub.board.len() {
                        self.hub.offset += ROWS;
                    }
                    self.dirty = true;
                }
            }
            WM_MOUSEWHEEL => {
                self.wheel += (e.w.0 >> 16) as i16 as i32;
                let steps = self.wheel / 120;
                self.wheel %= 120;
                if steps != 0 {
                    let s = self.volume.step(steps * 2);
                    self.changed_volume(s);
                }
            }
            _ => {}
        }
        None
    }

    fn poll(&mut self, now: Instant, win: &Window) {
        if now >= self.next_info {
            self.next_info = now + ms(1000);
            if self.open && matches!(self.page, Page::Activities | Page::Detail) {
                self.dirty = true;
            }
            let info = Info::read();
            if let (Some((_, old)), Some((_, new))) = (self.info.battery, info.battery) {
                if old != new && !self.open {
                    self.charge_until = now + ms(2250);
                }
            }
            let desk = Desktop::read();
            if desk.scale != self.desk.scale {
                self.chat_icon = self.chat_status.and_then(|s| s.icon(desk.scale));
            }
            if desk != self.desk || info != self.info {
                self.dirty = true;
                self.info = info;
                self.desk = desk;
            }
        }
        if now >= self.next_poll {
            self.next_poll = now + ms(120);
            self.fullscreen = self.prefs.hide_fullscreen && self.desk.fullscreen(win.hwnd);
            let chat = self.watcher.as_ref().and_then(chat::Watcher::current);
            if self.chat_status != chat {
                // Keep the icon through the outgoing animation. Do not load
                // the resource on each frame of the text highlight.
                if let Some(status) = chat {
                    self.chat_icon = status.icon(self.desk.scale);
                }
                self.chat_status = chat;
                if chat.is_some() {
                    self.last_chat = chat;
                }
                self.hub.set_chat(chat.map(|s| s.reply), now);
                self.dirty = true;
            }
            let sound = self.volume.poll();
            self.changed_volume(sound);
            let track = self.media.current();
            let changed = match (&self.track, &track) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            };
            if changed {
                self.dirty = true;
                self.track = track;
                self.hub.set_music(self.track.as_deref(), now);
            }
        }
        let before = self.focus.seconds();
        if self.focus.tick(now) {
            self.hub.set_timer(&self.focus, now);
            self.dirty = true;
            // A visual completion state persists until acknowledged.
        }
        if self.focus.seconds() != before {
            self.dirty = true;
        }
    }

    fn update(&mut self, win: &mut Window) -> Result<()> {
        let now = Instant::now();
        self.poll(now, win);
        self.dirty |= self.hub.normalize(now);
        // Expiring a spotlight can switch jobs without changing the pill size or mode.
        let lead = self.hub.board.lead(now).map(|e| &e.key);
        if self.rendered_lead.as_ref() != lead {
            self.rendered_lead = lead.cloned();
            self.dirty = true;
        }
        if self.page == Page::Detail && self.hub.detail().is_none() {
            self.page = Page::Activities;
            self.dirty = true;
        }
        if !self.visible || self.fullscreen {
            win.show(false);
            if self.dragging {
                self.close();
            }
            self.dirty = true;
            return win.timer(380);
        }
        let (x, y) = win.cursor();
        let inside = win.contains(x, y);
        if self.open {
            if inside || self.dragging {
                self.collapse = now + ms(1350);
            }
            let escape = unsafe { GetAsyncKeyState(VK_ESCAPE.0.into()) } < 0;
            if escape || (!self.prefs.pinned && !inside && !self.dragging && now >= self.collapse) {
                self.close();
            }
        }
        let mode = self.mode(now);
        self.motion.retarget(mode, now);
        let (bounds, t) = self.motion.frame(now);
        let was_moving = self.moving;
        self.moving = t < 1.;
        let hover = if self.dragging {
            Button::Slider
        } else {
            self.hit(win, x, y)
        };
        if self.hover != hover || was_moving != self.moving || !win.visible {
            self.dirty = true;
            self.hover = hover;
            if inside {
                host::hand(hover != Button::None);
            }
        }
        let wave = (mode == Mode::Music && self.track.as_ref().is_some_and(|s| s.playing))
            || matches!(mode, Mode::Chat(chat::Reply::Generating))
            || matches!(mode, Mode::Group(Glance::Chat(chat::Reply::Generating)))
            || (mode == Mode::Group(Glance::Music)
                && self.track.as_ref().is_some_and(|s| s.playing))
            || (self.open
                && matches!(self.page, Page::Focus | Page::Media)
                && self
                    .chat_status
                    .is_some_and(|s| s.reply == chat::Reply::Generating));
        if self.dirty || self.moving || (wave && now >= self.next_draw) {
            if self.page == Page::Activities && self.open {
                self.display_keys = self
                    .hub
                    .board
                    .ordered(now)
                    .into_iter()
                    .skip(self.hub.offset)
                    .take(ROWS)
                    .map(Displayed::from)
                    .collect();
            }
            self.display_detail = if self.open && self.page == Page::Detail {
                self.hub.detail().map(Displayed::from)
            } else {
                None
            };
            let view = View {
                hub: &self.hub,
                now,
                info: &self.info,
                track: self.track.as_deref(),
                reply: self
                    .chat_status
                    .filter(|_| self.hub.board.get(&CHAT).is_some())
                    .map(|s| s.reply),
                chat_icon: self.chat_icon.as_ref(),
                focus: &self.focus,
                sound: self.sound,
                pin: self.prefs.pinned,
                hover: self.hover,
                elapsed: now.saturating_duration_since(self.started).as_secs_f32(),
            };
            let (shown, opacity) = if t < 0.22 {
                (self.motion.from, 1. - t / 0.22)
            } else {
                (mode, ((t - 0.22) / 0.56).min(1.))
            };
            let pix = ui::paint(
                &mut self.cache,
                self.desk.scale,
                &view,
                shown,
                bounds,
                opacity,
            );
            win.render(self.desk, &pix)?;
            win.show(true);
            self.next_draw = now + ms(44);
            self.dirty = false;
        }
        win.timer(if self.moving {
            16
        } else if wave {
            50
        } else if self.open {
            85
        } else {
            150
        })
    }
}
