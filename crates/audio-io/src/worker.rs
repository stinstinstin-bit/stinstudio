//! The thread that renders the sound, apart from the system's own audio thread.
//!
//! On macOS every stream of a program on one device is served by one system thread, behind one
//! lock. When a plugin hung inside the callback, that thread hung with it, and so did the
//! attempt to stop the stream and open another. So the callback only hands the block over and
//! waits: normally for as long as rendering takes, and at most [`HUNG`]. After that it never
//! waits again and plays silence; the hung thread is left behind and the control thread opens a
//! fresh stream, which works because the system's thread is free.
//!
//! No lock and no allocation on either side once running. The wait is a park (a semaphore), as
//! the engine's own worker threads use.

use std::cell::UnsafeCell;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64,
    Ordering::{Acquire, Release},
};
use std::sync::{Arc, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// How long the callback waits for a block before the sound counts as hung.
pub(crate) const HUNG: Duration = Duration::from_secs(2);

/// One block's request: frames, output latency in frames, the callback's time in ns.
pub(crate) type Block = (usize, u32, f64);

const RUNNING: u32 = 0;
const CRASHED: u32 = 1;
const STUCK: u32 = 2;

struct Wires {
    /// Written by the callback before `asked` moves on, read by the renderer after.
    block: UnsafeCell<Block>,
    /// Written by the renderer before `done` moves on, read by the callback after.
    out: UnsafeCell<(Vec<f32>, Vec<f32>)>,
    asked: AtomicU64,
    done: AtomicU64,
    quit: AtomicBool,
    callback: OnceLock<Thread>,
}

// `block` and `out` have one writer at a time: `asked` and `done` hand them over, and after a
// hang the callback never touches them again
unsafe impl Sync for Wires {}
unsafe impl Send for Wires {}

/// How the renderer is doing, readable from any thread.
#[derive(Clone)]
pub(crate) struct Health(Arc<AtomicU32>);

impl Health {
    pub fn new() -> Self {
        Self(Arc::new(AtomicU32::new(RUNNING)))
    }
    pub fn crashed(&self) -> bool {
        self.0.load(Acquire) == CRASHED
    }
    pub fn hung(&self) -> bool {
        self.0.load(Acquire) == STUCK
    }
}

/// The callback's side.
pub(crate) struct Renderer {
    wires: Arc<Wires>,
    thread: Thread,
    health: Health,
    hung: Duration,
}

impl Renderer {
    /// Starts the thread; `render` fills the two channels with a block of at most `max` frames.
    #[cfg(test)]
    pub fn start(
        max: usize,
        health: Health,
        hung: Duration,
        render: impl FnMut(Block, &mut [f32], &mut [f32]) + Send + 'static,
    ) -> Result<Self, String> {
        Self::start_for(max, health, hung, 512, 48_000, render)
    }

    /// The host's real configured period; buffer capacity is not the scheduling period.
    #[cfg(test)]
    pub fn start_for(
        max: usize,
        health: Health,
        hung: Duration,
        frames: u32,
        rate: u32,
        render: impl FnMut(Block, &mut [f32], &mut [f32]) + Send + 'static,
    ) -> Result<Self, String> {
        Self::start_with_workgroup(max, health, hung, frames, rate, None, render)
    }

    pub fn start_with_workgroup(
        max: usize,
        health: Health,
        hung: Duration,
        frames: u32,
        rate: u32,
        group: Option<wave_engine::pool::AudioWorkgroup>,
        mut render: impl FnMut(Block, &mut [f32], &mut [f32]) + Send + 'static,
    ) -> Result<Self, String> {
        let wires = Arc::new(Wires {
            block: UnsafeCell::new((0, 0, 0.0)),
            out: UnsafeCell::new((vec![0.0; max], vec![0.0; max])),
            asked: AtomicU64::new(0),
            done: AtomicU64::new(0),
            quit: AtomicBool::new(false),
            callback: OnceLock::new(),
        });
        let (w, h) = (wires.clone(), health.clone());
        let thread = std::thread::Builder::new()
            .name("wave-render".into())
            .stack_size(8 << 20)
            .spawn(move || {
                wave_engine::pool::boost_priority_for(frames, rate);
                let _membership = group.as_ref().and_then(wave_engine::pool::AudioWorkgroup::join);
                let mut seen = 0;
                loop {
                    let asked = w.asked.load(Acquire);
                    if w.quit.load(Acquire) {
                        return;
                    }
                    if asked == seen {
                        std::thread::park();
                        continue;
                    }
                    seen = asked;
                    // SAFETY: between `asked` and `done` moving on, both are this thread's
                    let (block, out) = unsafe { (*w.block.get(), &mut *w.out.get()) };
                    let n = block.0;
                    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(block, &mut out.0[..n], &mut out.1[..n])));
                    if ok.is_err() {
                        h.0.store(CRASHED, Release);
                    }
                    w.done.store(seen, Release);
                    if let Some(t) = w.callback.get() {
                        t.unpark();
                    }
                    if ok.is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| format!("the sound thread did not start: {e}"))?;
        Ok(Self { wires, thread: thread.thread().clone(), health, hung })
    }

    /// Renders one block and returns its channels; `None` once the renderer crashed or hung.
    pub fn block(&mut self, block: Block) -> Option<(&[f32], &[f32])> {
        if self.health.0.load(Acquire) != RUNNING {
            return None;
        }
        let w = &*self.wires;
        w.callback.get_or_init(std::thread::current);
        // SAFETY: the renderer is done with the block before (else `health` says so)
        let max = unsafe { (*w.out.get()).0.len() };
        let n = block.0.min(max);
        unsafe { *w.block.get() = (n, block.1, block.2) };
        let ask = w.asked.load(Acquire) + 1;
        w.asked.store(ask, Release);
        self.thread.unpark();
        let t0 = Instant::now();
        while w.done.load(Acquire) != ask {
            let left = self.hung.saturating_sub(t0.elapsed());
            if left.is_zero() {
                self.health.0.store(STUCK, Release);
                return None;
            }
            std::thread::park_timeout(left);
        }
        if self.health.crashed() {
            return None;
        }
        // SAFETY: `done` moved on: the renderer waits for the next block
        let out = unsafe { &*w.out.get() };
        Some((&out.0[..n], &out.1[..n]))
    }
}

impl Drop for Renderer {
    /// Tells the thread to end and does not wait for it: it may be the one that hangs.
    fn drop(&mut self) {
        self.wires.quit.store(true, Release);
        self.thread.unpark();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hardware check: only resolve the currently selected output's device workgroup
    /// and join/leave on an auxiliary thread. Does not open an input/output stream.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs an actual CoreAudio output device"]
    fn coreaudio_device_workgroup_joins_and_leaves() {
        use cpal::traits::{DeviceTrait, HostTrait};
        let dev = cpal::default_host().default_output_device().expect("CoreAudio output");
        let id = dev.id().expect("output UID");
        assert!(wave_engine::pool::AudioWorkgroup::from_device_uid("nonexistent-stinstudio-qa-device").is_none());
        let group = wave_engine::pool::AudioWorkgroup::from_device_uid(id.id()).expect("device workgroup");
        std::thread::spawn(move || {
            wave_engine::pool::boost_priority_for(512, 44100);
            let membership = group.join().expect("helper joined device workgroup");
            drop(membership);
            let second = group.join().expect("helper can rejoin after leaving");
            drop(second);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn blocks_come_back_in_order_and_soon() {
        let mut k = 0.0f32;
        let mut r = Renderer::start(512, Health::new(), HUNG, move |(n, lat, _), l, r| {
            k += 1.0;
            l.fill(k);
            r.fill(n as f32 + lat as f32);
        })
        .unwrap();
        let mut spent = vec![];
        for i in 1..=2000 {
            let t = Instant::now();
            let (l, rr) = r.block((128, 1, 0.0)).unwrap();
            assert!(l.len() == 128 && l[0] == i as f32 && l[127] == i as f32 && rr[5] == 129.0);
            spent.push(t.elapsed());
        }
        spent.sort();
        println!("handover: median {:?}, 99 % {:?}, longest {:?}", spent[1000], spent[1980], spent[1999]);
        // far below a 64-frame period (1.3 ms), also on a busy machine
        assert!(spent[1000] < Duration::from_micros(500), "{:?}", spent[1000]);
    }

    #[test]
    fn a_block_that_never_returns_frees_the_callback() {
        let health = Health::new();
        let mut r = Renderer::start(64, health.clone(), Duration::from_millis(100), |_, _, _| loop {
            std::thread::sleep(Duration::from_millis(50));
        })
        .unwrap();
        let t = Instant::now();
        assert!(r.block((64, 0, 0.0)).is_none() && health.hung());
        assert!(t.elapsed() < Duration::from_secs(1));
        let t = Instant::now();
        assert!(r.block((64, 0, 0.0)).is_none(), "and it never waits again");
        drop(r);
        assert!(t.elapsed() < Duration::from_millis(50), "nor does closing it");
    }

    #[test]
    fn a_panic_ends_the_sound_not_the_program() {
        let health = Health::new();
        let mut r = Renderer::start(64, health.clone(), HUNG, |_, _, _| panic!("test")).unwrap();
        assert!(r.block((64, 0, 0.0)).is_none() && health.crashed() && !health.hung());
    }
}
