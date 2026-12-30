//! Input jitter buffer: turns input packets that arrive on their own schedule (and, with a
//! separate input device, on their own clock) into a time-aligned stream for the output
//! callback.
//!
//! Before: the output callback took whatever input had arrived and padded the rest of the
//! callback with zeros, and dropped frames once more than two callbacks piled up. With
//! 480-frame WASAPI input periods against 512-frame output callbacks the ring ran nearly
//! empty, so a packet arriving a moment late put ~477 zeros into the take several times a
//! second (heard as clicks), and the next pile-up dropped audio.
//!
//! Now:
//! - **Prefill**: nothing is consumed until the ring holds a target backlog (two input
//!   periods + half a callback + a jitter margin). The output never waits mid-stream for a
//!   packet that is merely late.
//! - **Drift steering**: the backlog is kept at the target by reading the input slightly
//!   faster or slower (±0.1 % at most) through a 32-tap windowed-sinc interpolator. At a
//!   step of exactly 1 the interpolator is an exact copy, so a device sharing the output's
//!   clock passes through untouched. Different nominal rates use a fixed conversion ratio
//!   with a band-limited table, while a separate device's clock (±hundreds of ppm) is
//!   followed smoothly, never by dropping or repeating samples.
//! - **Real stalls** (the input stops delivering): the last sample fades to silence over
//!   2 ms, the buffer refills (with a larger margin) and the input fades back in. Overflow
//!   (the output stalled): fade out, skip to the target, fade in. Both are counted in the
//!   audio status (`inputUnderruns`, `inputOverruns`) and never produce a hard jump.
//! - **Driver discontinuities** carry a frame position. Missing frames retain their
//!   place in the take, with fades inside the gap. If the output already went quiet,
//!   it resumes at the position that would have played without the interruption.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;

const TAPS: usize = 32;
/// Tap index of the frame the read position falls on (taps cover `-15 ..= +16`).
const CENTRE: usize = 15;
const PHASES: usize = 256;
const HIST: usize = 64;
/// Steering gain: backlog error (frames, smoothed) → step correction. 20 frames of error
/// ↔ 200 ppm; with the 0.5 s backlog smoothing the loop settles in ~2 s, critically damped.
const KP: f64 = 1e-5;
/// Callbacks after (re)priming before steering starts: the backlog it settled at becomes
/// the reference, so a device on the output's clock is never resampled.
const SETTLE: u32 = 50;
const MAX_CORR: f64 = 1e-3;

/// What one captured frame holds: one channel, or all of a device's.
pub(crate) trait Frame: Copy + Send + 'static {
    const ZERO: Self;
    fn scale(self, k: f32) -> Self;
    fn plus(self, o: Self) -> Self;
}

impl Frame for f32 {
    const ZERO: f32 = 0.0;
    fn scale(self, k: f32) -> f32 {
        self * k
    }
    fn plus(self, o: f32) -> f32 {
        self + o
    }
}

/// Every channel of the device, up to the engine's most.
pub(crate) type Wide = [f32; wave_engine::rt::INPUTS];

impl Frame for Wide {
    const ZERO: Wide = [0.0; wave_engine::rt::INPUTS];
    #[inline]
    fn scale(mut self, k: f32) -> Wide {
        self.iter_mut().for_each(|v| *v *= k);
        self
    }
    #[inline]
    fn plus(mut self, o: Wide) -> Wide {
        self.iter_mut().zip(o).for_each(|(a, b)| *a += b);
        self
    }
}

#[derive(Clone, Copy)]
pub(crate) struct CaptureFrame<S = f32> {
    pub index: u64,
    pub sample: S,
}

/// Conceal a gap using only missing frames, leaving the captured samples intact.
struct Gap<S> {
    start: u64,
    from: S,
}

impl<S: Frame> Gap<S> {
    fn sample(&self, index: u64, next: CaptureFrame<S>, fade: u32) -> S {
        let offset = index - self.start + 1;
        let length = next.index - self.start;
        let fade = u64::from(fade);
        if length < 2 * fade {
            let mix = offset as f32 / (length + 1) as f32;
            return self.from.scale(1.0 - mix).plus(next.sample.scale(mix));
        }
        let out = 1.0 - offset.min(fade) as f32 / fade as f32;
        let into = fade.saturating_sub(next.index - index - 1) as f32 / fade as f32;
        self.from.scale(out).plus(next.sample.scale(into))
    }
}

/// Counters for the audio status ("przerwy w wejściu").
#[derive(Debug, Default)]
pub(crate) struct IoStats {
    pub underruns: AtomicU32,
    pub overruns: AtomicU32,
    /// Capture discontinuities reported by the device driver.
    pub capture_xruns: AtomicU32,
    /// Measured clock difference input vs output in ppm (f32 bits): the steering correction.
    pub drift_ppm: AtomicU32,
}

impl IoStats {
    pub fn reset(&self) {
        self.underruns.store(0, Relaxed);
        self.overruns.store(0, Relaxed);
        self.capture_xruns.store(0, Relaxed);
        self.drift_ppm.store(0f32.to_bits(), Relaxed);
    }
}

struct Sinc {
    h: Vec<[f32; TAPS]>,
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > 1e-12 * sum {
        term *= (x / (2.0 * k)) * (x / (2.0 * k));
        sum += term;
        k += 1.0;
    }
    sum
}

/// Kaiser-windowed sinc, PHASES + 1 rows (row `p` = fraction `p / PHASES`), each summing to 1.
fn sinc() -> &'static Sinc {
    static T: OnceLock<Sinc> = OnceLock::new();
    T.get_or_init(|| build_sinc(1.0))
}

fn build_sinc(cutoff: f64) -> Sinc {
    let beta = 8.0;
    let half = TAPS as f64 / 2.0 + 0.5;
    let h = (0..=PHASES)
        .map(|p| {
            let f = p as f64 / PHASES as f64;
            let mut row = [0f64; TAPS];
            for (k, v) in row.iter_mut().enumerate() {
                let t = k as f64 - CENTRE as f64 - f;
                let s = if cutoff == 1.0 {
                    if t.abs() < 1e-12 {
                        1.0
                    } else {
                        (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t)
                    }
                } else {
                    let x = std::f64::consts::PI * t * cutoff;
                    if x.abs() < 1e-12 {
                        1.0
                    } else {
                        x.sin() / x
                    }
                };
                let r = t / half;
                let w = if r.abs() < 1.0 { bessel_i0(beta * (1.0 - r * r).sqrt()) / bessel_i0(beta) } else { 0.0 };
                *v = s * w;
            }
            let sum: f64 = row.iter().sum();
            // whole-frame positions are exact copies (no rounding residue)
            if cutoff == 1.0 && (p == 0 || p == PHASES) {
                return std::array::from_fn(|k| if k == CENTRE + p / PHASES { 1.0 } else { 0.0 });
            }
            std::array::from_fn(|k| (row[k] / sum) as f32)
        })
        .collect();
    Sinc { h }
}

/// Builds the interpolation table now (off the audio thread).
pub(crate) fn warm_up() {
    let _ = sinc();
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// Waiting for the backlog to reach the target; outputs silence.
    Priming,
    Running,
    /// Fading to silence over `left` more frames: `hold` = no input left (underrun), the
    /// last sample decays; otherwise (overflow) the input keeps playing and then skips.
    FadeOut {
        left: u32,
        hold: bool,
    },
}

pub(crate) struct JitterBuf<S = f32> {
    buf: [S; HIST],
    /// Next input position to fill; earlier frames sit in `buf[i % HIST]`.
    have: u64,
    pending: Option<CaptureFrame<S>>,
    gap: Option<Gap<S>>,
    last_input: S,
    /// Output frames already rendered while waiting for the missing input.
    starved: u64,
    /// Read position (absolute input frame, fractional) of the next output frame.
    x: f64,
    mode: Mode,
    fade_in: u32,
    fade: u32,
    capture_fade: u32,
    /// Nominal input frames per output frame; steering is relative to this ratio.
    nominal_step: f64,
    /// Rate-specific anti-alias filter constructed on the control thread only.
    rate_filter: Option<Sinc>,
    last: S,
    corr: f64,
    fill_s: f64,
    /// Backlog the steering holds (NaN until settled after priming).
    anchor: f64,
    settle: u32,
    settle_sum: f64,
    /// Smoothed steering correction: the measured clock difference.
    drift: f64,
    /// No steering within this many frames of the anchor (jitter that the smoothing leaves).
    deadband: f64,
    /// Extra backlog for jitter, frames; grows after every underrun.
    margin: f64,
    max_margin: f64,
    /// Margin to add if starvation required rebuffering.
    refill_extra: f64,
    /// Input periods kept in reserve: 2 for independent streams (WASAPI, ALSA…), 1 for ASIO,
    /// whose input buffer arrives in step with each output callback, and for CoreAudio, whose
    /// callbacks run on real-time threads and come within a fraction of a millisecond.
    periods: usize,
    /// Small buffers chosen to hear oneself: a smaller jitter margin (CoreAudio).
    prompt: bool,
    /// The input runs on a clock of its own: now and then a callback finds no new packet, so a
    /// whole callback is kept instead of half of one (CoreAudio; the others keep a second period).
    drifts: bool,
}

impl<S: Frame> JitterBuf<S> {
    pub fn new(rate: u32, periods: usize) -> Self {
        Self::new_rates(rate, rate, periods)
    }

    fn new_rates(input_rate: u32, output_rate: u32, periods: usize) -> Self {
        warm_up();
        let rate = input_rate.max(1);
        let fade = (output_rate / 500).max(8);
        let nominal_step = rate as f64 / output_rate.max(1) as f64;
        // Narrow the passband before decimation. The existing exact-unity filter stays
        // unchanged at equal rates; upsampling uses the same interpolator.
        let rate_filter = (nominal_step > 1.0).then(|| build_sinc(0.94 / nominal_step));
        Self {
            buf: [S::ZERO; HIST],
            have: 0,
            pending: None,
            gap: None,
            last_input: S::ZERO,
            starved: 0,
            x: 0.0,
            mode: Mode::Priming,
            fade_in: 0,
            fade,
            capture_fade: (rate / 500).max(8),
            nominal_step,
            rate_filter,
            last: S::ZERO,
            corr: 0.0,
            fill_s: 0.0,
            anchor: f64::NAN,
            settle: 0,
            settle_sum: 0.0,
            drift: 0.0,
            deadband: rate as f64 * 0.001,
            margin: rate as f64 * 0.002,
            max_margin: rate as f64 * 0.05,
            refill_extra: 0.0,
            periods: periods.max(1),
            prompt: false,
            drifts: false,
        }
    }

    /// For CoreAudio. With a buffer under 256 frames, picked to hear oneself without delay, only
    /// 1.4 ms is kept for lateness; every dropout adds more, as on the other systems.
    /// `same_device`: the output plays on the device the microphone is plugged into, in step.
    #[cfg(test)]
    pub fn core_audio(rate: u32, same_device: bool) -> Self {
        Self::core_audio_rates(rate, rate, same_device)
    }

    /// Use actual separate-device rates without ever changing the output rate.
    pub fn core_audio_rates(input_rate: u32, output_rate: u32, same_device: bool) -> Self {
        Self { prompt: true, drifts: !same_device || input_rate != output_rate, ..Self::new_rates(input_rate, output_rate, 1) }
    }

    fn step(&self) -> f64 {
        self.nominal_step * (1.0 + self.corr)
    }

    fn input_frames(&self, output_frames: usize) -> usize {
        (output_frames as f64 * self.nominal_step).ceil() as usize
    }

    /// Backlog aimed for: `periods` input periods + half a callback (a whole one, see `drifts`) + the
    /// interpolator's look-ahead + the jitter margin.
    fn target(&self, n: usize, packet: usize) -> f64 {
        let margin = if self.is_prompt(n) { self.margin * 0.7 } else { self.margin };
        let input_n = self.input_frames(n);
        (self.periods * packet + if self.drifts { input_n } else { input_n / 2 } + TAPS - CENTRE) as f64 + margin
    }

    fn is_prompt(&self, n: usize) -> bool {
        self.prompt && n < 256
    }

    /// Read position of the next output frame while real input flows (`None` while
    /// priming or fading out).
    pub fn pos(&self) -> Option<f64> {
        (self.mode == Mode::Running).then_some(self.x)
    }

    /// Frames buffered ahead of the read position.
    pub fn fill(&self, end: u64) -> f64 {
        if self.mode == Mode::Priming {
            end.saturating_sub(self.have) as f64
        } else {
            end as f64 - self.x
        }
    }

    fn take(&mut self, ring: &mut rtrb::Consumer<CaptureFrame<S>>) -> bool {
        let Some(next) = self.pending.or_else(|| ring.pop().ok()) else { return false };
        let sample = if next.index > self.have {
            self.pending = Some(next);
            let gap = self.gap.get_or_insert(Gap { start: self.have, from: self.last_input });
            gap.sample(self.have, next, self.capture_fade)
        } else {
            self.pending = None;
            self.gap = None;
            next.sample
        };
        self.buf[(self.have % HIST as u64) as usize] = sample;
        self.last_input = sample;
        self.have += 1;
        true
    }

    fn skip_before(&mut self, ring: &mut rtrb::Consumer<CaptureFrame<S>>, first: u64) {
        if first <= self.have {
            return;
        }
        self.pending = self.pending.filter(|next| next.index >= first);
        // Only inspect frames already queued. Virtual gaps require no loop even when long.
        for _ in 0..ring.slots() {
            if ring.peek().map_or(true, |next| next.index >= first) {
                break;
            }
            let _ = ring.pop();
        }
        self.have = first;
        self.gap = None;
        self.buf.fill(S::ZERO);
        self.last_input = S::ZERO;
    }

    fn interp(&self) -> S {
        let i0 = self.x.floor();
        let f = (self.x - i0) * PHASES as f64;
        let p = (f.floor() as usize).min(PHASES - 1);
        let a = (f - p as f64) as f32;
        let t = self.rate_filter.as_ref().unwrap_or_else(|| sinc());
        let (h0, h1) = (&t.h[p], &t.h[p + 1]);
        let first = i0 as u64 - CENTRE as u64;
        let mut y = S::ZERO;
        for k in 0..TAPS {
            let s = self.buf[((first + k as u64) % HIST as u64) as usize];
            y = y.plus(s.scale(h0[k] + a * (h1[k] - h0[k])));
        }
        y
    }

    /// Fills `out` for one output callback. `n_ref`: the callback size the backlog
    /// is planned for (max of this callback and the nominal buffer); `packet`: the input
    /// period in frames. `end` is the position after the last captured frame.
    pub fn pull(
        &mut self,
        ring: &mut rtrb::Consumer<CaptureFrame<S>>,
        out: &mut [S],
        n_ref: usize,
        packet: usize,
        end: u64,
        stats: &IoStats,
    ) {
        let n = out.len();
        let n_ref = n_ref.max(n);
        let packet_unknown = packet == 0;
        let packet = packet.max(1);
        let target = self.target(n_ref, packet);
        let n_ref_in = self.input_frames(n_ref);
        if self.mode == Mode::Priming && packet_unknown {
            out.fill(S::ZERO); // no packet seen yet: its size sets the target
            return;
        }
        let recovering_gap = self.mode == Mode::Priming
            && self.starved > 0
            && self.pending.or_else(|| ring.peek().ok().copied()).is_some_and(|next| next.index > self.have);
        match self.mode {
            Mode::Priming if recovering_gap => {
                let step = self.step();
                let on_time = self.x + self.starved as f64 * step;
                let latest = end as f64 - n as f64 * step - (TAPS - CENTRE) as f64;
                if latest >= self.x {
                    // This callback already played part of the gap as silence. Consume
                    // only the portion still due, with enough lead to render this block.
                    self.x = on_time.min(latest);
                    self.skip_before(ring, self.x.floor() as u64 - CENTRE as u64);
                    self.mode = Mode::Running;
                    self.fade_in = self.fade;
                    self.starved = 0;
                    self.refill_extra = 0.0;
                }
            }
            Mode::Priming if self.fill(end) >= target + self.refill_extra => {
                // start reading at the first new frame; older history is faded in over
                self.x = self.have as f64 + CENTRE as f64;
                if self.is_prompt(n_ref) {
                    // the packet that filled the buffer may have brought more than was missing:
                    // it would be heard as delay for as long as the input runs
                    let spare = (end as f64 - self.x - target - self.refill_extra).floor().max(0.0);
                    self.x += spare;
                    self.skip_before(ring, self.x as u64 - CENTRE as u64);
                }
                // (CENTRE frames of look-behind come from the ring too: start a little later)
                self.fill_s = self.fill(end);
                self.mode = Mode::Running;
                self.fade_in = self.fade;
                self.anchor = f64::NAN;
                self.settle = 0;
                self.settle_sum = 0.0;
                self.starved = 0;
                self.margin += self.refill_extra;
                self.refill_extra = 0.0;
            }
            Mode::Running => {
                let fill = self.fill(end);
                if fill > target + (4 * n_ref_in.max(packet)) as f64 + self.max_margin {
                    stats.overruns.fetch_add(1, Relaxed);
                    self.mode = Mode::FadeOut { left: self.fade, hold: false };
                } else {
                    self.fill_s = self.fill_s * 0.98 + fill * 0.02;
                    if self.anchor.is_nan() {
                        // the mean backlog over the first callbacks (not the slow average,
                        // which would still be on its way there)
                        self.settle += 1;
                        self.settle_sum += fill;
                        if self.settle >= SETTLE {
                            self.fill_s = self.settle_sum / SETTLE as f64;
                            // hold what it settled at, but never less than the target
                            self.anchor = self.fill_s.max(target);
                        }
                    } else {
                        // near the anchor nothing is steered: a shared clock stays an exact copy
                        let e = self.fill_s - self.anchor;
                        self.corr = (KP
                            * e.signum()
                            * (e.abs() - if self.is_prompt(n_ref) { self.deadband * 0.25 } else { self.deadband }).max(0.0))
                        .clamp(-MAX_CORR, MAX_CORR);
                    }
                    self.drift = self.drift * 0.995 + self.corr * 0.005;
                    stats.drift_ppm.store(((self.drift * 1e6) as f32).to_bits(), Relaxed);
                }
            }
            _ => {}
        }
        for o in out.iter_mut() {
            match self.mode {
                Mode::Priming => {
                    *o = S::ZERO;
                    if self.starved > 0 {
                        self.starved += 1;
                    }
                }
                Mode::FadeOut { left, hold: true } => {
                    *o = self.last.scale(left as f32 / self.fade as f32);
                    self.starved += 1;
                    self.step_fade(left, true, ring, target, end);
                }
                Mode::Running | Mode::FadeOut { hold: false, .. } => {
                    let need = self.x.floor() as u64 + (TAPS - CENTRE) as u64;
                    while self.have < need && self.take(ring) {}
                    if self.have < need {
                        // the input stopped delivering: fade out what was playing, refill
                        stats.underruns.fetch_add(1, Relaxed);
                        self.refill_extra = (self.max_margin - self.margin).min((n_ref_in as f64 / 4.0).max(self.deadband));
                        self.mode = Mode::FadeOut { left: self.fade, hold: true };
                        self.starved = 1;
                        *o = self.last;
                        continue;
                    }
                    let mut y = self.interp();
                    if self.mode == Mode::Running && self.fade_in > 0 {
                        y = y.scale(1.0 - self.fade_in as f32 / self.fade as f32);
                        self.fade_in -= 1;
                    }
                    if let Mode::FadeOut { left, .. } = self.mode {
                        y = y.scale(left as f32 / self.fade as f32);
                        self.step_fade(left, false, ring, target, end);
                    }
                    self.last = y;
                    *o = y;
                    self.x += self.step();
                }
            }
        }
    }

    fn step_fade(&mut self, left: u32, hold: bool, ring: &mut rtrb::Consumer<CaptureFrame<S>>, target: f64, end: u64) {
        if left > 1 {
            self.mode = Mode::FadeOut { left: left - 1, hold };
            return;
        }
        self.last = S::ZERO;
        if hold {
            self.mode = Mode::Priming;
            return;
        }
        // overflow: skip ahead so the backlog is back at the target, then fade in
        let excess = (self.fill(end) - target).floor().max(0.0);
        self.x += excess;
        self.skip_before(ring, self.x.floor() as u64 - CENTRE as u64);
        self.mode = Mode::Running;
        self.fade_in = self.fade;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two simulated devices at different *nominal* rates, not a small ppm drift.
    fn mixed_rate_tone(input_rate: u32, output_rate: u32, hz: f64) -> (f64, f64) {
        let (mut tx, mut rx) = rtrb::RingBuffer::new(input_rate as usize);
        let stats = IoStats::default();
        let mut jb = JitterBuf::<f32>::core_audio_rates(input_rate, output_rate, false);
        let packet = 480usize;
        let block = 512usize;
        let (mut fed, mut output) = (0usize, Vec::new());
        let mut o = vec![0.0f32; block];
        for j in 0..400 {
            let desired = (((j + 1) * block) as f64 * input_rate as f64 / output_rate as f64).ceil() as usize + packet * 3;
            while fed < desired {
                for i in fed..fed + packet {
                    tx.push(CaptureFrame {
                        index: i as u64,
                        sample: (2.0 * std::f64::consts::PI * hz * i as f64 / input_rate as f64).sin() as f32,
                    })
                    .unwrap();
                }
                fed += packet;
            }
            jb.pull(&mut rx, &mut o, block, packet, fed as u64, &stats);
            if j >= 100 {
                output.extend_from_slice(&o);
            }
        }
        assert_eq!(stats.underruns.load(Relaxed), 0, "mixed-rate input must not starve");
        assert_eq!(stats.overruns.load(Relaxed), 0, "mixed-rate input must not pile up");
        let first = output.windows(2).position(|w| w[0] <= 0.0 && w[1] > 0.0).unwrap();
        let last = output.windows(2).rposition(|w| w[0] <= 0.0 && w[1] > 0.0).unwrap();
        let crossings = output.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let frequency = (crossings - 1) as f64 * output_rate as f64 / (last - first) as f64;
        let rms = (output.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / output.len() as f64).sqrt();
        (frequency, rms)
    }

    #[test]
    fn coreaudio_iphone_48k_to_44100_and_reverse_preserve_pitch_without_starvation() {
        for (input, output) in [(48_000, 44_100), (44_100, 48_000)] {
            let (pitch, rms) = mixed_rate_tone(input, output, 997.0);
            assert!((pitch - 997.0).abs() < 0.5, "{input}->{output}: {pitch}");
            assert!((rms - 2f64.sqrt().recip()).abs() < 0.005, "{input}->{output}: rms {rms}");
        }
    }

    #[test]
    fn coreaudio_downsampling_rejects_above_output_nyquist() {
        let (_, rms) = mixed_rate_tone(48_000, 44_100, 23_500.0);
        assert!(rms < 0.12, "alias attenuation should exceed 15 dB, got rms {rms}");
    }

    #[test]
    fn a_shared_clock_passes_the_input_through_untouched() {
        let (mut tx, mut rx) = rtrb::RingBuffer::new(1 << 15);
        let src: Vec<f32> = (0..200_000).map(|i| ((i * 7919) % 1000) as f32 / 1000.0 - 0.5).collect();
        let mut jb = JitterBuf::new(48000, 2);
        let stats = IoStats::default();
        let (mut out, mut o, mut fed) = (vec![], vec![0f32; 512], 0);
        for _ in 0..300 {
            // exactly one callback of input per callback, in 480-frame packets
            while fed < out.len() + 512 + 1500 {
                for (index, &sample) in src.iter().enumerate().skip(fed).take(480) {
                    tx.push(CaptureFrame { index: index as u64, sample }).unwrap();
                }
                fed += 480;
            }
            jb.pull(&mut rx, &mut o, 512, 480, fed as u64, &stats);
            out.extend_from_slice(&o);
        }
        assert_eq!(stats.underruns.load(Relaxed), 0);
        let start = out.iter().position(|v| *v != 0.0).unwrap() + 200;
        let lag = (0..src.len() - 64).find(|&k| (0..64).all(|j| src[k + j] == out[start + j])).expect("the input passes through bit-exact");
        let bad = (start..out.len()).find(|&i| out[i] != src[lag + i - start]);
        assert_eq!(
            bad,
            None,
            "an interpolated sample (start {start}, len {}, fill {}, anchor {}, target {})",
            out.len(),
            jb.fill_s,
            jb.anchor,
            jb.target(512, 480)
        );
    }
}
