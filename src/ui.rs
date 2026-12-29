//! All geometry is in 96-DPI logical pixels. The window and hit map use
//! the same interpolated bounds as the painted capsule.
use crate::{
    desktop::Info,
    draw::{round_path, Canvas, Face::*, TextCache},
    media::Track,
    model::*,
    palette::*,
    volume::VolumeState,
};
use tiny_skia::{FillRule, Mask, Pixmap, PixmapPaint, Transform};

pub struct View<'a> {
    pub hub: &'a crate::hub::Hub,
    pub now: std::time::Instant,
    pub chat_icon: Option<&'a Pixmap>,
    pub info: &'a Info,
    pub track: Option<&'a Track>,
    pub focus: &'a Focus,
    pub stopwatch: &'a crate::stopwatch::Stopwatch,
    pub editor: Option<&'a crate::duration_edit::Editor>,
    pub sound: Option<VolumeState>,
    pub feedback: Option<Mode>,
    pub pin: bool,
    pub hover: Button,
    pub elapsed: f32,
    pub winter: Option<crate::winter::Frame>,
}

fn blend(a: u32, b: u32, t: f32) -> u32 {
    let comp =
        |k: u32| (((a >> k) & 255) as f32 * (1. - t) + ((b >> k) & 255) as f32 * t).round() as u32;
    (comp(16) << 16) | (comp(8) << 8) | comp(0)
}

pub fn paint(
    cache: &mut TextCache,
    scale: f32,
    view: &View,
    mode: Mode,
    size: (f32, f32),
    fade: f32,
) -> Pixmap {
    let (w, h) = size;
    let r = (h * 0.5).min(30.);
    let mut c = Canvas::new(w, h, scale, cache);
    let outside = round_path(0., 0., w, h, r);
    let highlighted = view.hover == Button::Expand;
    let edge = if highlighted { DISABLED } else { 0x424246 };
    c.gradient(&outside, (0., 0.), (0., h), edge, 0x1c1c1e);
    let inset = 1. / scale;
    let inner = round_path(inset, inset, w - 2. * inset, h - 2. * inset, r - inset);
    let bg = if highlighted { 0x19191a } else { INK };
    if matches!(mode, Mode::Chat(_) | Mode::Group(Glance::Chat(_))) {
        c.fill(&inner, if highlighted { 0x242424 } else { 0x161616 });
    } else {
        c.gradient(&inner, (0., 0.), (w * 0.24, h), bg, 0x060608);
    }
    if fade <= 0.001 {
        return c.pix;
    }
    let (cw, ch) = mode.size();
    let mut layer = Canvas::new(cw, ch, scale, c.cache);
    match mode {
        Mode::Panel(page) => panel(&mut layer, view, page),
        _ => compact(&mut layer, view, mode),
    };
    let dx = (c.pix.width() as i32 - layer.pix.width() as i32) / 2;
    let dy = (c.pix.height() as i32 - layer.pix.height() as i32) / 2;
    let paint = PixmapPaint {
        opacity: fade.clamp(0., 1.),
        ..Default::default()
    };
    let mask = if w < cw - 0.1 || h < ch - 0.1 {
        let mut m = Mask::new(c.pix.width(), c.pix.height()).unwrap();
        m.fill_path(
            &inner,
            FillRule::Winding,
            true,
            Transform::from_scale(scale, scale),
        );
        Some(m)
    } else {
        None
    };
    c.pix.draw_pixmap(
        dx,
        dy,
        layer.pix.as_ref(),
        &paint,
        Transform::identity(),
        mask.as_ref(),
    );
    c.pix
}

fn compact(c: &mut Canvas, v: &View, mode: Mode) {
    if matches!(
        mode,
        Mode::Music
            | Mode::Chat(_)
            | Mode::Clocks {
                row: Clocks::Focus,
                activity: false,
                notice: false
            }
    ) {
        if let Some(winter) = v.winter {
            winter.margins(c, mode.size().0);
        }
    }
    match mode {
        Mode::Work => crate::board_ui::work(c, v),
        Mode::Group(g) => {
            let base = g.face();
            compact(c, v, base);
            crate::board_ui::count(c, v, base);
        }
        Mode::Chat(reply) => chat_badge(c, v, reply, false),
        Mode::Idle => {
            if let Some(winter) = v.winter {
                winter.paint(c);
            } else {
                c.sun(22., 19., 10.5, INK);
            }
            c.label(&v.info.time, 37., 18.6, 64., 14., Bold, WHITE, true);
            c.rect(106., 13., 1., 12., 0.5, TRACK);
            match v.info.battery {
                Some((n, ac)) => {
                    c.label(&format!("{n}%"), 107., 19., 35., 11.5, Bold, LIGHT, true);
                    c.battery(151., 19., n, ac);
                }
                None => c.label(&v.info.short_date, 111., 19., 50., 12., Bold, LIGHT, true),
            }
        }
        Mode::Charge => {
            if let Some((n, ac)) = v.info.battery {
                c.battery(24., 20., n, ac);
                c.label(
                    if ac { "Plugged in" } else { "On battery" },
                    45.,
                    19.5,
                    83.,
                    13.,
                    Bold,
                    WHITE,
                    false,
                );
                c.label(
                    &format!("{n}%"),
                    123.,
                    19.5,
                    45.,
                    13.,
                    Bold,
                    if ac { CHARGING } else { WHITE },
                    true,
                );
            }
        }
        Mode::Sound => {
            sound(c, v, 23., 20., 44., 164., 168.);
        }
        Mode::Microphone { muted } => {
            let (x, label) = if muted {
                (46., "Mic muted")
            } else {
                (38., "Mic unmuted")
            };
            c.microphone(x, 20., muted);
            c.label(label, x + 20., 19.5, 104., 14., Bold, WHITE, false);
        }
        Mode::Brightness(percent) => {
            c.brightness(23., 20.);
            level_bar(c, 44., 164., 20., percent, 4., WHITE);
            c.label(
                &format!("{percent}%"),
                168.,
                19.6,
                46.,
                12.,
                Bold,
                LIGHT,
                true,
            );
        }
        Mode::Music => {
            if let Some(t) = v.track {
                artwork(c, Some(t), 8., 6., 28.);
                c.label(&t.title, 46., 19.5, 130., 13.5, Bold, WHITE, false);
                c.wave(196., 20., v.elapsed, t.playing);
            }
        }
        Mode::MicBrightness { muted, percent } => {
            c.microphone(23., 20., muted);
            c.label(
                if muted { "Mic muted" } else { "Mic unmuted" },
                40.,
                19.5,
                92.,
                13.,
                Bold,
                WHITE,
                false,
            );
            c.rect(136., 11., 1., 18., 0.5, TRACK);
            c.brightness(159., 20.);
            level_bar(c, 177., 218., 20., percent, 4., WHITE);
            c.label(
                &format!("{percent}%"),
                221.,
                19.6,
                43.,
                12.,
                Bold,
                LIGHT,
                true,
            );
        }
        Mode::Clocks {
            row,
            activity,
            notice,
        } => {
            let width = mode.size().0;
            clock_row(c, v, row, width, 20.);
            if activity {
                let other = v.hub.activity_mode(v.now, v.chat_icon.is_some());
                compact_strip(c, v, other, width, 40.);
            }
            if let Some(alert) = v.feedback.filter(|_| notice) {
                compact_strip(c, v, alert, width, if activity { 80. } else { 40. });
            }
        }
        Mode::Panel(_) => {}
    }
}

fn compact_strip(c: &mut Canvas, v: &View, mode: Mode, width: f32, top: f32) {
    c.rect(19., top - 0.5, width - 38., 1., 0.5, DIVIDER);
    let (w, h) = mode.size();
    let mut strip = Canvas::new(w, h, c.scale, c.cache);
    compact(&mut strip, v, mode);
    c.pix.draw_pixmap(
        ((width - w) * c.scale * 0.5).round() as i32,
        (top * c.scale).round() as i32,
        strip.pix.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn clock_row(c: &mut Canvas, v: &View, row: Clocks, width: f32, y: f32) {
    let left = (width - row.width()) * 0.5;
    if row != Clocks::Stopwatch {
        let x = left + 24.;
        if v.focus.phase == Phase::Done {
            c.sun(x, y, 10., INK);
            let label = if row == Clocks::Both {
                "Done"
            } else {
                "Focus complete"
            };
            c.label(label, left + 41., y - 0.5, 111., 13., Bold, ACCENT, false);
        } else {
            c.ring(x, y, 10., 2.2, TRACK);
            let f = v.focus.fraction();
            if f > 0.001 {
                c.arc(
                    x,
                    y,
                    10.,
                    -1.571,
                    std::f32::consts::TAU * f - 1.571,
                    2.2,
                    ACCENT,
                );
            }
            let paused = v.focus.phase == Phase::Paused;
            if paused {
                c.play(x, y, 0.52, true, ACCENT);
            } else {
                c.dot(x, y, 3., ACCENT);
            }
            let size = if v.focus.seconds() >= 6000 { 15. } else { 17. };
            c.label(
                &v.focus.time(),
                left + 40.,
                y,
                60.,
                size,
                Digits,
                WHITE,
                true,
            );
            if row == Clocks::Focus {
                c.label(
                    if paused { "Paused" } else { "Focus" },
                    left + 98.,
                    y - 0.5,
                    49.,
                    12.,
                    Bold,
                    ACCENT,
                    true,
                );
            }
        }
    }
    if row == Clocks::Focus {
        return;
    }
    let start = row.watch_start(width);
    if row == Clocks::Both {
        c.rect(start - 0.5, y - 9., 1., 18., 0.5, TRACK);
    }
    let running = v.stopwatch.phase() == Phase::Running;
    c.stopwatch(start + 21., y, if running { WHITE } else { LIGHT });
    let time = v.stopwatch.time(v.now);
    let size = match time.len() {
        0..=5 => 17.,
        6..=7 => 15.,
        8 => 13.5,
        _ => 12.,
    };
    c.label(&time, start + 31., y, 75., size, Digits, WHITE, true);

    let toggle = start + WATCH_TOGGLE_X;
    let stop = start + WATCH_STOP_X;
    let hot = v.hover == Button::WatchToggle;
    c.dot(toggle, y, if hot { 15. } else { 13. }, WHITE);
    c.play(toggle, y, 0.65, running, INK);
    watch_secondary(c, v, stop, y, 13.);
}

// Stop keeps the result on screen. A separate reset clears it.
fn watch_secondary(c: &mut Canvas, v: &View, x: f32, y: f32, radius: f32) {
    let action = watch_action(v.stopwatch.phase());
    c.dot(
        x,
        y,
        radius,
        if v.hover == action {
            CONTROL_HOVER
        } else {
            CONTROL
        },
    );
    if action == Button::WatchReset {
        c.reset_icon(x, y, WHITE);
    } else {
        let side = radius * 0.69;
        c.rect(x - side * 0.5, y - side * 0.5, side, side, 2., WHITE);
    }
}

fn chat_badge(c: &mut Canvas, v: &View, b: ChatBadge, panel: bool) {
    let cy = if panel { 26. } else { 20. };
    let left = if panel { 20. } else { 14. };
    let size = if panel { 13. } else { 14. };
    let many = b.total() > 1;
    let mixed = b.mixed();
    let mark = v.chat_icon;
    let right = if panel { 199. } else { b.width() - 14. };
    if panel && v.hover == Button::ShowChat {
        c.rect(11., 10., 197., 32., 16., CONTROL);
    }
    let text = if let Some(mark) = mark {
        let x = (left * c.scale).round() as i32;
        let y = (cy * c.scale - mark.height() as f32 / 2.).round() as i32;
        c.pix.draw_pixmap(
            x,
            y,
            mark.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        left + 29.
    } else {
        c.label("ChatGPT", left, cy - 0.6, 60., size, Bold, WHITE, false);
        left + if panel { 60. } else { 64. }
    };
    let count = |n: usize| {
        if n > 99 {
            "99+".to_owned()
        } else {
            n.to_string()
        }
    };
    let compact = panel && (mark.is_none() || b.total() > 99);
    let label = match (b.active, many) {
        (0, false) => "Finished".to_owned(),
        (0, true) => format!("{} finished", count(b.done)),
        (_, false) => "Generating".to_owned(),
        (_, true) if compact => format!("{} active", count(b.active)),
        (_, true) => format!("{} generating", count(b.active)),
    };
    let tail = if mixed {
        if b.done > 9 {
            54.
        } else {
            42.
        }
    } else if b.active == 0 || panel {
        21.
    } else {
        0.
    };
    let width = right - text - tail;
    if b.active > 0 {
        // Only the caption shimmers, keeping the app mark and completed count still.
        let center = (v.elapsed / 2.1).fract() * 1.85 - 0.45;
        c.label_ink(&label, text, cy - 0.6, width, size, Body, false, |u| {
            let s = (1. - (u - center).abs() / 0.35).max(0.);
            blend(LIGHT, WHITE, s * s * (3. - 2. * s))
        });
    } else {
        c.label(&label, text, cy - 0.6, width, size, Body, WHITE, false);
    }
    if b.done > 0 {
        let x = if mixed {
            right - tail + 16.
        } else {
            right - 5.
        };
        if mixed {
            c.rect(right - tail + 2., cy - 7., 1., 14., 0.5, TRACK);
            c.label(
                &count(b.done),
                x + 9.,
                cy - 0.6,
                tail - 23.,
                13.,
                Bold,
                WHITE,
                false,
            );
        }
        c.line(
            &[(x - 5., cy), (x - 1.4, cy + 3.4), (x + 5., cy - 3.7)],
            1.7,
            WHITE,
        );
    } else if panel {
        if many {
            c.line(&[(189., 22.), (193., 26.), (189., 30.)], 1.6, LIGHT);
        } else {
            c.line(&[(188., 30.), (196., 22.)], 1.45, LIGHT);
            c.line(&[(189., 22.), (196., 22.), (196., 29.)], 1.45, LIGHT);
        }
    }
}

/// Fit a transient setting in the dock or an expanded panel's header.
fn system_readout(c: &mut Canvas, v: &View, mode: Mode, x: f32, y: f32) -> bool {
    let label = match mode {
        Mode::Sound => {
            let Some(s) = v.sound else { return false };
            c.speaker(x - 14., y, s.muted, s.percent, LIGHT);
            format!("{}%", s.percent)
        }
        Mode::Microphone { muted } => {
            c.microphone(x - 14., y, muted);
            if muted { "Off" } else { "On" }.to_owned()
        }
        Mode::Brightness(percent) => {
            c.brightness(x - 14., y);
            format!("{percent}%")
        }
        Mode::MicBrightness { muted, percent } => {
            c.microphone(x - 25., y, muted);
            c.brightness(x - 5., y);
            c.label(
                &format!("{percent}%"),
                x + 5.,
                y,
                33.,
                11.,
                Bold,
                WHITE,
                true,
            );
            return true;
        }
        _ => return false,
    };
    c.label(&label, x - 3., y, 33., 12., Bold, WHITE, true);
    true
}

fn panel(c: &mut Canvas, v: &View, page: Page) {
    if matches!(page, Page::Activities | Page::Detail) {
        crate::board_ui::heading(c, v, page);
    } else if let Some(reply) = v.hub.badge(v.chat_icon.is_some()) {
        chat_badge(c, v, reply, true);
    } else {
        c.label(&v.info.time, 21., 25., 65., 14., Bold, WHITE, false);
        c.dot(90., 26., 1.6, DISABLED);
        c.label(&v.info.date, 101., 25., 98., 13., Body, LIGHT, false);
    }
    if let Some(mode) = v.feedback {
        // Leave the count and Clear done action visible on the activities page.
        let x = if page == Page::Activities { 159. } else { 249. };
        system_readout(c, v, mode, x, 26.);
    } else if let Some((n, ac)) = v.info.battery.filter(|_| page != Page::Activities) {
        c.label(&format!("{n}%"), 213., 25., 42., 12., Bold, LIGHT, true);
        c.battery(269., 26., n, ac);
    }
    if v.pin || v.hover == Button::Pin {
        c.dot(306., 26., 14., CONTROL);
    }
    c.pin(306., 26., if v.pin { ACCENT } else { LIGHT });
    if v.hover == Button::Close {
        c.dot(341., 26., 14., CONTROL);
    }
    c.line(
        &[(335.5, 28.), (341., 23.), (346.5, 28.)],
        1.8,
        if v.hover == Button::Close {
            WHITE
        } else {
            LIGHT
        },
    );
    let y = match page {
        Page::Activities => return crate::board_ui::list(c, v),
        Page::Detail => return crate::board_ui::details(c, v),
        Page::Time => {
            if let Some(editor) = v.editor {
                crate::duration_edit::paint(c, editor, v.hover);
            } else {
                timer(c, v);
            }
            c.rect(22., 137., 328., 0.85, 0.4, DIVIDER);
            stopwatch(c, v);
            166. + WATCH_OFFSET
        }
        Page::Media => {
            player(c, v);
            166.
        }
    };
    c.rect(22., y - 25., 328., 0.85, 0.4, DIVIDER);
    if v.sound.is_some() {
        sound(c, v, 27., y, BAR_START, BAR_END, 121.);
    } else {
        c.speaker(27., y, true, 0, DIM);
        c.label(
            "No audio output",
            47.,
            y - 0.5,
            120.,
            13.,
            Body,
            LIGHT,
            false,
        );
    }
    crate::board_ui::list_button(c, v, y);
    page_tabs(c, v, page, y);
}

fn level_bar(c: &mut Canvas, start: f32, end: f32, y: f32, percent: u8, h: f32, color: u32) -> f32 {
    let pos = start + (end - start) * percent as f32 / 100.;
    c.rect(start, y - h / 2., end - start, h, 3., TRACK);
    c.rect(start, y - h / 2., pos - start, h, 3., color);
    pos
}

fn sound(c: &mut Canvas, v: &View, x: f32, y: f32, start: f32, end: f32, label: f32) {
    let Some(s) = v.sound else { return };
    let icon = if s.muted { LIGHT } else { WHITE };
    let level = if s.muted { DISABLED } else { WHITE };
    if v.hover == Button::Speaker {
        c.dot(x, y, 15., CONTROL);
    }
    c.speaker(x, y, s.muted, s.percent, icon);
    let h = if v.hover == Button::Slider { 6. } else { 4. };
    let pos = level_bar(c, start, end, y, s.percent, h, level);
    if start == BAR_START {
        c.dot(
            pos,
            y,
            if v.hover == Button::Slider { 6.5 } else { 5. },
            level,
        );
    }
    c.label(
        &format!("{}%", s.percent),
        label,
        y - 0.4,
        46.,
        12.,
        Bold,
        LIGHT,
        true,
    );
}

fn page_tabs(c: &mut Canvas, v: &View, page: Page, y: f32) {
    c.rect(210., y - 15.5, 144., 31., 15.5, INSET);
    for (x, tab, button, label) in [
        (212., Page::Time, Button::TimePage, "Time"),
        (282., Page::Media, Button::MediaPage, "Media"),
    ] {
        let selected = page == tab;
        if selected || v.hover == button {
            c.rect(
                x,
                y - 13.5,
                70.,
                27.,
                13.5,
                if selected { TRACK } else { CONTROL },
            );
        }
        let ink = if selected || v.hover == button {
            WHITE
        } else {
            LIGHT
        };
        if tab == Page::Time {
            let active = v.focus.phase != Phase::Ready || v.stopwatch.active();
            let tint = if active && !selected { ACCENT } else { ink };
            c.clock(x + 17., y, 6.2, tint);
        } else {
            let tint = if !selected && v.track.is_some_and(|t| t.playing) {
                ACCENT
            } else {
                ink
            };
            c.note(x + 14., y, 0.84, tint);
        }
        c.label(label, x + 23., y - 0.5, 41., 12.5, Bold, ink, true);
    }
}

fn timer(c: &mut Canvas, v: &View) {
    let phase = v.focus.phase;
    let y = 93.;
    c.dial(53., y, 30., v.focus.fraction());
    let label = match phase {
        Phase::Ready => "Focus · Edit",
        Phase::Running => "Focusing",
        Phase::Paused => "Paused · Edit",
        Phase::Done => "Focus complete",
    };
    if v.hover == Button::EditTime {
        c.rect(90., y - 32., 113., 64., 12., INSET);
    }
    c.label(
        &v.focus.time(),
        98.,
        y - 9.,
        109.,
        if v.focus.seconds() >= 6000 { 30. } else { 34. },
        Digits,
        WHITE,
        false,
    );
    if matches!(phase, Phase::Ready | Phase::Paused) {
        let tint = if v.hover == Button::EditTime {
            WHITE
        } else {
            LIGHT
        };
        c.line(
            &[
                (100., y + 22.),
                (101., y + 18.),
                (108., y + 11.),
                (111., y + 14.),
                (104., y + 21.),
                (100., y + 22.),
            ],
            1.35,
            tint,
        );
        c.label(label, 117., y + 17., 88., 12.5, Bold, tint, false);
    } else {
        c.label(
            label,
            99.,
            y + 17.,
            135.,
            13.,
            Body,
            if phase == Phase::Done { ACCENT } else { LIGHT },
            false,
        );
    }
    if phase == Phase::Ready {
        for (x, b) in [(227., Button::Earlier), (266., Button::Later)] {
            let disabled = (b == Button::Earlier && v.focus.seconds() <= 60)
                || (b == Button::Later && v.focus.seconds() == 7200);
            let tint = if disabled { DISABLED } else { WHITE };
            c.dot(
                x,
                y,
                16.,
                if v.hover == b && !disabled {
                    CONTROL_HOVER
                } else {
                    CONTROL
                },
            );
            c.line(&[(x - 5., y), (x + 5., y)], 1.75, tint);
            if b == Button::Later {
                c.line(&[(x, y - 5.), (x, y + 5.)], 1.75, tint);
            }
        }
    }
    timer_controls(c, v, y, phase, false);
}

fn stopwatch(c: &mut Canvas, v: &View) {
    let phase = v.stopwatch.phase();
    let elapsed = v.stopwatch.elapsed(v.now);
    let y = 93. + WATCH_OFFSET;
    let angle = (elapsed.as_secs() % 60) as f32 + elapsed.subsec_millis() as f32 / 1000.;
    let (dx, dy) = (angle * std::f32::consts::TAU / 60.).sin_cos();
    c.ring(53., y, 29., 2., TRACK);
    for i in 0..60 {
        let (a, b) = (i as f32 * std::f32::consts::TAU / 60.).sin_cos();
        let at = |r| (53. + a * r, y - b * r);
        let major = i % 5 == 0;
        c.line(
            &[at(25.), at(if major { 20. } else { 23. })],
            if major { 1.6 } else { 0.9 },
            if major { LIGHT } else { DISABLED },
        );
    }
    c.line(
        &[(53. - dx * 4., y + dy * 4.), (53. + dx * 20., y - dy * 20.)],
        1.8,
        WHITE,
    );
    c.dot(53., y, 3., WHITE);
    let time = v.stopwatch.time(v.now);
    // Keep the decimal point fixed even when narrow digits roll over.
    let size = match time.len() {
        0..=5 => 34.,
        6..=7 => 29.,
        8 => 26.,
        _ => 22.,
    };
    let mut x = 98.;
    for digit in time.chars() {
        let step = size * if digit == ':' { 0.25 } else { 0.54 };
        c.label(
            &digit.to_string(),
            x + (step - size) / 2.,
            y - 9.,
            size,
            size,
            Digits,
            WHITE,
            true,
        );
        x += step;
    }
    c.label(
        &format!(".{}", elapsed.subsec_millis() / 100),
        x + 1.,
        y - 9. + (size - 21.) * 0.36,
        29.,
        21.,
        Digits,
        LIGHT,
        false,
    );
    let label = match phase {
        Phase::Running => "Stopwatch · Running",
        Phase::Paused => "Stopwatch · Paused",
        Phase::Done => "Stopwatch · Stopped",
        Phase::Ready => "Stopwatch",
    };
    c.label(label, 99., y + 17., 145., 13., Body, LIGHT, false);
    timer_controls(c, v, y, phase, true);
}

fn timer_controls(c: &mut Canvas, v: &View, y: f32, phase: Phase, watch: bool) {
    let toggle = if watch {
        Button::WatchToggle
    } else {
        Button::TimerPlay
    };
    if watch && phase != Phase::Ready {
        watch_secondary(c, v, 266., y, 16.);
    } else if watch || matches!(phase, Phase::Running | Phase::Paused) {
        let disabled = phase == Phase::Ready;
        let hot = v.hover == Button::Reset && !disabled;
        c.dot(266., y, 16., if hot { CONTROL_HOVER } else { CONTROL });
        c.reset_icon(266., y, if disabled { DISABLED } else { WHITE });
    }
    let hovered = v.hover == toggle;
    let r = if hovered { 25. } else { 23.5 };
    c.dot(322., y, r, WHITE);
    if watch || phase != Phase::Done {
        c.play(322., y, 1.05, phase == Phase::Running, INK);
    } else {
        c.line(&[(315., y), (320., y + 5.), (329., y - 5.)], 2.8, INK);
    }
}

fn artwork(c: &mut Canvas, track: Option<&Track>, x: f32, y: f32, d: f32) {
    let r = d * 0.23;
    if let Some(cover) = track.and_then(|t| t.cover.as_deref()) {
        c.cover(cover, x, y, d, r);
    } else {
        c.rect(x, y, d, d, r, CONTROL);
        c.note(x + d * 0.515, y + d * 0.485, d / 33., WHITE);
    }
}

fn player(c: &mut Canvas, v: &View) {
    artwork(c, v.track, 22., 62., 62.);
    let Some(t) = v.track else {
        c.label("Nothing playing", 101., 81., 242., 17., Bold, WHITE, false);
        c.label(
            "Start audio or video in a media app.",
            101.,
            105.,
            253.,
            13.,
            Body,
            LIGHT,
            false,
        );
        return;
    };
    let has_time = t.duration > 0.;
    let cy = if has_time { 74. } else { 81. };
    c.label(&t.title, 98., cy, 133., 15., Bold, WHITE, false);
    c.label(
        if t.artist.is_empty() {
            if t.playing {
                "Playing"
            } else {
                "Paused"
            }
        } else {
            &t.artist
        },
        98.,
        cy + 22.,
        133.,
        13.,
        Body,
        LIGHT,
        false,
    );
    if has_time {
        c.rect(99., 115., 126., 3., 1.5, TRACK);
        let ratio = (t.position_now() / t.duration).clamp(0., 1.) as f32;
        c.rect(99., 115., 126. * ratio, 3., 1.5, WHITE);
    }
    for (x, b, k) in [(251., Button::Prev, -1.), (340., Button::Next, 1.)] {
        if v.hover == b {
            c.dot(x, 93., 16., CONTROL);
        }
        c.skip(x, 93., k, WHITE);
    }
    let t_hover = (v.hover == Button::Play) as u8 as f32;
    c.dot(296., 93., 20. + t_hover * 1.5, WHITE);
    c.play(296., 93., 0.97, t.playing, INK);
}

/// A single surface behind the native controls. Expanded pages use the same
/// content and click coordinates as the standalone panel, below the dock.
pub fn docked(
    cache: &mut TextCache,
    scale: f32,
    v: &View,
    dock: crate::skydive::Dock,
    mode: Mode,
    bounds: (f32, f32),
    fade: f32,
) -> Pixmap {
    let extra = if matches!(mode, Mode::Panel(_)) {
        ((bounds.1 - 40.) / (mode.size().1 - 40.)).clamp(0., 1.)
    } else {
        0.
    };
    let (w, h) = if let Mode::Clocks { row, .. } = mode {
        (dock.width.max(row.width()), dock.height + 40.)
    } else {
        (
            dock.width.max(bounds.0.min(372.) * extra),
            dock.height + extra * mode.size().1,
        )
    };
    let mut c = Canvas::new(w, h, scale, cache);
    let inset = 1. / scale;
    let radius = (h / 2.).min(28.);
    let edge = round_path(0., 0., w, h, radius);
    let inner = round_path(inset, inset, w - 2. * inset, h - 2. * inset, radius - inset);
    let hover = v.hover == Button::Expand;
    c.gradient(
        &edge,
        (0., 0.),
        (0., h),
        if hover { 0x747479 } else { 0x48484c },
        0x212124,
    );
    c.gradient(
        &inner,
        (0., 0.),
        (w * 0.27, h),
        if hover { 0x202023 } else { 0x141416 },
        0x080809,
    );
    let y = dock.row_y;
    let (clock, x) = dock.slots(w);
    c.label(
        &v.info.time,
        clock - 31.,
        y - 0.5,
        62.,
        12.,
        Bold,
        WHITE,
        true,
    );
    let (readout, lead, count) = if let Mode::Clocks { row, .. } = mode {
        c.rect(18., dock.height - 0.5, w - 36., 1., 0.5, DIVIDER);
        clock_row(&mut c, v, row, w, dock.height + 20.);
        (
            v.feedback.unwrap_or(mode),
            v.hub.activity_lead(v.now),
            v.hub.activity_count(),
        )
    } else {
        (mode, v.hub.board.lead(v.now), v.hub.board.len())
    };
    if system_readout(&mut c, v, readout, x, y) {
        return c.pix;
    }
    if let Some(e) = lead {
        crate::board_ui::glyph(&mut c, v, e, x - 11., y);
        if count > 1 {
            c.label(&count.to_string(), x + 5., y, 21., 13., Bold, WHITE, true);
        } else if e.finished() {
            if e.event.state == island_core::State::Failed {
                c.label("!", x + 4., y, 22., 16., Bold, ALERT, true);
            } else {
                c.line(
                    &[(x + 7., y), (x + 11., y + 4.), (x + 18., y - 4.)],
                    1.7,
                    WHITE,
                );
            }
        } else {
            for k in 0..3 {
                let phase = (v.elapsed * 4. - k as f32 * 0.9).sin();
                c.dot(
                    x + 7. + k as f32 * 5.,
                    y,
                    1.5,
                    blend(DISABLED, WHITE, phase * 0.5 + 0.5),
                );
            }
        }
    } else if let Some((n, ac)) = v.info.battery {
        c.label(&format!("{n}%"), x - 30., y, 34., 11.5, Bold, LIGHT, true);
        c.battery(x + 16., y, n, ac);
    } else {
        c.sun(x, y, 10., INK);
    }
    if let Mode::Panel(page) = mode {
        let (pw, ph) = mode.size();
        c.rect(18., dock.height - 0.5, w - 36., 1., 0.5, DIVIDER);
        if extra > 0.75 {
            let mut layer = Canvas::new(pw, ph, scale, c.cache);
            panel(&mut layer, v, page);
            let paint = PixmapPaint {
                opacity: (fade * (extra - 0.75) * 4.).clamp(0., 1.),
                ..Default::default()
            };
            c.pix.draw_pixmap(
                ((w - pw) * scale / 2.).round() as i32,
                (dock.height * scale).round() as i32,
                layer.pix.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
        }
    }
    c.pix
}
