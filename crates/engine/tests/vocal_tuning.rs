//! Autotune on made test voices (a pulsing source through vowel filters, with breath, consonants,
//! slides and vibrato): octave errors, how soon a note is on pitch, how clean hard tuning is; and
//! how much every sound of "Record vocals" delays the singer in their own headphones.
//!
//! `cargo test -p wave-engine --test vocal_tuning -- --nocapture` prints the tables.

use std::sync::Arc;

use wave_engine::catalog::{load_preset, new_fx, param_block, presets};
use wave_engine::dsp::suite::studio;
use wave_engine::processor::{ProcessCtx, Processor, METERS};
use wave_engine::*;

const SR: f32 = 48_000.0;

fn hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}
fn midi(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

struct Rnd(u32);
impl Rnd {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// A made voice: `pitch` (MIDI per sample; ≤ 0 silence, −1 an "s"), amount of `breath` (0..1).
struct Voice {
    x: Vec<f32>,
    pitch: Vec<f32>,
}

fn voice(pitch: Vec<f32>, breath: f32) -> Voice {
    let mut rnd = Rnd(0x1357_9bdf);
    // vowel: three resonances in a row, slowly moving between "ah" and "eh"
    let mut st = [[0f32; 2]; 3];
    let (mut ph, mut env, mut prev_g, mut hiss) = (0f64, 0f32, 0f32, 0f32);
    let mut x = Vec::with_capacity(pitch.len());
    for (i, &m) in pitch.iter().enumerate() {
        let voiced = m > 0.0;
        env += ((voiced as u8 as f32) - env) * (1.0 - (-1.0 / (0.006 * SR)).exp());
        let f = if voiced { hz(m) } else { 0.0 };
        // a cycle to cycle wobble of 0.3 %, as in a real throat
        ph += (f * (1.0 + 0.003 * rnd.next())) as f64 / SR as f64;
        ph = ph.fract();
        let p = ph as f32;
        // glottal flow: opens over 40 % of the cycle, closes over 16 %
        let g = if p < 0.4 {
            0.5 - 0.5 * (std::f32::consts::PI * p / 0.4).cos()
        } else if p < 0.56 {
            (std::f32::consts::FRAC_PI_2 * (p - 0.4) / 0.16).cos()
        } else {
            0.0
        };
        let mut y = (g - prev_g) * 4.0 * SR / 48_000.0;
        prev_g = g;
        y = y * (1.0 - 0.6 * breath) + breath * f / 1000.0 * rnd.next() * (0.4 + 0.6 * g);
        let sway = (i as f32 / SR * 1.7).sin();
        for (k, (fc, bw)) in [(650.0 + 80.0 * sway, 90.0), (1250.0 + 250.0 * sway, 110.0), (2600.0, 160.0)].into_iter().enumerate() {
            let r = (-std::f32::consts::PI * bw / SR).exp();
            let a1 = 2.0 * r * (std::f32::consts::TAU * fc / SR).cos();
            let out = y * (1.0 - a1 + r * r) + a1 * st[k][0] - r * r * st[k][1];
            st[k] = [out, st[k][0]];
            y = out;
        }
        let n = rnd.next();
        let s = if m == -1.0 { 0.12 * (n - hiss) } else { 0.0 };
        hiss = n;
        x.push(y * env * 1.6 + s + 0.0005 * n);
    }
    let peak = x.iter().fold(0f32, |a, v| a.max(v.abs()));
    x.iter_mut().for_each(|v| *v *= 0.5 / peak);
    Voice { x, pitch }
}

/// Notes as (seconds, MIDI), one after another.
fn notes(list: &[(f32, f32)]) -> Vec<f32> {
    list.iter().flat_map(|&(d, m)| std::iter::repeat_n(m, (d * SR) as usize)).collect()
}

fn cases() -> Vec<(&'static str, Voice)> {
    let wob = |mut p: Vec<f32>, depth: f32| {
        for (i, m) in p.iter_mut().enumerate().filter(|(_, m)| **m > 0.0) {
            *m += depth * (std::f32::consts::TAU * 5.5 * i as f32 / SR).sin();
        }
        p
    };
    let slide = |a: f32, b: f32, s: f32| (0..(s * SR) as usize).map(move |i| a + (b - a) * i as f32 / (s * SR));
    let melody = |at: f32| {
        notes(&[(0.1, 0.0), (0.45, at + 0.35), (0.08, -1.0), (0.4, at + 2.65), (0.1, 0.0), (0.4, at + 4.65), (0.35, at - 0.35), (0.1, 0.0)])
    };
    // a syllable every 125 ms: 25 ms of consonant, 100 ms of note
    let fast = |at: f32| {
        let steps = [0.3, 0.25, 3.3, 2.7, 0.3, 5.3, 4.7, 3.2, 0.2, 0.3, -1.7, 0.3];
        notes(&steps.iter().flat_map(|s| [(0.025, -1.0), (0.1, at + s)]).collect::<Vec<_>>())
    };
    let mut slides = notes(&[(0.1, 0.0), (0.3, 50.0)]);
    slides.extend(slide(50.0, 57.0, 0.15));
    slides.extend(notes(&[(0.3, 57.0)]));
    slides.extend(slide(57.0, 45.2, 0.3));
    slides.extend(notes(&[(0.3, 45.2), (0.1, 0.0)]));
    vec![
        ("very low (82 Hz)", voice(melody(40.0), 0.05)),
        ("low (110 Hz)", voice(wob(melody(45.0), 0.12), 0.05)),
        ("middle (175 Hz)", voice(wob(melody(53.0), 0.12), 0.05)),
        ("high (350 Hz)", voice(wob(melody(65.0), 0.12), 0.05)),
        ("very high (620 Hz)", voice(melody(75.0), 0.05)),
        ("breathy (130 Hz)", voice(melody(48.0), 0.6)),
        ("breathy (290 Hz)", voice(melody(62.0), 0.6)),
        ("fast syllables (110 Hz)", voice(fast(45.0), 0.1)),
        ("fast syllables (220 Hz)", voice(fast(57.0), 0.1)),
        ("slides", voice(slides, 0.05)),
    ]
}

/// The pitch of `x` around `at`, near `guess` (MIDI, ±8 semitones and an octave either way), by
/// autocorrelation of 40 ms: `None` when nothing repeats.
fn pitch_at(x: &[f32], at: usize, guess: f32) -> Option<f32> {
    let len = 1920.min(at.min(x.len().saturating_sub(at)) * 2);
    let (lo, hi) = ((SR / hz(guess + 14.0)) as usize, (SR / hz(guess - 14.0)) as usize);
    if len < 1900 || hi * 2 > len * 2 || at + len / 2 + hi >= x.len() {
        return None;
    }
    let a = at - len / 2;
    let score = |lag: usize| {
        let (mut ab, mut aa, mut bb) = (0f64, 1e-12f64, 1e-12f64);
        let from = a.saturating_sub(lag / 2);
        for k in from..from + len {
            let (p, q) = (x[k] as f64, x[k + lag] as f64);
            ab += p * q;
            aa += p * p;
            bb += q * q;
        }
        (ab / (aa * bb).sqrt()) as f32
    };
    let s: Vec<f32> = (lo..=hi).map(score).collect();
    let top = s.iter().fold(f32::MIN, |a, &b| a.max(b));
    if top < 0.6 {
        return None;
    }
    // the shortest lag nearly as good as the best is the cycle
    let near = top - 0.015 - 0.4 * (1.0 - top);
    let i = (1..s.len() - 1).find(|&i| s[i] > near && s[i] >= s[i - 1] && s[i] >= s[i + 1])?;
    let den = s[i - 1] - 2.0 * s[i] + s[i + 1];
    let off = if den.abs() > 1e-9 { 0.5 * (s[i - 1] - s[i + 1]) / den } else { 0.0 };
    Some(midi(SR / ((lo + i) as f32 + off)))
}

struct Out {
    y: Vec<f32>,
    /// what the detector said, every 128 samples (Hz, 0 = no note)
    seen: Vec<f32>,
}

fn run(p: &mut dyn Processor, x: &[f32]) -> Out {
    let (mut y, mut r) = (x.to_vec(), x.to_vec());
    let mut seen = vec![];
    let c = ProcessCtx { sample_rate: SR, bpm: 120.0, beat: 0.0, playing: true };
    for (l, r) in y.chunks_mut(128).zip(r.chunks_mut(128)) {
        p.process(l, r, &c);
        let mut m = [0.0; METERS];
        p.meters(&mut m);
        seen.push(m[0]);
    }
    Out { y, seen }
}

/// Loudness curve of a sound: rectified, smoothed over some 10 ms.
fn loudness(x: &[f32]) -> Vec<f32> {
    let k = 1.0 - (-1.0 / (0.004 * SR)).exp();
    let mut s = [0f32; 3];
    x.iter()
        .map(|v| {
            let mut y = v.abs();
            for z in &mut s {
                *z += (y - *z) * k;
                y = *z;
            }
            y
        })
        .collect()
}

/// How much later `y` is heard than `x` (ms): where their loudness curves match best.
fn heard_late(x: &[f32], y: &[f32]) -> f32 {
    let (a, b) = (loudness(x), loudness(y));
    let score = |lag: usize| {
        let (mut ab, mut aa, mut bb) = (0f64, 1e-12, 1e-12);
        for i in (0..a.len().min(b.len()) - lag).step_by(8) {
            let (p, q) = (a[i] as f64, b[i + lag] as f64);
            ab += p * q;
            aa += p * p;
            bb += q * q;
        }
        ab / f64::sqrt(aa * bb)
    };
    let best = (0..4000).step_by(4).map(|l| (score(l), l)).max_by(|p, q| p.0.total_cmp(&q.0)).unwrap().1;
    best as f32 / SR * 1000.0
}

/// A note at `m` that keeps swelling and sinking.
fn rapped(m: f32) -> Voice {
    let mut v = voice(notes(&[(0.05, 0.0), (1.9, m), (0.05, 0.0)]), 0.05);
    for (i, s) in v.x.iter_mut().enumerate() {
        let t = i as f32 / SR;
        *s *= 0.55 + 0.25 * (std::f32::consts::TAU * 4.3 * t).sin() + 0.2 * (std::f32::consts::TAU * 7.1 * t).sin();
    }
    v
}

/// The effect as the engine builds it.
fn built(f: &Fx) -> Box<dyn Processor> {
    let mut p = wave_engine::dsp::create(f.kind).unwrap();
    if f.kind.is_suite() {
        let _ = p.swap_data(studio::values_data(f.kind, &studio::values(f, None)).unwrap());
        p.prepare(SR, 128);
    } else {
        p.prepare(SR, 128);
        p.set_params(&param_block(f));
    }
    p
}

fn fx(kind: FxKind, set: &[(&str, f64)]) -> Fx {
    let mut f = new_fx(1, kind, 120.0);
    for (k, v) in set {
        assert!(f.params.contains_key(*k), "{k}");
        f.params.insert((*k).into(), *v);
    }
    f
}

/// One held note of a test voice: samples `from..to`, on `target` when tuned.
struct Held {
    from: usize,
    to: usize,
    target: f32,
}

fn held(v: &Voice) -> Vec<Held> {
    let p = &v.pitch;
    let (mut out, mut from) = (vec![], 0);
    for i in 1..=p.len() {
        if i == p.len() || (p[i] - p[i - 1]).abs() > 0.1 {
            if p[from] > 0.0 && i - from > (0.09 * SR) as usize {
                let mean = p[from..i].iter().sum::<f32>() / (i - from) as f32;
                // (a slide is no held note: its ends are)
                if p[from..i].iter().any(|m| (m - mean).abs() > 1.0) {
                    let len = (0.28 * SR) as usize;
                    out.push(Held { from, to: from + len, target: p[from].round() });
                    from = i;
                    out.push(Held { from: i - len, to: i, target: p[i - 1].round() });
                    continue;
                }
                out.push(Held { from, to: i, target: mean.round() });
            }
            from = i;
        }
    }
    out
}

/// How a corrector did on one voice.
struct Score {
    /// share of the readings an octave (over 7 semitones) off, and of notes read as none
    octave: f32,
    missed: f32,
    /// time from a note's start until it is within 22 cents and stays, median and worst (ms)
    settle: f32,
    settle_max: f32,
    /// after that: median distance to the note (cents) and share of time over 40 cents off
    off: f32,
    out_of_tune: f32,
    /// how well the cycles repeat, the tuned voice's less the raw one's
    clean: f32,
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f32::NAN)
}

/// Correlation of 30 ms around `at` with one cycle later.
fn repeats(x: &[f32], at: usize, m: f32) -> f32 {
    let t = (SR / hz(m)).round() as usize;
    (t - t / 40 - 1..=t + t / 40 + 1)
        .map(|lag| {
            let (mut ab, mut aa, mut bb) = (0f64, 1e-12f64, 1e-12f64);
            for k in at - 720..(at + 720).min(x.len() - lag) {
                ab += x[k] as f64 * x[k + lag] as f64;
                aa += (x[k] as f64).powi(2);
                bb += (x[k + lag] as f64).powi(2);
            }
            (ab / (aa * bb).sqrt()) as f32
        })
        .fold(f32::MIN, f32::max)
}

fn score(f: &Fx, v: &Voice) -> Score {
    let mut p = built(f);
    let lat = wave_engine::catalog::latency(f, SR);
    let mut x = v.x.clone();
    x.extend(std::iter::repeat_n(0.0, lat + 4800));
    let o = run(&mut *p, &x);
    let (mut bad, mut none, mut all) = (0, 0, 0);
    for (b, &s) in o.seen.iter().enumerate() {
        let now = b * 128;
        // the reading is of some moment of the last 70 ms: judged only when a note filled them
        if now < 3360 || now >= v.pitch.len() || v.pitch[now - 3360..now].iter().any(|m| *m <= 0.0) {
            continue;
        }
        all += 1;
        if s <= 0.0 {
            none += 1;
        } else if v.pitch[now - 3360..now].iter().step_by(64).all(|m| (midi(s) - m).abs() > 7.0) {
            bad += 1;
        }
    }
    let y = &o.y[lat..];
    let (mut settle, mut off, mut clean, mut wrong) = (vec![], vec![], vec![], 0);
    for h in held(v) {
        let at: Vec<usize> = (h.from + 960..h.to.saturating_sub(960)).step_by(96).collect();
        let e: Vec<f32> = at.iter().map(|&i| pitch_at(y, i, h.target).map_or(1200.0, |m| (m - h.target) * 100.0)).collect();
        let on = (0..e.len()).find(|&i| e[i..(i + 20).min(e.len())].iter().all(|c| c.abs() < 22.0)).unwrap_or(e.len());
        settle.push(at.get(on).map_or((h.to - h.from) as f32, |i| (i - h.from) as f32) / SR * 1000.0);
        for (i, c) in e.iter().enumerate().skip(on) {
            off.push(c.abs());
            wrong += (c.abs() > 40.0) as usize;
            if i % 5 == 0 && at[i] + 2400 < y.len() {
                clean.push(repeats(y, at[i], h.target) - repeats(&v.x, at[i], v.pitch[at[i]]));
            }
        }
    }
    let n = off.len().max(1) as f32;
    Score {
        octave: 100.0 * bad as f32 / all.max(1) as f32,
        missed: 100.0 * none as f32 / all.max(1) as f32,
        settle_max: settle.iter().fold(0.0, |a: f32, b| a.max(*b)),
        settle: median(&mut settle),
        off: median(&mut off),
        out_of_tune: 100.0 * wrong as f32 / n,
        clean: clean.iter().sum::<f32>() / clean.len().max(1) as f32,
    }
}

/// The hard-tune effect of each corrector: the old Tune, Lyric for playback, Lyric heard live.
fn tuners() -> [(&'static str, Fx); 3] {
    let lyric = |live: f64| {
        fx(
            FxKind::Lyric,
            &[
                ("tune.speed", 0.0),
                ("tune.flavour", 1.0),
                ("tune.flex", 0.0),
                ("tune.vibrato", -100.0),
                ("tune.key", 1.0),
                ("tune.scale", 1.0),
                ("tune.detect", live),
            ],
        )
    };
    [
        ("Tune", fx(FxKind::Tune, &[("retune", 0.0), ("flex", 0.0), ("vibrato", 0.0), ("humanize", 0.0), ("scale", 0.0)])),
        ("Lyric", lyric(0.0)),
        ("Lyric Live", lyric(1.0)),
    ]
}

#[test]
fn hard_tuning_lands_on_the_note_without_octave_errors() {
    for (name, f) in tuners() {
        println!("{name}\n{:26} octave%  none%  settle ms (worst)  off ct  >40ct %  clean", "");
        for (voice, v) in cases() {
            let s = score(&f, &v);
            println!(
                "{voice:26} {:6.1} {:6.1} {:8.0} {:8.0} {:8.1} {:8.1} {:+8.3}",
                s.octave, s.missed, s.settle, s.settle_max, s.off, s.out_of_tune, s.clean
            );
            let breathy = voice.starts_with("breathy");
            let what = format!("{name}, {voice}");
            assert!(s.octave <= if breathy { 12.0 } else { 4.0 }, "{what}: {} % read an octave off", s.octave);
            assert!(s.settle <= if breathy { 90.0 } else { 45.0 }, "{what}: on the note after {} ms", s.settle);
            assert!(breathy || s.settle_max <= 110.0, "{what}: a note takes {} ms", s.settle_max);
            assert!(s.off <= 8.0, "{what}: {} cents off", s.off);
            assert!(s.out_of_tune <= if breathy { 15.0 } else { 2.0 }, "{what}: {} % of the time out of tune", s.out_of_tune);
            assert!(s.clean >= -0.03, "{what}: the cycles no longer repeat ({})", s.clean);
        }
    }
}

// ------------------------------------------------------------------ delay in the headphones

/// "Record vocals" as the app sets it up (`ui/src/state/vocalRec.ts`): the sounds, each with its
/// Lyric preset and its grit (a Saturator preset), read from there.
fn sounds() -> Vec<(String, Option<String>, Option<String>)> {
    let src = include_str!("../../../ui/src/state/vocalRec.ts");
    let list = &src[src.find("export const VOCAL_SOUNDS").expect("the list of sounds")..];
    let list = &list[..list.find("] as const").expect("its end")];
    let field = |line: &str, key: &str| {
        let at = line.find(&format!("{key}: '"))? + key.len() + 3;
        Some(line[at..at + line[at..].find('\'')?].to_string())
    };
    list.lines().filter_map(|l| Some((field(l, "name")?, field(l, "lyric"), field(l, "grit")))).collect()
}

fn preset(kind: FxKind, name: &str, id: Id) -> Fx {
    let i = presets(kind).iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no preset {name}"));
    let mut f = new_fx(id, kind, 120.0);
    assert!(load_preset(&mut f, i, 120.0));
    f
}

/// What the singer hears of `x`, sung into an armed track with `fx` on its mixer track (a low cut
/// at 90 Hz too), 128 frames at a time: the engine's own part, without the buffers.
fn monitored(fx: Vec<Fx>, x: &[f32]) -> Vec<f32> {
    let mut p = Project::routed();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    p.tracks.iter_mut().for_each(|t| t.arm = false);
    p.tracks[0].arm = true;
    p.key = Some(0);
    let ins = p.tracks[0].insert;
    let m = p.inserts.iter_mut().find(|m| m.id == ins).unwrap();
    m.fx = fx;
    m.eq.hp = 90.0;
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR, 128);
    e.set_transport(None, None, None, Some(true));
    let mut out = Vec::with_capacity(x.len());
    let (mut l, mut r) = ([0f32; 128], [0f32; 128]);
    for c in x.chunks(128) {
        rt.process(&mut l[..c.len()], &mut r[..c.len()], Some((c, c)));
        out.extend_from_slice(&l[..c.len()]);
    }
    out
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

/// The buffers alone take 5.3 ms at 128 frames (one in, one out), so a sound may add 4.6. What
/// the devices and the reserve against dropouts take: docs/stinstudio/vocal-delay.md.
#[test]
fn every_sound_of_record_vocals_is_heard_within_10_ms_at_a_small_buffer() {
    let list = sounds();
    assert!(list.len() >= 5, "{list:?}");
    println!("{:18} consonant  110 Hz  150 Hz  220 Hz   loudness", "");
    for (name, lyric, grit) in list {
        // without the echo and the room: they are meant to come later
        let chain = |space: bool| {
            let mut fx = vec![preset(FxKind::Fet, "Wokal — z przodu", 900)];
            if let Some(l) = &lyric {
                let mut f = preset(FxKind::Lyric, l, 901);
                f.params.insert("tune.detect".into(), 1.0);
                if !space {
                    f.params.insert("throw.send".into(), 0.0);
                }
                fx.push(f);
            }
            if let Some(g) = &grit {
                fx.push(preset(FxKind::Sat, g, 902));
            }
            fx
        };
        // a consonant: one burst after silence
        let mut burst = vec![0f32; 24_000];
        let mut rnd = Rnd(77);
        burst[12_000..12_400].iter_mut().for_each(|v| *v = 0.4 * rnd.next());
        let y = monitored(chain(false), &burst);
        let start = y.iter().position(|v| v.abs() > 0.02).expect("the burst comes through");
        let consonant = (start as f32 - 12_000.0).max(0.0) / SR * 1000.0;
        // notes a third of a semitone beside the scale, so that every one is being tuned
        let late: Vec<f32> = [45.33, 50.33, 57.33]
            .iter()
            .map(|&m| {
                let x = rapped(m).x;
                let y = monitored(chain(false), &x);
                // against the same chain without the tuner: a compressor moves the loudness curve
                let bare = monitored(chain(false).into_iter().filter(|f| f.kind != FxKind::Lyric && f.kind != FxKind::Sat).collect(), &x);
                heard_late(&bare, &y)
            })
            .collect();
        let x = rapped(50.33).x;
        let gain = 20.0 * (rms(&monitored(chain(false), &x)) / rms(&monitored(chain(false)[..1].to_vec(), &x))).log10();
        println!("{name:18} {consonant:6.1} ms {:7.1} {:7.1} {:7.1}   {gain:+.1} dB", late[0], late[1], late[2]);
        assert!(consonant < 1.0, "{name}: a consonant comes {consonant} ms late");
        assert!(late.iter().all(|&l| l < 4.6), "{name}: {late:?} ms");
        assert!(gain.abs() < 2.5, "{name}: {gain} dB louder or softer than without it");
        // and with everything on it stays clean and bounded
        let full = monitored(chain(true), &x);
        assert!(full.iter().all(|v| v.is_finite() && v.abs() < 1.5), "{name}");
    }
}

// ------------------------------------------------------------------ the whole-chain presets

/// A preset of `ui/src/lib/vocalPresets.json` as the app builds it (`ui/src/state/vocalChain.ts`). `space`: with
/// doubles, echo and room, which are meant to come after the voice.
fn whole_chain(p: &serde_json::Value, space: bool) -> Vec<Fx> {
    let mut id = 900;
    let mut make = |kind: FxKind, set: &[(&str, f64)]| {
        id += 1;
        let mut f = new_fx(id, kind, 120.0);
        f.preset = None;
        f.params = wave_engine::catalog::default_params(kind);
        for (k, v) in set {
            assert!(f.params.insert((*k).into(), *v).is_some(), "{kind:?} has no {k}");
        }
        f
    };
    let n = |s: &str, k: &str| p[s][k].as_f64().unwrap_or_else(|| panic!("{s}.{k} in {}", p["name"]));
    let mut fx = vec![make(
        FxKind::Deess,
        &[("thr", -10.0), ("range", n("clean", "range")), ("freq", n("clean", "freq")), ("look", 0.0), ("detect", 1.0)],
    )];
    if let Some(t) = p["tune"].as_object() {
        let mut f = make(FxKind::Lyric, &[("tune.detect", 1.0)]);
        for (k, v) in t {
            assert!(f.params.insert(k.clone(), v.as_f64().unwrap()).is_some(), "no {k}");
        }
        fx.push(f);
    }
    let drive = n("punch", "drive");
    fx.push(make(
        FxKind::Fet,
        &[
            ("input", 14.0 + drive),
            ("output", -4.0 - 0.6 * drive),
            ("ratio", n("punch", "ratio")),
            ("attack", n("punch", "attack")),
            ("release", n("punch", "release")),
            ("mix", p["punch"]["mix"].as_f64().unwrap_or(100.0)),
        ],
    ));
    let mut eq = make(FxKind::Eq, &[("out", p["trim"].as_f64().unwrap())]);
    let e = p["eq"].as_array().unwrap();
    let mut b = wave_engine::catalog::default_bands();
    (b[0].on, b[0].f) = (true, e[0].as_f64().unwrap());
    for i in 1..6 {
        b[i].g = e[i].as_f64().unwrap();
    }
    if let Some(hc) = e[6].as_f64() {
        (b[6].on, b[6].f) = (true, hc);
    }
    eq.bands = Some(b);
    if p["dirt"].is_object() {
        fx.push(make(
            FxKind::Sat,
            &[("style", n("dirt", "style")), ("drive", n("dirt", "drive")), ("punish", n("dirt", "punish")), ("mix", n("dirt", "mix"))],
        ));
    }
    // after the dirt: it shapes what that adds, and its gain sets the loudness. The limiter only works on playback: it needs a
    // look ahead, and what adds a delay is left out while singing
    fx.push(eq);
    fx.push(make(FxKind::Limit, &[("gain", p["limit"].as_f64().unwrap()), ("look", 1.0)]));
    if space {
        if p["double"].is_object() {
            fx.push(make(FxKind::Chorus, &["mode", "rate", "depth", "delay", "width", "mix"].map(|k| (k, n("double", k)))));
        }
        if p["echo"].is_object() {
            fx.push(make(FxKind::Delay, &["beats", "fb", "mix", "cutoff", "model", "duck"].map(|k| (k, n("echo", k)))));
        }
        if p["space"].is_object() {
            fx.push(make(FxKind::Reverb, &["size", "pre", "mix", "space", "hi", "duck"].map(|k| (k, n("space", k)))));
        }
    }
    fx
}

#[test]
fn every_whole_chain_preset_is_quick_even_in_loudness_and_unlike_the_others() {
    let list: Vec<serde_json::Value> = {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/lib/vocalPresets.json");
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    };
    assert!(list.len() >= 18);
    let mut burst = vec![0f32; 24_000];
    let mut rnd = Rnd(77);
    burst[12_000..12_400].iter_mut().for_each(|v| *v = 0.4 * rnd.next());
    let x = rapped(50.33).x;
    let plain = rms(&x);
    let mut faces: Vec<(String, Vec<f32>)> = Vec::new();
    let mut bad = Vec::new();
    println!("{:15} consonant  tuned late  loudness  peak   tail", "");
    for p in &list {
        let name = p["name"].as_str().unwrap();
        let y = monitored(whole_chain(p, false), &burst);
        let start = y.iter().position(|v| v.abs() > 0.02).expect("the burst comes through");
        let consonant = (start as f32 - 12_000.0).max(0.0) / SR * 1000.0;
        let dry = monitored(whole_chain(p, false), &x);
        let bare = monitored(
            whole_chain(p, false).into_iter().filter(|f| !matches!(f.kind, FxKind::Lyric | FxKind::Sat | FxKind::Limit)).collect(),
            &x,
        );
        let late = heard_late(&bare, &dry);
        let full = monitored(whole_chain(p, true), &x);
        let loud = 20.0 * (rms(&full) / plain).log10();
        let peak = full.iter().fold(0f32, |a, v| a.max(v.abs()));
        // what is still heard after the voice stops, against the voice
        let tail = 20.0 * (rms(&full[full.len() - 2400..]) / rms(&full)).max(1e-6).log10();
        println!("{name:15} {consonant:6.1} ms {late:8.1} ms {loud:+7.1} dB  {peak:5.2} {tail:6.1} dB");
        if consonant >= 2.5 || late >= 4.6 {
            bad.push(format!("{name}: {consonant} / {late} ms late"));
        }
        if !full.iter().all(|v| v.is_finite()) || peak > 1.2 {
            bad.push(format!("{name}: peak {peak}"));
        }
        // a face: the voice's level in eight bands, and the tail
        let mut face: Vec<f32> = (0..8)
            .map(|k| {
                let f = 120.0 * 2f32.powf(k as f32 * 0.93);
                let w = std::f32::consts::TAU * f / SR;
                let (mut a, mut b2) = (0f64, 0f64);
                // energy near f, over short blocks
                for c in full.chunks(512) {
                    let (mut re, mut im) = (0f32, 0f32);
                    for (i, v) in c.iter().enumerate() {
                        re += v * (w * i as f32).cos();
                        im += v * (w * i as f32).sin();
                    }
                    a += (re * re + im * im) as f64;
                    b2 += c.iter().map(|v| (v * v) as f64).sum::<f64>() * 512.0;
                }
                10.0 * ((a / b2.max(1e-12)).max(1e-7) as f32).log10()
            })
            .collect();
        face.push(tail.max(-60.0) * 0.5);
        face.push(loud);
        faces.push((name.into(), face));
        if (loud - TARGET).abs() > 1.5 {
            bad.push(format!("{name}: {loud:+.1} dB, not {TARGET:+.1}"));
        }
    }
    for i in 0..faces.len() {
        for j in 0..i {
            let d = (faces[i].1.iter().zip(&faces[j].1).map(|(a, b)| (a - b) * (a - b)).sum::<f32>() / 10.0).sqrt();
            if d < 0.8 {
                bad.push(format!("{} sounds like {} ({d:.2})", faces[i].0, faces[j].0));
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}
/// How much louder than the bare voice every preset is, in dB: switching never jumps.
const TARGET: f32 = -1.0;
