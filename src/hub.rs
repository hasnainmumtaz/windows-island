//! Connect the built-in sources to the same model as published Rust events.
use crate::{
    chat::{Reply, Status},
    media::Track,
    model::{ChatBadge, Focus, Glance, Mode, Phase},
};
use island_core::{Activity, Board, Entry, Key, Kind, State};
use std::time::Instant;

pub const MUSIC: Key = Key::Local("media");
pub const TIMER: Key = Key::Local("focus");
pub const ROWS: usize = 4;

pub fn chat_key(id: u64) -> Key {
    Key::Instance("chat", id)
}
pub fn is_chat(key: &Key) -> bool {
    matches!(key, Key::Instance("chat", _))
}

#[derive(Default)]
pub struct Hub {
    pub board: Board,
    pub offset: usize,
    pub selected: Option<Key>,
    // Includes acknowledged completions until the watcher reports the next cycle.
    chats: Vec<Status>,
}

impl Hub {
    pub fn sync_chats(&mut self, next: Vec<Status>, now: Instant) -> bool {
        if next == self.chats {
            return false;
        }
        for old in &self.chats {
            if !next.iter().any(|s| s.id == old.id) {
                self.board.remove(&chat_key(old.id));
            }
        }
        for status in &next {
            // Don't bring back a dismissed reply just because another window changed.
            if self.chats.contains(status) {
                continue;
            }
            let id = status.id;
            let state = if status.reply == Reply::Generating {
                State::Running
            } else {
                State::Succeeded
            };
            self.board.instance(
                "chat",
                id,
                Activity::new(format!("chat.{id}"), format!("Chat {id}"), Kind::Ai).state(state),
                now,
            );
        }
        self.chats = next;
        true
    }
    pub fn chat_icon(&self, scale: f32) -> Option<tiny_skia::Pixmap> {
        self.chats.iter().find_map(|s| s.icon(scale))
    }
    pub fn visible_chats(&self) -> impl Iterator<Item = Status> + '_ {
        self.chats
            .iter()
            .copied()
            .filter(|s| self.board.get(&chat_key(s.id)).is_some())
    }
    pub fn badge(&self, logo: bool) -> Option<ChatBadge> {
        let mut b = ChatBadge {
            logo,
            ..Default::default()
        };
        for status in self.visible_chats() {
            match status.reply {
                Reply::Generating => b.active += 1,
                Reply::Finished => b.done += 1,
            }
        }
        (b.total() > 0).then_some(b)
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

    pub fn mode(&self, now: Instant, logo: bool) -> Mode {
        let lead = self.board.lead(now);
        let face = match lead.map(|e| &e.key) {
            None => Glance::Idle,
            Some(key) if is_chat(key) => self.badge(logo).map(Glance::Chat).unwrap_or(Glance::Idle),
            Some(&TIMER) => Glance::Timer,
            Some(&MUSIC) if self.board.get(&TIMER).is_some_and(|e| !e.finished()) => Glance::Timer,
            Some(&MUSIC) => Glance::Music,
            Some(_) => Glance::Work,
        };
        let represented = match face {
            Glance::Chat(b) => b.total(),
            Glance::Idle => 0,
            _ => 1,
        };
        if self.board.len() > represented {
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
    fn active(id: u64) -> Status {
        Status::sample(id, Reply::Generating)
    }
    fn done(id: u64) -> Status {
        Status::sample(id, Reply::Finished)
    }

    #[test]
    fn no_double_counting_parallel_replies() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.sync_chats(vec![active(1), active(2)], t);
        let b = ChatBadge {
            active: 2,
            done: 0,
            logo: true,
        };
        assert_eq!(h.mode(t, true), Mode::Chat(b));
        h.sync_chats(vec![done(1), active(2)], t);
        let b = ChatBadge {
            active: 1,
            done: 1,
            logo: true,
        };
        assert_eq!(h.mode(t, true), Mode::Chat(b));
        h.board
            .publish(Activity::new("compile", "Build", Kind::Build), t);
        assert_eq!(h.mode(t, true), Mode::Group(Glance::Chat(b)));
        h.board.remove(&chat_key(1));
        h.sync_chats(vec![done(1), active(2), active(7)], t);
        assert_eq!(
            h.visible_chats().map(|s| s.id).collect::<Vec<_>>(),
            vec![2, 7]
        );
        h.sync_chats(vec![active(1), active(7)], t);
        assert!(h.board.get(&chat_key(2)).is_none());
        assert!(h.board.get(&chat_key(1)).is_some());
    }

    #[test]
    fn a_finished_reply_survives_behind_a_build_failure() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.sync_chats(vec![active(1)], t);
        h.sync_chats(vec![done(1)], t);
        h.board.publish(
            Activity::new("desktop", "Desktop build", Kind::Build).state(State::Failed),
            t,
        );
        assert_eq!(h.mode(t, true), Mode::Group(Glance::Work));
        assert_eq!(
            h.mode(t + Duration::from_secs(10), true),
            Mode::Group(Glance::Idle)
        );
        h.board.clear_completed();
        assert!(h.board.any_attention());
        assert_eq!(h.board.len(), 1);
    }

    #[test]
    fn clear_done_while_another_chat_is_running() {
        let mut h = Hub::default();
        let t = Instant::now();
        h.sync_chats(vec![done(1), active(2)], t);
        h.board.clear_completed();
        h.sync_chats(vec![done(1), done(2)], t);
        assert_eq!(h.board.len(), 1);
        assert_eq!(h.visible_chats().next(), Some(done(2)));
        h.sync_chats(vec![], t);
        assert!(h.board.is_empty());
    }
}
