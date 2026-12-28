//! Render documentation screenshots from the production UI and sample data.
//! No screen capture, real clock, current media, notifications or conversation text.
use crate::{
    appicon,
    chat::{Reply, Status},
    desktop::Info,
    draw::TextCache,
    hub::Hub,
    model::{Button, Focus, Mode, Page},
    presence,
    ui::{self, View},
    volume::VolumeState,
};
use island_core::{Activity, Key, Kind, State};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

const SCALE: f32 = 2.0;

// A reusable presentation background so dark and light GitHub themes see
// the same edges. The foreground pixels all come from ui::paint.
fn backdrop(w: u32, h: u32) -> Pixmap {
    let mut p = Pixmap::new(w * 2, h * 2).unwrap();
    let stride = p.width() as usize;
    for (i, rgb) in p.data_mut().chunks_exact_mut(4).enumerate() {
        let x = (i % stride) as f32 / stride as f32;
        let y = (i / stride) as f32 / (h * 2) as f32;
        let light = (-2.2 * ((x - 0.19).powi(2) + (y - 1.08).powi(2))).exp();
        let blue = (-2.7 * ((x - 1.).powi(2) + (y - 0.33).powi(2))).exp();
        let noise = ((i as u32).wrapping_mul(2654435761) >> 29) as f32 * 0.38;
        rgb[0] = (162. + light * 109. - blue * 50. + noise) as u8;
        rgb[1] = (164. + light * 34. + blue * 4. + noise) as u8;
        rgb[2] = (239. - light * 92. + blue * 13. + noise) as u8;
        rgb[3] = 255;
    }
    p
}
fn place(canvas: &mut Pixmap, p: &Pixmap, cx: i32, top: i32) {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let left = cx * 2 - w / 2;
    let top = top * 2;
    let stride = canvas.width() as usize;
    let radius = (h / 2).min(60) as f32;
    let bottom = (top + h + 120).min(canvas.height() as i32);
    for y in (top - 80).max(0)..bottom {
        for x in (left - 120).max(0)..(left + w + 120).min(stride as i32) {
            let dx = ((x - left - w / 2).abs() as f32 - w as f32 / 2. + radius).max(0.);
            let dy = ((y - top - h / 2 - 17).abs() as f32 - h as f32 / 2. + radius).max(0.);
            let d = (dx.hypot(dy) - radius).max(0.);
            let shade = 1. - 0.22 * (-(d / 40.).powi(2)).exp();
            let i = (y as usize * stride + x as usize) * 4;
            for channel in &mut canvas.data_mut()[i..i + 3] {
                *channel = (*channel as f32 * shade) as u8;
            }
        }
    }
    canvas.draw_pixmap(
        left,
        top,
        p.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

#[test]
#[ignore = "renders the README screenshots on Windows"]
fn render_docs() {
    let dir = Path::new("target/screenshots");
    fs::create_dir_all(dir).unwrap();
    let info = Info {
        time: "9:41".into(),
        date: "Mon, Jun 15".into(),
        short_date: "Mon".into(),
        battery: Some((84, false)),
    };
    let mut cache = TextCache::default();
    let mut focus = Focus::default();
    let now = Instant::now();
    let ago = |s| now - Duration::from_secs(s);
    focus.toggle(ago(153));
    focus.tick(now);
    let icon = presence::chat_windows()
        .first()
        .and_then(|&hwnd| appicon::load(hwnd, 40));
    let mut draw = |hub: &Hub, mode: Mode| {
        let view = View {
            hub,
            now,
            chat_icon: icon.as_ref(),
            info: &info,
            track: None,
            focus: &focus,
            sound: Some(VolumeState {
                percent: 48,
                muted: false,
            }),
            pin: false,
            hover: Button::None,
            elapsed: 0.94,
        };
        ui::paint(&mut cache, SCALE, &view, mode, mode.size(), 1.)
    };
    let mut hub = Hub::default();
    let preview = Activity::new("store.preview", "Storefront", Kind::Server)
        .state(State::Ready)
        .port(5173);
    hub.board.publish(preview.clone(), ago(50));
    hub.board.publish(
        Activity::new("checkout.build", "Checkout UI", Kind::Build)
            .progress(72)
            .detail("Bundling assets"),
        ago(14),
    );
    hub.sync_chats(vec![Status::sample(1, Reply::Generating)], ago(10));
    hub.board.publish(preview, ago(3));
    hub.board.publish(
        Activity::new("api.tests", "API tests", Kind::Test)
            .state(State::Failed)
            .detail("Exit 1  ·  12.4 s"),
        now,
    );

    let mut overview = backdrop(856, 424);
    let compact = draw(&hub, hub.mode(now, icon.is_some()));
    let list = draw(&hub, Mode::Panel(Page::Activities));
    place(&mut overview, &compact, 222, 34);
    place(&mut overview, &list, 222, 94);
    let mut chat = Hub::default();
    for (r, y) in [(Reply::Generating, 43), (Reply::Finished, 109)] {
        chat.sync_chats(vec![Status::sample(1, r)], now);
        place(
            &mut overview,
            &draw(&chat, chat.mode(now, icon.is_some())),
            634,
            y,
        );
    }
    let mut timer = Hub::default();
    timer.set_timer(&focus, now);
    place(
        &mut overview,
        &draw(&timer, Mode::Panel(Page::Focus)),
        634,
        186,
    );
    overview.save_png(dir.join("overview.png")).unwrap();
    let mut multi = backdrop(856, 372);
    let mut row = backdrop(606, 92);
    let mut chats = Hub::default();
    let active = |id| Status::sample(id, Reply::Generating);
    let done = |id| Status::sample(id, Reply::Finished);
    chats.sync_chats(vec![active(1)], ago(50));
    let one = draw(&chats, chats.mode(now, icon.is_some()));
    place(&mut multi, &one, 218, 40);
    place(&mut row, &one, 101, 24);
    chats.sync_chats(vec![active(1), active(2)], ago(32));
    chats.sync_chats(vec![active(1), active(2), active(3)], ago(24));
    let three = draw(&chats, chats.mode(now, icon.is_some()));
    place(&mut multi, &three, 218, 118);
    place(&mut row, &three, 285, 24);
    chats.sync_chats(vec![active(1), done(2), active(3)], ago(2));
    let mixed = draw(&chats, chats.mode(now, icon.is_some()));
    place(&mut multi, &mixed, 218, 196);
    place(&mut row, &mixed, 478, 24);
    row.save_png(dir.join("chat-strip.png")).unwrap();
    place(
        &mut multi,
        &draw(&chats, Mode::Panel(Page::Activities)),
        619,
        35,
    );
    chats.sync_chats(vec![done(1), done(2), done(3)], now);
    place(
        &mut multi,
        &draw(&chats, chats.mode(now, icon.is_some())),
        218,
        274,
    );
    multi.save_png(dir.join("chats.png")).unwrap();
    let mut details = backdrop(856, 366);
    for (id, x) in [("checkout.build", 222), ("store.preview", 634)] {
        hub.selected = Some(Key::Tool(id.into()));
        place(&mut details, &draw(&hub, Mode::Panel(Page::Detail)), x, 32);
    }
    details.save_png(dir.join("details.png")).unwrap();
}
