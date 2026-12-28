//! Connect the built-in sources to the same model as published Rust events.
use crate::{
    chat::Reply,
    media::Track,
    model::{Focus, Glance, Mode, Phase},
};
use island_core::{Activity, Board, Entry, Key, Kind, State};
use std::time::Instant;

pub const CHAT: Key = Key::Local("chat");
pub const MUSIC: Key = Key::Local("media");
pub const TIMER: Key = Key::Local("focus");
pub const ROWS: usize = 4;

#[derive(Default)]
pub struct Hub {
    pub board: Board,
    pub offset: usize,
    pub selected: Option<Key>,
    last_reply: Option<Reply>,
}

impl Hub {
    pub fn set_chat(&mut self, reply: Option<Reply>, now: Instant) {
        if self.last_reply == reply {
            return;
        }
        let old = self.last_reply;
        self.last_reply = reply;
        match reply {
            Some(r) => {
                let state = if r == Reply::Generating {
                    State::Running
                } else {
                    State::Succeeded
                };
                self.board.local(
                    "chat",
                    Activity::new("chat", "ChatGPT", Kind::Ai).state(state),
                    now,
                );
            }
            None if old == Some(Reply::Generating) => {
                self.board.remove(&CHAT);
            }
            _ => {}
        }
    }
    pub fn clear_chat(&mut self) {
        self.board.remove(&CHAT);
        self.last_reply = None;
    }
    pub fn set_timer(&mut self, timer: &Focus, now: Instant) {
        if timer.phase == Phase::Ready {
            self.board.remove(&TIMER);
            return;
        }
        let state = if timer.phase == Phase::Done {
            State::Succeeded
        } else {
            State::Running
        };
        self.board.local(
            "focus",
            Activity::new("focus", "Focus timer", Kind::Task).state(state),
            now,
        );
    }
    pub fn set_music(&mut self, track: Option<&Track>, now: Instant) {
        if let Some(t) = track {
            self.board.local(
                "media",
                Activity::new("media", &t.title, Kind::Task).detail(&t.artist),
                now,
            );
        } else {
            self.board.remove(&MUSIC);
        }
    }
    pub fn normalize(&mut self, now: Instant) -> bool {
        let expired = self.board.expire(now);
        let last = self.board.len().saturating_sub(1) / ROWS * ROWS;
        self.offset = self.offset.min(last);
        if let Some(key) = &self.selected {
            if self.board.get(key).is_none() {
                self.selected = None;
            }
        }
        expired
    }
    pub fn detail(&self) -> Option<&Entry> {
        self.selected.as_ref().and_then(|k| self.board.get(k))
    }
    pub fn mode(&self, now: Instant) -> Mode {
        let lead = self.board.lead(now);
        let face = match lead.map(|e| &e.key) {
            None => Glance::Idle,
            Some(&CHAT) => Glance::Chat(if lead.unwrap().finished() {
                Reply::Finished
            } else {
                Reply::Generating
            }),
            Some(&TIMER) => Glance::Timer,
            Some(&MUSIC) => {
                if self.board.get(&TIMER).is_some_and(|e| !e.finished()) {
                    Glance::Timer
                } else {
                    Glance::Music
                }
            }
            Some(_) => Glance::Work,
        };
        if self.board.len() > usize::from(lead.is_some()) {
            Mode::Group(face)
        } else {
            face.face()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn a_finished_reply_survives_behind_a_build_failure() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.set_chat(Some(Reply::Generating), t);
        h.set_chat(Some(Reply::Finished), t);
        h.board.publish(
            Activity::new("desktop", "Desktop build", Kind::Build).state(State::Failed),
            t,
        );
        assert_eq!(h.mode(t), Mode::Group(Glance::Work));
        let t = t + Duration::from_secs(10);
        h.set_chat(None, t);
        assert_eq!(h.mode(t), Mode::Group(Glance::Idle));
        assert_eq!(h.board.len(), 2);
        h.board.clear_completed();
        assert!(h.board.any_attention());
        assert_eq!(h.board.len(), 1);
    }
    #[test]
    fn clearing_is_not_undone_by_repeated_finish_samples() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.set_chat(Some(Reply::Finished), t);
        h.board.clear_completed();
        h.set_chat(Some(Reply::Finished), t);
        assert_eq!(h.mode(t), Mode::Idle);
        h.set_chat(Some(Reply::Generating), t);
        assert_eq!(h.mode(t), Mode::Chat(Reply::Generating));
        h.set_chat(None, t);
        assert!(h.board.is_empty());
    }
}
