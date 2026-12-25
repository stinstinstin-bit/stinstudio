//! Vertex's M2 oscillator modes: **Sample**, **Multisample**, **Granular**, **Spectral**,
//! **Physical**, **Additive** and **Shape**. Each oscillator slot of each voice has one
//! [`ModeState`] (in a pool built in `prepare`), which runs whichever of these modes the slot
//! is set to; a switch between two M2 modes crossfades inside it (20 ms), a switch to or from
//! the M1 modes crossfades against the slot's [`super::oscs::OscUnit`].
//!
//! - **Additive**: up to 256 harmonics, each cut above 0.45 × the rate, drawn from a spectrum
//!   model (saw, square, triangle, organ, comb, formant) shaped by Position (brightness), Warp
//!   (odd/even balance) and the mode controls (tilt, comb/formant place, partial stretch of
//!   the levels). The harmonics come from one Chebyshev recurrence per sample (no drift) and
//!   their levels glide between control steps.
//! - **Spectral**: the same harmonic bank resynthesising the analysed spectra of the
//!   oscillator's wavetable (analysed once, off the audio thread), so the scan position moves
//!   through the table independently of pitch; spectral warps: shift (Warp), smear, noise
//!   (tonal/noise balance) and formant shift (the mode controls). This is pitch-synchronous
//!   resynthesis of tables; resynthesis of free audio (an STFT of a recording) is not built.
//! - **Shape**: seven one-knob models (Position is the knob, Warp a second character):
//!   Chord, Swarm, Vowel, Pluck, Bell, Alias, Organ.
//! - **Physical**: the engine's Resonator voice (`crate::resonator::ResVoice`) as an
//!   oscillator: String, Bar, Plate, Membrane or Tube; Position = strike position, Warp =
//!   brightness, mode controls = decay, structure (inharmonicity), hardness. Up to two
//!   Physical oscillators per voice.
//! - **Granular**: the shared grain engine (`dsp::shared::grain`) reading the oscillator's
//!   table (as one long scan of its frames, played at the note's pitch), the loaded sample or
//!   a factory sample: Position = scan, Warp = pitch spread, mode controls = density, size and
//!   spray; window and direction picks; width = the oscillator's unison width.
//! - **Sample**: one recording (the loaded sample or a code-made factory sample) with start
//!   (Position), slices (count row, choice = control 1), loop start (control 2), loop
//!   crossfade (control 3) and loop mode (off, forward, ping-pong). Playback reuses the
//!   engine's sample voice core ideas (cubic reads, key-relative rate); Chop's voice core
//!   (another suite plugin) is not shared yet.
//! - **Multisample**: an SFZ or StinStudio Instruments bank (`crate::keys::KeysBank`) picked by
//!   key and velocity with round robin; the first matching zone plays with its loop.

use std::sync::{Arc, OnceLock};

use crate::dsp::flush;
use crate::dsp::saturate_tanh;
use crate::dsp::shared::grain::{GrainParams, GrainPool, GrainSource};
use crate::dsp::shared::noise::Rng;
use crate::dsp::shared::osc::{fast_sin, SINE_N};
use crate::dsp::shared::wavetable::{tables as tb, Table};
use crate::keys::KeysBank;
use crate::resonator::{Params as ResParams, ResVoice};

pub mod mode {
    pub const SAMPLE: u8 = 3;
    pub const MULTI: u8 = 4;
    pub const GRANULAR: u8 = 5;
    pub const SPECTRAL: u8 = 6;
    pub const PHYSICAL: u8 = 7;
    pub const ADDITIVE: u8 = 8;
    pub const SHAPE: u8 = 9;
    /// Audio into Vertex (M3): another track's audio, played by the voice.
    pub const INPUT: u8 = 10;
}

/// Whether oscillator mode `m` is one of these (M2) modes.
pub fn is_m2(m: u8) -> bool {
    (mode::SAMPLE..=mode::INPUT).contains(&m)
}

pub const MAX_PARTIALS: usize = 256;
const XFADE_S: f32 = 0.02;
const PLUCK_LEN: usize = 4096;

// ------------------------------------------------------------------ data

/// A code-made factory sample (mono).
pub struct SampleBuf {
    pub name: &'static str,
    pub data: Vec<f32>,
    pub sr: f32,
    /// Root key (MIDI).
    pub root: f32,
}

impl SampleBuf {
    #[inline]
    fn read(&self, pos: f64) -> f32 {
        let n = self.data.len();
        if pos < 0.0 || n < 4 {
            return 0.0;
        }
        let i = pos as usize;
        if i + 2 >= n {
            return 0.0;
        }
        let f = (pos - i as f64) as f32;
        let xm1 = if i > 0 { self.data[i - 1] } else { self.data[0] };
        crate::dsp::shared::delayline::hermite(f, xm1, self.data[i], self.data[i + 1], self.data[i + 2])
    }
}

/// The factory samples: Breath, Vox, Pluck, Metal, Noise sweep (made once, off the audio
/// thread; deterministic).
pub fn factory_samples() -> &'static [SampleBuf] {
    static S: OnceLock<Vec<SampleBuf>> = OnceLock::new();
    S.get_or_init(|| {
        let sr = 48_000.0f32;
        let n = (1.6 * sr) as usize;
        let tau = std::f32::consts::TAU;
        let f0 = crate::synth::mtof(48.0);
        let mut rng = Rng::new(0x5A3B_1E5D);
        // a two-pole resonator, for formants and sweeps
        let reson = |x: &[f32], f: &dyn Fn(usize) -> f32, q: f32| -> Vec<f32> {
            let (mut y1, mut y2) = (0f32, 0f32);
            x.iter()
                .enumerate()
                .map(|(i, &v)| {
                    let w = tau * f(i) / sr;
                    let r = (-w / (2.0 * q)).exp();
                    let a1 = 2.0 * r * w.cos();
                    let a2 = -r * r;
                    let y = (1.0 - r) * v + a1 * y1 + a2 * y2;
                    y2 = y1;
                    y1 = y;
                    y
                })
                .collect()
        };
        let norm = |mut v: Vec<f32>| {
            let pk = v.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-6);
            v.iter_mut().for_each(|x| *x *= 0.8 / pk);
            v
        };
        let env = |i: usize, a: f32, d: f32| -> f32 {
            let t = i as f32 / sr;
            (t / a).min(1.0) * (-(t / d)).exp()
        };
        // Breath: noise through two formants, swelling in and out
        let noise: Vec<f32> = (0..n).map(|_| rng.white()).collect();
        let b1 = reson(&noise, &|_| 700.0, 6.0);
        let b2 = reson(&noise, &|_| 1800.0, 8.0);
        let breath: Vec<f32> =
            (0..n).map(|i| (b1[i] + 0.6 * b2[i]) * (i as f32 / (0.4 * sr)).min(1.0) * ((n - i) as f32 / (0.3 * sr)).min(1.0)).collect();
        // Vox: a glottal saw with vibrato through the vowel "ah"
        let mut ph = 0f32;
        let src: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                ph += f0 * (1.0 + 0.006 * (tau * 5.2 * t).sin() * (t / 0.4).min(1.0)) / sr;
                ph -= ph.floor();
                1.0 - 2.0 * ph
            })
            .collect();
        let v1 = reson(&src, &|_| 730.0, 9.0);
        let v2 = reson(&src, &|_| 1090.0, 11.0);
        let v3 = reson(&src, &|_| 2440.0, 14.0);
        let vox: Vec<f32> = (0..n).map(|i| (v1[i] + 0.5 * v2[i] + 0.25 * v3[i]) * (i as f32 / (0.05 * sr)).min(1.0)).collect();
        // Pluck: a Karplus–Strong string
        let period = (sr / f0) as usize;
        // the string's averaging filter adds half a sample: its real pitch is the root
        let pluck_root = 69.0 + 12.0 * (sr / (period as f32 + 0.5) / 440.0).log2();
        let mut line: Vec<f32> = (0..period).map(|_| rng.white()).collect();
        let mut pluck = Vec::with_capacity(n);
        let mut k = 0;
        for _ in 0..n {
            let a = line[k];
            let b = line[(k + 1) % period];
            let y = 0.996 * 0.5 * (a + b);
            line[k] = y;
            pluck.push(a);
            k = (k + 1) % period;
        }
        // Metal: inharmonic partials, each decaying at its own rate
        let ratios = [1.0f32, 2.76, 5.40, 8.93, 13.34];
        let metal: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                ratios
                    .iter()
                    .enumerate()
                    .map(|(j, r)| (tau * f0 * r * t).sin() * (-(t * (1.0 + j as f32))).exp() / (1.0 + j as f32))
                    .sum::<f32>()
                    * env(i, 0.002, 5.0)
            })
            .collect();
        // Noise sweep: a resonant band rising from 200 Hz to 8 kHz
        let ns = (2.0 * sr) as usize;
        let noise2: Vec<f32> = (0..ns).map(|_| rng.white()).collect();
        let sweep = reson(&noise2, &|i| 200.0 * 40f32.powf(i as f32 / ns as f32), 5.0);
        vec![
            SampleBuf { name: "Breath", data: norm(breath), sr, root: 48.0 },
            SampleBuf { name: "Vox", data: norm(vox), sr, root: 48.0 },
            SampleBuf { name: "Pluck", data: norm(pluck), sr, root: pluck_root },
            SampleBuf { name: "Metal", data: norm(metal), sr, root: 48.0 },
            SampleBuf { name: "Noise sweep", data: norm(sweep), sr, root: 48.0 },
        ]
    })
}

/// Loaded material for the Sample and Multisample modes (built off the audio thread; swapped in
/// through `Vertex::swap_data` as a `Box<VertexSamples>`).
#[derive(Clone, Default)]
pub struct VertexSamples {
    /// The Sample mode's recording (a one-zone bank, `KeysBank::single`).
    pub sample: Option<Arc<KeysBank>>,
    /// The Multisample mode's bank (SFZ or a StinStudio Instruments bank).
    pub multi: Option<Arc<KeysBank>>,
}

/// The factory multisample (used until a bank is loaded): a looped Vox up to B4, Metal above,
/// made from the factory samples.
pub fn factory_multi() -> &'static KeysBank {
    static B: OnceLock<KeysBank> = OnceLock::new();
    B.get_or_init(|| {
        let f = factory_samples();
        let audio = |b: &SampleBuf| {
            let mut v = Vec::with_capacity(b.data.len() * 2);
            for &x in &b.data {
                v.push(x);
                v.push(x);
            }
            crate::sources::Audio::from_stereo(v, b.sr as u32, 1)
        };
        let vox_loop = (0.5 * 48_000.0) as usize;
        let text = format!(
            "<region> sample=vox lokey=0 hikey=71 pitch_keycenter=48 loop_mode=loop_continuous loop_start={vox_loop} loop_end={}\n\
             <region> sample=metal lokey=72 hikey=127 pitch_keycenter=48\n",
            vox_loop + 24_000
        );
        crate::keys::bank_from(&text, vec![("vox", audio(&f[1])), ("metal", audio(&f[3]))]).expect("the factory multisample parses")
    })
}

/// Harmonic magnitudes of every frame of every factory table (Spectral mode), analysed once.
pub fn table_spectra(tables: &[Table]) -> &'static [Vec<[f32; MAX_PARTIALS]>] {
    static S: OnceLock<Vec<Vec<[f32; MAX_PARTIALS]>>> = OnceLock::new();
    S.get_or_init(|| tables.iter().map(analyse_table).collect())
}

/// Harmonic magnitudes of every frame of `t` (off the audio thread).
pub fn analyse_table(t: &Table) -> Vec<[f32; MAX_PARTIALS]> {
    const N: usize = 1024;
    (0..t.frames())
        .map(|f| {
            let mut re: Vec<f32> = (0..N).map(|i| t.read_level(f, 0, i as f32 / N as f32)).collect();
            let mut im = vec![0f32; N];
            fft(&mut re, &mut im);
            let mut m = [0f32; MAX_PARTIALS];
            for (k, v) in m.iter_mut().enumerate() {
                let h = k + 1;
                *v = (re[h] * re[h] + im[h] * im[h]).sqrt() * 2.0 / N as f32;
            }
            m
        })
        .collect()
}

/// In-place radix-2 FFT (length a power of two). Off the audio thread.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for s in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f64).cos() as f32, (ang * k as f64).sin() as f32);
                let (a, b) = (s + k, s + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

// ------------------------------------------------------------------ control

/// An M2 oscillator's settings at a control step (from the voice).
#[derive(Clone, Copy, Debug, Default)]
pub struct ModeSet {
    pub mode: u8,
    /// Position and Warp amount (0..1), mode controls 1–3 (0..1).
    pub pos: f32,
    pub warp: f32,
    pub m: [f32; 3],
    pub shape: u8,
    pub phys: u8,
    pub spec: u8,
    pub source: u8,
    pub looping: u8,
    pub slices: u8,
    pub window: u8,
    pub dir: u8,
    /// The table (Wavetable mode's choice), for Granular and Spectral.
    pub table: u8,
    /// Unison width (0..1), for grain spread and the Swarm and Chord models.
    pub width: f32,
    /// Samples to the next control step.
    pub len: u32,
    /// Counts control steps (a change tells the state to take the new targets).
    pub step: u32,
}

/// What an M2 oscillator reads per sample that it does not own.
pub struct ModeEnv<'a> {
    pub tables: &'a [Table],
    pub sine: &'a [f32; SINE_N + 1],
    pub sr: f32,
    pub samples: &'a VertexSamples,
    pub factory: &'a [SampleBuf],
    pub spectra: &'a [Vec<[f32; MAX_PARTIALS]>],
    /// The bank Multisample plays until one is loaded.
    pub multi_fallback: Option<&'a KeysBank>,
    /// The user tables and their spectra (choices after the factory tables).
    pub user: &'a [Table],
    pub user_spectra: &'a [Vec<[f32; MAX_PARTIALS]>],
    /// The note: key, velocity, held, its count (a change = a new note), a seed.
    pub key: u8,
    pub vel: f32,
    pub held: bool,
    pub note: u32,
    pub seed: u32,
    /// Input mode: this sample of the audio input (after the Input gain row).
    pub input: [f32; 2],
}

// ------------------------------------------------------------------ state

#[derive(Clone, Copy)]
struct Bank {
    a0: [f32; MAX_PARTIALS],
    a1: [f32; MAX_PARTIALS],
    n: usize,
    t: f32,
    dt: f32,
    p: f32,
    noise: f32,
    tone: f32,
    rng: u32,
}

impl Default for Bank {
    fn default() -> Self {
        Bank { a0: [0.0; MAX_PARTIALS], a1: [0.0; MAX_PARTIALS], n: 0, t: 1.0, dt: 0.0, p: 0.0, noise: 0.0, tone: 0.0, rng: 1 }
    }
}

#[derive(Clone, Copy)]
struct ShapeSt {
    ph: [f32; 9],
    sv: [[f32; 2]; 3],
    line: [f32; PLUCK_LEN],
    w: usize,
    lp: f32,
    hold: f32,
    hold_t: f32,
    model: u8,
    prev_model: u8,
    xf: f32,
    env: f32,
}

impl Default for ShapeSt {
    fn default() -> Self {
        ShapeSt {
            ph: [0.0; 9],
            sv: [[0.0; 2]; 3],
            line: [0.0; PLUCK_LEN],
            w: 0,
            lp: 0.0,
            hold: 0.0,
            hold_t: 0.0,
            model: 0,
            prev_model: 0,
            xf: 1.0,
            env: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Play {
    pos: f64,
    dir: f64,
    done: bool,
    /// Multisample: the zone playing, its gain and pitch offset (semitones).
    zone: Option<u16>,
    gain: f32,
    semis: f32,
    rr: u32,
}

/// One oscillator slot's M2 state.
#[derive(Clone)]
pub struct ModeState {
    cur: u8,
    prev: u8,
    xf: f32,
    seen_note: u32,
    seen_step: u32,
    was_held: bool,
    set: ModeSet,
    bank: Bank,
    shape: ShapeSt,
    grains: GrainPool,
    play: Play,
    res_on: bool,
}

impl Default for ModeState {
    fn default() -> Self {
        ModeState {
            cur: 0,
            prev: 0,
            xf: 1.0,
            seen_note: u32::MAX,
            seen_step: u32::MAX,
            was_held: false,
            set: ModeSet::default(),
            bank: Bank::default(),
            shape: ShapeSt::default(),
            grains: GrainPool::default(),
            play: Play::default(),
            res_on: false,
        }
    }
}

#[inline]
fn hz_of(inc: f32, sr: f32) -> f32 {
    inc * sr
}

/// The additive spectrum model's harmonic levels into `a` (`n` harmonics below Nyquist).
fn additive_levels(s: &ModeSet, n: usize, a: &mut [f32; MAX_PARTIALS]) {
    let kc = 1.0 + 255.0 * s.pos * s.pos;
    let tilt = (s.m[0] - 0.5) * 2.0;
    let place = s.m[1];
    let mut sum = 0.0;
    for (i, v) in a.iter_mut().enumerate() {
        if i >= n {
            *v = 0.0;
            continue;
        }
        let k = (i + 1) as f32;
        let odd = (i + 1) % 2 == 1;
        let mut x = match s.spec {
            1 => {
                if odd {
                    1.0 / k
                } else {
                    0.0
                }
            }
            2 => {
                if odd {
                    let sgn = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
                    sgn / (k * k)
                } else {
                    0.0
                }
            }
            3 => match i + 1 {
                1 => 1.0,
                2 => 0.8,
                3 => 0.7,
                4 => 0.55,
                6 => 0.45,
                8 => 0.4,
                10 => 0.25,
                12 => 0.2,
                16 => 0.15,
                _ => 0.0,
            },
            4 => (std::f32::consts::PI * k * (0.05 + 0.45 * place)).cos().abs() / k.powf(0.7),
            5 => {
                let c = 2.0 + 38.0 * place;
                let d = (k - c) / (1.0 + 0.25 * c);
                (-0.5 * d * d).exp() / k.sqrt() + 0.3 / k
            }
            _ => 1.0 / k,
        };
        x /= 1.0 + (k / kc).powi(4);
        if !odd {
            x *= 1.0 - s.warp;
        }
        x *= k.powf(tilt);
        *v = x;
        sum += x * x;
    }
    let g = if sum > 0.0 { 0.8 / sum.sqrt() } else { 0.0 };
    for v in a.iter_mut().take(n) {
        *v *= g;
    }
}

/// The Spectral mode's harmonic levels: the table's spectrum at the scan position, shifted
/// (Warp), smeared (control 1) and formant-shifted (control 3).
fn spectral_levels(s: &ModeSet, n: usize, env: &ModeEnv, a: &mut [f32; MAX_PARTIALS]) {
    let i = s.table as usize;
    let nf = crate::dsp::shared::wavetable::FACTORY_NAMES.len().min(env.spectra.len());
    let frames = if i < nf { env.spectra.get(i) } else { env.user_spectra.get(i - nf).or_else(|| env.spectra.get(nf - 1)) };
    let Some(frames) = frames.filter(|f| !f.is_empty()) else {
        *a = [0.0; MAX_PARTIALS];
        return;
    };
    let last = (frames.len().max(1) - 1) as f32;
    let fp = s.pos.clamp(0.0, 1.0) * last;
    let f0 = fp as usize;
    let f1 = (f0 + 1).min(frames.len() - 1);
    let fr = fp - f0 as f32;
    let shift = (s.warp * 24.0) as i32;
    let smear = (s.m[0] * 6.0) as i32;
    let formant = 2f32.powf((s.m[2] - 0.2) * 2.5);
    let mut sum = 0.0;
    for i in 0..MAX_PARTIALS {
        if i >= n {
            a[i] = 0.0;
            continue;
        }
        // formant shift reads the source spectrum at a scaled harmonic, then the shift moves it
        let src_k = ((i as f32 + 1.0) / formant - 1.0) as i32 - shift;
        let mut acc = 0.0;
        let mut cnt = 0.0;
        for d in -smear..=smear {
            let k = src_k + d;
            if (0..MAX_PARTIALS as i32).contains(&k) {
                let k = k as usize;
                acc += frames[f0][k] + (frames[f1][k] - frames[f0][k]) * fr;
                cnt += 1.0;
            }
        }
        let x = if cnt > 0.0 { acc / cnt } else { 0.0 };
        a[i] = x;
        sum += x * x;
    }
    let g = if sum > 0.0 { 0.8 / sum.sqrt() } else { 0.0 };
    for v in a.iter_mut().take(n) {
        *v *= g;
    }
}

/// A wavetable's frames as one long grain source (one frame = 2048 samples = one cycle).
struct TableSrc<'a>(&'a Table);

impl GrainSource for TableSrc<'_> {
    fn len(&self) -> f64 {
        self.0.frames() as f64 * 2048.0
    }
    #[inline]
    fn read(&self, pos: f64, inc: f32) -> f32 {
        let f = (pos / 2048.0) as usize;
        let ph = ((pos / 2048.0).fract()) as f32;
        self.0.read(f.min(self.0.frames() - 1), Table::levels_for(inc / 2048.0), ph)
    }
}

struct BufSrc<'a>(&'a SampleBuf);

impl GrainSource for BufSrc<'_> {
    fn len(&self) -> f64 {
        self.0.data.len() as f64
    }
    #[inline]
    fn read(&self, pos: f64, _inc: f32) -> f32 {
        self.0.read(pos)
    }
}

struct PcmSrc<'a>(&'a crate::keys::Pcm);

impl GrainSource for PcmSrc<'_> {
    fn len(&self) -> f64 {
        self.0.frames as f64
    }
    #[inline]
    fn read(&self, pos: f64, _inc: f32) -> f32 {
        self.0.sample(pos).0
    }
}

impl ModeState {
    /// A new note in this slot (Physical's resonator restarts with it).
    fn trigger(&mut self, env: &ModeEnv, phys: Option<&mut ResVoice>) {
        self.grains.reset(env.seed);
        self.play = Play { dir: 1.0, rr: self.play.rr.wrapping_add(1), ..Play::default() };
        self.bank.p = 0.0;
        self.bank.rng = env.seed | 1;
        let sh = &mut self.shape;
        sh.ph = [0.0; 9];
        sh.sv = [[0.0; 2]; 3];
        sh.env = 1.0;
        sh.hold = 0.0;
        // pluck: a burst of noise into the line
        let mut r = Rng::new(env.seed | 1);
        for v in sh.line.iter_mut() {
            *v = r.white();
        }
        sh.w = 0;
        sh.lp = 0.0;
        if let Some(rv) = phys {
            rv.note_on(env.key, env.vel.max(0.05), &res_params(&self.set, env.sr), env.seed);
            self.res_on = true;
        }
        // multisample: the zone for this key and velocity
        if let Some(bank) = env.samples.multi.as_deref().or(env.multi_fallback) {
            let mut hit = None;
            let rand = (env.seed >> 8) as f32 / (1u32 << 24) as f32;
            bank.pick(crate::sfz::Trigger::Attack, env.key, env.vel, self.play.rr, rand, None, 1.0, 0.0, |h| {
                if hit.is_none() {
                    hit = Some(h);
                }
            });
            if let Some(h) = hit {
                self.play.zone = Some(h.zone);
                self.play.gain = h.gain;
                self.play.semis = h.semis;
                if let Some(z) = bank.zone(h.zone) {
                    self.play.pos = z.offset;
                }
            }
        }
    }

    /// One output sample (left, right, raw mono) of mode `m`, at base increment `inc` (cycles
    /// per sample of the note) and its ramps `pos` (0..1), `warp` (0..1).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn render(&mut self, m: u8, inc: f32, env: &ModeEnv, phys: &mut Option<&mut ResVoice>) -> (f32, f32) {
        let sr = env.sr;
        let s = self.set;
        match m {
            mode::ADDITIVE | mode::SPECTRAL => {
                let b = &mut self.bank;
                b.p += inc;
                b.p -= b.p.floor();
                let sn = fast_sin(env.sine, b.p);
                let c2 = 2.0 * fast_sin(env.sine, b.p + 0.25);
                let t = b.t;
                let (mut s1, mut s0) = (sn, 0.0f32);
                let mut y = 0.0;
                for k in 0..b.n {
                    let a = b.a0[k] + (b.a1[k] - b.a0[k]) * t;
                    y += a * s1;
                    let s2 = c2 * s1 - s0;
                    s0 = s1;
                    s1 = s2;
                }
                b.t = (b.t + b.dt).min(1.0);
                if m == mode::SPECTRAL && b.noise > 0.0 {
                    // the noise part: noise shaped by a one-pole near the spectrum's centre
                    let mut x = b.rng;
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    b.rng = x;
                    let w = (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
                    b.tone = flush(b.tone + (w - b.tone) * 0.3);
                    y = y * (1.0 - b.noise) + b.tone * b.noise * 0.6;
                }
                (y, y)
            }
            mode::SHAPE => {
                let model = self.shape.model;
                let mut y = shape_tick(&mut self.shape, model, inc, &s, env);
                if self.shape.xf < 1.0 {
                    let pm = self.shape.prev_model;
                    let o = shape_tick(&mut self.shape, pm, inc, &s, env);
                    self.shape.xf = (self.shape.xf + 1.0 / (XFADE_S * sr)).min(1.0);
                    y = o + (y - o) * self.shape.xf;
                }
                (y, y)
            }
            mode::INPUT => {
                // the input, gated and shaped by the voice: Position rings it with a sine at
                // the note's pitch (from the plain input to fully tonal), Warp drives it,
                // mode control 1 sets its width (mono to as it came)
                let b = &mut self.bank;
                b.p += inc;
                b.p -= b.p.floor();
                let sn = fast_sin(env.sine, b.p);
                let k = s.pos.clamp(0.0, 1.0);
                let ring = (1.0 - k) + k * 2.0 * sn;
                let w = s.m[0].clamp(0.0, 1.0);
                let (il, ir) = (env.input[0], env.input[1]);
                let mid = 0.5 * (il + ir);
                let side = 0.5 * (il - ir) * w;
                let drive = 1.0 + 15.0 * s.warp.clamp(0.0, 1.0);
                let norm = 1.0 / saturate_tanh(drive).max(1e-3);
                let sh = |x: f32| if drive > 1.0001 { saturate_tanh(x * drive) * norm } else { x };
                (sh((mid + side) * ring), sh((mid - side) * ring))
            }
            mode::PHYSICAL => match phys.as_deref_mut() {
                Some(rv) if self.res_on => {
                    let bend = hz_of(inc, sr) / crate::synth::mtof(env.key as f32);
                    let y = rv.sample(&res_params(&s, sr), bend);
                    (y, y)
                }
                _ => (0.0, 0.0),
            },
            mode::GRANULAR => {
                let f = hz_of(inc, sr);
                let mut gp = GrainParams {
                    density: 4.0 * 64f32.powf(s.m[0]),
                    size: (0.005 * 100f32.powf(s.m[1])) * sr,
                    position: s.pos,
                    spray: s.m[2],
                    speed: 1.0,
                    pitch_spread: s.warp * 12.0,
                    width: s.width,
                    window: s.window,
                    dir: s.dir,
                    max: 128,
                    sr,
                };
                match s.source {
                    0 => {
                        let tab = super::oscs::pick_table(env.tables, env.user, s.table);
                        gp.speed = f * 2048.0 / sr;
                        self.grains.tick(&gp, &TableSrc(tab))
                    }
                    1 => match env.samples.sample.as_deref().and_then(|b| b.zone(0).map(|z| (b, z))) {
                        Some((b, z)) => {
                            let pcm = b.pcm(z);
                            gp.speed = f / crate::synth::mtof(z.keycenter) * pcm.sr as f32 / sr;
                            self.grains.tick(&gp, &PcmSrc(pcm))
                        }
                        None => (0.0, 0.0),
                    },
                    k => {
                        let buf = &env.factory[((k - 2) as usize).min(env.factory.len() - 1)];
                        gp.speed = f / crate::synth::mtof(buf.root) * buf.sr / sr;
                        self.grains.tick(&gp, &BufSrc(buf))
                    }
                }
            }
            mode::SAMPLE => {
                let y = self.sample_tick(inc, env);
                (y, y)
            }
            _ => {
                // multisample
                let Some(bank) = env.samples.multi.as_deref().or(env.multi_fallback) else { return (0.0, 0.0) };
                let Some(z) = self.play.zone.and_then(|zi| bank.zone(zi)) else { return (0.0, 0.0) };
                if self.play.done {
                    return (0.0, 0.0);
                }
                let pcm = bank.pcm(z);
                let (l, r) = pcm.sample(self.play.pos);
                let pitch = 12.0 * (hz_of(inc, sr) / crate::synth::mtof(env.key as f32)).log2();
                let rate = ((self.play.semis + pitch) / 12.0).exp2() as f64 * pcm.sr as f64 / sr as f64;
                self.play.pos += rate;
                let looped = z.loop_len > 0.0 && matches!(z.loop_mode, crate::sfz::LoopMode::Continuous | crate::sfz::LoopMode::Sustain);
                if looped && self.play.pos >= z.loop_start + z.loop_len && (env.held || z.loop_mode == crate::sfz::LoopMode::Continuous) {
                    self.play.pos -= z.loop_len;
                } else if self.play.pos >= z.end.min(pcm.frames as f64) {
                    self.play.done = true;
                }
                (l * self.play.gain, r * self.play.gain)
            }
        }
    }

    /// The Sample mode: start, slices, loop start, loop crossfade, loop mode.
    #[inline]
    fn sample_tick(&mut self, inc: f32, env: &ModeEnv) -> f32 {
        let s = self.set;
        let sr = env.sr;
        // the source: the loaded recording or a factory sample (the table choice has none)
        let (len, root, ssr) = match s.source {
            1 => match env.samples.sample.as_deref().and_then(|b| b.zone(0).map(|z| (b, z))) {
                Some((b, z)) => (b.pcm(z).frames as f64, z.keycenter, b.pcm(z).sr as f32),
                None => return 0.0,
            },
            0 => {
                let b = &env.factory[0];
                (b.data.len() as f64, b.root, b.sr)
            }
            k => {
                let b = &env.factory[((k - 2) as usize).min(env.factory.len() - 1)];
                (b.data.len() as f64, b.root, b.sr)
            }
        };
        let read = |pos: f64| -> f32 {
            match s.source {
                1 => env.samples.sample.as_deref().and_then(|b| b.zone(0).map(|z| b.pcm(z).sample(pos).0)).unwrap_or(0.0),
                0 => env.factory[0].read(pos),
                k => env.factory[((k - 2) as usize).min(env.factory.len() - 1)].read(pos),
            }
        };
        let n = (s.slices.max(1)) as f64;
        let slice = ((s.m[0] as f64 * n).floor()).min(n - 1.0);
        let r0 = len * slice / n;
        let r1 = len * (slice + 1.0) / n - 3.0;
        let start = r0 + (r1 - r0) * s.pos as f64;
        let ls = start + (r1 - start) * s.m[1] as f64 * 0.95;
        let p = &mut self.play;
        if p.pos == 0.0 && p.dir == 1.0 && !p.done {
            p.pos = start.max(0.0);
        }
        if p.done {
            return 0.0;
        }
        let rate = (hz_of(inc, sr) / crate::synth::mtof(root)) as f64 * ssr as f64 / sr as f64;
        let mut y = read(p.pos);
        let loop_len = (r1 - ls).max(4.0);
        let xf = s.m[2] as f64 * loop_len * 0.5;
        match s.looping {
            1 => {
                // forward loop with a crossfade into the loop start
                if xf > 1.0 && p.pos > r1 - xf {
                    let t = ((p.pos - (r1 - xf)) / xf) as f32;
                    y = y * (1.0 - t) + read(p.pos - loop_len) * t;
                }
                p.pos += rate;
                if p.pos >= r1 {
                    p.pos -= loop_len;
                }
            }
            2 => {
                p.pos += rate * p.dir;
                if p.pos >= r1 {
                    p.pos = r1 - (p.pos - r1);
                    p.dir = -1.0;
                } else if p.pos <= ls && p.dir < 0.0 {
                    p.pos = ls + (ls - p.pos);
                    p.dir = 1.0;
                }
            }
            _ => {
                p.pos += rate;
                if p.pos >= r1 {
                    p.done = true;
                }
            }
        }
        y
    }

    /// One sample of this slot: crossfades between M2 modes; takes a control step's targets
    /// when the step count moves on. Returns (left, right, raw) before the slot's level/pan.
    #[inline]
    pub fn tick(&mut self, set: &ModeSet, inc: f32, env: &ModeEnv, mut phys: Option<&mut ResVoice>) -> (f32, f32, f32) {
        if self.seen_note != env.note {
            self.seen_note = env.note;
            self.set = *set;
            self.cur = set.mode;
            self.xf = 1.0;
            self.seen_step = u32::MAX;
            self.trigger(env, phys.as_deref_mut());
        }
        if env.held != self.was_held {
            if !env.held {
                if let Some(rv) = phys.as_deref_mut() {
                    rv.release();
                }
            }
            self.was_held = env.held;
        }
        if set.mode != self.cur && is_m2(set.mode) {
            self.prev = self.cur;
            self.cur = set.mode;
            self.xf = 0.0;
            if set.mode == mode::PHYSICAL && !self.res_on {
                if let Some(rv) = phys.as_deref_mut() {
                    rv.note_on(env.key, env.vel.max(0.05), &res_params(set, env.sr), env.seed);
                    self.res_on = true;
                }
            }
        }
        if set.step != self.seen_step {
            self.seen_step = set.step;
            if set.shape != self.shape.model {
                self.shape.prev_model = self.shape.model;
                self.shape.model = set.shape;
                self.shape.xf = 0.0;
            }
            self.set = *set;
            // harmonic levels for the bank: glide from where they are to the new targets
            if matches!(set.mode, mode::ADDITIVE | mode::SPECTRAL) || matches!(self.prev, mode::ADDITIVE | mode::SPECTRAL) {
                let b = &mut self.bank;
                let t = b.t;
                for k in 0..MAX_PARTIALS {
                    b.a0[k] += (b.a1[k] - b.a0[k]) * t;
                }
                let n = ((0.45 / inc.max(1e-6)) as usize).clamp(1, MAX_PARTIALS);
                let mut a = [0f32; MAX_PARTIALS];
                if set.mode == mode::SPECTRAL {
                    spectral_levels(set, n, env, &mut a);
                    b.noise = set.m[1];
                } else {
                    additive_levels(set, n, &mut a);
                }
                b.a1 = a;
                // the bank runs as far as either level set reaches
                let top = |x: &[f32; MAX_PARTIALS]| x.iter().rposition(|v| v.abs() > 1e-5).map_or(0, |i| i + 1);
                b.n = top(&b.a0).max(top(&b.a1)).min(n);
                b.t = 0.0;
                b.dt = 1.0 / set.len.max(1) as f32;
            }
        }
        let cur = self.cur;
        let (mut l, mut r) = if is_m2(cur) { self.render(cur, inc, env, &mut phys) } else { (0.0, 0.0) };
        if self.xf < 1.0 {
            let pm = self.prev;
            let (a, b) = if is_m2(pm) && pm != cur { self.render(pm, inc, env, &mut phys) } else { (0.0, 0.0) };
            self.xf = (self.xf + 1.0 / (XFADE_S * env.sr)).min(1.0);
            let x = self.xf;
            l = a + (l - a) * x;
            r = b + (r - b) * x;
        }
        (flush(l), flush(r), 0.5 * (l + r))
    }
}

/// The Physical mode's settings as the Resonator's parameters.
fn res_params(s: &ModeSet, _sr: f32) -> ResParams {
    // (material, structure, exciter) per model: String, Bar (wood), Plate (metal), Membrane,
    // Tube (a bowed string's sustained tone)
    let (material, structure, exciter) = match s.phys {
        1 => (0.25, 0.1, 0u8),
        2 => (0.75, 0.55, 0),
        3 => (1.0, 0.3, 0),
        4 => (0.0, 0.05, 2),
        _ => (0.0, 0.0, 1),
    };
    ResParams {
        exciter,
        hardness: s.m[2].clamp(0.0, 1.0),
        material,
        structure: (structure + (s.m[1] - 0.5) * 0.8).clamp(0.0, 1.0),
        position: s.pos.clamp(0.0, 1.0),
        brightness: s.warp.clamp(0.0, 1.0),
        decay: 0.1 * 80f32.powf(s.m[0].clamp(0.0, 1.0)),
        life: 0.0,
        ensemble: 0.0,
        space: 0.0,
        motion: 0.0,
        ..ResParams::default()
    }
}

/// One sample of a Shape model at increment `inc`.
#[inline]
fn shape_tick(st: &mut ShapeSt, model: u8, inc: f32, s: &ModeSet, env: &ModeEnv) -> f32 {
    let k = s.pos.clamp(0.0, 1.0);
    let w = s.warp.clamp(0.0, 1.0);
    let saw = |t: &[Table], ph: f32, inc: f32| t[tb::SAW].read(0, Table::levels_for(inc), ph);
    match model {
        0 => {
            // Chord: four saws; the knob walks minor 7 → major 7 → sus → fifths stack
            const SETS: [[f32; 4]; 4] = [[0.0, 3.0, 7.0, 10.0], [0.0, 4.0, 7.0, 11.0], [0.0, 5.0, 7.0, 12.0], [0.0, 7.0, 12.0, 19.0]];
            let pos = k * 3.0;
            let i0 = (pos as usize).min(2);
            let f = pos - i0 as f32;
            let mut y = 0.0;
            for v in 0..4 {
                let semis = SETS[i0][v] + (SETS[i0 + 1][v] - SETS[i0][v]) * f + (v as f32 - 1.5) * w * 0.15;
                let di = inc * (semis / 12.0).exp2();
                st.ph[v] = (st.ph[v] + di).fract();
                y += saw(env.tables, st.ph[v], di);
            }
            y * 0.45
        }
        1 => {
            // Swarm: seven saws spread up to ±50 cents by the knob
            const OFF: [f32; 7] = [0.0, -1.0, 1.0, -0.66, 0.66, -0.33, 0.33];
            let mut y = 0.0;
            for v in 0..7 {
                let di = inc * (OFF[v] * k * 0.5 / 12.0).exp2();
                st.ph[v] = (st.ph[v] + di).fract();
                y += saw(env.tables, st.ph[v] + v as f32 * 0.137, di);
            }
            y * 0.35
        }
        2 => {
            // Vowel: a saw through three formants walking A–E–I–O–U
            st.ph[0] = (st.ph[0] + inc).fract();
            let x = saw(env.tables, st.ph[0], inc);
            const F: [[f32; 3]; 5] =
                [[730.0, 1090.0, 2440.0], [530.0, 1840.0, 2480.0], [270.0, 2290.0, 3010.0], [570.0, 840.0, 2410.0], [300.0, 870.0, 2240.0]];
            let pos = k * 4.0;
            let i0 = (pos as usize).min(3);
            let f = pos - i0 as f32;
            let mut y = 0.0;
            for (j, amp) in [1.0f32, 0.6, 0.3].iter().enumerate() {
                let hz = F[i0][j] + (F[i0 + 1][j] - F[i0][j]) * f;
                let g = (std::f32::consts::PI * hz.min(0.45 * env.sr) / env.sr).tan();
                let q = 0.12 - 0.09 * w;
                let sv = &mut st.sv[j];
                // trapezoidal SVF band pass
                let a1 = 1.0 / (1.0 + g * (g + q));
                let v3 = x - sv[1];
                let v1 = a1 * sv[0] + g * a1 * v3;
                let v2 = sv[1] + g * v1;
                sv[0] = flush(2.0 * v1 - sv[0]);
                sv[1] = flush(2.0 * v2 - sv[1]);
                y += v1 * q * amp * 4.0;
            }
            y
        }
        3 => {
            // Pluck: a Karplus–Strong string; the knob damps it, Warp sets the decay
            let period = (1.0 / inc.max(1e-5)).clamp(2.0, (PLUCK_LEN - 2) as f32);
            let d = period - 0.5;
            let i = d as usize;
            let fr = d - i as f32;
            let a = st.line[(st.w + PLUCK_LEN - i) % PLUCK_LEN];
            let b = st.line[(st.w + PLUCK_LEN - i - 1) % PLUCK_LEN];
            let z = a + (b - a) * fr;
            let damp = 0.2 + 0.8 * (1.0 - k);
            st.lp = flush(st.lp + (z - st.lp) * damp);
            let fb = 0.985 + 0.0149 * w;
            st.w = (st.w + 1) % PLUCK_LEN;
            st.line[st.w] = flush(st.lp * fb);
            z * 0.8
        }
        4 => {
            // Bell: two-operator FM, the knob is the index, Warp the (inharmonic) ratio
            let ratio = 1.4 + 2.1 * w;
            st.ph[0] = (st.ph[0] + inc).fract();
            st.ph[1] = (st.ph[1] + inc * ratio).fract();
            let m = fast_sin(env.sine, st.ph[1]) * k * 3.0;
            fast_sin(env.sine, st.ph[0] + m) * 0.8
        }
        5 => {
            // Alias: a raw (aliasing) saw, sample-rate reduced by the knob, bit-crushed by Warp
            st.ph[0] = (st.ph[0] + inc).fract();
            let raw = 1.0 - 2.0 * st.ph[0];
            let hold = 1.0 + 31.0 * k * k;
            st.hold_t += 1.0;
            if st.hold_t >= hold {
                st.hold_t -= hold;
                let q = 2f32.powf(12.0 - 10.0 * w);
                st.hold = (raw * q).round() / q;
            }
            st.hold * 0.7
        }
        _ => {
            // Organ: nine drawbars; the knob walks from a flute to full registration
            const RATIO: [f32; 9] = [0.5, 1.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0];
            const A: [[f32; 9]; 3] = [
                [0.6, 0.0, 1.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0],
                [0.8, 0.5, 1.0, 0.8, 0.5, 0.4, 0.0, 0.2, 0.0],
                [1.0, 0.8, 1.0, 1.0, 0.8, 0.8, 0.6, 0.7, 0.7],
            ];
            let pos = k * 2.0;
            let i0 = (pos as usize).min(1);
            let f = pos - i0 as f32;
            let mut y = 0.0;
            for j in 0..9 {
                let di = inc * RATIO[j];
                st.ph[j] = (st.ph[j] + di).fract();
                if di < 0.45 {
                    let a = A[i0][j] + (A[i0 + 1][j] - A[i0][j]) * f;
                    y += a * fast_sin(env.sine, st.ph[j]);
                }
            }
            // Warp: the key click at the note's start
            if st.env > 0.0 {
                st.env = (st.env - 1.0 / (0.004 * env.sr)).max(0.0);
                y += w * st.env * saturate_tanh(y * 3.0);
            }
            y * 0.25
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::shared::osc::sine_table;
    use crate::dsp::shared::wavetable::factory;

    fn env<'a>(t: &'a [Table], smp: &'a VertexSamples, note: u32) -> ModeEnv<'a> {
        ModeEnv {
            tables: t,
            sine: sine_table(),
            sr: 48_000.0,
            samples: smp,
            factory: factory_samples(),
            spectra: table_spectra(t),
            multi_fallback: Some(factory_multi()),
            user: &[],
            user_spectra: &[],
            key: 60,
            vel: 0.8,
            held: true,
            note,
            seed: 99,
            input: [0.25, -0.25],
        }
    }

    #[test]
    fn additive_harmonics_stop_below_nyquist_and_track_pitch() {
        let t = factory();
        let smp = VertexSamples::default();
        let e = env(t, &smp, 1);
        let mut st = ModeState::default();
        let hz = 1000.0;
        let inc = hz / 48_000.0;
        let set = ModeSet { mode: mode::ADDITIVE, pos: 1.0, warp: 0.0, m: [0.5, 0.5, 0.2], len: 32, step: 1, ..Default::default() };
        let mut out = vec![];
        for i in 0..48_000 {
            let s = ModeSet { step: 1 + (i / 32) as u32, ..set };
            out.push(st.tick(&s, inc, &e, None).0);
        }
        // 21 harmonics of 1 kHz fit under 0.45·48 kHz; none past it
        assert!(st.bank.n <= 21, "{}", st.bank.n);
        let snr = super::super::oscs::tests::alias_snr(&out[4800..], hz, 48_000.0);
        assert!(snr > 60.0, "additive alias SNR {snr}");
    }

    #[test]
    fn every_m2_mode_and_model_renders_finite_and_bounded() {
        let t = factory();
        let smp = VertexSamples::default();
        let mut res = ResVoice::new(48_000.0);
        for m in mode::SAMPLE..=mode::INPUT {
            for sub in 0..7u8 {
                let mut st = ModeState::default();
                let e = env(t, &smp, 1);
                let mut pk = 0f32;
                for i in 0..24_000 {
                    let s = ModeSet {
                        mode: m,
                        pos: 0.7,
                        warp: 0.6,
                        m: [0.6, 0.5, 0.3],
                        shape: sub,
                        phys: sub % 5,
                        spec: sub % 6,
                        source: sub,
                        looping: sub % 3,
                        slices: 1 + sub,
                        window: sub % 5,
                        dir: sub % 3,
                        width: 0.5,
                        len: 32,
                        step: (i / 32) as u32,
                        ..Default::default()
                    };
                    let (l, r, _) = st.tick(&s, 220.0 / 48_000.0, &e, if m == mode::PHYSICAL { Some(&mut res) } else { None });
                    assert!(l.is_finite() && r.is_finite(), "mode {m} sub {sub}");
                    pk = pk.max(l.abs()).max(r.abs());
                }
                assert!(pk < 4.0, "mode {m} sub {sub}: {pk}");
                // something sounds (Multisample needs a bank; Sample's loaded slot needs one)
                let silent_ok = (m == mode::SAMPLE && sub == 1) || (m == mode::GRANULAR && sub == 1);
                assert!(silent_ok || pk > 0.01, "mode {m} sub {sub} silent");
            }
        }
    }
}
