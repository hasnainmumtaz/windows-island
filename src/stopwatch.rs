//! Keep the start of the current run so an infrequent redraw never loses time.
use crate::model::Phase;
use std::time::{Duration, Instant};

#[derive(Default)]
pub enum Stopwatch {
    #[default]
    Ready,
    Running {
        started: Instant,
        carried: Duration,
    },
    Paused(Duration),
    Stopped(Duration),
}

impl Stopwatch {
    pub fn phase(&self) -> Phase {
        match self {
            Self::Ready => Phase::Ready,
            Self::Running { .. } => Phase::Running,
            Self::Paused(_) => Phase::Paused,
            Self::Stopped(_) => Phase::Done,
        }
    }

    pub fn active(&self) -> bool {
        matches!(self, Self::Running { .. } | Self::Paused(_))
    }

    pub fn is_visible(&self) -> bool {
        !matches!(self, Self::Ready)
    }

    pub fn toggle(&mut self, now: Instant) {
        let elapsed = self.elapsed(now);
        *self = match self {
            Self::Running { .. } => Self::Paused(elapsed),
            _ => Self::Running {
                started: now,
                carried: elapsed,
            },
        };
    }

    pub fn reset(&mut self) {
        *self = Self::Ready;
    }

    pub fn stop(&mut self, now: Instant) {
        if self.active() {
            *self = Self::Stopped(self.elapsed(now));
        }
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        match self {
            Self::Ready => Duration::ZERO,
            Self::Running { started, carried } => {
                carried.saturating_add(now.saturating_duration_since(*started))
            }
            Self::Paused(elapsed) | Self::Stopped(elapsed) => *elapsed,
        }
    }

    pub fn time(&self, now: Instant) -> String {
        let seconds = self.elapsed(now).as_secs();
        let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if h == 0 {
            format!("{m:02}:{s:02}")
        } else {
            format!("{h}:{m:02}:{s:02}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_excludes_idle_time_and_preserves_fractions() {
        let now = Instant::now();
        let mut watch = Stopwatch::default();
        assert_eq!(watch.phase(), Phase::Ready);
        assert_eq!(watch.time(now), "00:00");
        watch.toggle(now);
        watch.toggle(now + Duration::from_millis(925));
        let later = now + Duration::from_secs(600);
        assert_eq!(watch.phase(), Phase::Paused);
        assert_eq!(watch.elapsed(later), Duration::from_millis(925));
        watch.toggle(later);
        assert_eq!(watch.phase(), Phase::Running);
        assert_eq!(watch.time(later + Duration::from_millis(75)), "00:01");
        watch.reset();
        assert_eq!(
            watch.elapsed(later + Duration::from_secs(10)),
            Duration::ZERO
        );
        assert_eq!(watch.phase(), Phase::Ready);
    }

    #[test]
    fn stop_retains_the_result_until_resume_or_reset() {
        let now = Instant::now();
        let later = now + Duration::from_secs(10);
        let mut watch = Stopwatch::default();
        watch.stop(now);
        assert_eq!(watch.phase(), Phase::Ready);
        assert!(!watch.active());
        assert!(!watch.is_visible());

        watch.toggle(now);
        assert!(watch.active());
        watch.stop(now + Duration::from_millis(1575));
        watch.stop(later);
        assert_eq!(watch.phase(), Phase::Done);
        assert!(!watch.active());
        assert!(watch.is_visible());
        assert_eq!(watch.elapsed(later), Duration::from_millis(1575));

        watch.toggle(later);
        assert_eq!(watch.phase(), Phase::Running);
        watch.stop(later + Duration::from_millis(425));
        assert_eq!(
            watch.elapsed(later + Duration::from_secs(1)),
            Duration::from_secs(2)
        );
        watch.reset();
        assert_eq!(watch.phase(), Phase::Ready);
        assert!(!watch.is_visible());
        assert_eq!(
            watch.elapsed(later + Duration::from_secs(2)),
            Duration::ZERO
        );
    }

    #[test]
    fn stopping_while_paused_does_not_count_the_pause() {
        let now = Instant::now();
        let mut watch = Stopwatch::default();
        watch.toggle(now);
        watch.toggle(now + Duration::from_millis(780));
        assert!(watch.active());
        watch.stop(now + Duration::from_secs(60));
        assert_eq!(watch.phase(), Phase::Done);
        assert!(!watch.active());
        assert_eq!(
            watch.elapsed(now + Duration::from_secs(61)),
            Duration::from_millis(780)
        );
    }

    #[test]
    fn a_long_run_needs_no_intermediate_ticks() {
        let now = Instant::now();
        let mut watch = Stopwatch::default();
        watch.toggle(now);
        assert_eq!(watch.time(now + Duration::from_secs(3599)), "59:59");
        assert_eq!(watch.time(now + Duration::from_secs(3600)), "1:00:00");
        assert_eq!(watch.time(now + Duration::from_secs(90061)), "25:01:01");
    }
}
