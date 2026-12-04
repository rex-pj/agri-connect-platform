//! Telling a visitor's repeat from a first time, for the demand figures: the
//! same search again, the same call button tapped again. Fingerprints are
//! hashes kept in memory only, never stored, and forgotten once their window
//! has passed (`forget_older_than`, called by the server every few minutes).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// What was seen lately. Cloning shares the memory.
#[derive(Clone, Default)]
pub(crate) struct RepeatFilter {
    seen: Arc<Mutex<HashMap<String, Instant>>>,
}

impl RepeatFilter {
    /// True the first time `fingerprint` is seen within `window`: one lookup,
    /// however many are remembered. What is older stays until
    /// `forget_older_than` drops it; it is not a repeat meanwhile.
    pub(crate) fn first_in_window(&self, fingerprint: String, window: Duration) -> bool {
        let now = Instant::now();
        let Ok(mut seen) = self.seen.lock() else {
            return true;
        };
        match seen.get(&fingerprint) {
            Some(at) if now.duration_since(*at) < window => false,
            _ => {
                seen.insert(fingerprint, now);
                true
            }
        }
    }

    /// Forgets what was seen longer ago than `window`, so the memory holds
    /// one window of visitors and no more. The server calls it now and then:
    /// doing it on every tap would walk the whole map under the lock.
    pub(crate) fn forget_older_than(&self, window: Duration) {
        let now = Instant::now();
        if let Ok(mut seen) = self.seen.lock() {
            seen.retain(|_, at| now.duration_since(*at) < window);
            seen.shrink_to_fit();
        }
    }
}

/// How many times each key happened within a window that starts at its first
/// time: wrong passwords from one client for one account, job posts from one
/// client in a day. Keys are hashes, kept in memory only, never stored; a
/// restart forgets them (one server, like the rate limiters). Cloning shares
/// the memory.
#[derive(Clone, Default)]
pub(crate) struct WindowCounter {
    counts: Arc<Mutex<HashMap<String, (Instant, u32)>>>,
}

impl WindowCounter {
    /// How many times `key` happened in its current window (none once the
    /// window has passed).
    pub fn count(&self, key: &str, window: Duration) -> u32 {
        let now = Instant::now();
        let Ok(counts) = self.counts.lock() else {
            return 0;
        };
        match counts.get(key) {
            Some((since, n)) if now.duration_since(*since) < window => *n,
            _ => 0,
        }
    }

    /// Counts one more time for `key`; the count, this one included. A key
    /// whose window has passed starts a new one.
    pub(crate) fn hit(&self, key: String, window: Duration) -> u32 {
        let now = Instant::now();
        let Ok(mut counts) = self.counts.lock() else {
            return 1;
        };
        let entry = counts.entry(key).or_insert((now, 0));
        if now.duration_since(entry.0) >= window {
            *entry = (now, 0);
        }
        entry.1 = entry.1.saturating_add(1);
        entry.1
    }

    /// Takes one of `max` slots for `key` in its window: `true`, counted,
    /// when one was free; `false`, nothing counted, when all are taken.
    /// Checked and counted in one step, so callers at the same moment never
    /// all see the same free slot (`count` then `hit` would let them).
    pub fn take(&self, key: &str, window: Duration, max: u32) -> bool {
        let now = Instant::now();
        let Ok(mut counts) = self.counts.lock() else {
            return true;
        };
        let entry = counts.entry(key.to_owned()).or_insert((now, 0));
        if now.duration_since(entry.0) >= window {
            *entry = (now, 0);
        }
        if entry.1 >= max {
            return false;
        }
        entry.1 += 1;
        true
    }

    /// Gives back a slot `take` took, for an attempt that came to nothing
    /// (refused, or failed to store).
    pub(crate) fn give_back(&self, key: &str) {
        if let Ok(mut counts) = self.counts.lock() {
            if let Some(entry) = counts.get_mut(key) {
                entry.1 = entry.1.saturating_sub(1);
            }
        }
    }

    /// Forgets `key` (the right password clears the wrong ones before it).
    pub fn clear(&self, key: &str) {
        if let Ok(mut counts) = self.counts.lock() {
            counts.remove(key);
        }
    }

    /// Forgets the keys whose window has passed; the server calls it now and
    /// then, as for `RepeatFilter`.
    pub(crate) fn forget_older_than(&self, window: Duration) {
        let now = Instant::now();
        if let Ok(mut counts) = self.counts.lock() {
            counts.retain(|_, (since, _)| now.duration_since(*since) < window);
            counts.shrink_to_fit();
        }
    }
}

/// Which distinct items each key was served lately, at most `max` per key
/// in a rolling window: the providers whose phone one visitor was shown.
/// Keys are hashes and items ids, kept in memory only, never stored.
/// `with_key_limit` bounds how many keys are held at once: past it a new
/// key is refused (fails closed), so many addresses cannot grow the memory
/// without end. Cloning shares the memory.
#[derive(Clone, Default)]
pub(crate) struct DistinctCounter {
    served: Arc<Mutex<HashMap<String, HashMap<String, Instant>>>>,
    key_limit: Option<usize>,
}

impl DistinctCounter {
    /// A counter holding at most `limit` keys at once.
    pub(crate) fn with_key_limit(limit: usize) -> Self {
        Self {
            served: Arc::default(),
            key_limit: Some(limit),
        }
    }

    /// True when `item` may be served to `key`: it already was within
    /// `window`, or fewer than `max` distinct items were, and then it is
    /// recorded. Checked and recorded in one step, so callers at the same
    /// moment never pass `max` together. A refusal records nothing; a new
    /// key past the key limit is refused.
    pub(crate) fn admit(&self, key: &str, item: &str, window: Duration, max: u32) -> bool {
        let now = Instant::now();
        let Ok(mut served) = self.served.lock() else {
            return true;
        };
        if !served.contains_key(key) && self.key_limit.is_some_and(|limit| served.len() >= limit) {
            return false;
        }
        let items = served.entry(key.to_owned()).or_default();
        items.retain(|_, at| now.duration_since(*at) < window);
        if items.contains_key(item) {
            return true;
        }
        if items.len() >= usize::try_from(max).unwrap_or(usize::MAX) {
            return false;
        }
        items.insert(item.to_owned(), now);
        true
    }

    /// Gives back the slot `item` took under `key` (a refusal further on,
    /// e.g. a wider limit, means it was not served after all).
    pub(crate) fn release(&self, key: &str, item: &str) {
        if let Ok(mut served) = self.served.lock() {
            if let Some(items) = served.get_mut(key) {
                items.remove(item);
            }
        }
    }

    /// Forgets the items past `window` and the keys left with none; the
    /// server calls it now and then, as for `RepeatFilter`.
    pub(crate) fn forget_older_than(&self, window: Duration) {
        let now = Instant::now();
        if let Ok(mut served) = self.served.lock() {
            served.retain(|_, items| {
                items.retain(|_, at| now.duration_since(*at) < window);
                !items.is_empty()
            });
            served.shrink_to_fit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counter_counts_within_its_window_and_starts_again_after() {
        let counter = WindowCounter::default();
        let hour = Duration::from_secs(3600);
        assert_eq!(counter.count("a", hour), 0);
        assert_eq!(counter.hit("a".into(), hour), 1);
        assert_eq!(counter.hit("a".into(), hour), 2);
        assert_eq!(counter.count("a", hour), 2);
        assert_eq!(counter.count("b", hour), 0, "each key on its own");
        // A window that has passed starts a new count.
        assert_eq!(counter.count("a", Duration::ZERO), 0);
        assert_eq!(counter.hit("a".into(), Duration::ZERO), 1);
        counter.clear("a");
        assert_eq!(counter.count("a", hour), 0);
        counter.hit("c".into(), hour);
        counter.forget_older_than(Duration::ZERO);
        assert_eq!(counter.count("c", hour), 0);
    }

    #[test]
    fn a_repeat_within_the_window_is_not_a_first_time() {
        let filter = RepeatFilter::default();
        let hour = Duration::from_secs(3600);
        assert!(filter.first_in_window("a".into(), hour));
        assert!(!filter.first_in_window("a".into(), hour));
        assert!(filter.first_in_window("b".into(), hour));
        // A window that has passed is a first time again.
        assert!(filter.first_in_window("a".into(), Duration::ZERO));
    }

    #[test]
    fn what_is_past_its_window_is_forgotten() {
        let filter = RepeatFilter::default();
        let remembered = || filter.seen.lock().map(|s| s.len()).ok();
        assert!(filter.first_in_window("a".into(), Duration::from_secs(3600)));
        filter.forget_older_than(Duration::from_secs(3600));
        assert_eq!(remembered(), Some(1), "still in its window");
        filter.forget_older_than(Duration::ZERO);
        assert_eq!(remembered(), Some(0));
    }

    #[test]
    fn a_slot_is_taken_only_while_one_is_free_and_can_be_given_back() {
        let counter = WindowCounter::default();
        let day = Duration::from_secs(86_400);
        assert!(counter.take("k", day, 2));
        assert!(counter.take("k", day, 2));
        assert!(!counter.take("k", day, 2), "both taken");
        assert_eq!(counter.count("k", day), 2, "a refusal is not counted");
        counter.give_back("k");
        assert!(counter.take("k", day, 2), "a slot given back is free again");
        assert!(!counter.take("k", day, 0), "no slot at all");
    }

    #[test]
    fn many_at_once_never_take_more_slots_than_there_are() {
        let counter = WindowCounter::default();
        let day = Duration::from_secs(86_400);
        let taken: usize = std::thread::scope(|s| {
            let runs: Vec<_> = (0..32)
                .map(|_| s.spawn(|| counter.take("k", day, 5)))
                .collect();
            runs.into_iter()
                .map(|r| usize::from(r.join().unwrap_or(false)))
                .sum()
        });
        assert_eq!(taken, 5);
    }

    // The phones one visitor is served (docs/work/phone-harvesting, TC-33,
    // TC-34): at most `max` distinct items per key within a rolling window,
    // an item already served served again.

    #[test]
    fn a_released_item_frees_its_slot() {
        let served = DistinctCounter::default();
        let day = Duration::from_secs(86_400);
        assert!(served.admit("v", "1", day, 1));
        assert!(!served.admit("v", "2", day, 1), "full");
        served.release("v", "1");
        assert!(
            served.admit("v", "2", day, 1),
            "the slot given back is free"
        );
        served.release("x", "1");
    }

    #[test]
    fn tc_33_a_key_is_served_at_most_max_distinct_items_in_a_rolling_window() {
        let served = DistinctCounter::default();
        let day = Duration::from_secs(86_400);
        assert!(served.admit("v", "1", day, 2));
        assert!(served.admit("v", "2", day, 2));
        assert!(!served.admit("v", "3", day, 2), "a third item past the cap");
        assert!(
            served.admit("v", "1", day, 2),
            "an item served is served again"
        );
        assert!(served.admit("v", "2", day, 2));
        assert!(
            !served.admit("v", "3", day, 2),
            "a refusal does not take a slot"
        );
        assert!(served.admit("w", "3", day, 2), "each key on its own");
        // Once the window has passed, the earlier items no longer count.
        assert!(served.admit("v", "3", Duration::ZERO, 2));
        // Pruned: what is past its window is forgotten.
        served.forget_older_than(Duration::ZERO);
        assert!(served.admit("v", "4", day, 1));
        assert!(!served.admit("v", "5", day, 1));
    }

    #[test]
    fn tc_34_many_at_once_never_admit_more_distinct_items_than_max() {
        let served = DistinctCounter::default();
        let day = Duration::from_secs(86_400);
        let admitted: usize = std::thread::scope(|s| {
            let runs: Vec<_> = (0..32)
                .map(|n| {
                    let served = &served;
                    s.spawn(move || served.admit("v", &n.to_string(), day, 5))
                })
                .collect();
            runs.into_iter()
                .map(|r| usize::from(r.join().unwrap_or(false)))
                .sum()
        });
        assert_eq!(admitted, 5);
    }
}
