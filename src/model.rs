#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Running,
    Paused,
    Done,
}

pub use crate::focus::Focus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Time,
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
    Work,
}

impl Glance {
    pub fn face(self) -> Mode {
        match self {
            Self::Idle => Mode::Idle,
            Self::Chat(r) => Mode::Chat(r),
            Self::Music => Mode::Music,
            Self::Work => Mode::Work,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clocks {
    Focus,
    Stopwatch,
    Both,
}

impl Clocks {
    pub fn width(self) -> f32 {
        match self {
            Self::Focus => 157.,
            Self::Stopwatch => 184.,
            Self::Both => 292.,
        }
    }

    // Keep the readout and both controls centered as one unit in the dock,
    // in a standalone capsule, or above an activity.
    pub fn watch_start(self, width: f32) -> f32 {
        (width + self.width()) * 0.5 - Self::Stopwatch.width()
    }

    pub fn hit(self, width: f32, watch: Phase, x: f32, y: f32) -> Button {
        if self != Self::Focus && (3.0..37.0).contains(&y) {
            let dx = x - self.watch_start(width);
            if (dx - WATCH_TOGGLE_X).abs() < 16. {
                return Button::WatchToggle;
            }
            if (dx - WATCH_STOP_X).abs() < 16. {
                return watch_action(watch);
            }
        }
        Button::TimePage
    }
}

// Use the same action for the painted button and every hit map.
pub fn watch_action(phase: Phase) -> Button {
    match phase {
        Phase::Running | Phase::Paused => Button::WatchStop,
        Phase::Done => Button::WatchReset,
        Phase::Ready => Button::None,
    }
}

pub const WATCH_TOGGLE_X: f32 = 123.;
pub const WATCH_STOP_X: f32 = 158.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Idle,
    Work,
    Group(Glance),
    Chat(ChatBadge),
    Sound,
    Microphone {
        muted: bool,
    },
    Brightness(u8),
    MicBrightness {
        muted: bool,
        percent: u8,
    },
    Music,
    Clocks {
        row: Clocks,
        activity: bool,
        notice: bool,
    },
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
            Self::Music | Self::Sound | Self::Brightness(_) => (222., 40.),
            Self::MicBrightness { .. } => (276., 40.),
            Self::Clocks {
                row,
                activity,
                notice,
            } => {
                let width = if activity || notice {
                    Clocks::Both.width()
                } else {
                    row.width()
                };
                (
                    width,
                    40. * (1 + u8::from(activity) + u8::from(notice)) as f32,
                )
            }
            Self::Charge | Self::Microphone { .. } => (180., 40.),
            Self::Panel(Page::Activities | Page::Detail) => (372., 294.),
            Self::Panel(Page::Time) => (372., 194. + WATCH_OFFSET),
            Self::Panel(Page::Media) => (372., 194.),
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
    TimePage,
    EditTime,
    Edit(crate::duration_edit::EditAction),
    MediaPage,
    Back,
    More,
    ShowChat,
    Pin,
    Close,
    WatchToggle,
    WatchStop,
    WatchReset,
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

pub const BAR_START: f32 = 50.;
pub const BAR_END: f32 = 119.;
pub const WATCH_OFFSET: f32 = 88.;

pub fn button(mode: Mode, phase: Phase, watch: Phase, x: f32, y: f32) -> Button {
    use Button::*;
    if let Mode::Clocks { row, activity, .. } = mode {
        return if activity && (40.0..80.0).contains(&y) {
            Activities
        } else {
            row.hit(mode.size().0, watch, x, y)
        };
    }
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
                10.0..110.0 => TimePage,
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
    let footer = if page == Page::Time {
        143. + WATCH_OFFSET
    } else {
        143.
    };
    if y > footer {
        return match x {
            8.0..43.0 => Speaker,
            43.0..128.0 => Slider,
            166.0..207.0 => Activities,
            210.0..282.0 if page != Page::Time => TimePage,
            282.0..356.0 if page != Page::Media => MediaPage,
            _ => None,
        };
    }
    if page == Page::Time && (149.0..215.0).contains(&y) {
        return match x {
            240.0..287.0 => watch_action(watch),
            291.0..354.0 => WatchToggle,
            _ => None,
        };
    }
    if !(61.0..127.0).contains(&y) {
        return None;
    }
    match page {
        Page::Time => match x {
            90.0..207.0 if matches!(phase, Phase::Ready | Phase::Paused) => EditTime,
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
        if matches!(
            (self.to, mode),
            (Mode::Brightness(_), Mode::Brightness(_))
                | (Mode::MicBrightness { .. }, Mode::MicBrightness { .. })
                | (Mode::Microphone { .. }, Mode::Microphone { .. })
        ) {
            // Holding a brightness key can produce several readings during the
            // opening animation. Update the value without restarting the fade.
            if self.from == self.to {
                self.from = mode;
            }
            self.to = mode;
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
    fn fast_changes_keep_the_opening_animation_and_update_in_place() {
        let now = Instant::now();
        let mut motion = Motion::new(Mode::Idle, now);
        motion.retarget(Mode::Brightness(10), now);
        let later = now + Duration::from_millis(95);
        let frame = motion.frame(later);
        motion.retarget(Mode::Brightness(20), later);
        assert_eq!(motion.to, Mode::Brightness(20));
        assert_eq!(motion.frame(later), frame);
        let end = now + Duration::from_millis(220);
        motion.retarget(Mode::Brightness(100), end);
        assert_eq!(motion.frame(end).1, 1.);
        let mut mic = Motion::new(Mode::Microphone { muted: true }, now);
        mic.retarget(Mode::Microphone { muted: false }, later);
        assert_eq!(mic.frame(later).1, 1.);
    }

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
        let hit = |x, y| button(Mode::Panel(Page::Detail), Phase::Ready, Phase::Ready, x, y);
        assert_eq!(hit(83., 270.), Button::OpenServer);
        assert_eq!(hit(308., 270.), Button::Acknowledge);
        for (x, y) in [(91., 250.), (180., 263.), (352., 267.), (310., 286.)] {
            assert_eq!(hit(x, y), Button::None);
        }
        let mode = Mode::Panel(Page::Activities);
        assert_eq!(
            button(mode, Phase::Ready, Phase::Ready, 274., 26.),
            Button::Clear
        );
        assert_eq!(
            button(mode, Phase::Ready, Phase::Ready, 338., 122.),
            Button::Remove(1)
        );
        assert_eq!(
            button(mode, Phase::Ready, Phase::Ready, 111., 174.),
            Button::Row(2)
        );
    }

    #[test]
    fn compact_clock_controls_stay_aligned_with_the_readout() {
        for (row, activity, toggle) in [
            (Clocks::Stopwatch, false, 123.),
            (Clocks::Stopwatch, true, 177.),
            (Clocks::Both, false, 231.),
            (Clocks::Both, true, 231.),
        ] {
            let mode = Mode::Clocks {
                row,
                activity,
                notice: false,
            };
            let hit = |x, y| button(mode, Phase::Running, Phase::Paused, x, y);
            assert_eq!(hit(toggle - 55., 20.), Button::TimePage);
            assert_eq!(hit(toggle, 20.), Button::WatchToggle);
            assert_eq!(hit(toggle + 35., 20.), Button::WatchStop);
            let stopped = |x| button(mode, Phase::Running, Phase::Done, x, 20.);
            assert_eq!(stopped(toggle), Button::WatchToggle);
            assert_eq!(stopped(toggle + 35.), Button::WatchReset);
            if activity {
                assert_eq!(hit(toggle + 35., 60.), Button::Activities);
            }
        }
        assert_eq!(
            Clocks::Focus.hit(292., Phase::Done, 177., 20.),
            Button::TimePage
        );
        assert_eq!(
            Clocks::Both.hit(372., Phase::Done, 271., 20.),
            Button::WatchToggle
        );
        let all = Mode::Clocks {
            row: Clocks::Both,
            activity: true,
            notice: true,
        };
        assert_eq!(all.size(), (292., 120.));
        let hit = |y| button(all, Phase::Paused, Phase::Running, 266., y);
        assert_eq!(hit(20.), Button::WatchStop);
        assert_eq!(hit(60.), Button::Activities);
        assert_eq!(hit(100.), Button::TimePage);
    }

    #[test]
    fn control_hit_areas() {
        let mode = Mode::Panel(Page::Time);
        let hit = |phase, watch, x, y| button(mode, phase, watch, x, y);
        use Phase::*;
        assert_eq!(hit(Running, Paused, 266., 93.), Button::Reset);
        assert_eq!(hit(Ready, Running, 266., 93.), Button::Later);
        assert_eq!(hit(Ready, Running, 320., 93.), Button::TimerPlay);
        assert_eq!(hit(Ready, Running, 155., 93.), Button::EditTime);
        assert_eq!(hit(Paused, Running, 155., 93.), Button::EditTime);
        assert_eq!(hit(Running, Paused, 155., 93.), Button::None);
        assert_eq!(hit(Running, Ready, 266., 181.), Button::None);
        assert_eq!(hit(Ready, Running, 266., 181.), Button::WatchStop);
        assert_eq!(hit(Running, Paused, 266., 181.), Button::WatchStop);
        assert_eq!(hit(Running, Done, 266., 181.), Button::WatchReset);
        assert_eq!(hit(Paused, Done, 322., 181.), Button::WatchToggle);
        assert_eq!(hit(Ready, Ready, 110., 254.), Button::Slider);
        assert_eq!(hit(Ready, Ready, 187., 254.), Button::Activities);
        assert_eq!(hit(Ready, Ready, 320., 254.), Button::MediaPage);
        assert_eq!(
            button(Mode::Panel(Page::Media), Ready, Ready, 245., 166.),
            Button::TimePage
        );
        assert_eq!(slider(-1.), 0);
        assert_eq!(slider(250.), 100);
        assert_eq!(slider((BAR_START + BAR_END) / 2.), 50);
    }
}
