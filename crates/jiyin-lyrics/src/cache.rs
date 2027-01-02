//! Bounded, per-track enrichment cache for translations and phonetic readings.
//!
//! The cache is the only place enriched results are remembered between songs.
//! It is bounded in entry count, drops everything when the feature is switched
//! off, and never holds network payloads beyond what the two maps keep. Lookups
//! and writes are plain `&`/`&mut`; the service wraps this in a lock when it
//! needs to be shared across threads.

use crate::enrich::PhoneticToken;
use std::collections::{HashMap, VecDeque};

/// Default number of cached line enrichments when settings leave the capacity
/// unspecified. The cache keys are short (one lyric line), so this is a few
/// megabytes at most.
pub const DEFAULT_CAPACITY: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Translation,
    Phonetic,
}

/// Bounded LRU-style cache (oldest insertion order) keyed by track, target
/// language and original line text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrichCache {
    translations: HashMap<String, String>,
    phonetics: HashMap<String, Vec<PhoneticToken>>,
    order: VecDeque<String>,
    capacity: usize,
    enabled: bool,
}

impl Default for EnrichCache {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY, true)
    }
}

impl EnrichCache {
    /// Creates a cache with the given entry capacity. A `capacity` of 0 means
    /// the cache never stores anything.
    pub fn new(capacity: usize, enabled: bool) -> Self {
        Self {
            translations: HashMap::new(),
            phonetics: HashMap::new(),
            order: VecDeque::new(),
            capacity,
            enabled,
        }
    }

    /// Turns the cache on or off. Switching it off clears every stored entry so
    /// a disabled feature holds zero enrichment data and zero extra memory.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled && !enabled {
            self.clear();
        }
        self.enabled = enabled;
    }

    /// Changes the entry capacity, evicting oldest entries until the new bound
    /// holds.
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity;
        self.evict_to_capacity();
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Number of entries currently held (translation + phonetic).
    pub fn len(&self) -> usize {
        self.translations.len() + self.phonetics.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every cached entry.
    pub fn clear(&mut self) {
        self.translations.clear();
        self.phonetics.clear();
        self.order.clear();
    }

    pub fn translation(&self, track: &str, lang: &str, text: &str) -> Option<&str> {
        if !self.enabled {
            return None;
        }
        let key = Self::key(Kind::Translation, track, lang, text);
        self.translations.get(&key).map(String::as_str)
    }

    pub fn put_translation(&mut self, track: &str, lang: &str, text: &str, value: impl Into<String>) {
        let value = value.into();
        if !self.enabled || self.capacity == 0 || value.is_empty() {
            return;
        }
        let key = Self::key(Kind::Translation, track, lang, text);
        if !self.translations.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.translations.insert(key, value);
        self.evict_to_capacity();
    }

    pub fn phonetic(&self, track: &str, lang: &str, text: &str) -> Option<&[PhoneticToken]> {
        if !self.enabled {
            return None;
        }
        let key = Self::key(Kind::Phonetic, track, lang, text);
        self.phonetics.get(&key).map(Vec::as_slice)
    }

    pub fn put_phonetic(
        &mut self,
        track: &str,
        lang: &str,
        text: &str,
        value: Vec<PhoneticToken>,
    ) {
        if !self.enabled || self.capacity == 0 || value.is_empty() {
            return;
        }
        let key = Self::key(Kind::Phonetic, track, lang, text);
        if !self.phonetics.contains_key(&key) {
            self.order.push_back(key.clone());
        }
        self.phonetics.insert(key, value);
        self.evict_to_capacity();
    }

    fn key(kind: Kind, track: &str, lang: &str, text: &str) -> String {
        let kind_tag = match kind {
            Kind::Translation => "t",
            Kind::Phonetic => "p",
        };
        // Keep the key small: track and text are already in memory, the cache
        // only stores this one short string per entry.
        format!("{kind_tag}:{track}:{lang}:{text}")
    }

    fn evict_to_capacity(&mut self) {
        if self.capacity == 0 {
            self.clear();
            return;
        }
        while self.len() > self.capacity {
            let Some(front) = self.order.pop_front() else {
                break;
            };
            self.translations.remove(&front);
            self.phonetics.remove(&front);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enrich::PhoneticToken;

    #[test]
    fn stores_and_reads_translation_per_track_and_language() {
        let mut cache = EnrichCache::new(16, true);
        cache.put_translation("song-1", "en", "你好", "Hello");
        assert_eq!(cache.translation("song-1", "en", "你好"), Some("Hello"));
        // Different track / language / text miss independently.
        assert_eq!(cache.translation("song-2", "en", "你好"), None);
        assert_eq!(cache.translation("song-1", "ja", "你好"), None);
        assert_eq!(cache.translation("song-1", "en", "世界"), None);
    }

    #[test]
    fn evicts_oldest_entries_at_capacity() {
        let mut cache = EnrichCache::new(3, true);
        for i in 0..5 {
            cache.put_translation("s", "en", &format!("line-{i}"), format!("T{i}"));
        }
        assert_eq!(cache.len(), 3);
        // The two oldest were evicted; the three newest remain.
        assert_eq!(cache.translation("s", "en", "line-0"), None);
        assert_eq!(cache.translation("s", "en", "line-1"), None);
        assert_eq!(cache.translation("s", "en", "line-2"), Some("T2"));
        assert_eq!(cache.translation("s", "en", "line-4"), Some("T4"));
    }

    #[test]
    fn phonetic_entries_are_cached_and_aligned() {
        let mut cache = EnrichCache::new(8, true);
        let tokens = vec![PhoneticToken { text: "你".into(), reading: "nǐ".into() }];
        cache.put_phonetic("s", "zh", "你好", tokens.clone());
        let cached = cache.phonetic("s", "zh", "你好").unwrap();
        assert_eq!(cached, tokens.as_slice());
    }

    #[test]
    fn disabled_cache_holds_nothing_and_ignores_writes() {
        let mut cache = EnrichCache::new(16, false);
        cache.put_translation("s", "en", "你好", "Hello");
        cache.put_phonetic(
            "s",
            "zh",
            "你好",
            vec![PhoneticToken { text: "你".into(), reading: "nǐ".into() }],
        );
        assert!(cache.is_empty());
        assert_eq!(cache.translation("s", "en", "你好"), None);
        assert_eq!(cache.phonetic("s", "zh", "你好"), None);

        // Re-enabling starts from a clean slate.
        cache.set_enabled(true);
        cache.put_translation("s", "en", "你好", "Hello");
        assert_eq!(cache.translation("s", "en", "你好"), Some("Hello"));
    }

    #[test]
    fn turning_off_clears_existing_entries() {
        let mut cache = EnrichCache::new(16, true);
        cache.put_translation("s", "en", "你好", "Hello");
        assert!(!cache.is_empty());
        cache.set_enabled(false);
        assert!(cache.is_empty());
    }
}
