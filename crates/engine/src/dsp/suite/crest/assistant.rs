//! Master mode's assistant: listens to the whole song (not an excerpt, so a breakdown never
//! tilts the drop's tone), sets the chain, and finds the drive that hits the loudness target.
//! Off the audio thread; it allocates and renders.
//!
//! Steps, each in the engine Master's footsteps (`mastering.rs`, whose measures it reuses):
//! 1. **Tone**: the long-term third-octave spectrum against the reference balance at the
//!    style target's tilt (`mastering::balance_at`, `tone_gains_with`), scaled by intensity.
//! 2. **Glue**: each band's RMS over the song; the threshold sits a few dB over it, so the
//!    band's louder half is pressed 1–2 dB.
//! 3. **Low End, Clip, limiter style** from the style target (house: Thump and a light clip;
//!    bassline: Sub; dubstep: Dense and more clip; melodic: Clear and little clip).
//! 4. **Loudness search**: render the chain, measure integrated loudness (`mastering::measure`,
//!    the loudness meter's BS.1770 gating) and correct the drive by secant steps until it is
//!    within 0.05 LU (at most 8 renders). **Drop-aware**: only the marked drops are measured,
//!    for club tracks with long intros.
//! 5. **Explain**: a plain-words line for each module it set.

use super::params::{idx, N, STYLE_TARGETS, TABLE};
use super::{Crest, MASTER};
use crate::dsp::shared::bands::{slope, Crossover};
use crate::mastering;
use crate::processor::{ProcessCtx, Processor};

/// Tilt of the reference balance per style target (third-octave dB/oct, inside
/// `mastering::SLOPE_RANGE`).
pub const STYLE_SLOPES: [f64; 6] = [-2.0, -2.1, -1.9, -2.3, -2.4, -1.9];
/// Limiter style (index into `params::STYLES`) per style target.
pub const STYLE_LIMIT: [f32; 6] = [1.0, 1.0, 2.0, 9.0, 5.0, 0.0];
/// Clip amount (%) per style target at full intensity.
pub const STYLE_CLIP: [f32; 6] = [25.0, 20.0, 25.0, 40.0, 50.0, 10.0];
/// Low peak control (%) per style target at full intensity.
pub const STYLE_LOW: [f32; 6] = [25.0, 30.0, 20.0, 35.0, 30.0, 15.0];

#[derive(Clone, Debug)]
pub struct AssistOptions {
    /// Index into [`STYLE_TARGETS`].
    pub style: usize,
    pub target_lufs: f32,
    pub ceiling_db: f32,
    /// How much of each correction to take, 0..1.
    pub intensity: f32,
    /// Sample ranges of the drops (from the song's markers or Lens).
    pub drops: Vec<(usize, usize)>,
    pub drop_aware: bool,
    pub tone: bool,
    pub glue: bool,
    pub clip: bool,
    pub low_end: bool,
}

impl Default for AssistOptions {
    fn default() -> Self {
        AssistOptions {
            style: 0,
            target_lufs: -14.0,
            ceiling_db: -1.0,
            intensity: 1.0,
            drops: vec![],
            drop_aware: false,
            tone: true,
            glue: true,
            clip: true,
            low_end: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Assisted {
    /// The whole value set, Master mode, ready to load.
    pub values: Vec<f32>,
    pub explain: Vec<String>,
    /// What the measured part reaches after the chain: integrated LUFS, true peak dBTP.
    pub lufs: f64,
    pub true_peak_db: f64,
    pub renders: usize,
}

/// Renders `values` over `l`/`r` offline, aligned (the latency taken out).
pub fn render(values: &[f32], l: &[f32], r: &[f32], sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut c = Crest::new();
    c.set_values(values);
    c.set_offline(true);
    c.prepare(sr, 1024);
    let lat = c.latency_samples();
    let n = l.len().min(r.len());
    let total = n + lat;
    let mut ol = vec![0f32; total];
    let mut or = vec![0f32; total];
    ol[..n].copy_from_slice(&l[..n]);
    or[..n].copy_from_slice(&r[..n]);
    let mut at = 0;
    while at < total {
        let e = (at + 1024).min(total);
        let beat = at as f64 / sr as f64 * 2.0;
        c.process(&mut ol[at..e], &mut or[at..e], &ProcessCtx { sample_rate: sr, bpm: 120.0, beat, playing: true });
        at = e;
    }
    (ol[lat..].to_vec(), or[lat..].to_vec())
}

fn pick_parts(x: &[f32], parts: &[(usize, usize)]) -> Vec<f32> {
    let mut v = Vec::new();
    for &(a, b) in parts {
        let b = b.min(x.len());
        if a < b {
            v.extend_from_slice(&x[a..b]);
        }
    }
    v
}

/// The whole assistant on the song `l`/`r` as it reaches Crest; `current` are Crest's values
/// now (crossovers, ceiling and the rest are kept unless a step sets them).
pub fn assist(l: &[f32], r: &[f32], sr: f32, current: &[f32], o: &AssistOptions) -> Result<Assisted, String> {
    let n = l.len().min(r.len());
    if n < (sr * 2.0) as usize {
        return Err("too short to listen to (2 s at least)".into());
    }
    let mut v = current.to_vec();
    v.resize(N, 0.0);
    for (i, d) in TABLE.iter().enumerate() {
        if current.len() <= i {
            v[i] = d.def as f32;
        }
    }
    let style = o.style.min(STYLE_TARGETS.len() - 1);
    let k = o.intensity.clamp(0.0, 1.0);
    let name = STYLE_TARGETS[style].to_lowercase();
    let mut explain = Vec::new();
    v[idx::MODE] = MASTER as f32;
    v[idx::M_STYLE_T] = style as f32;
    v[idx::TARGET] = o.target_lufs.clamp(-24.0, -5.0);
    v[idx::CEIL] = o.ceiling_db.clamp(-12.0, 0.0);
    // the face controls start at "as set"
    for i in [idx::M_LOUD, idx::M_GLUE, idx::M_WIDTH, idx::M_PUNCH, idx::M_LOW, idx::M_CLIP] {
        v[i] = 0.0;
    }
    v[idx::M_TONE] = 100.0;
    // 1. tone
    if o.tone {
        let spec = mastering::spectrum(&l[..n], &r[..n], sr);
        let bal = mastering::balance_at(&spec, STYLE_SLOPES[style]);
        let g = mastering::tone_gains_with(&bal, &mastering::Config::default());
        let names = ["sub", "low end", "mids", "presence", "air"];
        for b in 0..5 {
            let db = (g[b] as f32 * k).clamp(-6.0, 6.0);
            v[idx::M_EQ + b] = db;
            if db.abs() >= 1.0 {
                let how = if db < 0.0 { "heavier" } else { "lighter" };
                explain.push(format!(
                    "Tone: the {} was {:.1} dB {how} than {name} masters usually are, so I {} it by {:.1} dB.",
                    names[b],
                    db.abs(),
                    if db < 0.0 { "cut" } else { "lifted" },
                    db.abs()
                ));
            }
        }
    } else {
        for b in 0..5 {
            v[idx::M_EQ + b] = 0.0;
        }
    }
    // 2. glue: band RMS over the song
    if o.glue {
        let (xlo, xhi) = (v[idx::M_XLO] as f64, v[idx::M_XHI] as f64);
        let mut xo = [[Crossover::default(); 2]; 2];
        for c in 0..2 {
            xo[c][0].set(xlo, slope(24.0), sr as f64);
            xo[c][1].set(xhi, slope(24.0), sr as f64);
        }
        let mut pw = [0f64; 3];
        for i in 0..n {
            for (c, x) in [l[i], r[i]].into_iter().enumerate() {
                let lo = xo[c][0].low(x as f64);
                let rest = x as f64 - lo;
                let mid = xo[c][1].low(rest);
                let b = [lo, mid, rest - mid];
                for j in 0..3 {
                    pw[j] += b[j] * b[j];
                }
            }
        }
        for j in 0..3 {
            let rms = 10.0 * (pw[j] / (2 * n) as f64).max(1e-12).log10();
            v[idx::M_THR + j] = ((rms + 6.0 - 3.0 * k as f64) as f32).clamp(-30.0, -0.5);
        }
        v[idx::M_RATIO] = 1.5;
        explain.push("Glue: each band is pressed about 1–2 dB on its louder half, so the parts sit together.".into());
    } else {
        for j in 0..3 {
            v[idx::M_THR + j] = 0.0;
        }
    }
    // 3. low end, clip, limiter style
    v[idx::M_STYLE] = STYLE_LIMIT[style];
    v[idx::M_CLIP_AMT] = if o.clip { STYLE_CLIP[style] * k } else { 0.0 };
    v[idx::M_LOW_CTL] = if o.low_end { STYLE_LOW[style] * k } else { 0.0 };
    explain.push(format!(
        "Limit: style {} for {name}; clip takes the tallest peaks first ({:.0} %) so the limiter does not pump.",
        super::params::STYLES[STYLE_LIMIT[style] as usize],
        v[idx::M_CLIP_AMT]
    ));
    if v[idx::M_LOW_CTL] > 0.0 {
        explain.push(format!(
            "Low end: kick and bass peaks under {:.0} Hz are held back ({:.0} %), which leaves headroom for loudness.",
            v[idx::M_LOW_HZ],
            v[idx::M_LOW_CTL]
        ));
    }
    // 4. loudness search
    let parts: Vec<(usize, usize)> = if o.drop_aware && !o.drops.is_empty() { o.drops.clone() } else { vec![(0, n)] };
    v[idx::M_DROP] = if o.drop_aware { 1.0 } else { 0.0 };
    let measure = |v: &[f32]| -> Option<(f64, f64)> {
        let (ol, or) = render(v, &l[..n], &r[..n], sr);
        let (pl, pr) = (pick_parts(&ol, &parts), pick_parts(&or, &parts));
        let (lufs, _, _) = mastering::measure(&pl, &pr, sr)?;
        let tp = mastering::true_peak(&ol).max(mastering::true_peak(&or));
        Some((lufs, 20.0 * (tp.max(1e-10) as f64).log10()))
    };
    let target = v[idx::TARGET] as f64;
    let mut g0 = v[idx::M_GAIN].clamp(0.0, 24.0) as f64;
    v[idx::M_GAIN] = g0 as f32;
    let (mut l0, mut tp) = measure(&v).ok_or("the song is silent")?;
    let mut renders = 1;
    let mut g1 = (g0 + (target - l0)).clamp(0.0, 24.0);
    while renders < 8 && (target - l0).abs() > 0.05 {
        v[idx::M_GAIN] = g1 as f32;
        let (l1, tp1) = measure(&v).ok_or("the song is silent")?;
        renders += 1;
        let slope = if (g1 - g0).abs() > 1e-6 { ((l1 - l0) / (g1 - g0)).clamp(0.2, 1.5) } else { 1.0 };
        g0 = g1;
        l0 = l1;
        tp = tp1;
        g1 = (g1 + (target - l1) / slope).clamp(0.0, 24.0);
        if (g1 - g0).abs() < 1e-4 {
            break;
        }
    }
    v[idx::M_GAIN] = g0 as f32;
    let what = if parts.len() == 1 && parts[0] == (0, n) { "the whole song" } else { "the drops" };
    explain
        .push(format!("Loudness: {:.1} dB of drive brings {what} to {:.1} LUFS (target {:.1}), true peak {:.2} dBTP.", g0, l0, target, tp));
    Ok(Assisted { values: v, explain, lufs: l0, true_peak_db: tp, renders })
}
