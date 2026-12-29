//! Render documentation screenshots from the production UI and sample data.
//! Native captures for Skydive are staged separately and reviewed before publication.
use crate::{
    appicon,
    chat::{Reply, Status},
    desktop::Info,
    draw::TextCache,
    duration_edit::Editor,
    hub::Hub,
    model::{Button, Clocks, Focus, Mode, Page},
    presence,
    stopwatch::Stopwatch,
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
const COMPACT_FOCUS: Mode = Mode::Clocks {
    row: Clocks::Focus,
    activity: false,
    notice: false,
};

// One horizon palette for the gallery, matching the tray icon.
fn backdrop(w: u32, h: u32) -> Pixmap {
    let mut p = Pixmap::new(w * 2, h * 2).unwrap();
    let stride = p.width() as usize;
    let sky = [
        [47., 54., 99.],
        [124., 127., 185.],
        [214., 160., 173.],
        [250., 169., 118.],
    ];
    let ridges = [[126., 91., 137.], [81., 67., 123.], [43., 48., 91.]];
    let mix = |a: [f32; 3], b: [f32; 3], v: f32| -> [f32; 3] {
        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * v.clamp(0., 1.))
    };
    for (i, rgba) in p.data_mut().chunks_exact_mut(4).enumerate() {
        let x = (i % stride) as f32 / stride as f32;
        let y = (i / stride) as f32 / (h * 2) as f32;
        let t = ((y * 1.2 + x * 0.22) * 2.7).clamp(0., 2.999);
        let j = t as usize;
        let mut c = mix(sky[j], sky[j + 1], t - j as f32);
        let glow = (-7. * (x - 0.68).powi(2) - 6. * (y - 0.64).powi(2)).exp();
        c = mix(c, [255., 205., 142.], glow * 0.88);
        let waves = [
            0.69 + 0.11 * (6.2 * x - 1.2).sin() - x * 0.06,
            0.78 + 0.14 * (5.2 * x + 0.8).sin(),
            0.95 + 0.12 * (5.8 * x - 0.45).sin() - 0.14 * x,
        ];
        for (crest, tone) in waves.into_iter().zip(ridges) {
            let d = y - crest;
            let tint = mix(tone, [232., 151., 119.], glow * 0.62 - d * 1.65);
            c = mix(c, tint, ((d * h as f32) * 1.4 + 0.5).clamp(0., 1.) * 0.86);
        }
        for k in 0..3 {
            rgba[k] = c[k].round() as u8;
        }
        rgba[3] = 255;
    }
    rounded(&mut p, 32.);
    p
}

fn rounded(p: &mut Pixmap, r: f32) {
    let mut m = tiny_skia::Mask::new(p.width(), p.height()).unwrap();
    m.fill_path(
        &crate::draw::round_path(0., 0., p.width() as f32, p.height() as f32, r),
        tiny_skia::FillRule::Winding,
        true,
        Transform::identity(),
    );
    p.apply_mask(&m);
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

fn sample_info() -> Info {
    Info {
        month: 6,
        time: "9:41".into(),
        date: "Mon, Jun 15".into(),
        short_date: "Mon".into(),
        battery: Some((84, false)),
    }
}

#[test]
#[ignore = "renders the README screenshots on Windows"]
fn render_docs() {
    let dir = Path::new("target/screenshots");
    fs::create_dir_all(dir).unwrap();
    let info = sample_info();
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
            stopwatch: &Stopwatch::default(),
            editor: None,
            sound: Some(VolumeState {
                percent: 48,
                muted: false,
            }),
            feedback: None,
            pin: false,
            hover: Button::None,
            elapsed: 0.94,
            winter: None,
        };
        ui::paint(&mut cache, SCALE, &view, mode, mode.size(), 1.)
    };
    let mut hub = Hub::default();
    let mut feedback = backdrop(856, 120);
    for (mode, x) in [
        (Mode::Microphone { muted: true }, 158),
        (Mode::Microphone { muted: false }, 416),
        (Mode::Brightness(75), 685),
    ] {
        place(&mut feedback, &draw(&hub, mode), x, 40);
    }
    feedback.save_png(dir.join("feedback.png")).unwrap();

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
    hub.board.publish(preview.clone(), ago(3));
    hub.board.publish(
        Activity::new("api.tests", "API tests", Kind::Test)
            .state(State::Failed)
            .detail("Exit 1  ·  12.4 s"),
        now,
    );

    let mut overview = backdrop(856, 372);
    let list = draw(&hub, Mode::Panel(Page::Activities));
    place(&mut overview, &list, 230, 39);
    let compact = draw(&hub, hub.activity_mode(now, icon.is_some()));
    place(&mut overview, &compact, 636, 56);
    let mut chat = Hub::default();
    chat.sync_chats(vec![Status::sample(1, Reply::Generating)], now);
    place(
        &mut overview,
        &draw(&chat, chat.activity_mode(now, icon.is_some())),
        636,
        128,
    );
    let mut build = Hub::default();
    build.board.publish(
        Activity::new("checkout.build", "Checkout UI", Kind::Build)
            .progress(72)
            .detail("Bundling assets"),
        ago(14),
    );
    place(&mut overview, &draw(&build, Mode::Work), 636, 200);
    let mut server = Hub::default();
    server.board.publish(preview, ago(3));
    place(&mut overview, &draw(&server, Mode::Work), 636, 272);
    overview.save_png(dir.join("overview.png")).unwrap();

    // Two displays sharing a single timer. The panel expands on one only.
    let mut timer = Hub::default();
    timer.set_timer(&focus, now);
    let h = Mode::Panel(Page::Time).size().1 + 46.;
    let mut left = backdrop(414, h as u32);
    let mut right = backdrop(414, h as u32);
    place(&mut left, &draw(&timer, Mode::Panel(Page::Time)), 207, 20);
    place(&mut right, &draw(&timer, COMPACT_FOCUS), 302, 20);
    let mut frame_cache = TextCache::default();
    let mut pair = crate::draw::Canvas::new(856., h + 34., SCALE, &mut frame_cache);
    for (x, screen) in [(0, &left), (430, &right)] {
        pair.rect(x as f32 + 174., h + 1., 78., 29., 6., 0x454653);
        pair.rect(x as f32 + 146., h + 29., 134., 5., 2.5, 0x717481);
        pair.rect(x as f32, 0., 426., h + 12., 21., 0x262730);
        pair.pix.draw_pixmap(
            (x + 6) * 2,
            12,
            screen.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    pair.pix.save_png(dir.join("displays.png")).unwrap();
    let mut multi = backdrop(856, 372);
    let mut row = backdrop(606, 92);
    let mut chats = Hub::default();
    let active = |id| Status::sample(id, Reply::Generating);
    let done = |id| Status::sample(id, Reply::Finished);
    chats.sync_chats(vec![active(1)], ago(50));
    let one = draw(&chats, chats.activity_mode(now, icon.is_some()));
    place(&mut multi, &one, 218, 40);
    place(&mut row, &one, 101, 24);
    chats.sync_chats(vec![active(1), active(2)], ago(32));
    chats.sync_chats(vec![active(1), active(2), active(3)], ago(24));
    let three = draw(&chats, chats.activity_mode(now, icon.is_some()));
    place(&mut multi, &three, 218, 118);
    place(&mut row, &three, 285, 24);
    chats.sync_chats(vec![active(1), done(2), active(3)], ago(2));
    let mixed = draw(&chats, chats.activity_mode(now, icon.is_some()));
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
        &draw(&chats, chats.activity_mode(now, icon.is_some())),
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

#[test]
#[ignore = "renders simultaneous clocks and their controls with fixed sample data"]
fn render_timers() {
    let dir = Path::new("target/screenshots");
    fs::create_dir_all(dir).unwrap();
    let info = sample_info();
    let start = Instant::now();
    let mut cache = TextCache::default();
    let mut draw = |mode: Mode,
                    now: Instant,
                    focus: &Focus,
                    stopwatch: &Stopwatch,
                    editor: Option<&Editor>| {
        let mut hub = Hub::default();
        hub.set_timer(focus, now);
        hub.set_stopwatch(stopwatch, now);
        if matches!(mode, Mode::Clocks { activity: true, .. }) {
            hub.board.publish(
                Activity::new("checkout.build", "Checkout UI", Kind::Build).progress(72),
                now,
            );
        }
        let view = View {
            hub: &hub,
            now,
            chat_icon: None,
            info: &info,
            track: None,
            focus,
            stopwatch,
            editor,
            sound: Some(VolumeState {
                percent: 48,
                muted: false,
            }),
            feedback: matches!(mode, Mode::Clocks { notice: true, .. }).then_some(
                Mode::MicBrightness {
                    muted: true,
                    percent: 75,
                },
            ),
            pin: false,
            hover: Button::None,
            elapsed: 0.94,
            winter: None,
        };
        ui::paint(&mut cache, SCALE, &view, mode, mode.size(), 1.)
    };
    let mut focus = Focus::default();
    let mut watch = Stopwatch::default();
    let panel = Mode::Panel(Page::Time);
    let solo = Mode::Clocks {
        row: Clocks::Stopwatch,
        activity: false,
        notice: false,
    };
    let both = Mode::Clocks {
        row: Clocks::Both,
        activity: false,
        notice: false,
    };
    let with_build = Mode::Clocks {
        row: Clocks::Both,
        activity: true,
        notice: true,
    };
    let mut gallery = backdrop(856, 356);

    // Each compact view shows the next step of a single session.
    watch.toggle(start);
    let first = start + Duration::from_secs(37);
    place(
        &mut gallery,
        &draw(solo, first, &focus, &watch, None),
        635,
        44,
    );
    focus.toggle(start + Duration::from_secs(60));
    let paused = start + Duration::from_millis(162_370);
    watch.stop(paused);
    focus.toggle(paused);
    place(
        &mut gallery,
        &draw(both, paused, &focus, &watch, None),
        635,
        118,
    );
    let resume = paused + Duration::from_secs(60);
    focus.toggle(resume);
    watch.toggle(resume);
    let now = resume + Duration::from_secs(240);
    focus.tick(now);
    place(
        &mut gallery,
        &draw(panel, now, &focus, &watch, None),
        228,
        37,
    );
    place(
        &mut gallery,
        &draw(with_build, now, &focus, &watch, None),
        635,
        192,
    );
    gallery.save_png(dir.join("timers.png")).unwrap();

    // Review the editor, the widest labels and a retained stopwatch result.
    focus.reset();
    draw(panel, now, &focus, &watch, Some(&Editor::new(18 * 60 + 30)))
        .save_png(dir.join("timer-editor.png"))
        .unwrap();
    focus.set_duration(7200);
    draw(panel, now, &focus, &Stopwatch::default(), None)
        .save_png(dir.join("focus-ready.png"))
        .unwrap();
    let later = resume + Duration::from_millis(90_064_560);
    focus.toggle(later - Duration::from_secs(34));
    focus.toggle(later);
    let mut checks = backdrop(856, 434);
    place(
        &mut checks,
        &draw(panel, later, &focus, &watch, None),
        223,
        32,
    );
    place(
        &mut checks,
        &draw(both, later, &focus, &watch, None),
        223,
        348,
    );
    watch.stop(later);
    place(
        &mut checks,
        &draw(panel, later, &focus, &watch, None),
        633,
        32,
    );
    place(
        &mut checks,
        &draw(both, later, &focus, &watch, None),
        633,
        348,
    );
    checks.save_png(dir.join("timer-checks.png")).unwrap();
}

// Optional native captures. These are the empty Skydive input field and
// clock, taken at the same DPI in the center and at the edge of the screen.
// The rounded aperture excludes everything outside the actual island.
#[test]
#[ignore = "requires two reviewed, tightly bounded Skydive captures"]
fn skydive_gallery() {
    let dir = Path::new("target/screenshots");
    let mut gallery = backdrop(856, 192);
    for (name, x, y) in [("center", 428, 31), ("edge", 223, 111)] {
        let mut image = Pixmap::load_png(dir.join(format!("input-{name}.png"))).unwrap();
        let h = image.height() as f32;
        let w = image.width() as f32;
        assert!((8.2..8.6).contains(&(w / h)));
        rounded(&mut image, h / 2.);
        let scale = 96. / h;
        let mut frame = Pixmap::new((w * scale).round() as u32, 96).unwrap();
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        };
        frame.draw_pixmap(
            0,
            0,
            image.as_ref(),
            &paint,
            Transform::from_scale(scale, scale),
            None,
        );
        place(&mut gallery, &frame, x, y);
    }
    gallery.save_png(dir.join("skydive.png")).unwrap();
}

fn sample_compact(
    mode: Mode,
    scale: f32,
    battery: Option<(u8, bool)>,
    blank: bool,
    winter: Option<crate::winter::Frame>,
) -> Pixmap {
    let info = Info {
        month: 12,
        time: if blank { "" } else { "9:41 AM" }.into(),
        date: "Mon, Dec 15".into(),
        short_date: if blank { "" } else { "Mon 15" }.into(),
        battery,
    };
    let view = View {
        hub: &Hub::default(),
        now: Instant::now(),
        chat_icon: None,
        info: &info,
        track: Some(&crate::media::Track::sample()),
        focus: &Focus::default(),
        stopwatch: &Stopwatch::default(),
        editor: None,
        sound: None,
        feedback: None,
        pin: false,
        hover: Button::None,
        elapsed: 0.,
        winter,
    };
    ui::paint(
        &mut TextCache::default(),
        scale,
        &view,
        mode,
        mode.size(),
        1.,
    )
}

#[test]
fn winter_preserves_clock_labels_and_transient_notifications() {
    let now = Instant::now();
    let mut scene = crate::winter::Scene::default();
    scene.tick(now, true, true);
    let wave = scene.frame(now + Duration::from_millis(600), now, false);
    for scale in [1., 1.5, 2.] {
        for mode in [
            Mode::Idle,
            Mode::Charge,
            Mode::Sound,
            Mode::Work,
            Mode::Brightness(100),
            Mode::Microphone { muted: true },
            Mode::Microphone { muted: false },
        ] {
            let draw = |winter| sample_compact(mode, scale, Some((100, true)), false, winter);
            let normal = draw(None);
            let snow = draw(Some(wave));
            if mode != Mode::Idle {
                assert_eq!(normal.data(), snow.data());
                continue;
            }
            assert!(normal.data() != snow.data());
            assert_eq!(normal.width(), snow.width());
            assert_eq!(normal.height(), snow.height());
            // Every pixel in the clock, separator and battery band is unchanged.
            for y in (10. * scale) as u32..(28. * scale) as u32 {
                for x in (38. * scale) as u32..snow.width() {
                    assert_eq!(snow.pixel(x, y), normal.pixel(x, y));
                }
            }
        }
    }
}

#[test]
fn compact_snow_stays_clear_of_artwork_text_and_group_badges() {
    use crate::model::{ChatBadge, Glance};
    let start = Instant::now();
    let scene = crate::winter::Scene::default();
    let chat = ChatBadge {
        active: 1,
        done: 0,
        logo: false,
    };
    for scale in [1., 1.5, 2.] {
        for mode in [
            Mode::Chat(chat),
            Mode::Group(Glance::Chat(chat)),
            Mode::Music,
            Mode::Group(Glance::Music),
            COMPACT_FOCUS,
        ] {
            let width = match mode {
                Mode::Group(face) => face.face().size().0,
                _ => mode.size().0,
            };
            let draw = |winter| sample_compact(mode, scale, None, false, winter);
            let normal = draw(None);
            let frozen = draw(Some(scene.frame(start, start, false)));
            let moving = draw(Some(scene.frame(
                start + Duration::from_secs(2),
                start,
                true,
            )));
            assert!(frozen.data() != moving.data());
            for snow in [frozen, moving] {
                let mut bands = [false; 2];
                for (idx, (a, b)) in normal
                    .data()
                    .chunks_exact(4)
                    .zip(snow.data().chunks_exact(4))
                    .enumerate()
                {
                    if a == b {
                        continue;
                    }
                    let x = idx as u32 % normal.width();
                    let y = idx as u32 / normal.width();
                    let top = (2. * scale) as u32..(8. * scale) as u32;
                    let bottom = (32. * scale) as u32..(38. * scale) as u32;
                    let span = (44. * scale) as u32..((width - 18.) * scale) as u32;
                    assert!(
                        span.contains(&x) && (top.contains(&y) || bottom.contains(&y)),
                        "{mode:?} at ({x}, {y})"
                    );
                    bands[bottom.contains(&y) as usize] = true;
                }
                assert_eq!(bands, [true, true]);
            }
        }
    }
}

#[test]
#[ignore = "renders standalone winter clocks"]
fn render_winter() {
    let dir = Path::new("target/screenshots");
    fs::create_dir_all(dir).unwrap();
    for (name, battery) in [
        ("winter-clock", None),
        ("winter-full", Some((100, true))),
        ("winter-blank", None),
    ] {
        let pix = sample_compact(
            Mode::Idle,
            4.,
            battery,
            name == "winter-blank",
            Some(crate::winter::Frame::default()),
        );
        assert_eq!((pix.width(), pix.height()), (688, 152));
        pix.save_png(dir.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
#[ignore = "renders the snow buildup at 0, 5, 20 and 45 seconds"]
fn render_drift() {
    let dir = Path::new("target/screenshots");
    fs::create_dir_all(dir).unwrap();
    let mut image = backdrop(840, 110);
    for (i, secs) in [0, 5, 20, 45].into_iter().enumerate() {
        let clock = sample_compact(
            Mode::Idle,
            SCALE,
            Some((86, false)),
            false,
            Some(crate::winter::Frame::default()),
        );
        let cx = 105 + i as i32 * 210;
        place(&mut image, &clock, cx, 40);
        let snow = crate::winter::sample_drift(secs, SCALE);
        image.draw_pixmap(
            cx * 2 - snow.width() as i32 / 2,
            64,
            snow.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    rounded(&mut image, 28.);
    image.save_png(dir.join("snow-drift.png")).unwrap();
}
