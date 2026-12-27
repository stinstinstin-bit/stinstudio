//! What the audio thread is busy with, so that a sound that hangs can be found and left out.
//!
//! Every instrument and effect is entered through [`Parts::enter`], which notes its id and the
//! time in the running thread's own place (the audio thread and its workers each have one).
//! A part that hangs never clears its note: [`Parts::stuck`] names it from any other thread. A
//! part switched off with [`Parts::set_off`] is not entered any more: it is silent, everything
//! else plays.
//!
//! Real-time rules: a few atomics per part, no lock, no allocation.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::model::Id;

/// Threads that can be watched at once; one beyond that runs unwatched.
const THREADS: usize = 64;
/// Parts that can be switched off at once.
const OFF: usize = 32;
const NONE: usize = usize::MAX;

static TAKEN: [AtomicBool; THREADS] = [const { AtomicBool::new(false) }; THREADS];

/// The place this thread writes to, given back when the thread ends (a hung one keeps it).
struct Place(Cell<usize>);

impl Drop for Place {
    fn drop(&mut self) {
        if let Some(t) = TAKEN.get(self.0.get()) {
            t.store(false, Relaxed);
        }
    }
}

thread_local! {
    static PLACE: Place = const { Place(Cell::new(NONE)) };
}

fn place() -> Option<usize> {
    PLACE
        .try_with(|p| {
            if p.0.get() == NONE {
                let free = TAKEN.iter().position(|t| t.compare_exchange(false, true, Relaxed, Relaxed).is_ok());
                p.0.set(free.unwrap_or(THREADS));
            }
            p.0.get()
        })
        .ok()
        .filter(|&i| i < THREADS)
}

/// Milliseconds since the first use.
fn now_ms() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub struct Parts {
    /// Per thread: the part it is in (0 = none) and since when.
    at: [(AtomicU64, AtomicU64); THREADS],
    off: [AtomicU64; OFF],
    n_off: AtomicUsize,
}

impl Default for Parts {
    fn default() -> Self {
        now_ms();
        Self {
            at: [const { (AtomicU64::new(0), AtomicU64::new(0)) }; THREADS],
            off: [const { AtomicU64::new(0) }; OFF],
            n_off: AtomicUsize::new(0),
        }
    }
}

/// The thread is inside a part until this is dropped.
pub struct Inside<'a> {
    parts: &'a Parts,
    place: Option<usize>,
    /// The part around this one (a rack's chain runs inside the rack), and since when.
    outer: (u64, u64),
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        if let Some(p) = self.place {
            self.parts.at[p].1.store(self.outer.1, Relaxed);
            self.parts.at[p].0.store(self.outer.0, Relaxed);
        }
    }
}

impl Parts {
    /// The calling thread starts working on `id`; `None` when that part is switched off.
    pub fn enter(&self, id: Id) -> Option<Inside<'_>> {
        if self.is_off(id) {
            return None;
        }
        let place = place();
        let outer = place.map_or((0, 0), |p| {
            let (at, since) = &self.at[p];
            let outer = (at.load(Relaxed), since.load(Relaxed));
            since.store(now_ms(), Relaxed);
            at.store(id, Relaxed);
            outer
        });
        Some(Inside { parts: self, place, outer })
    }

    pub fn is_off(&self, id: Id) -> bool {
        self.off[..self.n_off.load(Relaxed).min(OFF)].iter().any(|o| o.load(Relaxed) == id)
    }

    /// The parts that are switched off from now on (all others play).
    pub fn set_off(&self, ids: impl IntoIterator<Item = Id>) {
        let mut n = 0;
        for id in ids.into_iter().take(OFF) {
            self.off[n].store(id, Relaxed);
            n += 1;
        }
        self.n_off.store(n, Relaxed);
    }

    pub fn all_off(&self) -> Vec<Id> {
        self.off[..self.n_off.load(Relaxed).min(OFF)].iter().map(|o| o.load(Relaxed)).collect()
    }

    /// The parts a thread has been inside for at least `t`.
    pub fn stuck(&self, t: Duration) -> Vec<Id> {
        let now = now_ms();
        let mut ids: Vec<Id> = self
            .at
            .iter()
            .filter(|(at, since)| at.load(Relaxed) != 0 && now.saturating_sub(since.load(Relaxed)) >= t.as_millis() as u64)
            .map(|(at, _)| at.load(Relaxed))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_innermost_part_that_does_not_return_is_the_stuck_one() {
        let parts = Arc::new(Parts::default());
        let (go, p) = (Arc::new(AtomicBool::new(false)), parts.clone());
        let g = go.clone();
        let t = std::thread::spawn(move || {
            drop(p.enter(1)); // came back
            let _rack = p.enter(2);
            let _in_it = p.enter(3);
            while !g.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(parts.stuck(Duration::from_millis(50)), vec![3]);
        assert!(parts.stuck(Duration::from_secs(60)).is_empty(), "only one that has been in there that long");
        go.store(true, Relaxed);
        t.join().unwrap();
        assert!(parts.stuck(Duration::ZERO).is_empty(), "everything returned");
    }

    #[test]
    fn a_part_switched_off_is_not_entered_until_it_is_on_again() {
        let parts = Parts::default();
        parts.set_off([7, 9]);
        assert!(parts.enter(7).is_none() && parts.enter(9).is_none() && parts.enter(8).is_some());
        parts.set_off([9]);
        assert!(parts.enter(7).is_some() && parts.enter(9).is_none());
    }
}
