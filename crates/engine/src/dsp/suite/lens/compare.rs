//! Compare: the sidechain key against this signal. The key runs through a second copy of the
//! engine's loudness meter, so both read alike; the match gain is what the reference has to be
//! turned by to sound as loud (integrated once both have one, short-term before that), which
//! the engine's preview uses to play it level-matched (Lens itself stays silent). Kick/Bass
//! finds each kick onset in the key's low band and keeps 40 ms of both low bands from there:
//! their correlation over that window says whether kick and bass push together or cancel, and
//! the last onset's two waveforms are the phase overlay.

use crate::dsp::{Biquad, FilterType};

/// Points of an onset overlay.
pub const OVERLAY: usize = 256;
const LOW_HZ: f32 = 150.0;
const WINDOW_S: f32 = 0.04;
const REFRACTORY_S: f32 = 0.1;
/// The key's low band must rise this far above its slow average to count as an onset.
const ONSET_RATIO: f32 = 2.0;
const ONSET_FLOOR: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompareReadings {
    /// Compare is on (not Off)
    pub active: bool,
    /// a key arrived within the last half second
    pub key_present: bool,
    pub key_m: f32,
    pub key_s: f32,
    pub key_i: f32,
    pub key_lra: f32,
    pub key_tp: f32,
    /// gain (dB) that brings the key to the mix's loudness; positive = the key is quieter
    pub match_db: f32,
    /// the same from short-term loudness alone
    pub match_now_db: f32,
    /// mix minus key: PSR, LRA and PLR
    pub psr_diff: f32,
    pub lra_diff: f32,
    pub plr_diff: f32,
    pub onsets: u32,
    /// kick/bass correlation in the 40 ms after onsets (averaged); 1 = together, −1 = cancelling
    pub onset_phase: f32,
    pub overlay_main: [f32; OVERLAY],
    pub overlay_key: [f32; OVERLAY],
}

impl Default for CompareReadings {
    fn default() -> Self {
        CompareReadings {
            active: false,
            key_present: false,
            key_m: -200.0,
            key_s: -200.0,
            key_i: -200.0,
            key_lra: -1.0,
            key_tp: -200.0,
            match_db: 0.0,
            match_now_db: 0.0,
            psr_diff: 0.0,
            lra_diff: 0.0,
            plr_diff: 0.0,
            onsets: 0,
            onset_phase: 1.0,
            overlay_main: [0.0; OVERLAY],
            overlay_key: [0.0; OVERLAY],
        }
    }
}

pub struct Compare {
    lp_main: [Biquad; 2],
    lp_key: [Biquad; 2],
    fast: f32,
    slow: f32,
    k_att: f32,
    k_rel: f32,
    k_slow: f32,
    refractory: usize,
    refractory_len: usize,
    win_len: usize,
    /// samples into the capture window, None when not capturing
    at: Option<usize>,
    sxy: f64,
    sxx: f64,
    syy: f64,
    acc: [[f32; OVERLAY]; 2],
    cnt: [u16; OVERLAY],
    since_key: usize,
    present_len: usize,
    pub out: CompareReadings,
}

fn coef(secs: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (secs * sr)).exp()
}

impl Compare {
    pub fn new(sr: f32) -> Self {
        let mut lp = Biquad::default();
        lp.set(FilterType::Lowpass, sr, LOW_HZ, 0.707, 0.0);
        Compare {
            lp_main: [lp; 2],
            lp_key: [lp; 2],
            fast: 0.0,
            slow: 0.0,
            k_att: coef(0.0005, sr),
            k_rel: coef(0.02, sr),
            k_slow: coef(0.15, sr),
            refractory: 0,
            refractory_len: (REFRACTORY_S * sr) as usize,
            win_len: ((WINDOW_S * sr) as usize).max(OVERLAY),
            at: None,
            sxy: 0.0,
            sxx: 0.0,
            syy: 0.0,
            acc: [[0.0; OVERLAY]; 2],
            cnt: [0; OVERLAY],
            since_key: usize::MAX / 2,
            present_len: (0.5 * sr) as usize,
            out: CompareReadings::default(),
        }
    }

    /// One sample: the mix's mid and the key's mid (0 when there is no key), and whether a key
    /// arrived with this block.
    #[inline]
    pub fn feed(&mut self, main: f32, key: f32, has_key: bool) {
        if has_key {
            self.since_key = 0;
        } else {
            self.since_key = self.since_key.saturating_add(1);
        }
        let m = self.lp_main[0].tick(main);
        let m = self.lp_main[1].tick(m);
        let k = self.lp_key[0].tick(key);
        let k = self.lp_key[1].tick(k);
        let a = k.abs();
        self.fast += (a - self.fast) * if a > self.fast { self.k_att } else { self.k_rel };
        self.slow += (a - self.slow) * self.k_slow;
        if let Some(at) = self.at {
            self.sxy += (m * k) as f64;
            self.sxx += (m * m) as f64;
            self.syy += (k * k) as f64;
            let j = (at * OVERLAY / self.win_len).min(OVERLAY - 1);
            self.acc[0][j] += m;
            self.acc[1][j] += k;
            self.cnt[j] += 1;
            if at + 1 >= self.win_len {
                self.finish();
            } else {
                self.at = Some(at + 1);
            }
        }
        if self.refractory > 0 {
            self.refractory -= 1;
        } else if self.fast > ONSET_FLOOR && self.fast > ONSET_RATIO * self.slow {
            self.refractory = self.refractory_len;
            if self.at.is_none() {
                self.at = Some(0);
                self.sxy = 0.0;
                self.sxx = 0.0;
                self.syy = 0.0;
                self.acc = [[0.0; OVERLAY]; 2];
                self.cnt = [0; OVERLAY];
            }
        }
    }

    fn finish(&mut self) {
        self.at = None;
        for j in 0..OVERLAY {
            let c = f32::from(self.cnt[j].max(1));
            self.out.overlay_main[j] = self.acc[0][j] / c;
            self.out.overlay_key[j] = self.acc[1][j] / c;
        }
        let d = (self.sxx * self.syy).sqrt();
        // the bass has to be there for a phase reading
        if d > 1e-9 && self.sxx > 1e-6 * self.win_len as f64 {
            let c = (self.sxy / d) as f32;
            self.out.onset_phase = if self.out.onsets == 0 { c } else { 0.7 * self.out.onset_phase + 0.3 * c };
            self.out.onsets = self.out.onsets.saturating_add(1);
        }
    }

    /// A step ended: the key's meter readings and the mix's (M, S, I, LRA, TP max, PSR, PLR).
    pub fn end_step(&mut self, active: bool, key: [f32; 5], key_psr: f32, mix: [f32; 4], mix_psr: f32) {
        let live = |v: f32| v > -199.0;
        let o = &mut self.out;
        o.active = active;
        o.key_present = self.since_key < self.present_len;
        let [km, ks, ki, klra, ktp] = key;
        o.key_m = km;
        o.key_s = ks;
        o.key_i = ki;
        o.key_lra = klra;
        o.key_tp = ktp;
        let [ms, mi, mlra, mtp] = mix;
        o.match_now_db = if live(ms) && live(ks) { ms - ks } else { 0.0 };
        o.match_db = if live(mi) && live(ki) { mi - ki } else { o.match_now_db };
        o.psr_diff = if live(ks) && live(ms) { mix_psr - key_psr } else { 0.0 };
        o.lra_diff = if mlra >= 0.0 && klra >= 0.0 { mlra - klra } else { 0.0 };
        o.plr_diff = if live(mi) && live(ki) && live(mtp) && live(ktp) { (mtp - mi) - (ktp - ki) } else { 0.0 };
    }

    pub fn restart(&mut self) {
        self.out.onsets = 0;
        self.out.onset_phase = 1.0;
    }

    pub fn reset(&mut self) {
        for b in self.lp_main.iter_mut().chain(self.lp_key.iter_mut()) {
            b.reset();
        }
        self.fast = 0.0;
        self.slow = 0.0;
        self.refractory = 0;
        self.at = None;
    }
}
