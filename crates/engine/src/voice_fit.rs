//! "Fit to my voice": listens to a few seconds of somebody rapping without a beat and works out how
//! the vocal sounds have to be set for that voice on that microphone: how far to drive the
//! compressor, where the low cut may sit, whether S sounds need taming. The same measurements and
//! the same way of calibrating (search the real effect until it does the wanted amount of work) as
//! the auto vocal for finished takes ([`crate::autovocal`]), kept to what can run live without delay.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::autovocal::{integrated_lufs, percentile, render, sibilance_p95, SIB_TARGET_DB};
use crate::model::FxKind;

/// What the compressor takes off the loudest 1 % of the voice, dB: firm, words stay alive.
const PEAK_GR_DB: f64 = 6.0;
/// How loud the voice leaves the compressor, LUFS: every voice and microphone the same.
const OUT_LUFS: f64 = -18.0;
/// S sounds this much over a mastered vocal's get a de-esser.
const S_OVER_DB: f64 = 0.5;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceFit {
    pub peak_db: f64,
    /// How loud the words are, and the room between them, dBFS.
    pub voice_db: f64,
    pub room_db: f64,
    /// The range the voice was in (MIDI notes); `None` when it held no note.
    pub low_note: Option<f64>,
    pub high_note: Option<f64>,
    pub low_cut_hz: f64,
    /// The compressor's Input and Output, dB.
    pub comp_in: f64,
    pub comp_out: f64,
    /// The de-esser's threshold, dB; `None`: this voice needs none.
    pub deess_thr: Option<f64>,
}

fn db(p: f64) -> f64 {
    10.0 * p.max(1e-12).log10()
}

/// The de-esser as the live chain runs it: no look-ahead, so no delay.
pub fn live_deess(thr: f64) -> BTreeMap<String, f64> {
    crate::autovocal::params(
        FxKind::Deess,
        &[("thr", thr), ("range", 10.0), ("freq", 5000.0), ("mode", 0.0), ("look", 0.0), ("listen", 0.0), ("detect", 1.0)],
    )
}

/// Measures `x` (mono) and fits the sounds to it. `comp`: the compressor's own settings in them.
pub fn fit(x: &[f32], sr: f32, comp: &BTreeMap<String, f64>) -> Result<VoiceFit, &'static str> {
    // 50 ms levels: the words are the loud part, the room the quiet one
    let n = ((sr * 0.05) as usize).max(1);
    let lv: Vec<f64> = x.chunks_exact(n).map(|w| db(w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / n as f64)).collect();
    let (voice_db, room_db) = (percentile(&lv, 90.0), percentile(&lv, 5.0));
    let spoken = lv.iter().filter(|v| **v > voice_db - 12.0).count() as f64 * 0.05;
    if !voice_db.is_finite() || voice_db < -55.0 || spoken < 3.0 {
        return Err(
            "too little voice was heard. Is the right microphone chosen? Rap for the whole time, as loud as you will when you record",
        );
    }
    let peak_db = 20.0 * x.iter().fold(1e-9f64, |m, v| m.max(f64::from(v.abs()))).log10();
    if peak_db > -0.2 {
        return Err("the microphone distorts at this level. Turn it down (Check my mic level can do it for you), then try again");
    }
    let pa = crate::pitch::analyze(x, sr);
    let held: Vec<f64> =
        pa.curve.iter().zip(&pa.confidence).filter(|(m, c)| m.is_finite() && **c > 0.6).map(|(m, _)| f64::from(*m)).collect();
    let notes = (held.len() > 60).then(|| (percentile(&held, 5.0), percentile(&held, 95.0)));
    // the low cut stays under the lowest note; without one known, where it does no harm
    let low_cut_hz = notes.map_or(90.0, |(lo, _)| (440.0 * ((lo - 69.0) / 12.0).exp2() * 0.75).clamp(60.0, 140.0)).round();

    // what the compressor takes off each loud millisecond, for its Input at `v`
    let ms = ((sr * 0.001) as usize).max(1);
    let at = |v: f64, out: f64| {
        let mut p = comp.clone();
        p.insert("input".into(), v);
        p.insert("output".into(), out);
        render(FxKind::Fet, &p, x, sr)
    };
    let work = |v: f64| {
        let y = at(v, 0.0);
        let g: Vec<f64> = x
            .chunks_exact(ms)
            .zip(y.chunks_exact(ms))
            .filter_map(|(a, b)| {
                let e = |w: &[f32]| w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
                (db(e(a) / ms as f64) > voice_db - 12.0).then(|| v - db(e(b) / e(a).max(1e-12)))
            })
            .collect();
        percentile(&g, 99.0)
    };
    let (mut lo, mut hi) = (0.0, 36.0);
    for _ in 0..9 {
        let mid = (lo + hi) / 2.0;
        if work(mid) < PEAK_GR_DB {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let comp_in = ((lo + hi) * 5.0).round() / 10.0;
    let comp_out = ((OUT_LUFS - integrated_lufs(&at(comp_in, 0.0), sr)).clamp(-24.0, 24.0) * 10.0).round() / 10.0;
    let y = at(comp_in, comp_out);
    let sib = |z: &[f32]| sibilance_p95(&z.iter().map(|v| f64::from(*v)).collect::<Vec<_>>(), sr);
    let deess_thr = (sib(&y) > SIB_TARGET_DB + S_OVER_DB).then(|| {
        // (no lower: a voice that stays sharp is softened, not lisped)
        let (mut lo, mut hi) = (-28.0, 0.0);
        for _ in 0..8 {
            let mid = (lo + hi) / 2.0;
            if sib(&render(FxKind::Deess, &live_deess(mid), &y, sr)) < SIB_TARGET_DB {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        ((lo + hi) * 5.0).round() / 10.0
    });
    let r = |v: f64| (v * 10.0).round() / 10.0;
    Ok(VoiceFit {
        peak_db: r(peak_db),
        voice_db: r(voice_db),
        room_db: r(room_db),
        low_note: notes.map(|n| r(n.0)),
        high_note: notes.map(|n| r(n.1)),
        low_cut_hz,
        comp_in,
        comp_out,
        deess_thr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;

    /// Words of 300 ms at `hz`, 150 ms apart, `s` of hiss at the end of each.
    fn voice(hz: f32, level: f32, s: f32) -> Vec<f32> {
        let mut seed = 5u32;
        let (mut y, mut last) = (vec![], 0.0f32);
        for i in 0..(SR * 8.0) as usize {
            let t = i as f32 / SR;
            let at = t % 0.45;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = seed as f32 / u32::MAX as f32 - 0.5;
            let hiss = noise - last;
            last = noise;
            let tone: f32 = (1..=12).map(|h| (std::f32::consts::TAU * hz * h as f32 * t).sin() / h as f32).sum();
            let word = if at < 0.24 {
                tone * (1.0 + 0.6 * (t * 3.1).sin())
            } else if at < 0.3 {
                hiss * s
            } else {
                0.0
            };
            y.push(word * level + noise * 1e-4);
        }
        y
    }
    fn comp() -> BTreeMap<String, f64> {
        crate::autovocal::params(
            FxKind::Fet,
            &[("input", 12.0), ("output", -4.0), ("ratio", 1.0), ("attack", 200.0), ("release", 150.0), ("mix", 100.0)],
        )
    }

    #[test]
    fn a_quiet_and_a_loud_voice_come_out_alike() {
        let done = |level: f32| {
            let x = voice(130.0, level, 0.2);
            let f = fit(&x, SR, &comp()).unwrap();
            let mut p = comp();
            p.insert("input".into(), f.comp_in);
            p.insert("output".into(), f.comp_out);
            (integrated_lufs(&render(FxKind::Fet, &p, &x, SR), SR), f)
        };
        let ((a, quiet), (b, loud)) = (done(0.03), done(0.2));
        assert!((a - OUT_LUFS).abs() < 0.6 && (a - b).abs() < 0.6, "{a} {b}");
        assert!(quiet.comp_in > loud.comp_in + 10.0, "{quiet:?} {loud:?}");
    }

    #[test]
    fn the_low_cut_stays_under_the_voice() {
        let (low, high) = (fit(&voice(98.0, 0.1, 0.2), SR, &comp()).unwrap(), fit(&voice(260.0, 0.1, 0.2), SR, &comp()).unwrap());
        assert!(low.low_cut_hz < 90.0 && high.low_cut_hz == 140.0, "{low:?} {high:?}");
        assert!((low.low_note.unwrap() - 43.0).abs() < 1.0, "{low:?}");
    }

    #[test]
    fn only_sharp_s_sounds_get_a_de_esser_and_it_adds_no_delay() {
        // no S at all, then one as loud as the vowels: brought down, without going under the limit
        assert_eq!(fit(&voice(130.0, 0.1, 0.0), SR, &comp()).unwrap().deess_thr, None);
        let thr = fit(&voice(130.0, 0.1, 3.0), SR, &comp()).unwrap().deess_thr.unwrap();
        assert!((-28.0..0.0).contains(&thr), "{thr}");
        let mut d = crate::catalog::new_fx(1, FxKind::Deess, 120.0);
        d.params.extend(live_deess(-20.0));
        assert_eq!(crate::catalog::latency(&d, SR), 0);
    }

    #[test]
    fn silence_and_a_distorted_microphone_are_told_apart() {
        assert!(fit(&vec![0.0; 48000 * 8], SR, &comp()).unwrap_err().contains("too little"));
        let hot: Vec<f32> = voice(130.0, 3.0, 0.2).iter().map(|v| v.clamp(-1.0, 1.0)).collect();
        assert!(fit(&hot, SR, &comp()).unwrap_err().contains("distorts"));
    }
}
