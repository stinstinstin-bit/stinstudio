//! Lane sampler: Chop's voice core as the sample layer of another instrument (Pulse's sample
//! lanes and its kick's Sample layer; Grove's sample layers later). Each lane holds one
//! recording ([`ChopData`]) and its own voice pool; hits and chokes arrive with a frame offset
//! for the coming block and are applied on that frame, so the result does not depend on the
//! block size.
//!
//! Its methods match Pulse's `SampleLayer` hook (`prepare`, `has`, `hit`, `choke`, `render`,
//! mono out) one for one, so plugging in is a few-line `impl SampleLayer for LaneSampler` once
//! both branches are merged (Chop does not depend on Pulse's code here).
//!
//! A hit plays the lane's first slice to the end of the recording (one-shot, Tape pitch), with
//! the 1 ms raised-cosine head and 5 ms tail of every Chop voice; a choke fades every voice of
//! the lane over 2 ms. Velocity layers and round robin come with Multi mode (a later wave).
//! Audio thread: `hit`, `choke` and `render` never allocate; everything is made in `prepare`.

use super::data::ChopData;
use super::params::{self as pr, COUNT};
use super::read::Sinc;
use super::voice::{Live, NoteSet, Pool, Set};
use crate::dsp::suite::kit;

/// Lanes one sampler can hold.
pub const MAX_LANES: usize = crate::dsp::suite::pulse::params::N_LANES;
/// Hits and chokes one lane can queue for one block.
pub const MAX_PENDING: usize = 64;
/// Choke fade.
pub const CHOKE_S: f32 = 0.002;

#[derive(Clone, Copy, Debug, Default)]
struct Pend {
    offset: usize,
    choke: bool,
    gain: f32,
    semis: f32,
    start: f32,
}

struct Lane {
    data: Option<Box<ChopData>>,
    pool: Option<Box<Pool>>,
    pend: [Pend; MAX_PENDING],
    n: usize,
    next_id: i32,
}

impl Default for Lane {
    fn default() -> Self {
        Lane { data: None, pool: None, pend: [Pend::default(); MAX_PENDING], n: 0, next_id: 0 }
    }
}

/// Chop voices for up to [`MAX_LANES`] lanes.
pub struct LaneSampler {
    lanes: Vec<Lane>,
    sinc: Box<Sinc>,
    vals: Box<[f32; COUNT]>,
    live: Live,
    set: Set,
    sr: f32,
    ready: bool,
}

impl Default for LaneSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl LaneSampler {
    pub fn new() -> Self {
        let mut vals = Box::new([0.0; COUNT]);
        kit::defaults_into(pr::params(), &mut vals[..]);
        vals[pr::TRIGGER_ROW] = 1.0;
        LaneSampler {
            lanes: (0..MAX_LANES).map(|_| Lane::default()).collect(),
            sinc: Box::new(Sinc::new()),
            vals,
            live: Live { cutoff: 20_000.0, mod_ratio: 1.0, bpm: 120.0, ..Live::default() },
            set: Set { interp: 1, ..Set::default() },
            sr: 48_000.0,
            ready: false,
        }
    }

    /// Loads (or with `None` clears) a lane's recording; returns the old one to drop off the
    /// audio thread. Between blocks or off the audio thread (no allocation); the lane's voices stop.
    pub fn set_lane(&mut self, lane: usize, d: Option<Box<ChopData>>) -> Option<Box<ChopData>> {
        let l = self.lanes.get_mut(lane)?;
        if let Some(p) = l.pool.as_mut() {
            p.kill_all();
        }
        l.n = 0;
        std::mem::replace(&mut l.data, d)
    }

    /// Sizes every lane's voices for `sample_rate` (the only allocation).
    pub fn prepare(&mut self, sample_rate: f32, _max_block: usize) {
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        self.sr = sr;
        for l in &mut self.lanes {
            l.pool = Some(Box::new(Pool::new(sr)));
            l.n = 0;
        }
        self.ready = true;
    }

    /// Whether `lane` has a recording to play.
    pub fn has(&self, lane: usize) -> bool {
        self.lanes.get(lane).is_some_and(|l| l.data.as_ref().is_some_and(|d| d.audio.is_some() && !d.slices.is_empty()))
    }

    fn push(&mut self, lane: usize, p: Pend) {
        if let Some(l) = self.lanes.get_mut(lane) {
            if l.n < MAX_PENDING {
                l.pend[l.n] = p;
                l.n += 1;
            }
        }
    }

    /// A hit at frame `offset` of the coming block: gain (linear), pitch in semitones, start
    /// 0..1 into the recording.
    pub fn hit(&mut self, lane: usize, offset: usize, gain: f32, semis: f32, start: f32) {
        let ok = |x: f32| if x.is_finite() { x } else { 0.0 };
        self.push(
            lane,
            Pend {
                offset,
                choke: false,
                gain: ok(gain).clamp(0.0, 4.0),
                semis: ok(semis).clamp(-48.0, 48.0),
                start: ok(start).clamp(0.0, 0.99),
            },
        );
    }

    /// Chokes the lane's sounding voices from frame `offset` (2 ms fade).
    pub fn choke(&mut self, lane: usize, offset: usize) {
        self.push(lane, Pend { offset, choke: true, ..Pend::default() });
    }

    /// Adds the lane's sound for this block (mono, the mean of left and right) into `out`, and
    /// applies its queued hits and chokes on their frames.
    pub fn render(&mut self, lane: usize, out: &mut [f32]) {
        let Some(l) = self.lanes.get_mut(lane) else { return };
        let n = l.n;
        l.n = 0;
        let (Some(d), Some(pool)) = (l.data.as_deref(), l.pool.as_deref_mut()) else { return };
        if !self.ready {
            return;
        }
        // order the queue by frame (stable: a choke and a hit on one frame keep their order)
        let q = &mut l.pend[..n];
        for i in 1..q.len() {
            let mut j = i;
            while j > 0 && q[j - 1].offset > q[j].offset {
                q.swap(j - 1, j);
                j -= 1;
            }
        }
        let mut k = 0;
        for (i, o) in out.iter_mut().enumerate() {
            while k < n && q[k].offset <= i {
                apply(pool, d, &q[k], &mut l.next_id, &self.vals[..]);
                k += 1;
            }
            let mut y = [0.0f32; 2];
            let mut th = [0.0f32; 2];
            pool.tick(d, &self.live, &self.set, &self.sinc, &mut y, &mut th);
            *o += 0.5 * (y[0] + y[1]);
        }
        // anything queued past the block's end starts on the next block's first frame
        for p in &q[k..] {
            apply(pool, d, p, &mut l.next_id, &self.vals[..]);
        }
    }
}

#[inline]
fn apply(pool: &mut Pool, d: &ChopData, p: &Pend, next_id: &mut i32, vals: &[f32]) {
    if p.choke {
        pool.cut_all(CHOKE_S);
    } else {
        *next_id = next_id.wrapping_add(1);
        let ns = NoteSet { thru: true, one_shot: true, gain: p.gain, pitch: p.semis, start_frac: p.start, tone: 1.0, ..NoteSet::default() };
        pool.note_on(d, 0, 0, *next_id, pr::PLAY_POLY, ns, vals);
    }
}

/// Pulse's sample layer is Chop's voice core: each method forwards one for one.
impl super::super::pulse::SampleLayer for LaneSampler {
    fn prepare(&mut self, sample_rate: f32, max_block: usize) {
        LaneSampler::prepare(self, sample_rate, max_block);
    }
    fn has(&self, lane: usize) -> bool {
        LaneSampler::has(self, lane)
    }
    fn hit(&mut self, lane: usize, offset: usize, gain: f32, semis: f32, start: f32) {
        LaneSampler::hit(self, lane, offset, gain, semis, start);
    }
    fn choke(&mut self, lane: usize, offset: usize) {
        LaneSampler::choke(self, lane, offset);
    }
    fn render(&mut self, lane: usize, out: &mut [f32]) {
        LaneSampler::render(self, lane, out);
    }
    fn set_lane(&mut self, lane: usize, d: Option<Box<ChopData>>) -> Option<Box<ChopData>> {
        LaneSampler::set_lane(self, lane, d)
    }
}
