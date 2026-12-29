//! Optional decoration for standalone islands. It uses the existing
//! window timer and hover hit map. Hidden or static scenes request no frames.
use crate::{
    desktop::Desktop,
    draw::{Canvas, TextCache},
    host::Window,
};
use std::time::{Duration, Instant};
use tiny_skia::{PathBuilder, Pixmap};
use windows::Win32::{
    Foundation::BOOL,
    UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION},
};

pub fn motion_enabled() -> bool {
    let mut enabled = BOOL::default();
    // SPI_GETCLIENTAREAANIMATION writes a BOOL. Stay still on query failure.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::addr_of_mut!(enabled).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled.as_bool()
    }
}

const SETTLE: Duration = Duration::from_secs(45);
const STEP_MS: u128 = 125;
const FULL: u16 = (SETTLE.as_millis() / STEP_MS) as u16;

#[derive(Default)]
struct Accumulation {
    elapsed: Duration,
    last: Option<Instant>,
}

impl Accumulation {
    fn advance(&mut self, now: Instant, animate: bool) -> u16 {
        if !animate {
            self.last = None;
            return FULL;
        }
        if let Some(last) = self.last.replace(now) {
            self.elapsed = (self.elapsed + now.saturating_duration_since(last)).min(SETTLE);
        }
        (self.elapsed.as_millis() / STEP_MS) as u16
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Strip {
    x: i32,
    y: i32,
    rise: i32,
    width: f32,
    inset: f32,
    scale: f32,
    stage: u16,
}

impl Strip {
    fn paint(self, cache: &mut TextCache) -> Pixmap {
        let h = self.rise as f32 / self.scale;
        let mut c = Canvas::new(self.width, h + 1., self.scale, cache);
        // Same 320-unit profile as the web island. The middle gathers first.
        // Each path winds the same way, so overlapping mounds form one bank.
        let dx = (self.width - self.inset * 2.) / 320.;
        let fraction = self.stage as f32 / FULL as f32;
        let depth = fraction.sqrt();
        let mut path = PathBuilder::new();
        for (x, radius, height) in [
            (22_f32, 22., 5.),
            (43., 29., 8.),
            (67., 28., 7.),
            (98., 36., 10.),
            (121., 27., 9.),
            (155., 40., 14.),
            (188., 34., 11.),
            (209., 30., 8.),
            (241., 34., 10.),
            (263., 32., 7.),
            (291., 29., 6.),
        ] {
            let growth = fraction + (depth - fraction) * (1. - (x - 160.).abs() / 160.);
            let span = (1.5 + (radius - 1.5) * growth) * dx;
            let top = h * (1. - (height - 1.) * growth / 14.);
            let cx = self.inset + x * dx;
            // Short, staggered tracks meet the rising snow. Stop repainting
            // once it settles, including when animation effects are disabled.
            if self.stage < FULL {
                let seconds = self.stage as f32 * STEP_MS as f32 / 1000.;
                let p = (x * 0.0618 + seconds * (0.4 + height * 0.017)).fract();
                let light = (std::f32::consts::PI * p).sin();
                if light > 0.05 {
                    c.dot(cx + 1.4 * light * x.sin(), top * p, 0.75 * light, 0xf4faff);
                }
            }
            path.move_to(cx - span, h + 1.);
            path.cubic_to(cx - span * 0.8, h + 0.65, cx - span * 0.6, top, cx, top);
            path.cubic_to(cx + span * 0.6, top, cx + span * 0.7, h, cx + span, h + 1.);
            path.close();
        }
        if let Some(bank) = path.finish() {
            c.gradient(&bank, (0., h * 0.55), (0., h + 1.), 0xffffff, 0xc1ddf4);
        }
        c.pix
    }
}

/// Owned, click-through strip above the real window. One logical pixel of
/// overlap seals the seam without changing the island's bounds or drag origin.
#[derive(Default)]
pub struct Drift {
    snow: Accumulation,
    layer: Option<Window>,
    last: Option<Strip>,
}

impl Drift {
    pub fn pause(&mut self) {
        self.snow.last = None;
        if let Some(layer) = &mut self.layer {
            layer.show(false);
        }
    }

    pub fn update(
        &mut self,
        owner: &Window,
        desk: Desktop,
        now: Instant,
        animate: bool,
        cache: &mut TextCache,
    ) {
        let rise = (owner.y - desk.top).min((8. * desk.scale).round() as i32);
        if rise <= 0 {
            self.pause();
            return;
        }
        let strip = Strip {
            x: owner.x,
            y: owner.y - rise,
            rise,
            width: owner.width,
            inset: (owner.height / 2.).min(30.),
            scale: desk.scale,
            stage: self.snow.advance(now, animate),
        };
        if self.last == Some(strip) {
            if let Some(layer) = &mut self.layer {
                layer.show(true);
            }
            return;
        }
        self.last = Some(strip);
        // Decorations never prevent the main island from rendering. Retry
        // only on the next change in snow depth or window geometry.
        if self.layer.is_none() {
            self.layer = owner.snow_layer().ok();
        }
        if let Some(layer) = &mut self.layer {
            if layer
                .render(desk, (strip.x, strip.y), &strip.paint(cache))
                .is_ok()
            {
                layer.show(true);
            } else {
                self.layer = None;
            }
        }
    }
}

#[derive(Default)]
pub struct Scene {
    last: Option<Instant>,
    entered: Option<Instant>,
}

const WAVE: f32 = 1.2;

impl Scene {
    pub fn tick(&mut self, now: Instant, animate: bool, hover: bool) -> bool {
        if !animate {
            *self = Self::default();
            return false;
        }
        if hover {
            self.entered.get_or_insert(now);
        } else {
            self.entered = None;
        }
        if let Some(last) = self.last {
            // A small tolerance keeps regular Windows timer events in step.
            if now.duration_since(last).as_millis() + 6 < self.delay(now) as u128 {
                return false;
            }
        }
        self.last = Some(now);
        true
    }

    fn delay(&self, now: Instant) -> u32 {
        if self
            .entered
            .is_some_and(|start| now.duration_since(start).as_secs_f32() < WAVE)
        {
            50
        } else {
            100
        }
    }

    pub fn interval(&self) -> Option<u32> {
        self.last.map(|now| self.delay(now))
    }

    pub fn frame(&self, now: Instant, started: Instant, animate_activity: bool) -> Frame {
        let seconds = if self.last.is_some() || animate_activity {
            now.duration_since(started).as_secs_f32()
        } else {
            0.
        };
        let phase = self
            .entered
            .map_or(1., |start| now.duration_since(start).as_secs_f32() / WAVE);
        let wave = if phase < 1. {
            let t = phase * std::f32::consts::PI;
            t.sin() * (0.42 - 0.28 * (6. * t).cos())
        } else {
            0.
        };
        Frame { seconds, wave }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Frame {
    seconds: f32,
    wave: f32,
}

impl Frame {
    // The 40 px compact views reserve the center for text and the left
    // edge for the app mark, album cover or dial. Exclude the +N badge.
    pub fn margins(self, c: &mut Canvas, width: f32) {
        for i in 0..6 {
            let top = if i % 2 == 0 { 3. } else { 33. };
            let i = i as f32;
            let p = (0.32 + i * 0.618 + self.seconds * (0.19 + i % 3. * 0.044)).fract();
            let x =
                46. + (width - 66.) * (i + 0.5) / 6. + 1.2 * (self.seconds * 0.8 + i * 4.).sin();
            let radius = 0.18 + 0.67 * (p * std::f32::consts::PI).sin();
            c.dot(x, top + 4. * p, radius, 0x93a7bd);
        }
    }

    pub fn paint(self, c: &mut Canvas) {
        // Keep the falling snow in the top and bottom margins, clear of
        // the time, date and battery. The short tracks fade at both ends.
        for (i, x) in [7., 35., 45., 60., 77., 89., 104., 121., 134., 148., 158.]
            .into_iter()
            .enumerate()
        {
            let i = i as f32;
            let p = (0.32 + i * 0.618 + self.seconds * (0.19 + i % 3. * 0.044)).fract();
            let (top, length) = if i == 0. {
                (12., 13.)
            } else if i == 1. {
                (5., 26.)
            } else if i % 2. == 0. {
                (3., 6.)
            } else {
                (29., 6.)
            };
            let light = (p * std::f32::consts::PI).sin();
            let x = x + 1.4 * (self.seconds * 0.8 + i * 4.).sin();
            let y = top + length * p;
            let r = (0.65 + i % 3. * 0.16) * (0.25 + 0.75 * light);
            c.dot(x, y, r, if i % 3. == 0. { 0xc9dbea } else { 0x97afc6 });
        }

        // The figure occupies a 28 px square in the original sunset slot.
        // Draw at logical scale so the same curves work on mixed-DPI displays.
        const S: f32 = 28. / 128.;
        let x = |n: f32| 8. + n * S;
        let y = |n: f32| 5. + n * S;
        let point = |a, b| (x(a), y(b));
        let (sin, cos) = self.wave.sin_cos();
        let arm = |a: f32, b: f32| point(87. + a * cos + b * sin, 83. + b * cos - a * sin);
        let twig = 0x9b624c;
        c.line(&[point(39., 85.), point(13., 67.)], 5.5 * S, twig);
        c.line(&[point(23., 74.), point(21., 61.)], 5.5 * S, twig);
        c.line(&[arm(0., 0.), arm(25., -23.)], 5.5 * S, twig);
        c.line(&[arm(15., -14.), arm(29., -13.)], 5.5 * S, twig);
        c.rect(13., 31., 19., 1.6, 0.8, 0xabbfd5);
        for (cx, cy, r, ink) in [
            (64., 89., 35., 0xdbeaf7),
            (67., 86., 31.5, 0xf9fcff),
            (65., 46., 26., 0xe2eff9),
            (67., 45., 23.5, 0xffffff),
        ] {
            c.dot(x(cx), y(cy), r * S, ink);
        }
        c.line(&[point(52., 65.), point(43., 89.)], 12. * S, 0xe84834);
        let mut scarf = PathBuilder::new();
        scarf.move_to(x(42.), y(65.));
        scarf.quad_to(x(62.), y(74.), x(86.), y(65.));
        c.stroke(&scarf.finish().unwrap(), 12. * S, 0xfa503b);
        let mut hat = PathBuilder::new();
        hat.move_to(x(42.), y(34.));
        hat.cubic_to(x(40.), y(3.), x(86.), y(1.), x(88.), y(31.));
        hat.close();
        c.fill(&hat.finish().unwrap(), 0xff883d);
        c.line(&[point(40., 33.), point(88., 29.)], 12. * S, 0xffac50);
        c.dot(x(60.), y(10.), 9. * S, 0xf7fbff);
        for (a, b, r) in [
            (59., 46., 4.3),
            (79., 44., 4.3),
            (69., 87., 4.5),
            (70., 104., 4.5),
        ] {
            c.dot(x(a), y(b), r * S, 0x161c2d);
        }
        c.polygon(
            &[
                point(69., 50.),
                point(93., 54.),
                point(69., 59.),
                point(66., 55.),
            ],
            0xff8130,
        );
    }
}

#[cfg(test)]
pub fn sample_drift(seconds: u64, scale: f32) -> Pixmap {
    let mut snow = Accumulation::default();
    let start = Instant::now();
    snow.advance(start, true);
    Strip {
        x: 0,
        y: 0,
        rise: (8. * scale).round() as i32,
        width: 172.,
        inset: 19.,
        scale,
        stage: snow.advance(start + Duration::from_secs(seconds), true),
    }
    .paint(&mut TextCache::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snow_accumulates_only_while_visible_and_stops_at_45_seconds() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut drift = Drift::default();
        assert_eq!(drift.snow.advance(start, true), 0);
        assert_eq!(drift.snow.advance(at(124), true), 0);
        assert_eq!(drift.snow.advance(at(125), true), 1);
        assert_eq!(drift.snow.advance(at(5000), true), 40);
        drift.pause();
        assert_eq!(drift.snow.advance(at(65000), true), 40);
        assert_eq!(drift.snow.advance(at(70000), false), FULL);
        assert_eq!(drift.snow.advance(at(80000), true), 40);
        assert_eq!(drift.snow.advance(at(119999), true), FULL - 1);
        assert_eq!(drift.snow.advance(at(120000), true), FULL);
        assert_eq!(drift.snow.advance(at(900000), true), FULL);
    }

    #[test]
    fn growing_bank_stays_between_the_shoulders_at_each_scale() {
        let mut cache = TextCache::default();
        for (width, inset) in [(172., 19.), (222., 20.), (400., 30.)] {
            for scale in [1_f32, 1.25, 1.5, 2., 3.] {
                for rise in [5., 8.] {
                    let mut coverage = 0;
                    for stage in [0, 40, 160, FULL] {
                        let strip = Strip {
                            x: -1440,
                            y: -900,
                            width,
                            inset,
                            scale,
                            stage,
                            rise: (rise * scale).round() as i32,
                        };
                        let p = strip.paint(&mut cache);
                        assert_eq!(p.height(), (strip.rise as f32 + scale).round() as u32);
                        let edge = (inset * scale).floor() as usize;
                        let mut total = 0_u64;
                        for row in p.pixels().chunks_exact(p.width() as usize) {
                            for px in row[..edge].iter().chain(&row[row.len() - edge..]) {
                                assert_eq!(px.alpha(), 0);
                            }
                            total += row.iter().map(|px| px.alpha() as u64).sum::<u64>();
                        }
                        assert!(total > coverage, "stage {stage}, scale {scale}");
                        coverage = total;
                    }
                }
            }
        }
    }

    #[test]
    fn idle_scene_slows_after_a_single_wave_and_honors_reduced_motion() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut scene = Scene::default();
        assert!(scene.tick(start, true, false));
        assert_eq!(scene.interval(), Some(100));
        assert!(!scene.tick(at(20), true, false));
        assert!(scene.tick(at(100), true, true));
        assert_eq!(scene.interval(), Some(50));
        assert!(scene.frame(at(300), start, false).wave > 0.);
        assert!(scene.tick(at(1500), true, true));
        assert_eq!(scene.frame(at(1500), start, false).wave, 0.);
        assert_eq!(scene.interval(), Some(100));
        assert!(!scene.tick(at(2000), false, true));
        assert_eq!(scene.interval(), None);
        let active = scene.frame(at(3000), start, true);
        assert_eq!(active.seconds, 3.);
        assert_eq!(scene.interval(), None);
        let still = scene.frame(at(3000), start, false);
        assert_eq!((still.seconds, still.wave), (0., 0.));
    }
}
