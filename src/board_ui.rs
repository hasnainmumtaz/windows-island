//! Shared compact and expanded presentations for all activity providers.
use crate::{
    draw::{Canvas, Face::*},
    hub::{is_chat, MUSIC, ROWS, TIMER},
    icons::*,
    model::{Button, Mode, Page, Phase},
    ui::View,
};
use island_core::{Entry, Key, Kind, State};
use tiny_skia::{PixmapPaint, Transform};

const DIM: u32 = 0x99999f;
const MINT: u32 = 0x80e1b3;
const CORAL: u32 = 0xff897f;
const SKY: u32 = 0x8fc4ff;

fn state(e: &Entry, v: &View) -> (&'static str, u32) {
    if is_chat(&e.key) {
        return if e.finished() {
            ("Finished", WHITE)
        } else {
            ("Generating", WHITE)
        };
    }
    if e.key == MUSIC {
        return if v.track.is_some_and(|t| t.playing) {
            ("Playing", ACCENT)
        } else {
            ("Paused", LIGHT)
        };
    }
    if e.key == TIMER {
        return match v.focus.phase {
            Phase::Paused => ("Paused", LIGHT),
            Phase::Done => ("Complete", ACCENT),
            _ => ("Focusing", ACCENT),
        };
    }
    match (e.event.kind, e.event.state) {
        (_, State::Failed) => ("Failed", CORAL),
        (Kind::Server, State::Waiting) => ("Offline", CORAL),
        (_, State::Waiting) => ("Waiting", ACCENT),
        (_, State::Cancelled) => ("Cancelled", LIGHT),
        (Kind::Test, State::Succeeded) => ("Passed", MINT),
        (_, State::Succeeded) => ("Done", MINT),
        (Kind::Server, State::Ready) => ("Listening", MINT),
        (_, State::Ready) => ("Ready", MINT),
        (Kind::Build, State::Running) => ("Building", SKY),
        (Kind::Test, State::Running) => ("Testing", SKY),
        (Kind::Ai, State::Running) => ("Generating", WHITE),
        _ => ("Running", SKY),
    }
}
fn category(k: Kind) -> &'static str {
    match k {
        Kind::Build => "Build",
        Kind::Test => "Tests",
        Kind::Ai => "AI",
        Kind::Server => "Local server",
        Kind::Task => "Task",
    }
}
fn elapsed(e: &Entry, v: &View) -> String {
    let secs = if e.finished() {
        e.age(v.now).saturating_sub(e.changed_ago(v.now))
    } else {
        e.age(v.now)
    }
    .as_secs();
    age_text(secs)
}
fn age_text(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}
fn subtitle(e: &Entry, v: &View) -> String {
    if is_chat(&e.key) {
        return if e.finished() {
            format!("Took {}", elapsed(e, v))
        } else {
            format!("Running for {}", elapsed(e, v))
        };
    }
    if e.key == TIMER {
        return v.focus.time();
    }
    if e.key == MUSIC {
        return if e.event.detail.is_empty() {
            "Media".into()
        } else {
            e.event.detail.clone()
        };
    }
    if let Some(port) = e.event.port {
        return format!("127.0.0.1:{port}");
    }
    if !e.event.detail.is_empty() {
        return e.event.detail.clone();
    }
    format!("{}  ·  {}", category(e.event.kind), elapsed(e, v))
}

pub(crate) fn glyph(c: &mut Canvas, v: &View, e: &Entry, x: f32, y: f32) {
    let (_, ink) = state(e, v);
    let plate = match ink {
        MINT => 0x142c24,
        CORAL => 0x351c1c,
        SKY => 0x16273a,
        ACCENT => 0x322517,
        _ => 0x242428,
    };
    if is_chat(&e.key) {
        if let Some(mark) = v.chat_icon {
            let dx = (x * c.scale - mark.width() as f32 / 2.).round() as i32;
            let dy = (y * c.scale - mark.height() as f32 / 2.).round() as i32;
            c.pix.draw_pixmap(
                dx,
                dy,
                mark.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            return;
        }
    }
    c.rect(x - 15., y - 15., 30., 30., 9., plate);
    if e.key == TIMER {
        c.clock(x, y, 7.5, ink);
        return;
    }
    if e.key == MUSIC {
        c.note(x, y, 1., ink);
        return;
    }
    match e.event.kind {
        Kind::Build => {
            c.line(&[(x - 7., y - 5.), (x - 2., y), (x - 7., y + 5.)], 1.8, ink);
            c.line(&[(x, y + 5.), (x + 6.5, y + 5.)], 1.8, ink);
        }
        Kind::Server => {
            for dy in [-4., 4.] {
                c.stroke(
                    &crate::draw::round_path(x - 7.5, y + dy - 2.9, 15., 5.8, 1.7),
                    1.4,
                    ink,
                );
                c.dot(x - 4., y + dy, 0.85, ink);
            }
        }
        Kind::Test => {
            c.line(&[(x - 3.5, y - 7.), (x + 3.5, y - 7.)], 1.6, ink);
            c.line(
                &[
                    (x - 2., y - 7.),
                    (x - 2., y - 2.),
                    (x - 6.7, y + 5.4),
                    (x - 5.9, y + 7.),
                    (x + 5.9, y + 7.),
                    (x + 6.7, y + 5.4),
                    (x + 2., y - 2.),
                    (x + 2., y - 7.),
                ],
                1.55,
                ink,
            );
            c.line(&[(x - 4., y + 1.6), (x + 4., y + 1.6)], 1.4, ink);
        }
        Kind::Ai => {
            c.line(
                &[
                    (x, y - 8.),
                    (x + 2.6, y - 2.5),
                    (x + 8., y),
                    (x + 2.6, y + 2.5),
                    (x, y + 8.),
                    (x - 2.6, y + 2.5),
                    (x - 8., y),
                    (x - 2.6, y - 2.5),
                    (x, y - 8.),
                ],
                1.5,
                ink,
            );
        }
        Kind::Task => {
            c.ring(x, y, 7.7, 1.5, ink);
            c.line(
                &[(x - 3.8, y), (x - 1., y + 2.8), (x + 4., y - 2.7)],
                1.6,
                ink,
            );
        }
    }
}
fn right(c: &mut Canvas, x: f32, y: f32, dir: f32, ink: u32) {
    c.line(
        &[
            (x - 2.5 * dir, y - 5.),
            (x + 2.5 * dir, y),
            (x - 2.5 * dir, y + 5.),
        ],
        1.65,
        ink,
    );
}
fn close(c: &mut Canvas, x: f32, y: f32) {
    c.line(&[(x - 3.4, y - 3.4), (x + 3.4, y + 3.4)], 1.5, LIGHT);
    c.line(&[(x - 3.4, y + 3.4), (x + 3.4, y - 3.4)], 1.5, LIGHT);
}
pub fn work(c: &mut Canvas, v: &View) {
    let Some(e) = v
        .hub
        .board
        .lead(v.now)
        .filter(|e| matches!(e.key, Key::Tool(_)))
    else {
        return;
    };
    let (label, ink) = state(e, v);
    glyph(c, v, e, 23., 20.);
    let progress = e.event.progress.filter(|_| e.event.state == State::Running);
    c.label(
        &e.event.title,
        46.,
        if progress.is_some() { 15. } else { 19.7 },
        107.,
        13.,
        Bold,
        WHITE,
        false,
    );
    if let Some(p) = progress {
        c.rect(46., 27., 104., 2.5, 1.3, 0x36373a);
        c.rect(46., 27., 104. * p as f32 / 100., 2.5, 1.3, ink);
        c.label(&format!("{p}%"), 163., 19.5, 60., 13., Bold, ink, true);
    } else {
        c.label(label, 151., 19.5, 80., 13., Bold, ink, true);
    }
}
pub fn count(c: &mut Canvas, v: &View, base: Mode) {
    let (w, h) = base.size();
    let cy = h / 2.;
    let shown = match base {
        Mode::Chat(b) => b.total(),
        Mode::Idle => 0,
        _ => 1,
    };
    let n = v.hub.board.len().saturating_sub(shown);
    if n == 0 {
        return;
    }
    let ink = if v.hub.board.any_attention() {
        CORAL
    } else {
        WHITE
    };
    c.rect(w - 1., cy - 7., 1., 14., 0.5, 0x3b3b3d);
    if v.hover == Button::Activities {
        c.dot(w + 19., cy, 15., 0x343438);
    }
    c.label(
        &format!("+{n}"),
        w + 1.,
        cy - 0.4,
        36.,
        12.5,
        Bold,
        ink,
        true,
    );
}
pub fn list_button(c: &mut Canvas, v: &View) {
    if v.hover == Button::Activities {
        c.dot(235., 166., 16., 0x303035);
    }
    for y in [161., 166., 171.] {
        c.dot(228., y, 1.1, LIGHT);
        c.line(&[(232., y), (241., y)], 1.6, LIGHT);
    }
    if !v.hub.board.is_empty() {
        c.dot(
            245.,
            158.,
            3.,
            if v.hub.board.any_attention() {
                CORAL
            } else {
                ACCENT
            },
        );
    }
}

pub fn heading(c: &mut Canvas, v: &View, page: Page) {
    if page == Page::Detail {
        right(c, 24., 26., -1., LIGHT);
        c.label(
            "Activities",
            38.,
            25.,
            100.,
            14.,
            Bold,
            if v.hover == Button::DetailBack {
                WHITE
            } else {
                LIGHT
            },
            false,
        );
        return;
    }
    c.label("Activities", 21., 25., 82., 17., Bold, WHITE, false);
    c.rect(104., 16., 26., 20., 10., 0x26262a);
    c.label(
        &v.hub.board.len().to_string(),
        104.,
        25.5,
        26.,
        12.,
        Bold,
        LIGHT,
        true,
    );
    if v.hub
        .board
        .ordered(v.now)
        .iter()
        .any(|e| matches!(e.event.state, State::Succeeded | State::Cancelled))
    {
        c.label(
            "Clear done",
            196.,
            25.,
            90.,
            12.5,
            Bold,
            if v.hover == Button::Clear {
                WHITE
            } else {
                LIGHT
            },
            true,
        );
    }
}
pub fn list(c: &mut Canvas, v: &View) {
    let entries = v.hub.board.ordered(v.now);
    if entries.is_empty() {
        c.dot(186., 108., 22., 0x252425);
        c.line(&[(177., 108.), (183., 114.), (195., 102.)], 2.3, MINT);
        c.label("All caught up", 25., 154., 322., 17., Bold, WHITE, true);
        c.label(
            "Builds, tests and AI replies will appear here.",
            16.,
            180.,
            340.,
            13.,
            Body,
            LIGHT,
            true,
        );
    }
    for (i, e) in entries.iter().skip(v.hub.offset).take(ROWS).enumerate() {
        let y = 72. + 50. * i as f32;
        let (mut name, ink) = state(e, v);
        let progress = e
            .event
            .progress
            .filter(|_| e.event.state == State::Running)
            .map(|n| format!("{n}%"));
        if let Some(ref s) = progress {
            name = s;
        }
        if v.hover == Button::Row(i) || v.hover == Button::Remove(i) {
            c.rect(10., y - 23., 352., 46., 13., 0x202023);
        }
        glyph(c, v, e, 36., y);
        let fallback;
        let title = if is_chat(&e.key) && v.chat_icon.is_none() {
            fallback = format!("ChatGPT  ·  {}", e.event.title);
            &fallback
        } else {
            &e.event.title
        };
        c.label(title, 62., y - 8.8, 173., 14., Bold, WHITE, false);
        c.label(&subtitle(e, v), 62., y + 9., 173., 12., Body, DIM, false);
        c.label(name, 234., y - 0.6, 86., 12.5, Bold, ink, true);
        if e.dismissible() {
            if v.hover == Button::Remove(i) {
                c.dot(338., y, 12., 0x424245);
            }
            close(c, 338., y);
        } else {
            right(c, 338., y, 1., 0x929297);
        }
    }
    c.rect(20., 247., 332., 1., 0.5, 0x29292c);
    for (x, button, label) in [
        (18., Button::FocusPage, "Focus"),
        (113., Button::MediaPage, "Media"),
    ] {
        c.rect(
            x,
            255.,
            88.,
            30.,
            15.,
            if v.hover == button {
                0x39393e
            } else {
                0x222225
            },
        );
        if button == Button::FocusPage {
            c.clock(x + 18., 270., 6.5, ACCENT);
        } else {
            c.note(x + 18., 270., 0.85, LIGHT);
        }
        c.label(label, x + 30., 269.4, 50., 13., Bold, WHITE, true);
    }
    let pages = entries.len().div_ceil(ROWS).max(1);
    if pages > 1 {
        right(
            c,
            255.,
            270.,
            -1.,
            if v.hub.offset == 0 { 0x545459 } else { WHITE },
        );
        c.label(
            &format!("{} / {pages}", v.hub.offset / ROWS + 1),
            273.,
            269.5,
            46.,
            12.,
            Bold,
            LIGHT,
            true,
        );
        right(
            c,
            338.,
            270.,
            1.,
            if v.hub.offset + ROWS >= entries.len() {
                0x545459
            } else {
                WHITE
            },
        );
    }
}

fn paragraph(c: &mut Canvas, text: &str, top: f32, lines: usize) {
    let mut rest = text.trim();
    for i in 0..lines {
        if rest.is_empty() {
            break;
        }
        let (mut n, mut space, mut cost) = (0, 0, 0);
        for (at, ch) in rest.char_indices() {
            cost += if ch.is_ascii() { 1 } else { 2 };
            if cost > 43 {
                break;
            }
            n = at + ch.len_utf8();
            if ch.is_whitespace() {
                space = n;
            }
        }
        if n < rest.len() && space > 0 {
            n = space;
        }
        let part = if i + 1 == lines { rest } else { &rest[..n] };
        c.label(
            part.trim(),
            23.,
            top + i as f32 * 18.,
            326.,
            13.,
            Body,
            LIGHT,
            false,
        );
        rest = rest[n..].trim();
    }
}
fn meta(c: &mut Canvas, y: f32, key: &str, value: &str) {
    c.label(key, 24., y, 101., 12.5, Body, DIM, false);
    c.label(value, 128., y, 218., 13., Body, LIGHT, false);
}
pub fn details(c: &mut Canvas, v: &View) {
    let Some(e) = v.hub.detail() else { return };
    let a = &e.event;
    let (label, ink) = state(e, v);
    glyph(c, v, e, 37., 73.);
    c.label(&a.title, 64., 64., 283., 16., Bold, WHITE, false);
    c.label(
        &format!("{}  ·  {}  ·  {}", category(a.kind), label, elapsed(e, v)),
        64.,
        84.,
        282.,
        12.5,
        Bold,
        ink,
        false,
    );
    let mut top = 114.;
    if let Some(p) = a.progress.filter(|_| a.state == State::Running) {
        c.rect(23., 110., 272., 4., 2., 0x34343a);
        c.rect(23., 110., 272. * p as f32 / 100., 4., 2., ink);
        c.label(&format!("{p}%"), 301., 111., 49., 12., Bold, LIGHT, true);
        top = 137.;
    }
    let ago = e.last_seen_ago(v.now).as_secs();
    let updated = if ago == 0 {
        "Just now".to_owned()
    } else {
        format!("{} ago", age_text(ago))
    };
    let address = a.port.map(|p| format!("127.0.0.1:{p}"));
    if let Some(addr) = address
        .as_ref()
        .filter(|addr| top == 114. && (a.detail.is_empty() || **addr == a.detail))
    {
        c.rect(20., 105., 332., 1., 0.5, 0x29292c);
        meta(c, 126., "Address", addr);
        meta(
            c,
            154.,
            "In this state",
            &age_text(e.changed_ago(v.now).as_secs()),
        );
        meta(c, 182., "Last update", &updated);
        c.label(&a.id, 23., 222., 326., 12., Body, DIM, false);
    } else {
        let short = a
            .detail
            .chars()
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum::<usize>()
            <= 42;
        if !a.detail.is_empty() {
            paragraph(c, &a.detail, top, 5);
        } else if let Some(addr) = address {
            paragraph(c, &addr, top, 2);
        }
        if short {
            c.rect(20., 177., 332., 1., 0.5, 0x29292c);
            meta(c, 196., "Last update", &updated);
        }
        c.label(&a.id, 23., 226., 326., 12., Body, DIM, false);
    }
    c.rect(20., 247., 332., 1., 0.5, 0x29292c);
    if let Some(port) = a
        .port
        .filter(|_| a.state == State::Ready && a.kind == Kind::Server)
    {
        c.rect(
            18.,
            255.,
            154.,
            30.,
            15.,
            if v.hover == Button::OpenServer {
                0xb8f6d5
            } else {
                MINT
            },
        );
        c.label(
            &format!("Open :{port}"),
            20.,
            269.5,
            148.,
            13.,
            Bold,
            0x10241b,
            true,
        );
    }
    if e.dismissible() {
        c.rect(
            218.,
            255.,
            134.,
            30.,
            15.,
            if v.hover == Button::Acknowledge {
                0xf5f5f6
            } else {
                0xdcdce0
            },
        );
        c.label("Dismiss", 219., 269.5, 132., 13., Bold, 0x121215, true);
    }
}
