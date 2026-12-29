use crate::draw::{round_path, Canvas};
use crate::palette::*;
use std::f32::consts::{PI, TAU};
use tiny_skia::PathBuilder;

impl Canvas<'_> {
    // The horizon motif is shared by the executable, idle capsule, and timer.
    pub fn sun(&mut self, x: f32, y: f32, r: f32, bg: u32) {
        self.dot(x, y, r, ACCENT);
        for (h, t) in [(0.08, 0.10), (0.40, 0.14), (0.72, 0.18)] {
            self.rect(x - r - 0.5, y + r * h, r * 2. + 1., r * t, 0., bg);
        }
    }

    pub fn clock(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.ring(x, y, r, 1.4, c);
        self.line(
            &[(x, y - r * 0.52), (x, y), (x + r * 0.42, y + r * 0.25)],
            1.45,
            c,
        );
    }
    pub fn stopwatch(&mut self, x: f32, y: f32, tint: u32) {
        self.ring(x, y + 1., 7., 1.5, tint);
        self.line(&[(x - 2., y - 9.), (x + 2., y - 9.)], 1.7, tint);
        self.line(&[(x + 5., y - 4.), (x + 6.5, y - 5.5)], 1.5, tint);
        self.line(&[(x, y + 1.), (x + 2.4, y - 2.5)], 1.5, tint);
    }
    pub fn note(&mut self, x: f32, y: f32, s: f32, c: u32) {
        self.line(
            &[
                (x - 4. * s, y + 4.5 * s),
                (x - 4. * s, y - 5. * s),
                (x + 5. * s, y - 7. * s),
                (x + 5. * s, y + 2.5 * s),
            ],
            1.65 * s,
            c,
        );
        self.line(
            &[(x - 4. * s, y - 3. * s), (x + 5. * s, y - 5. * s)],
            1.65 * s,
            c,
        );
        self.dot(x - 5.6 * s, y + 4.5 * s, 2.45 * s, c);
        self.dot(x + 3.4 * s, y + 2.5 * s, 2.45 * s, c);
    }
    pub fn play(&mut self, x: f32, y: f32, s: f32, playing: bool, c: u32) {
        if playing {
            for k in [-5.8, 1.6] {
                self.rect(x + k * s, y - 7. * s, 4.2 * s, 14. * s, 1.25 * s, c);
            }
        } else {
            let mut path = PathBuilder::new();
            path.move_to(x - 4.75 * s, y - 6. * s);
            path.quad_to(x - 4.75 * s, y - 8.65 * s, x - 2.3 * s, y - 7.25 * s);
            path.line_to(x + 7.45 * s, y - 1.4 * s);
            path.quad_to(x + 9.75 * s, y, x + 7.45 * s, y + 1.4 * s);
            path.line_to(x - 2.3 * s, y + 7.25 * s);
            path.quad_to(x - 4.75 * s, y + 8.65 * s, x - 4.75 * s, y + 6. * s);
            path.close();
            self.fill(&path.finish().unwrap(), c);
        }
    }
    pub fn skip(&mut self, x: f32, y: f32, dir: f32, c: u32) {
        self.play(x - 1.5 * dir, y, 0.78 * dir, false, c);
        self.line(&[(x + 5. * dir, y - 5.4), (x + 5. * dir, y + 5.4)], 2.35, c);
    }
    pub fn arc(&mut self, x: f32, y: f32, r: f32, start: f32, end: f32, width: f32, c: u32) {
        let n = (((end - start).abs() * r / 2.).ceil() as usize).clamp(3, 140);
        let mut pts = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let a = start + (end - start) * i as f32 / n as f32;
            pts.push((x + a.cos() * r, y + a.sin() * r));
        }
        self.line(&pts, width, c);
    }
    pub fn reset_icon(&mut self, x: f32, y: f32, c: u32) {
        self.arc(x, y, 7., -PI * 0.8, PI * 0.82, 1.8, c);
        self.line(
            &[(x - 6.5, y - 8.), (x - 6.5, y - 3.5), (x - 2., y - 3.5)],
            1.8,
            c,
        );
    }
    pub fn speaker(&mut self, x: f32, y: f32, muted: bool, level: u8, c: u32) {
        self.polygon(
            &[
                (x - 9., y - 3.),
                (x - 5.8, y - 3.),
                (x - 1., y - 7.2),
                (x - 1., y + 7.2),
                (x - 5.8, y + 3.),
                (x - 9., y + 3.),
            ],
            c,
        );
        if muted || level == 0 {
            self.line(&[(x + 2.5, y - 2.7), (x + 8., y + 2.7)], 1.7, c);
            self.line(&[(x + 2.5, y + 2.7), (x + 8., y - 2.7)], 1.7, c);
        } else {
            self.arc(x - 0.4, y, 4.5, -0.76, 0.76, 1.55, c);
            if level > 34 {
                self.arc(x - 0.4, y, 8., -0.78, 0.78, 1.55, c);
            }
        }
    }
    pub fn microphone(&mut self, x: f32, y: f32, muted: bool) {
        let color = if muted { LIGHT } else { WHITE };
        self.rect(x - 3.4, y - 9., 6.8, 11.5, 3.4, color);
        self.arc(x, y - 1., 6.4, 0., PI, 1.6, color);
        self.line(&[(x, y + 5.4), (x, y + 9.)], 1.6, color);
        self.line(&[(x - 3., y + 9.), (x + 3., y + 9.)], 1.6, color);
        if muted {
            let slash = [(x - 8., y - 8.), (x + 8., y + 8.)];
            self.line(&slash, 4.2, INK);
            self.line(&slash, 1.8, WHITE);
        }
    }
    pub fn brightness(&mut self, x: f32, y: f32) {
        self.dot(x, y, 4.6, WHITE);
        for i in 0..8 {
            let (dy, dx) = (TAU * i as f32 / 8.).sin_cos();
            let ray = |r: f32| (x + dx * r, y + dy * r);
            self.line(&[ray(7.), ray(9.4)], 1.6, WHITE);
        }
    }
    pub fn pin(&mut self, x: f32, y: f32, c: u32) {
        let t = |a: f32, b: f32| (x + 0.79 * a - 0.61 * b, y + 0.61 * a + 0.79 * b);
        self.line(&[t(-4., -7.), t(4., -7.)], 1.65, c);
        self.line(
            &[
                t(-3., -7.),
                t(-3., -1.),
                t(-5., 1.),
                t(-5., 2.),
                t(5., 2.),
                t(5., 1.),
                t(3., -1.),
                t(3., -7.),
            ],
            1.55,
            c,
        );
        self.line(&[t(0., 2.), t(0., 8.)], 1.65, c);
    }
    pub fn battery(&mut self, x: f32, y: f32, level: u8, plugged: bool) {
        let c = if plugged {
            CHARGING
        } else if level < 20 {
            ALERT
        } else {
            WHITE
        };
        self.stroke(&round_path(x - 10., y - 5., 19., 10., 2.6), 1.1, DIM);
        self.rect(x + 10.5, y - 1.8, 1.6, 3.6, 0.8, DIM);
        self.rect(x - 8.5, y - 3.5, 16. * level as f32 / 100., 7., 1.4, c);
        if plugged {
            self.polygon(
                &[
                    (x + 0.7, y - 5.),
                    (x - 3.2, y + 0.8),
                    (x - 0.5, y + 0.8),
                    (x - 1.5, y + 5.),
                    (x + 2.8, y - 0.9),
                    (x + 0.25, y - 0.9),
                ],
                if level < 50 { CHARGING } else { 0x173a2a },
            )
        }
    }
    pub fn wave(&mut self, x: f32, y: f32, t: f32, playing: bool) {
        for i in 0..5 {
            let u = i as f32;
            let h = if playing {
                3. + (t * 5.2 + u * 1.47).sin().abs() * (9. - (2. - u).abs() * 2.)
                    + (t * 9. + u).cos().abs() * 4.
            } else {
                [5., 10., 15., 8., 5.][i]
            };
            self.rect(
                x - 10. + u * 4.5,
                y - h / 2.,
                2.6,
                h,
                1.3,
                if playing { WHITE } else { LIGHT },
            );
        }
    }
    pub fn dial(&mut self, x: f32, y: f32, r: f32, f: f32) {
        self.ring(x, y, r, 2.8, TRACK);
        if f >= 0.999 {
            self.ring(x, y, r, 2.8, ACCENT)
        } else if f > 0.001 {
            self.arc(x, y, r, -PI / 2., TAU * f - PI / 2., 2.8, ACCENT);
        }
        for i in 0..60 {
            let a = TAU * i as f32 / 60.;
            let outer = r - 4.2;
            let big = i % 5 == 0;
            let inner = outer - if big { 3.8 } else { 1.45 };
            self.line(
                &[
                    (x + a.cos() * outer, y + a.sin() * outer),
                    (x + a.cos() * inner, y + a.sin() * inner),
                ],
                if big { 1.25 } else { 0.8 },
                if big { LIGHT } else { DISABLED },
            );
        }
        self.sun(x, y, 12.5, INK);
    }
}
