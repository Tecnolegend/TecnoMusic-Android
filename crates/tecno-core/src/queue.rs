//! Play queue with shuffle and repeat. Owned by the player thread; the UI gets
//! snapshots.

use serde::{Deserialize, Serialize};

use crate::model::Track;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Queue {
    /// Tracks in their original order.
    items: Vec<Track>,
    /// Play order: indices into `items`.
    order: Vec<usize>,
    /// Position in `order` of the current track.
    pos: Option<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
    seed: u64,
}

impl Queue {
    pub fn new() -> Self {
        Queue {
            seed: 0x5EED_7EC0,
            ..Default::default()
        }
    }

    pub fn set(&mut self, tracks: Vec<Track>, start: usize) {
        self.items = tracks;
        self.order = (0..self.items.len()).collect();
        if self.items.is_empty() {
            self.pos = None;
            return;
        }
        let start = start.min(self.items.len() - 1);
        if self.shuffle {
            self.shuffle_keeping(start);
        } else {
            self.pos = Some(start);
        }
    }

    pub fn current(&self) -> Option<&Track> {
        self.pos
            .and_then(|p| self.order.get(p))
            .map(|i| &self.items[*i])
    }

    pub fn current_pos(&self) -> Option<usize> {
        self.pos
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Tracks in play order.
    pub fn ordered(&self) -> Vec<Track> {
        self.order.iter().map(|i| self.items[*i].clone()).collect()
    }

    fn next_pos(&self, user: bool) -> Option<usize> {
        let p = self.pos?;
        if self.repeat == Repeat::One && !user {
            return Some(p);
        }
        if p + 1 < self.order.len() {
            Some(p + 1)
        } else if self.repeat != Repeat::Off {
            Some(0)
        } else {
            None
        }
    }

    /// The track that would play after the current one ends (for gapless).
    pub fn peek_next(&self) -> Option<&Track> {
        self.next_pos(false).map(|p| &self.items[self.order[p]])
    }

    /// Moves to the next track. `user` = the person pressed Next (skips Repeat One).
    pub fn advance(&mut self, user: bool) -> Option<&Track> {
        let n = self.next_pos(user)?;
        self.pos = Some(n);
        self.current()
    }

    pub fn previous(&mut self) -> Option<&Track> {
        let p = self.pos?;
        self.pos = Some(if p == 0 {
            if self.repeat == Repeat::All {
                self.order.len() - 1
            } else {
                0
            }
        } else {
            p - 1
        });
        self.current()
    }

    pub fn jump(&mut self, pos: usize) -> Option<&Track> {
        if pos < self.order.len() {
            self.pos = Some(pos);
        }
        self.current()
    }

    /// Adds after the current track ("Play next").
    pub fn insert_next(&mut self, track: Track) {
        self.items.push(track);
        let idx = self.items.len() - 1;
        let at = self.pos.map(|p| p + 1).unwrap_or(0);
        self.order.insert(at.min(self.order.len()), idx);
        if self.pos.is_none() {
            self.pos = Some(0);
        }
    }

    /// Adds at the end ("Add to queue").
    pub fn push(&mut self, track: Track) {
        self.items.push(track);
        self.order.push(self.items.len() - 1);
        if self.pos.is_none() {
            self.pos = Some(0);
        }
    }

    pub fn remove(&mut self, pos: usize) {
        if pos >= self.order.len() {
            return;
        }
        self.order.remove(pos);
        if let Some(p) = self.pos {
            if self.order.is_empty() {
                self.pos = None;
            } else if pos < p || (pos == p && p >= self.order.len()) {
                self.pos = Some(p.saturating_sub(1));
            }
        }
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        if from >= self.order.len() || to >= self.order.len() || from == to {
            return;
        }
        let item = self.order.remove(from);
        self.order.insert(to, item);
        if let Some(p) = self.pos {
            self.pos = Some(if p == from {
                to
            } else if from < p && to >= p {
                p - 1
            } else if from > p && to <= p {
                p + 1
            } else {
                p
            });
        }
    }

    /// Reorders everything after the current track. `perm` lists the upcoming
    /// tracks (0 = the next one) in their new order.
    pub fn reorder_upcoming(&mut self, perm: &[usize]) {
        let from = self.pos.map(|p| p + 1).unwrap_or(0);
        let up = &self.order[from.min(self.order.len())..];
        let mut seen = vec![false; up.len()];
        let valid = perm.len() == up.len()
            && perm
                .iter()
                .all(|i| *i < up.len() && !std::mem::replace(&mut seen[*i], true));
        if valid {
            let new: Vec<usize> = perm.iter().map(|i| up[*i]).collect();
            self.order.truncate(from);
            self.order.extend(new);
        }
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        let cur = self.pos.map(|p| self.order[p]);
        if on {
            if let Some(c) = cur {
                self.shuffle_keeping(c);
            }
        } else {
            self.order = (0..self.items.len()).collect();
            self.pos = cur;
        }
    }

    /// Shuffles all items with `first` (an index into items) at position 0.
    fn shuffle_keeping(&mut self, first: usize) {
        let mut rest: Vec<usize> = (0..self.items.len()).filter(|i| *i != first).collect();
        // Fisher-Yates with SplitMix64.
        for i in (1..rest.len()).rev() {
            self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            let j = ((z ^ (z >> 31)) % (i as u64 + 1)) as usize;
            rest.swap(i, j);
        }
        self.order = std::iter::once(first).chain(rest).collect();
        self.pos = Some(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(n: usize) -> Vec<Track> {
        (0..n)
            .map(|i| Track::new(format!("t{i}"), format!("T{i}"), ""))
            .collect()
    }

    fn id(q: &Queue) -> String {
        q.current().map(|t| t.id.clone()).unwrap_or_default()
    }

    #[test]
    fn advances_and_stops_at_end() {
        let mut q = Queue::new();
        q.set(tracks(3), 1);
        assert_eq!(id(&q), "t1");
        assert_eq!(q.peek_next().map(|t| t.id.as_str()), Some("t2"));
        q.advance(false);
        assert!(q.advance(false).is_none());
        assert_eq!(id(&q), "t2");
    }

    #[test]
    fn repeat_modes() {
        let mut q = Queue::new();
        q.set(tracks(2), 1);
        q.repeat = Repeat::All;
        assert_eq!(q.peek_next().unwrap().id, "t0");
        q.repeat = Repeat::One;
        assert_eq!(q.peek_next().unwrap().id, "t1");
        q.advance(true);
        assert_eq!(id(&q), "t0");
    }

    #[test]
    fn shuffle_keeps_current_first_and_all_items() {
        let mut q = Queue::new();
        q.set(tracks(50), 7);
        q.set_shuffle(true);
        assert_eq!(id(&q), "t7");
        assert_eq!(q.current_pos(), Some(0));
        let mut ids: Vec<String> = q.ordered().into_iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 50);
        q.set_shuffle(false);
        assert_eq!(id(&q), "t7");
        assert_eq!(q.current_pos(), Some(7));
    }

    #[test]
    fn reorders_only_what_is_still_to_come() {
        let mut q = Queue::new();
        q.set(tracks(4), 1);
        q.reorder_upcoming(&[1, 0]);
        let ids: Vec<String> = q.ordered().into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["t0", "t1", "t3", "t2"]);
        assert_eq!(id(&q), "t1");
        // A stale or broken order changes nothing.
        q.reorder_upcoming(&[0, 0]);
        q.reorder_upcoming(&[0]);
        assert_eq!(q.ordered()[2].id, "t3");
    }

    #[test]
    fn insert_remove_move_keep_current() {
        let mut q = Queue::new();
        q.set(tracks(4), 1);
        q.insert_next(Track::new("x", "X", ""));
        assert_eq!(q.peek_next().unwrap().id, "x");
        q.remove(0);
        assert_eq!(id(&q), "t1");
        q.move_item(0, 3);
        assert_eq!(id(&q), "t1");
        assert_eq!(q.ordered()[3].id, "t1");
    }
}
