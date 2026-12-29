#![windows_subsystem = "windows"]

mod appicon;
mod board_ui;
mod hub;
mod prefs;
use hub::{chat_key, Hub, MUSIC, ROWS, STOPWATCH, TIMER};
use island_core::{Key, Kind, State};
use prefs::{Preferences, SettingsFile};
mod chat;
mod desktop;
mod draw;
mod duration_edit;
mod feedback;
mod focus;
mod host;
mod icons;
mod media;
mod model;
mod palette;
mod presence;
#[cfg(test)]
mod screenshots;
mod skydive;
mod startup;
mod stopwatch;
mod surfaces;
mod tray;
mod ui;
mod update;
mod volume;
mod winter;

use crate::{
    desktop::{Desktop, Info},
    duration_edit::{EditAction, Editor},
    feedback::Feedback,
    host::{Event, Window},
    media::{Command, Media, Track},
    model::*,
    stopwatch::Stopwatch,
    surfaces::Surface,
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
    let Some(window) = Window::create()? else {
        return Ok(());
    };
    let mut tray = Tray::new(window.hwnd, window.icon);
    let mut screens = vec![Surface::new(window, Desktop::read())];
    let mut app = App::new();
    let flags: Vec<_> = std::env::args_os().skip(1).collect();
    let rolled_back = flags.iter().any(|a| a == "--update-rolled-back");
    if rolled_back {
        app.prefs.auto_update = false;
        app.settings.save(&app.prefs);
    }
    let mut updates = update::Updates::new(rolled_back);
    let mut warning = app.settings.warning();
    if let Some(message) = warning {
        // Avoid promising a permanent opt-out when recovery could only
        // disable updates in memory.
        updates.notice = None;
        if rolled_back {
            tray.notify(&format!(
                "Previous version restored. Updates are off for this session. {message}"
            ));
        } else {
            tray.notify(message);
        }
    }
    app.visible = !flags.iter().any(|a| a == "--start-hidden");
    app.update(&mut screens)?;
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
            let Some(index) = screens.iter().position(|s| s.window.hwnd == event.hwnd) else {
                continue;
            };
            if let Some(action) = app.event(event, index, &screens[index]).or_else(|| {
                (index == 0)
                    .then(|| tray.handle(event.msg, event.l))
                    .flatten()
            }) {
                let action = if action == Action::Menu {
                    tray.menu(
                        app.visible,
                        &app.prefs,
                        app.settings.warning().is_some(),
                        screens[0].window.hotkey,
                        &updates,
                    )
                } else {
                    Some(action)
                };
                if let Some(a) = action {
                    if a == Action::Exit {
                        return Ok(());
                    }
                    match a {
                        Action::SetStartup(enabled) => {
                            if let Err(message) = startup::set(enabled) {
                                tray.notify(message);
                            }
                        }
                        Action::CheckUpdates => updates.start(true),
                        Action::ToggleUpdates => {
                            app.prefs.auto_update = !app.prefs.auto_update;
                            app.settings.save(&app.prefs);
                            updates.toggle(app.prefs.auto_update);
                        }
                        _ => {
                            if matches!(a, Action::ShowActivities)
                                || (!app.open
                                    && matches!(a, Action::TogglePin | Action::TogglePanel))
                            {
                                app.panel = if event.msg == WM_RBUTTONUP {
                                    index
                                } else {
                                    Surface::under_pointer(&screens)
                                };
                            }
                            app.action(a);
                        }
                    }
                }
            }
        }
        app.update(&mut screens)?;
        if warning != app.settings.warning() {
            warning = app.settings.warning();
            if let Some(message) = warning {
                tray.notify(message);
            }
        }
        if let Some(update) = updates.tick(
            app.prefs.auto_update,
            app.open
                || screens.iter().any(|s| s.fullscreen || s.dock.is_some())
                || app.dragging
                || app.grab.is_some(),
            app.focus.phase,
            &app.hub.board,
        ) {
            let hidden = !app.visible;
            drop(tray);
            drop(screens);
            drop(app);
            if update.restart(hidden).is_err() {
                unsafe {
                    MessageBoxW(None,w!("Windows Island could not restart. Close any running Island tools. Check .island-previous in the installation folder and restore the previous app and CLI together."),w!("Windows Island"),MB_ICONERROR|MB_OK);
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

fn server_port(displayed: Option<&Displayed>, current: Option<&island_core::Entry>) -> Option<u16> {
    let entry = current?;
    if entry.event.kind == Kind::Server
        && entry.event.state == State::Ready
        && displayed? == &Displayed::from(entry)
    {
        entry.event.port
    } else {
        None
    }
}

// A click opens the panel on release. Crossing the drag threshold changes
// only the standalone position of the display where the gesture began.
struct Grab {
    screen: usize,
    hwnd: windows::Win32::Foundation::HWND,
    down: (i32, i32),
    origin: (i32, i32),
    click: Button,
    start: Instant,
    pending: Option<(f32, f32)>,
}

impl Grab {
    fn update(&mut self, screen: &Surface, point: (i32, i32)) {
        let dx = point.0 - self.down.0;
        let dy = point.1 - self.down.1;
        if self.pending.is_some()
            || dx.abs().max(dy.abs()) >= (4. * screen.desk.scale).round() as i32
        {
            self.pending = Some(screen.desk.position(self.origin.0 + dx, self.origin.1 + dy));
        }
    }
}

struct App {
    grab: Option<Grab>,
    follow: skydive::Follow,
    panel: usize,
    info: Info,
    focus: Focus,
    stopwatch: Stopwatch,
    stopwatch_second: u64,
    editing: Option<(Editor, host::EditFocus)>,
    ignore_escape: bool,
    volume: Volume,
    sound: Option<VolumeState>,
    media: Media,
    track: Option<Arc<Track>>,
    watcher: Option<chat::Watcher>,
    page: Page,
    open: bool,
    prefs: Preferences,
    settings: SettingsFile,
    hub: Hub,
    display_keys: Vec<Displayed>,
    display_detail: Option<Displayed>,
    rendered_lead: Option<Key>,
    visible: bool,

    dragging: bool,
    wheel: i32,
    started: Instant,
    next_info: Instant,
    next_poll: Instant,
    next_draw: Instant,
    animate_winter: bool,
    next_dock: Instant,
    collapse: Instant,
    feedback: Feedback,
    charge_until: Instant,
    dirty: bool,
}

fn ms(m: u64) -> Duration {
    Duration::from_millis(m)
}

impl App {
    fn new() -> Self {
        let now = Instant::now();
        let mut volume = Volume::new();
        let (prefs, settings) = SettingsFile::load();
        host::accept(prefs.track_dev);
        Self {
            panel: 0,
            grab: None,
            follow: skydive::Follow::default(),
            info: Info::read(),
            focus: Focus::default(),
            stopwatch: Stopwatch::default(),
            stopwatch_second: 0,
            editing: None,
            ignore_escape: false,
            sound: volume.poll(),
            volume,
            media: Media::new(),
            track: None,
            watcher: prefs.track_chat.then(chat::Watcher::start),
            page: Page::Time,
            open: false,
            prefs,
            settings,
            hub: Hub::default(),
            display_keys: Vec::new(),
            display_detail: None,
            rendered_lead: None,
            visible: true,

            dragging: false,
            wheel: 0,
            started: now,
            next_poll: now,
            next_info: now,
            next_draw: now,
            animate_winter: winter::motion_enabled(),
            next_dock: now,
            collapse: now,
            feedback: Feedback::default(),
            charge_until: now,
            dirty: true,
        }
    }

    fn notice(&self, now: Instant) -> Option<Mode> {
        self.feedback.mode().or_else(|| {
            (now < self.charge_until && self.info.battery.is_some()).then_some(Mode::Charge)
        })
    }

    fn mode(&self, now: Instant, panel: bool, logo: bool) -> Mode {
        if panel {
            return Mode::Panel(self.page);
        }
        let mode = self.hub.mode(now, logo);
        match (mode, self.notice(now)) {
            (Mode::Clocks { row, activity, .. }, Some(_)) => Mode::Clocks {
                row,
                activity,
                notice: true,
            },
            (_, Some(notice)) => notice,
            (_, None) => mode,
        }
    }

    fn show_board(&mut self) {
        self.editing = None;
        self.visible = true;
        self.open = true;
        self.page = Page::Activities;
        self.hub.offset = 0;
        self.hub.selected = None;
        self.collapse = Instant::now() + ms(5000);
        self.dirty = true;
    }

    fn expand(&mut self) {
        self.editing = None;
        let mode = self.hub.mode(Instant::now(), true);
        if !matches!(mode, Mode::Clocks { .. })
            && (self.hub.board.len() > 1
                || self.hub.visible_chats().next().is_some()
                || matches!(mode, Mode::Work | Mode::Group(_)))
        {
            self.show_board();
            return;
        }
        if mode == Mode::Music && !self.stopwatch.is_visible() && self.focus.phase == Phase::Ready {
            self.open_page(Page::Media);
        } else {
            self.open_page(Page::Time);
        }
    }

    fn open_page(&mut self, page: Page) {
        self.visible = true;
        self.open = true;
        self.page = page;
        self.collapse = Instant::now() + ms(4400);
        self.dirty = true;
    }

    fn close(&mut self) {
        self.editing = None;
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
                self.next_dock = Instant::now();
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
            Action::ToggleDisplays => {
                self.prefs.all_displays = !self.prefs.all_displays;
                self.next_info = Instant::now();
            }
            Action::ToggleFullscreen => {
                self.prefs.hide_fullscreen = !self.prefs.hide_fullscreen;
                self.next_poll = Instant::now();
            }
            Action::SetWinter(setting) => self.prefs.winter = setting,
            Action::ToggleVolume => self.prefs.show_volume = !self.prefs.show_volume,
            Action::ToggleMicrophone => {
                self.prefs.show_microphone = !self.prefs.show_microphone;
                if self.prefs.show_microphone {
                    // Discard any change made while the indicator was off.
                    self.volume.poll_microphone_change();
                }
            }
            Action::ToggleBrightness => self.prefs.show_brightness = !self.prefs.show_brightness,
            Action::ToggleFocusRing => self.prefs.focus_ring = !self.prefs.focus_ring,
            Action::ShowActivities => self.show_board(),
            Action::ToggleDev => {
                self.prefs.track_dev = !self.prefs.track_dev;
                host::accept(self.prefs.track_dev);
                if !self.prefs.track_dev {
                    self.hub.board.clear_tools();
                }
            }
            Action::ResetPositions => self.prefs.reset_positions(),
            Action::ToggleSkydive => {
                self.prefs.dock_skydive = !self.prefs.dock_skydive;
                self.next_dock = Instant::now();
            }
            Action::ToggleChat => {
                self.prefs.track_chat = !self.prefs.track_chat;
                self.hub.sync_chats(Vec::new(), Instant::now());
                self.watcher = self.prefs.track_chat.then(chat::Watcher::start);
            }
            _ => {}
        }
        if before != self.prefs {
            self.settings.save(&self.prefs);
        }
    }

    fn changed_volume(&mut self, sound: Option<VolumeState>) {
        if self.sound != sound {
            if sound.is_none() {
                self.feedback.clear_sound();
            } else if sound.is_some()
                && self.sound.is_some()
                && !self.open
                && self.prefs.show_volume
            {
                self.feedback.show(Mode::Sound, Instant::now());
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

    fn hit(&self, index: usize, screen: &Surface, x: f32, y: f32) -> Button {
        if !screen.window.contains(x, y) || screen.moving {
            return Button::None;
        }
        let panel = self.open && self.panel == index;
        let mode = screen.motion.to;
        if panel != matches!(mode, Mode::Panel(_)) || (panel && mode != Mode::Panel(self.page)) {
            return Button::None;
        }
        let (x, y) = if let Some(dock) = screen.dock {
            if y < dock.height {
                if !dock.hit(screen.window.width, x, y) {
                    return Button::None;
                }
                return if panel { Button::Close } else { Button::Expand };
            }
            if let Mode::Clocks { row, .. } = mode {
                return row.hit(
                    screen.window.width,
                    self.stopwatch.phase(),
                    x,
                    y - dock.height,
                );
            }
            let px = screen.panel_x(x);
            if !panel || !(0.0..mode.size().0).contains(&px) {
                return Button::None;
            }
            (px, y - dock.height)
        } else {
            (x, y)
        };
        if panel
            && matches!(self.page, Page::Time | Page::Media)
            && self.hub.visible_chats().next().is_some()
            && y < 47.
            && (10.0..209.0).contains(&x)
        {
            return Button::ShowChat;
        }
        if panel && self.editing.is_some() && (47.0..139.0).contains(&y) {
            return duration_edit::hit(x, y);
        }
        let b = button(mode, self.focus.phase, self.stopwatch.phase(), x, y);
        if b == Button::Acknowledge && self.hub.detail().map(Displayed::from) != self.display_detail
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
                if server_port(self.display_detail.as_ref(), self.hub.detail()).is_none() =>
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
        } else if key == STOPWATCH {
            self.stopwatch.reset();
        }
        self.hub.board.remove(&key);
        if self.page == Page::Detail {
            self.page = Page::Activities;
        }
    }

    fn choose(&mut self, key: Key) {
        match key {
            TIMER | STOPWATCH => self.page = Page::Time,
            MUSIC => self.page = Page::Media,
            Key::Instance("chat", id) => {
                let target = self.hub.visible_chats().find(|s| s.id == id);
                if target.is_some_and(chat::Status::show) {
                    if self.hub.board.get(&key).is_some_and(|e| e.finished()) {
                        self.dismiss(key);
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

    fn edit_time(&mut self, action: EditAction) {
        let Some((editor, _)) = &mut self.editing else {
            return;
        };
        match action {
            EditAction::Save => {
                let Some(seconds) = editor.seconds() else {
                    return;
                };
                if seconds != self.focus.seconds() {
                    self.focus.set_duration(seconds);
                }
                self.editing = None;
            }
            EditAction::Cancel => self.editing = None,
            other => editor.apply(other),
        }
        self.collapse = Instant::now() + ms(4400);
        self.dirty = true;
    }

    fn focus_changed(&mut self, now: Instant, finished: bool) {
        self.hub.set_timer(&self.focus, now);
        self.dirty = true;
        if finished && self.prefs.focus_ring {
            // One system reminder per completion, independent of the number
            // of displays. Windows owns the sound, volume and mute settings.
            use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_SYSTEM};
            unsafe {
                let _ = PlaySoundW(
                    w!("Notification.Reminder"),
                    None,
                    SND_ALIAS | SND_ASYNC | SND_SYSTEM,
                );
            }
        }
    }

    fn press(&mut self, win: &Window, b: Button, x: f32) {
        self.dirty = true;
        if matches!(b, Button::MediaPage | Button::ShowChat) {
            self.editing = None;
        }
        match b {
            Button::Expand => self.expand(),
            Button::Activities => self.show_board(),
            Button::MediaPage => self.open_page(Page::Media),
            Button::TimePage => self.open_page(Page::Time),
            Button::EditTime => {
                self.editing = Some((
                    Editor::new(self.focus.seconds()),
                    host::EditFocus::begin(win.hwnd),
                ));
            }
            Button::Edit(action) => self.edit_time(action),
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
                if let Some(port) = server_port(self.display_detail.as_ref(), self.hub.detail()) {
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
            Button::ShowChat => {
                let only = {
                    let mut chats = self.hub.visible_chats();
                    chats.next().filter(|_| chats.next().is_none())
                };
                if let Some(chat) = only {
                    self.choose(chat_key(chat.id))
                } else {
                    self.show_board()
                }
            }
            Button::Close => self.close(),
            Button::Pin => self.action(Action::TogglePin),
            Button::Earlier => self.focus.adjust(-5),
            Button::Later => self
                .focus
                .adjust(if self.focus.seconds() == 60 { 4 } else { 5 }),
            Button::Reset | Button::TimerPlay => {
                let now = Instant::now();
                let finished = if b == Button::Reset {
                    self.focus.reset();
                    false
                } else {
                    self.focus.toggle(now)
                };
                self.focus_changed(now, finished);
            }
            Button::WatchToggle | Button::WatchStop | Button::WatchReset => {
                let now = Instant::now();
                match b {
                    Button::WatchToggle => self.stopwatch.toggle(now),
                    Button::WatchStop => self.stopwatch.stop(now),
                    _ => self.stopwatch.reset(),
                }
                self.hub.set_stopwatch(&self.stopwatch, now);
            }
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
    }

    fn finish_grab(&mut self, screen: &Surface) {
        let Some(g) = self.grab.take() else {
            return;
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        self.dirty = true;
        if let Some((x, y)) = g.pending {
            self.prefs
                .set_display_position(g.screen, screen.desk.identity, x, y);
            self.settings.save(&self.prefs);
        } else {
            self.press(&screen.window, g.click, 0.);
        }
    }

    fn poll_grab(&mut self, screens: &[Surface], now: Instant) {
        let Some(g) = &mut self.grab else {
            return;
        };
        let screen = screens
            .get(g.screen)
            .filter(|s| s.window.hwnd == g.hwnd && s.dock.is_none() && !s.fullscreen);
        if !self.visible || screen.is_none() || unsafe { GetAsyncKeyState(VK_ESCAPE.0.into()) } < 0
        {
            self.grab = None;
            unsafe {
                let _ = ReleaseCapture();
            }
            self.dirty = true;
            return;
        }
        let screen = screen.unwrap();
        // Windows limits mouse capture by a non-activating background
        // window. Keep tracking quick drags even outside its old rectangle.
        if unsafe { GetAsyncKeyState(VK_LBUTTON.0.into()) } < 0 {
            let mut p = windows::Win32::Foundation::POINT::default();
            if unsafe { GetCursorPos(&mut p) }.is_ok() {
                let prev = g.pending;
                g.update(screen, (p.x, p.y));
                self.dirty |= prev != g.pending;
            }
        } else if now.duration_since(g.start) > ms(120) {
            self.finish_grab(screen);
        }
    }

    fn event(&mut self, e: Event, index: usize, screen: &Surface) -> Option<Action> {
        let win = &screen.window;
        let here = self.open && self.panel == index;
        let grabbed = self.grab.as_ref().is_some_and(|g| g.hwnd == win.hwnd);
        let point = (
            win.x + e.l.0 as i16 as i32,
            win.y + (e.l.0 >> 16) as i16 as i32,
        );
        let x = e.l.0 as i16 as f32 / win.scale;
        let y = (e.l.0 >> 16) as i16 as f32 / win.scale;
        match e.msg {
            WM_KEYDOWN if here && self.editing.is_some() => {
                if unsafe {
                    GetKeyState(VK_CONTROL.0.into()) < 0 || GetKeyState(VK_MENU.0.into()) < 0
                } {
                    return None;
                }
                if let Some(action) = Editor::key(e.w.0 as u32) {
                    self.ignore_escape = action == EditAction::Cancel;
                    self.edit_time(action);
                }
            }
            WM_KILLFOCUS if here && self.editing.is_some() => self.edit_time(EditAction::Cancel),
            WM_CLOSE => return Some(Action::Exit),
            WM_HOTKEY => return Some(Action::TogglePanel),
            host::RAISE => {
                if !self.open {
                    self.panel = 0;
                }
                self.expand();
            }
            host::ACTIVITY => {
                for a in host::drain() {
                    if self.prefs.track_dev {
                        self.dirty |= self.hub.board.publish(a, Instant::now());
                    }
                }
            }
            host::BRIGHTNESS if index == 0 => {
                if let Some(percent) = self
                    .feedback
                    .brightness_change(e.w.0)
                    .filter(|_| self.prefs.show_brightness)
                {
                    self.feedback
                        .show(Mode::Brightness(percent), Instant::now());
                    self.dirty = true;
                }
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_POWERBROADCAST => {
                if e.msg == WM_SETTINGCHANGE {
                    self.animate_winter = winter::motion_enabled();
                }
                self.next_info = Instant::now();
                self.next_poll = Instant::now();
                self.dirty = true;
            }
            WM_RBUTTONUP => return Some(Action::Menu),
            WM_LBUTTONDOWN => {
                let b = self.hit(index, screen, x, y);
                if matches!(b, Button::Expand | Button::Activities | Button::TimePage) {
                    if self.open && !here {
                        self.close();
                    }
                    self.panel = index;
                    if !here && screen.dock.is_none() {
                        self.grab = Some(Grab {
                            screen: index,
                            hwnd: win.hwnd,
                            down: point,
                            click: b,
                            start: Instant::now(),
                            pending: None,
                            origin: (win.x + (win.width * win.scale).round() as i32 / 2, win.y),
                        });
                        unsafe {
                            SetCapture(win.hwnd);
                        }
                        return None;
                    }
                }
                self.press(win, b, screen.panel_x(x));
            }
            WM_MOUSEMOVE if grabbed && e.w.0 & 1 != 0 => {
                if let Some(g) = &mut self.grab {
                    g.update(screen, point);
                    self.dirty |= g.pending.is_some();
                }
            }
            WM_LBUTTONUP if grabbed => {
                if let Some(g) = &mut self.grab {
                    g.update(screen, point);
                }
                self.finish_grab(screen);
            }
            WM_CAPTURECHANGED if grabbed => {
                self.grab = None;
                self.dirty = true;
            }
            WM_MOUSEMOVE if self.dragging && here => self.move_slider(screen.panel_x(x)),
            WM_LBUTTONUP if self.dragging && here => {
                self.move_slider(screen.panel_x(x));
                self.dragging = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            WM_CAPTURECHANGED if here => self.dragging = false,
            WM_MOUSEWHEEL if here && self.editing.is_some() => {
                let delta = (e.w.0 >> 16) as i16;
                self.edit_time(EditAction::Arrow(i32::from(delta.signum())));
            }
            WM_MOUSEWHEEL if here && matches!(self.page, Page::Activities | Page::Detail) => {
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

    fn poll(&mut self, now: Instant, screens: &mut Vec<Surface>) {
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
            if surfaces::reconcile(screens, self.prefs.all_displays, &self.hub) {
                // A retained window may now represent a different display.
                if self.grab.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                if self.panel >= screens.len() {
                    self.close();
                    self.panel = 0;
                }
                self.dirty = true;
                self.next_poll = now;
                self.next_dock = now;
            }
            if self
                .prefs
                .align_displays(screens.iter().map(|s| s.desk.identity))
            {
                self.settings.save(&self.prefs);
            }
            if info != self.info {
                self.dirty = true;
                self.info = info;
            }
        }
        if now >= self.next_poll {
            self.next_poll = now + ms(120);
            for screen in screens.iter_mut() {
                let fullscreen =
                    self.prefs.hide_fullscreen && screen.desk.fullscreen(screen.window.hwnd);
                if fullscreen != screen.fullscreen {
                    screen.fullscreen = fullscreen;
                    self.dirty = true;
                }
            }
            let chats = self
                .watcher
                .as_ref()
                .map(chat::Watcher::current)
                .unwrap_or_default();
            if self.hub.sync_chats(chats, now) {
                for screen in screens.iter_mut() {
                    screen.refresh_icon(&self.hub);
                }
                self.dirty = true;
            }
            let sound = self.volume.poll();
            self.changed_volume(sound);
            if self.prefs.show_microphone {
                if let Some(muted) = self.volume.poll_microphone_change() {
                    self.feedback.show(Mode::Microphone { muted }, now);
                    self.dirty = true;
                }
            }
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
        if now >= self.next_dock {
            let native = if self.prefs.dock_skydive && self.visible {
                self.follow.read()
            } else {
                self.follow = skydive::Follow::default();
                skydive::Controls::default()
            };
            for screen in screens.iter_mut() {
                let dock = native.dock(screen.desk);
                if screen.dock != dock {
                    screen.dock = dock;
                    self.dirty = true;
                }
            }
            self.next_dock = now
                + ms(if screens.iter().any(|s| s.dock.is_some()) {
                    40
                } else {
                    120
                });
        }
        let second = self.stopwatch.elapsed(now).as_secs();
        if self.stopwatch_second != second {
            self.stopwatch_second = second;
            self.dirty = true;
        }
        let before = self.focus.seconds();
        if self.focus.tick(now) {
            self.focus_changed(now, true);
        }
        if self.focus.seconds() != before {
            self.dirty = true;
        }
    }

    fn update(&mut self, screens: &mut Vec<Surface>) -> Result<()> {
        let now = Instant::now();
        self.poll(now, screens);
        self.dirty |= self
            .feedback
            .dismiss_if_needed(now, self.visible, &self.prefs);
        self.poll_grab(screens, now);
        self.dirty |= self.hub.normalize(now);
        // Expiring a spotlight can switch jobs without changing the pill size or mode.
        let lead = self.hub.activity_lead(now).map(|e| &e.key);
        if self.rendered_lead.as_ref() != lead {
            self.rendered_lead = lead.cloned();
            self.dirty = true;
        }
        if self.page == Page::Detail && self.hub.detail().is_none() {
            self.page = Page::Activities;
            self.dirty = true;
        }
        if self.open {
            let owner = &screens[self.panel];
            let (x, y) = owner.window.cursor();
            let inside = owner.window.contains(x, y);
            if inside || self.dragging || self.editing.is_some() {
                self.collapse = now + ms(1350);
            }
            let escape = unsafe { GetAsyncKeyState(VK_ESCAPE.0.into()) } < 0;
            if !escape {
                self.ignore_escape = false;
            } else if self.editing.is_some() {
                self.ignore_escape = true;
                self.edit_time(EditAction::Cancel);
            }
            if !self.visible
                || owner.fullscreen
                || (escape && !self.ignore_escape)
                || (!self.prefs.pinned && !inside && !self.dragging && now >= self.collapse)
            {
                self.close();
            }
        }

        // Poll sources once. Each display has its own layout, scale and animation.
        // The primary's timer keeps all displays updated even while it is hidden.
        let mut interval = if self.grab.is_some() { 16 } else { 380 };
        for (index, screen) in screens.iter_mut().enumerate() {
            if !self.prefs.winter.active(self.info.month) {
                screen.drift = winter::Drift::default();
            }
            if !self.visible || screen.fullscreen {
                screen.drift.pause();
                screen.window.show(false);
                screen.hover = Button::None;
                screen.winter = winter::Scene::default();
                continue;
            }
            interval = interval.min(self.render_screen(screen, index, now)?);
        }
        self.dirty = false;
        if now >= self.next_draw {
            self.next_draw = now + ms(44);
        }
        screens[0].window.timer(interval)
    }

    fn render_screen(&mut self, screen: &mut Surface, index: usize, now: Instant) -> Result<u32> {
        let panel = self.open && self.panel == index;
        let mode = self.mode(now, panel, screen.chat_icon.is_some());
        screen.motion.retarget(mode, now);
        let (bounds, t) = screen.motion.frame(now);
        let was_moving = screen.moving;
        screen.moving = t < 1.;
        let (x, y) = screen.window.cursor();
        let hover = if panel && self.dragging {
            Button::Slider
        } else {
            self.hit(index, screen, x, y)
        };
        let changed =
            hover != screen.hover || screen.moving != was_moving || !screen.window.visible;
        screen.hover = hover;
        if screen.window.contains(x, y) {
            host::hand(hover != Button::None);
        }
        let activity = if matches!(mode, Mode::Clocks { activity: true, .. }) {
            self.hub.activity_mode(now, screen.chat_icon.is_some())
        } else {
            mode
        };
        let wave = (matches!(activity, Mode::Music | Mode::Group(Glance::Music))
            && self.track.as_ref().is_some_and(|s| s.playing))
            || matches!(activity,Mode::Chat(b)|Mode::Group(Glance::Chat(b)) if b.active>0)
            || (panel && self.page == Page::Time && self.stopwatch.phase() == Phase::Running)
            || (panel
                && matches!(self.page, Page::Time | Page::Media)
                && self
                    .hub
                    .visible_chats()
                    .any(|s| s.reply == chat::Reply::Generating));
        let winter = self.prefs.winter.active(self.info.month) && screen.dock.is_none();
        let snowfall = screen.winter.tick(
            now,
            winter && self.animate_winter && matches!(mode, Mode::Idle),
            hover == Button::Expand,
        );
        if self.dirty || changed || screen.moving || snowfall || (wave && now >= self.next_draw) {
            // Only the expanded view owns the click map. Painting a compact
            // island on another display must never clear that panel's actions.
            if panel {
                if self.page == Page::Activities {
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
                self.display_detail = if self.page == Page::Detail {
                    self.hub.detail().map(Displayed::from)
                } else {
                    None
                };
            }
            let view = View {
                hub: &self.hub,
                now,
                info: &self.info,
                track: self.track.as_deref(),
                chat_icon: screen.chat_icon.as_ref(),
                focus: &self.focus,
                stopwatch: &self.stopwatch,
                editor: self.editing.as_ref().map(|(editor, _)| editor),
                sound: self.sound,
                feedback: if panel {
                    self.feedback.mode().filter(|mode| *mode != Mode::Sound)
                } else {
                    self.notice(now)
                },
                pin: self.prefs.pinned,
                hover,
                elapsed: now.saturating_duration_since(self.started).as_secs_f32(),
                winter: winter.then(|| {
                    // Activity snow samples existing waveform, shimmer or focus
                    // clock updates and never schedules a frame of its own.
                    let running_timer = matches!(
                        mode,
                        Mode::Clocks {
                            row: Clocks::Focus,
                            ..
                        }
                    ) && self.focus.phase == Phase::Running;
                    screen.winter.frame(
                        now,
                        self.started,
                        self.animate_winter && (wave || running_timer),
                    )
                }),
            };
            let (shown, opacity) = if t < 0.22 {
                (screen.motion.from, 1. - t / 0.22)
            } else {
                (mode, ((t - 0.22) / 0.56).min(1.))
            };
            let pix = if let Some(dock) = screen.dock {
                ui::docked(
                    &mut screen.cache,
                    screen.desk.scale,
                    &view,
                    dock,
                    mode,
                    bounds,
                    opacity,
                )
            } else {
                ui::paint(
                    &mut screen.cache,
                    screen.desk.scale,
                    &view,
                    shown,
                    bounds,
                    opacity,
                )
            };
            let preferred = self
                .grab
                .as_ref()
                .filter(|g| g.screen == index)
                .and_then(|g| g.pending)
                .or_else(|| self.prefs.position(index));
            let origin = screen.desk.origin(
                (pix.width() as i32, pix.height() as i32),
                preferred,
                screen.dock,
            );
            screen.window.render(screen.desk, origin, &pix)?;
            screen.window.show(true);
            if let Some(dock) = screen.dock {
                if !dock.place_behind(screen.window.hwnd) {
                    // Keep native controls reachable if their window disappeared.
                    screen.window.show(false);
                }
            }
        }
        if !winter || !screen.window.visible {
            screen.drift.pause();
        } else {
            screen.drift.update(
                &screen.window,
                screen.desk,
                now,
                self.animate_winter,
                &mut screen.cache,
            );
        }
        Ok(if screen.moving {
            16
        } else if screen.dock.is_some() {
            45
        } else if wave {
            50
        } else if let Some(interval) = screen.winter.interval() {
            interval
        } else if panel {
            85
        } else {
            150
        })
    }
}

#[cfg(test)]
mod action_tests {
    use super::*;
    use island_core::{Activity, Board};

    #[test]
    fn server_click_requires_the_same_ready_instance_and_port_as_painted() {
        let mut board = Board::new();
        let now = Instant::now();
        let key = Key::Tool("app".into());
        let ready = |port| {
            Activity::new("app", "app", Kind::Server)
                .state(State::Ready)
                .port(port)
        };
        assert!(board.publish(ready(3000), now));
        let displayed = Displayed::from(board.get(&key).unwrap());
        let click = |b: &Board| server_port(Some(&displayed), b.get(&key));
        assert_eq!(click(&board), Some(3000));
        assert_eq!(server_port(None, board.get(&key)), None);
        assert!(board.publish(ready(3001), now));
        assert_eq!(click(&board), None);
        assert!(board.publish(ready(3000).state(State::Running), now));
        assert_eq!(click(&board), None);
        assert!(board.remove(&key));
        assert_eq!(click(&board), None);
        assert!(board.publish(ready(3000), now + ms(1)));
        assert_eq!(click(&board), None);
        let refreshed = Displayed::from(board.get(&key).unwrap());
        assert_eq!(server_port(Some(&refreshed), board.get(&key)), Some(3000));
    }
}
