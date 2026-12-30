//! The Stereo view's measurements: correlation over the Iris's time (and the engine's 300 ms
//! reading beside it), balance, side/mid, per-band correlation and mono loss below 60, 60–120,
//! 120–250 Hz and above, the low-end mono check below a movable frequency, how long each band
//! has stayed out of phase, and the vectorscope's newest points.

use crate::dsp::shared::meters::{ema_coef, mono_loss_db, BandStereo, STEREO_BANDS};

/// Vectorscope points kept (L, R pairs).
pub const XY: usize = 1024;
/// Per-band statistics integrate over this long (s).
const BAND_SECS: f32 = 0.4;
/// A band quieter than this (mean square of L + R) is too quiet to judge.
const QUIET: f32 = 1e-6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BandReadings {
    pub corr: f32,
    pub side_mid: f32,
    pub mono_loss: f32,
    /// level (dB, mean square of L + R)
    pub level: f32,
    /// seconds the band has stayed below 0 correlation (0 when it is not)
    pub neg_secs: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoReadings {
    /// over the Iris's time
    pub corr: f32,
    pub balance: f32,
    pub side_mid: f32,
    pub mono_loss: f32,
    pub bands: [BandReadings; STEREO_BANDS],
    /// below the "Mono below" frequency
    pub low: BandReadings,
    pub low_hz: f32,
    /// newest XY points, interleaved L, R, oldest first
    pub xy: [f32; 2 * XY],
}

impl Default for StereoReadings {
    fn default() -> Self {
        StereoReadings {
            corr: 1.0,
            balance: 0.0,
            side_mid: -60.0,
            mono_loss: 0.0,
            bands: [BandReadings::default(); STEREO_BANDS],
            low: BandReadings::default(),
            low_hz: 120.0,
            xy: [0.0; 2 * XY],
        }
    }
}

pub struct StereoMeter {
    sr: f32,
    bs: BandStereo,
    k_all: f32,
    k_band: f32,
    iris_s: f32,
    xy: [f32; 2 * XY],
    xw: usize,
    scope_count: usize,
    neg: [f32; STEREO_BANDS + 1],
    low_hz: f32,
}

fn band(st: &crate::dsp::stereo::StereoStats, neg: f32) -> BandReadings {
    let lv = st.level();
    let sm = st.side_to_mid_db();
    BandReadings {
        corr: st.correlation(),
        side_mid: sm,
        mono_loss: mono_loss_db(sm),
        level: if lv > 1e-20 { 10.0 * lv.log10() } else { -200.0 },
        neg_secs: neg,
    }
}

impl StereoMeter {
    pub fn new(sr: f32) -> Self {
        StereoMeter {
            sr,
            bs: BandStereo::new(sr, 120.0),
            k_all: ema_coef(0.3, sr),
            k_band: ema_coef(BAND_SECS, sr),
            iris_s: 0.3,
            xy: [0.0; 2 * XY],
            xw: 0,
            scope_count: 0,
            neg: [0.0; STEREO_BANDS + 1],
            low_hz: 120.0,
        }
    }

    pub fn set(&mut self, iris_ms: f32, low_hz: f32) {
        let s = iris_ms * 0.001;
        if s != self.iris_s {
            self.iris_s = s;
            self.k_all = ema_coef(s, self.sr);
        }
        self.low_hz = low_hz;
        self.bs.set_low_hz(low_hz);
    }

    #[inline]
    pub fn feed(&mut self, l: f32, r: f32) {
        self.bs.feed(l, r, self.k_all, self.k_band);
        self.xy[2 * self.xw] = l;
        self.xy[2 * self.xw + 1] = r;
        self.xw = (self.xw + 1) % XY;
        self.scope_count = (self.scope_count + 1).min(XY);
    }

    /// Latest real stereo samples, chronological; reuse the existing XY ring.
    pub fn copy_scope(&self, dst: &mut [f32; 2 * XY]) -> usize {
        let first = (self.xw + XY - self.scope_count) % XY;
        let a = self.scope_count.min(XY - first);
        dst[..2 * a].copy_from_slice(&self.xy[2 * first..2 * (first + a)]);
        dst[2 * a..2 * self.scope_count].copy_from_slice(&self.xy[..2 * (self.scope_count - a)]);
        self.scope_count
    }

    /// A 100 ms step ended: band timers move on and the readings refresh into `out`.
    pub fn end_step(&mut self, dt: f32, out: &mut StereoReadings) {
        for j in 0..=STEREO_BANDS {
            let st = if j < STEREO_BANDS { &self.bs.bands[j] } else { &self.bs.below };
            if st.level() > QUIET && st.correlation() < 0.0 {
                self.neg[j] += dt;
            } else {
                self.neg[j] = 0.0;
            }
        }
        out.corr = self.bs.all.correlation();
        out.balance = self.bs.all.balance();
        out.side_mid = self.bs.all.side_to_mid_db();
        out.mono_loss = mono_loss_db(out.side_mid);
        for j in 0..STEREO_BANDS {
            out.bands[j] = band(&self.bs.bands[j], self.neg[j]);
        }
        out.low = band(&self.bs.below, self.neg[STEREO_BANDS]);
        out.low_hz = self.low_hz;
        for i in 0..XY {
            let j = (self.xw + i) % XY;
            out.xy[2 * i] = self.xy[2 * j];
            out.xy[2 * i + 1] = self.xy[2 * j + 1];
        }
    }

    pub fn reset(&mut self) {
        self.bs.clear();
        self.xy = [0.0; 2 * XY];
        self.xw = 0;
        self.scope_count = 0;
        self.neg = [0.0; STEREO_BANDS + 1];
    }

    pub fn quiet(level_db: f32) -> bool {
        level_db < 10.0 * QUIET.log10()
    }
}
