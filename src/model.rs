use std::time::{Duration, Instant};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Running,
    Paused,
    Done,
}

pub struct Focus {
    minutes: u32,
    left: Duration,
    end: Option<Instant>,
    pub phase: Phase,
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            minutes: 25,
            left: Duration::from_secs(1500),
            end: None,
            phase: Phase::Ready,
        }
    }
}

impl Focus {
    pub fn adjust(&mut self, step: i32) {
        if self.phase == Phase::Ready {
            self.minutes = (self.minutes as i32 + step).clamp(1, 120) as u32;
            self.reset();
        }
    }

    pub fn toggle(&mut self, now: Instant) {
        match self.phase {
            Phase::Running => {
                self.tick(now);
                if self.phase == Phase::Running {
                    self.phase = Phase::Paused;
                    self.end = None;
                }
            }
            Phase::Paused | Phase::Ready => {
                self.end = Some(now + self.left);
                self.phase = Phase::Running;
            }
            Phase::Done => self.reset(),
        }
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Ready;
        self.end = None;
        self.left = Duration::from_secs(self.minutes as u64 * 60);
    }

    /// Only the transition to Done fires the completion notification.
    pub fn tick(&mut self, now: Instant) -> bool {
        if let Some(end) = self.end {
            self.left = end.saturating_duration_since(now);
            if self.left.is_zero() {
                self.end = None;
                self.phase = Phase::Done;
                return true;
            }
        }
        false
    }

    pub fn seconds(&self) -> u32 {
        self.left.as_secs_f64().ceil() as u32
    }
    pub fn fraction(&self) -> f32 {
        self.left.as_secs_f32() / (self.minutes * 60) as f32
    }
    pub fn time(&self) -> String {
        let s = self.seconds();
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Focus,
    Media,
    Activities,
    Detail,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ChatBadge {
    pub active: usize,
    pub done: usize,
    pub logo: bool,
}

impl ChatBadge {
    pub fn total(self) -> usize {
        self.active + self.done
    }
    pub fn mixed(self) -> bool {
        self.active > 0 && self.done > 0
    }
    pub fn width(self) -> f32 {
        let base = if self.total() <= 1 {
            132.
        } else if self.mixed() {
            184.
        } else {
            146.
        };
        let digits = |n: usize| n.max(1).ilog10() as f32;
        base + 8. * (digits(self.active) + digits(self.done)) + if self.logo { 0. } else { 35. }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Glance {
    Idle,
    Chat(ChatBadge),
    Music,
    Timer,
    Work,
}

impl Glance {
    pub fn face(self) -> Mode {
        match self {
            Self::Idle => Mode::Idle,
            Self::Chat(r) => Mode::Chat(r),
            Self::Music => Mode::Music,
            Self::Timer => Mode::Timer,
            Self::Work => Mode::Work,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Idle,
    Work,
    Group(Glance),
    Chat(ChatBadge),
    Sound,
    Music,
    Timer,
    Charge,
    Panel(Page),
}

impl Mode {
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Idle => (172., 38.),
            Self::Work => (238., 40.),
            Self::Group(g) => {
                let (w, h) = g.face().size();
                (w + 42., h)
            }
            Self::Chat(b) => (b.width(), 40.),
            Self::Music => (222., 40.),
            Self::Timer => (157., 40.),
            Self::Charge => (180., 40.),
            Self::Sound => (222., 40.),
            Self::Panel(Page::Activities | Page::Detail) => (372., 294.),
            Self::Panel(_) => (372., 194.),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Expand,
    Activities,
    DetailBack,
    OpenServer,
    Row(usize),
    Remove(usize),
    Acknowledge,
    Clear,
    FocusPage,
    MediaPage,
    Back,
    More,
    ShowChat,
    Pin,
    Close,
    Switch,
    Earlier,
    Later,
    Reset,
    TimerPlay,
    Prev,
    Play,
    Next,
    Speaker,
    Slider,
    None,
}

pub const BAR_START: f32 = 55.;
pub const BAR_END: f32 = 165.;

pub fn button(mode: Mode, phase: Phase, x: f32, y: f32) -> Button {
    use Button::*;
    if let Mode::Group(g) = mode {
        if x >= g.face().size().0 - 2. {
            return Activities;
        }
    }
    let Mode::Panel(page) = mode else {
        return Expand;
    };
    if y < 47. {
        return match x {
            10.0..126.0 if page == Page::Detail => DetailBack,
            193.0..287.0 if page == Page::Activities => Clear,
            288.0..323.0 => Pin,
            323.0.. => Close,
            _ => None,
        };
    }
    if page == Page::Activities {
        if y >= 247. {
            return match x {
                10.0..110.0 => FocusPage,
                110.0..207.0 => MediaPage,
                237.0..274.0 => Back,
                320.0..365.0 => More,
                _ => None,
            };
        }
        let index = ((y - 47.) / 50.) as usize;
        return if x >= 319. { Remove(index) } else { Row(index) };
    }
    if page == Page::Detail {
        if !(255.0..285.0).contains(&y) {
            return None;
        }
        return match x {
            218.0..352.0 => Acknowledge,
            18.0..172.0 => OpenServer,
            _ => None,
        };
    }
    if y > 143. {
        return match x {
            8.0..47.0 => Speaker,
            47.0..175.0 => Slider,
            214.0..258.0 => Activities,
            260.0..360.0 => Switch,
            _ => None,
        };
    }
    if !(61.0..127.0).contains(&y) {
        return None;
    }
    match page {
        Page::Focus => match x {
            207.0..247.0 if phase == Phase::Ready => Earlier,
            247.0..287.0 if phase == Phase::Ready => Later,
            240.0..287.0 if matches!(phase, Phase::Running | Phase::Paused) => Reset,
            291.0..354.0 => TimerPlay,
            _ => None,
        },
        Page::Media => match x {
            235.0..271.0 => Prev,
            271.0..322.0 => Play,
            322.0..360.0 => Next,
            _ => None,
        },
        Page::Activities | Page::Detail => None,
    }
}

pub fn slider(x: f32) -> u8 {
    ((x - BAR_START) / (BAR_END - BAR_START) * 100.)
        .round()
        .clamp(0., 100.) as u8
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub from: Mode,
    pub to: Mode,
    start: Instant,
    size: (f32, f32),
}

impl Motion {
    pub fn new(mode: Mode, now: Instant) -> Self {
        Self {
            from: mode,
            to: mode,
            start: now,
            size: mode.size(),
        }
    }

    pub fn retarget(&mut self, mode: Mode, now: Instant) {
        if self.to == mode {
            return;
        }
        if self.to.size() == mode.size()
            && matches!(
                (self.to, mode),
                (Mode::Chat(_), Mode::Chat(_))
                    | (Mode::Group(Glance::Chat(_)), Mode::Group(Glance::Chat(_)))
            )
        {
            // Only the caption changes. Keep the product icon in place.
            *self = Self::new(mode, now);
            return;
        }
        self.size = self.frame(now).0;
        self.from = self.to;
        self.to = mode;
        self.start = now;
    }

    pub fn frame(&self, now: Instant) -> ((f32, f32), f32) {
        let target = self.to.size();
        if self.from == self.to {
            return (target, 1.);
        }
        let duration = if matches!(self.to, Mode::Panel(_)) {
            0.265
        } else {
            0.210
        };
        let t = (now.saturating_duration_since(self.start).as_secs_f32() / duration).min(1.);
        // Fast takeoff, a small overshoot and a soft landing.
        let v = t - 1.;
        let f = 1. + 1.65 * v * v * v + 0.65 * v * v;
        (
            (
                self.size.0 + (target.0 - self.size.0) * f,
                self.size.1 + (target.1 - self.size.1) * f,
            ),
            t,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_retains_fractional_time_and_finishes_once() {
        let mut timer = Focus::default();
        timer.adjust(-100);
        let now = Instant::now();
        timer.toggle(now);
        timer.toggle(now + Duration::from_millis(3950));
        assert_eq!(timer.time(), "00:57");
        timer.tick(now + Duration::from_secs(250));
        assert_eq!(timer.time(), "00:57");
        timer.toggle(now + Duration::from_secs(251));
        assert!(!timer.tick(now + Duration::from_secs(307)));
        assert!(timer.tick(now + Duration::from_secs(308)));
        assert!(!timer.tick(now + Duration::from_secs(309)));
        timer.toggle(now);
        assert_eq!(timer.time(), "01:00");
    }

    #[test]
    fn duration_changes_only_while_ready() {
        let mut t = Focus::default();
        t.adjust(5);
        assert_eq!(t.time(), "30:00");
        t.toggle(Instant::now());
        t.adjust(-5);
        assert_eq!(t.time(), "30:00");
        t.reset();
        t.adjust(500);
        assert_eq!(t.time(), "120:00");
    }

    #[test]
    fn reversible_motion_does_not_jump() {
        let now = Instant::now();
        let mut motion = Motion::new(Mode::Idle, now);
        motion.retarget(Mode::Panel(Page::Media), now);
        let mid = now + Duration::from_millis(100);
        let before = motion.frame(mid).0;
        motion.retarget(Mode::Idle, mid);
        assert_eq!(motion.frame(mid).0, before);
        assert_eq!(
            motion.frame(now + Duration::from_secs(1)).0,
            Mode::Idle.size()
        );
    }

    #[test]
    fn activity_actions_have_distinct_hit_areas() {
        let hit = |x, y| button(Mode::Panel(Page::Detail), Phase::Ready, x, y);
        assert_eq!(hit(83., 270.), Button::OpenServer);
        assert_eq!(hit(308., 270.), Button::Acknowledge);
        for (x, y) in [(91., 250.), (180., 263.), (352., 267.), (310., 286.)] {
            assert_eq!(hit(x, y), Button::None);
        }
        let mode = Mode::Panel(Page::Activities);
        assert_eq!(button(mode, Phase::Ready, 274., 26.), Button::Clear);
        assert_eq!(button(mode, Phase::Ready, 338., 122.), Button::Remove(1));
        assert_eq!(button(mode, Phase::Ready, 111., 174.), Button::Row(2));
    }

    #[test]
    fn control_hit_areas() {
        let mode = Mode::Panel(Page::Focus);
        assert_eq!(button(mode, Phase::Running, 266., 92.), Button::Reset);
        assert_eq!(button(mode, Phase::Ready, 266., 92.), Button::Later);
        assert_eq!(button(mode, Phase::Ready, 320., 92.), Button::TimerPlay);
        assert_eq!(slider(-1.), 0);
        assert_eq!(slider(250.), 100);
        assert_eq!(slider((BAR_START + BAR_END) / 2.), 50);
    }
}
