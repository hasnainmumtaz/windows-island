//! All geometry is in 96-DPI logical pixels. The window and hit map use
//! the same interpolated bounds as the painted capsule.
use crate::{
    desktop::Info,
    draw::{round_path, Canvas, Face::*, TextCache},
    icons::*,
    media::Track,
    model::*,
    volume::VolumeState,
};
use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Transform};

pub struct View<'a> {
    pub hub: &'a crate::hub::Hub,
    pub now: std::time::Instant,
    pub chat_icon: Option<&'a Pixmap>,
    pub info: &'a Info,
    pub track: Option<&'a Track>,
    pub focus: &'a Focus,
    pub sound: Option<VolumeState>,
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
    let edge = if highlighted { 0x676764 } else { 0x424246 };
    c.gradient(&outside, (0., 0.), (0., h), edge, 0x1c1c1e);
    let inset = 1. / scale;
    let inner = round_path(inset, inset, w - 2. * inset, h - 2. * inset, r - inset);
    let bg = if highlighted { 0x19191a } else { 0x101012 };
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
    if matches!(mode, Mode::Music | Mode::Chat(_) | Mode::Timer) {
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
                c.sun(22., 19., 10.5, 0x0e0e0f);
            }
            c.label(&v.info.time, 37., 18.6, 64., 14., Bold, WHITE, true);
            c.rect(106., 13., 1., 12., 0.5, 0x3f3f42);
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
                    if ac { 0x79eab2 } else { WHITE },
                    true,
                );
            }
        }
        Mode::Sound => {
            sound(c, v, 23., 20., 44., 164., 168.);
        }
        Mode::Music => {
            if let Some(t) = v.track {
                artwork(c, Some(t), 8., 6., 28.);
                c.label(&t.title, 46., 19.5, 130., 13.5, Bold, WHITE, false);
                c.wave(196., 20., v.elapsed, t.playing);
            }
        }
        Mode::Timer => {
            if v.focus.phase == Phase::Done {
                c.sun(23., 20., 10., 0x0d0d0e);
                c.label("Focus complete", 41., 19., 111., 13., Bold, ACCENT, false);
            } else {
                c.ring(24., 20., 10., 2.2, 0x4b3524);
                let f = v.focus.fraction();
                if f > 0.001 {
                    c.arc(
                        24.,
                        20.,
                        10.,
                        -1.571,
                        std::f32::consts::TAU * f - 1.571,
                        2.2,
                        ACCENT,
                    );
                }
                if v.focus.phase == Phase::Paused {
                    c.play(24., 20., 0.52, true, ACCENT);
                } else {
                    c.dot(24., 20., 3., ACCENT);
                }
                c.label(&v.focus.time(), 40., 20., 60., 17., Digits, WHITE, true);
                c.label(
                    if v.focus.phase == Phase::Paused {
                        "Paused"
                    } else {
                        "Focus"
                    },
                    98.,
                    19.5,
                    49.,
                    12.,
                    Bold,
                    ACCENT,
                    true,
                );
            }
        }
        Mode::Panel(_) => {}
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
        c.rect(11., 10., 197., 32., 16., 0x272727);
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
            blend(0xbebebe, 0xffffff, s * s * (3. - 2. * s))
        });
    } else {
        c.label(&label, text, cy - 0.6, width, size, Body, 0xe6e6e6, false);
    }
    if b.done > 0 {
        let x = if mixed {
            right - tail + 16.
        } else {
            right - 5.
        };
        if mixed {
            c.rect(right - tail + 2., cy - 7., 1., 14., 0.5, 0x444445);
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

fn panel(c: &mut Canvas, v: &View, page: Page) {
    if matches!(page, Page::Activities | Page::Detail) {
        crate::board_ui::heading(c, v, page);
    } else if let Some(reply) = v.hub.badge(v.chat_icon.is_some()) {
        chat_badge(c, v, reply, true);
    } else {
        c.label(&v.info.time, 21., 25., 65., 14., Bold, WHITE, false);
        c.dot(90., 26., 1.6, 0x75757a);
        c.label(&v.info.date, 101., 25., 98., 13., Body, LIGHT, false);
    }
    if let Some((n, ac)) = v.info.battery.filter(|_| page != Page::Activities) {
        c.label(&format!("{n}%"), 213., 25., 42., 12., Bold, LIGHT, true);
        c.battery(269., 26., n, ac);
    }
    if v.pin || v.hover == Button::Pin {
        c.dot(306., 26., 14., if v.pin { 0x3a2918 } else { 0x29292c });
    }
    c.pin(306., 26., if v.pin { ACCENT } else { LIGHT });
    if v.hover == Button::Close {
        c.dot(341., 26., 14., 0x29292c);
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
    match page {
        Page::Activities => return crate::board_ui::list(c, v),
        Page::Detail => return crate::board_ui::details(c, v),
        Page::Focus => timer(c, v),
        Page::Media => player(c, v),
    }
    c.rect(22., 141., 328., 0.85, 0.4, 0x2a2a2d);
    if v.sound.is_some() {
        sound(c, v, 30., 166., BAR_START, BAR_END, 169.);
    } else {
        c.speaker(30., 166., true, 0, 0x848489);
        c.label("No audio output", 54., 165.5, 165., 13., Body, LIGHT, false);
    }
    crate::board_ui::list_button(c, v);
    let active = page == Page::Media && v.focus.phase != Phase::Ready;
    let tint = if active { ACCENT } else { WHITE };
    c.rect(
        264.,
        151.,
        90.,
        30.,
        15.,
        if v.hover == Button::Switch {
            0x39393d
        } else if active {
            0x322415
        } else {
            0x212124
        },
    );
    if page == Page::Focus {
        c.note(
            284.,
            166.,
            0.86,
            if v.track.is_some_and(|t| t.playing) {
                ACCENT
            } else {
                tint
            },
        );
        c.label("Media", 296., 165., 49., 13., Bold, tint, true);
    } else {
        c.clock(283., 166., 6.3, tint);
        let label = match v.focus.phase {
            Phase::Ready => "Focus".to_string(),
            Phase::Done => "Done".to_string(),
            _ => v.focus.time(),
        };
        c.label(&label, 294., 165., 53., 13., Bold, tint, true);
    }
}

fn sound(c: &mut Canvas, v: &View, x: f32, y: f32, start: f32, end: f32, label: f32) {
    let Some(s) = v.sound else { return };
    let muted = if s.muted { 0xff8569 } else { WHITE };
    let level = if s.muted { 0x736969 } else { WHITE };
    if v.hover == Button::Speaker {
        c.dot(x, y, 15., 0x29292c);
    }
    c.speaker(x, y, s.muted, s.percent, muted);
    let pos = start + (end - start) * s.percent as f32 / 100.;
    let h = if v.hover == Button::Slider { 6. } else { 4. };
    c.rect(start, y - h / 2., end - start, h, 3., 0x3a3a3f);
    c.rect(start, y - h / 2., pos - start, h, 3., level);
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
        if s.muted { muted } else { LIGHT },
        true,
    );
}

fn timer(c: &mut Canvas, v: &View) {
    let phase = v.focus.phase;
    c.dial(53., 93., 30., v.focus.fraction());
    let label = match phase {
        Phase::Ready => "Focus timer",
        Phase::Running => "Focusing",
        Phase::Paused => "Paused",
        Phase::Done => "Focus complete",
    };
    let color = if phase == Phase::Ready { LIGHT } else { ACCENT };
    c.label(
        &v.focus.time(),
        98.,
        84.,
        116.,
        if v.focus.seconds() >= 6000 { 30. } else { 34. },
        Digits,
        WHITE,
        false,
    );
    c.label(label, 99., 111., 135., 13., Body, color, false);
    match phase {
        Phase::Ready => {
            for (x, b) in [(227., Button::Earlier), (266., Button::Later)] {
                let disabled = (b == Button::Earlier && v.focus.seconds() == 60)
                    || (b == Button::Later && v.focus.seconds() == 7200);
                let tint = if disabled { 0x646468 } else { WHITE };
                c.dot(
                    x,
                    93.,
                    16.,
                    if v.hover == b && !disabled {
                        0x414144
                    } else {
                        0x252528
                    },
                );
                c.line(&[(x - 5., 93.), (x + 5., 93.)], 1.75, tint);
                if b == Button::Later {
                    c.line(&[(x, 88.), (x, 98.)], 1.75, tint);
                }
            }
        }
        Phase::Paused | Phase::Running => {
            if v.hover == Button::Reset {
                c.dot(266., 93., 16., 0x29292c);
            }
            c.reset_icon(266., 93., WHITE);
        }
        Phase::Done => {}
    }
    let r = if v.hover == Button::TimerPlay {
        25.
    } else {
        23.5
    };
    let path = PathBuilder::from_circle(322., 93., r).unwrap();
    c.gradient(
        &path,
        (312., 70.),
        (329., 120.),
        if v.hover == Button::TimerPlay {
            0xffe29f
        } else {
            0xffc76c
        },
        0xff883b,
    );
    if phase != Phase::Done {
        c.play(322., 93., 1.05, phase == Phase::Running, INK);
    } else {
        c.line(&[(315., 93.), (320., 98.), (329., 88.)], 2.8, INK);
    }
}

fn artwork(c: &mut Canvas, track: Option<&Track>, x: f32, y: f32, d: f32) {
    let r = d * 0.23;
    if let Some(cover) = track.and_then(|t| t.cover.as_deref()) {
        c.cover(cover, x, y, d, r);
    } else {
        let path = round_path(x, y, d, d, r);
        c.gradient(&path, (x, y), (x + d, y + d), 0x693824, 0x25141b);
        c.note(x + d * 0.515, y + d * 0.485, d / 33., 0xffcb86);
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
        c.rect(99., 115., 126., 3., 1.5, 0x3c3c41);
        let ratio = (t.position_now() / t.duration).clamp(0., 1.) as f32;
        c.rect(99., 115., 126. * ratio, 3., 1.5, ACCENT);
    }
    for (x, b, k) in [(251., Button::Prev, -1.), (340., Button::Next, 1.)] {
        if v.hover == b {
            c.dot(x, 93., 16., 0x323236);
        }
        c.skip(x, 93., k, WHITE);
    }
    let t_hover = (v.hover == Button::Play) as u8 as f32;
    c.dot(
        296.,
        93.,
        20. + t_hover * 1.5,
        blend(WHITE, 0xffcd8a, t_hover),
    );
    c.play(296., 93., 0.97, t.playing, 0x121214);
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
    let w = dock.width.max(bounds.0.min(372.) * extra);
    let h = dock.height + extra * mode.size().1;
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
    if let Mode::Sound = mode {
        if let Some(s) = v.sound {
            c.speaker(x - 14., y, s.muted, s.percent, LIGHT);
            c.label(
                &format!("{}%", s.percent),
                x - 3.,
                y,
                33.,
                12.,
                Bold,
                WHITE,
                true,
            );
        }
    } else if let Some(e) = v.hub.board.lead(v.now) {
        crate::board_ui::glyph(&mut c, v, e, x - 11., y);
        let count = v.hub.board.len();
        if count > 1 {
            c.label(&count.to_string(), x + 5., y, 21., 13., Bold, WHITE, true);
        } else if e.finished() {
            if e.event.state == island_core::State::Failed {
                c.label("!", x + 4., y, 22., 16., Bold, 0xff897f, true);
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
                    blend(0x646468, WHITE, phase * 0.5 + 0.5),
                );
            }
        }
    } else if let Some((n, ac)) = v.info.battery {
        c.label(&format!("{n}%"), x - 30., y, 34., 11.5, Bold, LIGHT, true);
        c.battery(x + 16., y, n, ac);
    } else {
        c.sun(x, y, 10., 0x101012);
    }
    if let Mode::Panel(page) = mode {
        let (pw, ph) = mode.size();
        c.rect(18., dock.height - 0.5, w - 36., 1., 0.5, 0x303034);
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
