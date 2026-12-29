//! Microphone and brightness share the island while their notices overlap.
//! Each reading refreshes only its own deadline. Volume uses the full row.
use crate::{model::Mode, ms, prefs::Preferences};
use std::time::Instant;

#[derive(Default)]
pub(crate) struct Feedback {
    sound_until: Option<Instant>,
    microphone: Option<(bool, Instant)>,
    brightness: Option<(u8, Instant)>,
    // Keep the baseline even when feedback is hidden or turned off.
    last_brightness: Option<u8>,
}

impl Feedback {
    pub fn show(&mut self, mode: Mode, now: Instant) {
        self.expire(now);
        let until = now + ms(1550);
        match mode {
            Mode::Sound => {
                self.microphone = None;
                self.brightness = None;
            }
            Mode::Microphone { muted } => self.microphone = Some((muted, until)),
            Mode::Brightness(percent) => self.brightness = Some((percent, until)),
            Mode::MicBrightness { muted, percent } => {
                self.microphone = Some((muted, until));
                self.brightness = Some((percent, until));
            }
            _ => return,
        }
        self.sound_until = (mode == Mode::Sound).then_some(until);
    }

    pub fn clear_sound(&mut self) {
        self.sound_until = None;
    }

    pub fn brightness_change(&mut self, value: usize) -> Option<u8> {
        let percent = u8::try_from(value).ok().filter(|&n| n <= 100)?;
        (self.last_brightness.replace(percent)? != percent).then_some(percent)
    }

    pub fn mode(&self) -> Option<Mode> {
        match (self.microphone, self.brightness) {
            (Some((muted, _)), Some((percent, _))) => Some(Mode::MicBrightness { muted, percent }),
            (Some((muted, _)), None) => Some(Mode::Microphone { muted }),
            (None, Some((percent, _))) => Some(Mode::Brightness(percent)),
            (None, None) => self.sound_until.map(|_| Mode::Sound),
        }
    }

    fn expire(&mut self, now: Instant) {
        self.sound_until.take_if(|until| now >= *until);
        self.microphone.take_if(|(_, until)| now >= *until);
        self.brightness.take_if(|(_, until)| now >= *until);
    }

    pub fn dismiss_if_needed(&mut self, now: Instant, visible: bool, prefs: &Preferences) -> bool {
        let previous = self.mode();
        self.expire(now);
        if !visible || !prefs.show_volume {
            self.clear_sound();
        }
        if !visible || !prefs.show_microphone {
            self.microphone = None;
        }
        if !visible || !prefs.show_brightness {
            self.brightness = None;
        }
        previous != self.mode()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_uses_the_first_valid_reading_as_a_silent_baseline() {
        let mut feedback = Feedback::default();
        assert_eq!(feedback.brightness_change(usize::MAX), None);
        assert_eq!(feedback.brightness_change(90), None);
        assert_eq!(feedback.brightness_change(101), None);
        assert_eq!(feedback.brightness_change(90), None);
        assert_eq!(feedback.brightness_change(100), Some(100));
        assert_eq!(feedback.brightness_change(0), Some(0));
        assert_eq!(feedback.brightness_change(0), None);
    }

    #[test]
    fn latest_feedback_replaces_the_previous_value_and_extends_its_deadline() {
        let now = Instant::now();
        let mut feedback = Feedback::default();
        let mut prefs = Preferences::default();
        feedback.show(Mode::Sound, now);
        feedback.show(Mode::Microphone { muted: true }, now + ms(200));
        prefs.show_volume = false;
        assert!(!feedback.dismiss_if_needed(now + ms(1550), true, &prefs));
        assert_eq!(feedback.mode(), Some(Mode::Microphone { muted: true }));
        feedback.show(Mode::Brightness(45), now + ms(1600));
        feedback.show(Mode::Brightness(55), now + ms(1900));
        assert!(!feedback.dismiss_if_needed(now + ms(3200), true, &prefs));
        assert_eq!(feedback.mode(), Some(Mode::Brightness(55)));
        assert!(feedback.dismiss_if_needed(now + ms(3450), true, &prefs));
        assert_eq!(feedback.mode(), None);

        feedback.show(Mode::Brightness(60), now);
        prefs.show_brightness = false;
        assert!(feedback.dismiss_if_needed(now, true, &prefs));
        feedback.show(Mode::Microphone { muted: false }, now);
        assert!(feedback.dismiss_if_needed(now, false, &prefs));
        assert_eq!(feedback.mode(), None);
    }

    #[test]
    fn overlapping_changes_keep_independent_deadlines_in_both_orders() {
        let now = Instant::now();
        let prefs = Preferences::default();
        let mut feedback = Feedback::default();
        feedback.show(Mode::Microphone { muted: true }, now);
        feedback.show(Mode::Brightness(40), now + ms(100));
        feedback.show(Mode::Brightness(70), now + ms(700));
        assert_eq!(
            feedback.mode(),
            Some(Mode::MicBrightness {
                muted: true,
                percent: 70
            })
        );
        assert!(feedback.dismiss_if_needed(now + ms(1550), true, &prefs));
        assert_eq!(feedback.mode(), Some(Mode::Brightness(70)));
        feedback.show(Mode::Microphone { muted: false }, now + ms(1800));
        assert_eq!(
            feedback.mode(),
            Some(Mode::MicBrightness {
                muted: false,
                percent: 70
            })
        );
        assert!(feedback.dismiss_if_needed(now + ms(2250), true, &prefs));
        assert_eq!(feedback.mode(), Some(Mode::Microphone { muted: false }));
        assert!(feedback.dismiss_if_needed(now + ms(3350), true, &prefs));
        assert_eq!(feedback.mode(), None);
    }

    #[test]
    fn preferences_and_audio_disconnect_only_remove_the_requested_notice() {
        let now = Instant::now();
        let mut prefs = Preferences::default();
        let mut feedback = Feedback::default();
        let both = Mode::MicBrightness {
            muted: false,
            percent: 10,
        };
        feedback.show(both, now);
        feedback.clear_sound();
        assert_eq!(feedback.mode(), Some(both));
        prefs.show_microphone = false;
        assert!(feedback.dismiss_if_needed(now, true, &prefs));
        assert_eq!(feedback.mode(), Some(Mode::Brightness(10)));
        prefs.show_microphone = true;
        feedback.show(Mode::Microphone { muted: true }, now);
        prefs.show_brightness = false;
        assert!(feedback.dismiss_if_needed(now, true, &prefs));
        assert_eq!(feedback.mode(), Some(Mode::Microphone { muted: true }));
        feedback.show(Mode::Sound, now);
        assert_eq!(feedback.mode(), Some(Mode::Sound));
        feedback.clear_sound();
        assert_eq!(feedback.mode(), None);
    }
}
