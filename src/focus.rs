//! Countdown state shared by the compact island and the expanded controls.
use crate::model::Phase;
use std::time::{Duration, Instant};

pub struct Focus {
    duration: Duration,
    left: Duration,
    end: Option<Instant>,
    pub phase: Phase,
}

impl Default for Focus {
    fn default() -> Self {
        let duration = Duration::from_secs(25 * 60);
        Self {
            duration,
            left: duration,
            end: None,
            phase: Phase::Ready,
        }
    }
}

impl Focus {
    /// Editing a paused countdown sets the new remaining and reset duration.
    /// Resuming still requires an explicit press of Play.
    pub fn set_duration(&mut self, seconds: u32) -> bool {
        if !matches!(self.phase, Phase::Ready | Phase::Paused) || !(1..=7200).contains(&seconds) {
            return false;
        }
        self.duration = Duration::from_secs(seconds.into());
        self.left = self.duration;
        true
    }

    pub fn adjust(&mut self, step: i32) {
        if self.phase == Phase::Ready {
            let current = i64::from(self.seconds());
            // A minus press must never lengthen a custom sub-minute timer.
            let seconds = (current + i64::from(step) * 60).clamp(current.min(60), 7200);
            self.set_duration(seconds as u32);
        }
    }

    /// Pausing can observe the deadline before the next regular tick.
    /// Report completion exactly once, whichever path observes it first.
    pub fn toggle(&mut self, now: Instant) -> bool {
        match self.phase {
            Phase::Running => {
                if self.tick(now) {
                    return true;
                }
                self.phase = Phase::Paused;
                self.end = None;
            }
            Phase::Paused | Phase::Ready => {
                self.end = Some(now + self.left);
                self.phase = Phase::Running;
            }
            Phase::Done => self.reset(),
        }
        false
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Ready;
        self.end = None;
        self.left = self.duration;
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
        self.left.as_secs_f32() / self.duration.as_secs_f32()
    }

    pub fn time(&self) -> String {
        let s = self.seconds();
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_validates_limits_and_preserves_custom_seconds() {
        let mut timer = Focus::default();
        assert!(timer.set_duration(7200));
        for invalid in [0, 7201, u32::MAX] {
            assert!(!timer.set_duration(invalid));
            assert_eq!(timer.time(), "120:00");
        }
        assert!(timer.set_duration(30));
        timer.adjust(-5);
        assert_eq!(timer.time(), "00:30");
        timer.adjust(5);
        assert_eq!(timer.time(), "05:30");
        timer.adjust(i32::MAX);
        assert_eq!(timer.time(), "120:00");
        timer.adjust(i32::MIN);
        assert_eq!(timer.time(), "01:00");
    }

    #[test]
    fn paused_edit_stays_paused_and_becomes_the_new_reset_duration() {
        let mut timer = Focus::default();
        let now = Instant::now();
        assert!(!timer.toggle(now));
        assert!(!timer.set_duration(5));
        assert!(!timer.toggle(now + Duration::from_secs(12)));
        assert_eq!(timer.time(), "24:48");
        assert!(timer.set_duration(75));
        assert_eq!(timer.phase, Phase::Paused);
        let resume = now + Duration::from_secs(200);
        assert!(!timer.tick(resume));
        assert_eq!(timer.time(), "01:15");
        assert!(!timer.toggle(resume));
        assert!(!timer.tick(resume + Duration::from_millis(37500)));
        assert_eq!(timer.fraction(), 0.5);
        timer.reset();
        assert_eq!(timer.time(), "01:15");
        assert!(!timer.tick(resume + Duration::from_secs(80)));
    }

    #[test]
    fn completion_fires_once_per_run_even_when_pause_observes_the_deadline() {
        let mut timer = Focus::default();
        let start = Instant::now();
        let deadline = start + Duration::from_secs(1);
        assert!(timer.set_duration(1));
        assert!(!timer.toggle(start));
        assert!(timer.toggle(deadline));
        assert_eq!(timer.phase, Phase::Done);
        assert!(!timer.set_duration(10));
        assert!(!timer.tick(deadline));
        assert!(!timer.toggle(deadline));
        assert_eq!(timer.time(), "00:01");
        assert!(!timer.toggle(deadline));
        assert!(timer.tick(deadline + Duration::from_secs(1)));
        assert!(!timer.tick(deadline + Duration::from_secs(2)));
    }
}
