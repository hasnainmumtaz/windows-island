//! Optional decoration for compact islands. It uses the existing
//! window timer and hover hit map. Hidden or static scenes request no frames.
use crate::draw::Canvas;
use std::time::Instant;
use tiny_skia::PathBuilder;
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
mod tests {
    use super::*;
    use std::time::Duration;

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
