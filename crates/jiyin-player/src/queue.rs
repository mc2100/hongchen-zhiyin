//! The queue and the order it plays in, translated from MyGo Music's
//! `internal/player/player.go`: the tracks as the listener gave them, the
//! play order with shuffling, where the current track is, and the repeat mode.

use jiyin_core::Track;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

/// What happens once the queue plays out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// The tracks, their play order and where among them the current one is.
#[derive(Debug, Default)]
pub struct Queue {
    tracks: Vec<Track>,
    /// The queue's indices in play order: shuffled or not.
    order: Vec<usize>,
    /// Where in `order` the current track is, -1 for none.
    at: i32,
    shuffle: bool,
    repeat: Repeat,
}

impl Queue {
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn order(&self) -> &[usize] {
        &self.order
    }

    pub fn at(&self) -> i32 {
        self.at
    }

    pub fn set_at(&mut self, at: i32) {
        self.at = at;
    }

    /// The track playing or loading, if any.
    pub fn current(&self) -> Option<&Track> {
        let at = self.at.max(0) as usize;
        self.order.get(at).and_then(|i| self.tracks.get(*i))
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Replaces the queue, starting at `start`; with shuffle on, `start` is
    /// moved to the head and `None` lets any track come first.
    pub fn replace(&mut self, tracks: Vec<Track>, start: Option<i32>) -> bool {
        if tracks.is_empty() {
            return false;
        }
        self.tracks = tracks;
        self.order = (0..self.tracks.len()).collect();
        let first = start.map(|at| (at.max(0) as usize).min(self.tracks.len() - 1));
        if self.shuffle {
            self.shuffle_order(first);
            self.at = 0;
        } else {
            self.at = first.unwrap_or(0) as i32;
        }
        true
    }

    /// Picks up a queue where a session left it, if it still makes sense.
    pub fn restore(&mut self, session: &crate::Session) -> bool {
        let len = session.queue.len();
        if len == 0 || session.order.len() != len || session.at < 0 || session.at as usize >= len {
            return false;
        }
        let mut seen = vec![false; len];
        for &index in &session.order {
            if index >= len || seen[index] {
                return false;
            }
            seen[index] = true;
        }
        self.tracks = session.queue.clone();
        self.order = session.order.clone();
        self.at = session.at;
        self.shuffle = session.shuffle;
        self.repeat = session.repeat;
        true
    }

    /// Where to go after the current track, or none at the end.
    pub fn next_position(&self) -> Option<usize> {
        let next = self.at + 1;
        (next >= 0 && (next as usize) < self.order.len()).then_some(next as usize)
    }

    /// Where to go before the current track, wrapping to the last.
    pub fn prev_position(&self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        let prev = self.at - 1;
        Some(if prev < 0 { self.order.len() - 1 } else { prev as usize })
    }

    /// Where the queue's track `index` is in the play order.
    pub fn position_of(&self, index: usize) -> Option<usize> {
        self.order.iter().position(|&i| i == index)
    }

    /// Puts `tracks` right after the one playing, in their order, to play
    /// once it ends. With nothing queued, they are the queue.
    pub fn play_next(&mut self, tracks: Vec<Track>) {
        self.insert(tracks, self.at + 1);
    }

    /// Puts `tracks` at the end of the play order. With nothing queued, they
    /// are the queue.
    pub fn enqueue(&mut self, tracks: Vec<Track>) {
        self.insert(tracks, self.order.len() as i32);
    }

    /// Adds `tracks` at `place` in the play order, or plays them when there
    /// is nothing queued, as `insert` in MyGo's `queue.go` does.
    fn insert(&mut self, tracks: Vec<Track>, place: i32) {
        if tracks.is_empty() {
            return;
        }
        if self.at < 0 || self.order.is_empty() {
            self.replace(tracks, Some(0));
            return;
        }
        let place = place.clamp(0, self.order.len() as i32) as usize;
        let first = self.tracks.len();
        let count = tracks.len() as i32;
        let added: Vec<usize> = (first..first + tracks.len()).collect();
        self.tracks.extend(tracks);
        self.order.splice(place..place, added);
        if place <= self.at as usize {
            self.at += count;
        }
    }

    /// Adds tracks to the end, but those already queued.
    pub fn append_unique(&mut self, tracks: Vec<Track>) {
        // Hash set instead of a linear scan over a Vec: deduplicating a large
        // playlist was O(n²) on every enqueue, now O(n).
        let mut seen: HashSet<(String, String)> = self
            .tracks
            .iter()
            .map(|t| (t.source.clone().unwrap_or_default(), t.id.clone()))
            .collect();
        for track in tracks {
            let key = (track.source.clone().unwrap_or_default(), track.id.clone());
            if !seen.insert(key) {
                continue;
            }
            self.order.push(self.tracks.len());
            self.tracks.push(track);
        }
    }

    /// Keeps what has played up to the current track, dropping what a radio
    /// queued after it.
    pub fn truncate_after_current(&mut self) {
        if self.at < 0 || (self.at as usize) + 1 >= self.order.len() {
            return;
        }
        let kept: Vec<Track> = self.order[..=self.at as usize]
            .iter()
            .filter_map(|&i| self.tracks.get(i).cloned())
            .collect();
        self.tracks = kept;
        self.order = (0..self.tracks.len()).collect();
        self.at = self.at.min(self.tracks.len() as i32 - 1);
    }

    /// Takes the tracks at `places` in the play order out of the queue, but
    /// the one playing, which plays on, as `Player.Remove` in MyGo's
    /// `queue.go` does.
    pub fn remove(&mut self, places: &[usize]) {
        if self.order.is_empty() {
            return;
        }
        let mut drop = vec![false; self.tracks.len()];
        for &k in places {
            if k < self.order.len() && k as i32 != self.at {
                drop[self.order[k]] = true;
            }
        }
        if !drop.iter().any(|d| *d) {
            return;
        }
        // Where each kept track goes in the new queue.
        let mut moved = vec![-1i32; self.tracks.len()];
        let old = std::mem::take(&mut self.tracks);
        let mut tracks = Vec::with_capacity(old.len());
        for (i, track) in old.into_iter().enumerate() {
            if drop[i] {
                continue;
            }
            moved[i] = tracks.len() as i32;
            tracks.push(track);
        }
        let old_order = std::mem::take(&mut self.order);
        let mut order = Vec::with_capacity(tracks.len());
        let mut at = self.at;
        for (k, &i) in old_order.iter().enumerate() {
            let to = moved[i];
            if to < 0 {
                if (k as i32) < self.at {
                    at -= 1;
                }
                continue;
            }
            order.push(to as usize);
        }
        self.tracks = tracks;
        self.order = order;
        self.at = at;
    }

    /// Takes out of the queue every track after the one playing.
    pub fn clear_upcoming(&mut self) {
        if self.at < 0 {
            return;
        }
        let places: Vec<usize> = ((self.at as usize + 1)..self.order.len()).collect();
        self.remove(&places);
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Turns shuffling on or off, keeping the current track current.
    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        if self.order.is_empty() {
            return;
        }
        let current = self.order[self.at.max(0) as usize];
        if on {
            self.shuffle_order(Some(current));
            self.at = 0;
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.at = current as i32;
        }
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn cycle_repeat(&mut self) -> Repeat {
        self.repeat = self.repeat.cycle();
        self.repeat
    }

    /// Puts the order in a random one, with `first` at its head if given.
    /// The randomness is a seeded xorshift: what matters is the order not
    /// following the queue's, and tests get the same order for the same queue.
    fn shuffle_order(&mut self, first: Option<usize>) {
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            ^ (self.order.len() as u64).wrapping_mul(0x2545_f491_4f6c_dd1d);
        for i in (1..self.order.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let j = (seed % (i as u64 + 1)) as usize;
            self.order.swap(i, j);
        }
        if let Some(first) = first {
            if let Some(pos) = self.order.iter().position(|&v| v == first) {
                self.order.swap(0, pos);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            source: Some("local".into()),
            ..Track::default()
        }
    }

    fn ids(queue: &Queue) -> Vec<String> {
        queue.order().iter().map(|&i| queue.tracks()[i].id.clone()).collect()
    }

    #[test]
    fn replace_starts_where_asked() {
        let mut queue = Queue::default();
        assert!(queue.replace(vec![track("a"), track("b"), track("c")], Some(1)));
        assert_eq!(queue.at(), 1);
        assert_eq!(queue.current().unwrap().id, "b");
        assert_eq!(queue.next_position(), Some(2));
        assert_eq!(queue.prev_position(), Some(0));
    }

    #[test]
    fn next_stops_at_the_end_and_prev_wraps() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b")], Some(1));
        assert_eq!(queue.next_position(), None);
        queue.set_at(0);
        assert_eq!(queue.prev_position(), Some(1));
    }

    #[test]
    fn shuffled_order_keeps_the_pick_first() {
        let mut queue = Queue::default();
        queue.set_shuffle(true);
        let tracks: Vec<Track> = (0..20).map(|i| track(&i.to_string())).collect();
        queue.replace(tracks, Some(7));
        assert_eq!(queue.current().unwrap().id, "7");
        assert_eq!(ids(&queue).len(), 20);
        assert_eq!(queue.at(), 0);
    }

    #[test]
    fn turning_shuffle_off_keeps_the_track() {
        let mut queue = Queue::default();
        queue.replace((0..10).map(|i| track(&i.to_string())).collect(), Some(3));
        queue.set_shuffle(true);
        let current = queue.current().unwrap().id.clone();
        queue.set_shuffle(false);
        assert_eq!(queue.current().unwrap().id, current);
        assert_eq!(ids(&queue)[0], "0");
    }

    #[test]
    fn play_next_and_enqueue_keep_their_places() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b"), track("c")], Some(1));
        queue.play_next(vec![track("x"), track("y")]);
        queue.enqueue(vec![track("z")]);
        assert_eq!(
            ids(&queue),
            vec!["a", "b", "x", "y", "c", "z"]
        );
        assert_eq!(queue.current().unwrap().id, "b");
    }

    #[test]
    fn play_next_shuffled_comes_next() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b"), track("c"), track("d")], Some(0));
        queue.order = vec![2, 0, 3, 1];
        queue.at = 1;
        queue.play_next(vec![track("x")]);
        assert_eq!(
            ids(&queue),
            vec!["c", "a", "x", "d", "b"]
        );
        assert_eq!(queue.current().unwrap().id, "a");
    }

    #[test]
    fn play_next_with_nothing_queued_plays_it() {
        let mut queue = Queue::default();
        queue.play_next(vec![track("x"), track("y")]);
        assert_eq!(queue.at(), 0);
        assert_eq!(queue.current().unwrap().id, "x");
        assert_eq!(ids(&queue), vec!["x", "y"]);
    }

    #[test]
    fn append_unique_skips_what_is_queued() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b")], Some(0));
        queue.append_unique(vec![track("b"), track("c")]);
        assert_eq!(queue.tracks().len(), 3);
        assert_eq!(ids(&queue), vec!["a", "b", "c"]);
    }

    #[test]
    fn truncate_keeps_what_played() {
        let mut queue = Queue::default();
        queue.replace(vec![track("a"), track("b"), track("c")], Some(1));
        queue.truncate_after_current();
        assert_eq!(queue.tracks().len(), 2);
        assert_eq!(queue.current().unwrap().id, "b");
        assert_eq!(queue.next_position(), None);
    }

    #[test]
    fn remove_drops_places_but_keeps_the_current() {
        let mut q = Queue::default();
        q.replace(vec![track("a"), track("b"), track("c"), track("d")], Some(2));
        q.remove(&[0, 2]);
        assert_eq!(ids(&q), vec!["b", "c", "d"]);
        assert_eq!(q.current().unwrap().id, "c");
        assert_eq!(q.at(), 1);
    }

    #[test]
    fn clear_upcoming_keeps_what_has_played_and_the_current() {
        let mut q = Queue::default();
        q.replace(vec![track("a"), track("b"), track("c"), track("d")], Some(1));
        q.clear_upcoming();
        assert_eq!(ids(&q), vec!["a", "b"]);
        assert_eq!(q.current().unwrap().id, "b");
    }

    #[test]
    fn repeat_cycles_off_all_one() {
        assert_eq!(Repeat::Off.cycle(), Repeat::All);
        assert_eq!(Repeat::All.cycle(), Repeat::One);
        assert_eq!(Repeat::One.cycle(), Repeat::Off);
    }

    #[test]
    fn restore_rejects_a_session_with_a_broken_order() {
        let mut q = Queue::default();
        let session = crate::Session {
            queue: vec![track("a"), track("b")],
            order: vec![0, 0],
            at: 0,
            shuffle: false,
            repeat: Repeat::Off,
            ..crate::Session::default()
        };
        assert!(!q.restore(&session));

        let session = crate::Session {
            queue: vec![track("a"), track("b")],
            order: vec![0, 1],
            at: 5,
            shuffle: false,
            repeat: Repeat::Off,
            ..crate::Session::default()
        };
        assert!(!q.restore(&session));

        let session = crate::Session {
            queue: vec![track("a"), track("b")],
            order: vec![0, 2],
            at: 0,
            shuffle: false,
            repeat: Repeat::Off,
            ..crate::Session::default()
        };
        assert!(!q.restore(&session));

        // A valid permutation restores cleanly.
        let session = crate::Session {
            queue: vec![track("a"), track("b")],
            order: vec![1, 0],
            at: 1,
            shuffle: false,
            repeat: Repeat::All,
            ..crate::Session::default()
        };
        assert!(q.restore(&session));
        assert_eq!(q.at(), 1);
        assert_eq!(q.current().unwrap().id, "a");
        assert_eq!(q.repeat(), Repeat::All);
    }
}
