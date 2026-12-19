//! Compass tests on synthetic songs: a house arrangement built from parts that come and go on
//! the 8-bar grid, so where the sections are and how the energy moves are known exactly.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use super::sections::SectionKind;
use super::song::*;

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

fn hz(midi: f32) -> f32 {
    440.0 * 2f32.powf((midi - 69.0) / 12.0)
}

/// Which parts play in a bar.
#[derive(Clone, Copy, Default)]
pub(crate) struct Parts {
    pub kick: bool,
    pub bass: bool,
    pub hats: bool,
    pub pad: bool,
    pub lead: bool,
    /// 0..1 through a build: riser noise and a snare roll that speeds up
    pub riser: Option<f32>,
}

/// A song from a part list per bar at `bpm`, after `lead_in` seconds of silence. Chords cycle
/// Am Dm E Am (one per bar).
pub(crate) fn song(bars: &[Parts], bpm: f64, sr: u32, lead_in: f64) -> Vec<f32> {
    let beat = 60.0 / bpm;
    let bar_s = beat * 4.0;
    let n = ((lead_in + bars.len() as f64 * bar_s + 0.5) * sr as f64) as usize;
    let mut out = vec![0f32; n * 2];
    let mut rng = Rng(7);
    let chords: [[f32; 3]; 4] = [[57.0, 60.0, 64.0], [62.0, 65.0, 69.0], [56.0, 59.0, 64.0], [57.0, 60.0, 64.0]];
    let roots = [45.0f32, 50.0, 40.0, 45.0];
    let sr_f = sr as f64;
    let tau = std::f32::consts::TAU;
    let mut last = 0f32;
    for i in 0..n {
        let t = i as f64 / sr_f - lead_in;
        if t < 0.0 {
            continue;
        }
        let bar = (t / bar_s) as usize;
        let Some(p) = bars.get(bar) else { continue };
        let tb = t - bar as f64 * bar_s; // seconds into the bar
        let tbeat = (t % beat) as f32;
        let t8 = (t % (beat / 2.0)) as f32;
        let ch = bar % 4;
        let mut x = 0f32;
        if p.kick {
            let f = 50.0 + 120.0 * (-tbeat * 30.0).exp();
            x += 0.8 * (tau * f * tbeat).sin() * (-tbeat * 9.0).exp();
        }
        if p.bass && t8 >= 0.0 && ((t / (beat / 2.0)) as usize) % 2 == 1 {
            let f = hz(roots[ch]);
            let env = (-t8 * 6.0).exp();
            x += 0.45 * env * ((tau * f * t8).sin() + 0.4 * (tau * 2.0 * f * t8).sin());
        }
        let noise = rng.next();
        let hp = noise - last;
        last = noise;
        if p.hats && ((t / (beat / 2.0)) as usize) % 2 == 1 {
            x += 0.25 * hp * (-t8 * 60.0).exp();
        }
        if p.pad {
            let tt = tb as f32;
            for m in chords[ch] {
                x += 0.07 * (tau * hz(m) * tt).sin();
            }
            x += 0.08 * (tau * hz(roots[ch] + 12.0) * tt).sin();
        }
        if p.lead {
            let f = hz(chords[ch][2] + 12.0);
            let ph = (f * tb as f32).fract();
            x += 0.12 * (2.0 * ph - 1.0);
        }
        if let Some(r0) = p.riser {
            let r = (r0 + tb as f32 / bar_s as f32 / 8.0).min(1.0);
            x += 0.15 * r * r * hp;
            // a snare roll: quarter notes, then 8ths, then 16ths
            let div = if r < 0.5 {
                1.0
            } else if r < 0.75 {
                2.0
            } else {
                4.0
            };
            let ts = (t % (beat / div)) as f32;
            x += (0.12 + 0.2 * r) * noise * (-ts * 40.0).exp();
        }
        out[2 * i] = x * 0.5;
        out[2 * i + 1] = x * 0.5;
    }
    out
}

/// Intro 8 (kick), Groove 8 (kick, bass, hats), Break 8 (pad), Build 8 (pad + riser), Drop 16
/// (everything), Outro 8 (kick and hats).
pub(crate) fn house_layout() -> Vec<Parts> {
    let mut v = vec![];
    let k = Parts { kick: true, ..Default::default() };
    let g = Parts { kick: true, bass: true, hats: true, ..Default::default() };
    let b = Parts { pad: true, ..Default::default() };
    let d = Parts { kick: true, bass: true, hats: true, pad: true, lead: true, riser: None };
    let o = Parts { kick: true, hats: true, ..Default::default() };
    v.extend(std::iter::repeat_n(k, 8));
    v.extend(std::iter::repeat_n(g, 8));
    v.extend(std::iter::repeat_n(b, 8));
    v.extend((0..8).map(|i| Parts { pad: true, riser: Some(i as f32 / 8.0), ..Default::default() }));
    v.extend(std::iter::repeat_n(d, 16));
    v.extend(std::iter::repeat_n(o, 8));
    v
}

pub(crate) const TRUE_EDGES: [u32; 6] = [0, 8, 16, 24, 32, 48];

pub(crate) fn job(audio: Vec<f32>, sr: u32, grid: Option<Grid>) -> SongJob {
    SongJob { audio: Arc::new(audio), sample_rate: sr, grid, layers: None }
}

fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

#[test]
fn sections_land_on_the_bar_lines_of_the_project_grid() {
    for sr in [22_050u32, 48_000] {
        let layout = house_layout();
        let audio = song(&layout, 128.0, sr, 0.0);
        let dur = audio.len() as f64 / 2.0 / sr as f64;
        let grid = Grid::constant(128.0, 0.0, 4.0, dur);
        let a = analyze(&job(audio, sr, Some(grid)), &AtomicBool::new(false)).unwrap();
        let starts: Vec<u32> = a.sections.iter().map(|s| s.section.start_bar).collect();
        assert_eq!(starts, TRUE_EDGES, "{sr} Hz: {:?}", a.sections);
        let kinds: Vec<SectionKind> = a.sections.iter().map(|s| s.section.kind).collect();
        use SectionKind::*;
        assert_eq!(kinds, vec![Intro, Groove, Break, Build, Drop, Outro], "{sr} Hz");
        assert!(!a.tempo_measured);
    }
}

#[test]
fn energy_follows_the_build_into_the_drop() {
    let sr = 22_050;
    let audio = song(&house_layout(), 128.0, sr, 0.0);
    let dur = audio.len() as f64 / 2.0 / sr as f64;
    let a = analyze(&job(audio, sr, Some(Grid::constant(128.0, 0.0, 4.0, dur))), &AtomicBool::new(false)).unwrap();
    let e = &a.energy;
    let (intro, groove, brk, build, drop) = (mean(&e[0..8]), mean(&e[8..16]), mean(&e[16..24]), &e[24..32], mean(&e[32..48]));
    assert!(e.iter().all(|v| (1.0..=10.0).contains(v)));
    assert!(drop > groove + 0.5 && groove > intro && groove > brk, "{e:?}");
    assert!(build[6..].iter().sum::<f32>() > build[..2].iter().sum::<f32>() + 0.8, "the build rises: {build:?}");
    assert!(drop > mean(build) + 1.0, "the drop is above the build");
    assert!(drop >= 8.0, "the drop is near the top: {drop}");
    assert!((5..=10).contains(&a.song_energy));
}

#[test]
fn energy_rises_as_layers_come_in() {
    let sr = 22_050;
    let step = |k| Parts { kick: true, hats: k >= 1, bass: k >= 2, pad: k >= 3, lead: k >= 4, riser: None };
    let layout: Vec<Parts> = (0..40).map(|b| step(b / 8)).collect();
    let audio = song(&layout, 124.0, sr, 0.0);
    let dur = audio.len() as f64 / 2.0 / sr as f64;
    let a = analyze(&job(audio, sr, Some(Grid::constant(124.0, 0.0, 4.0, dur))), &AtomicBool::new(false)).unwrap();
    let per: Vec<f32> = (0..5).map(|s| mean(&a.energy[s * 8..s * 8 + 8])).collect();
    assert!(per.windows(2).all(|w| w[1] > w[0]), "{per:?}");
}

#[test]
fn key_and_chords_match_the_test_signal() {
    let sr = 22_050;
    let layout: Vec<Parts> = (0..8).map(|_| Parts { pad: true, bass: true, ..Default::default() }).collect();
    let audio = song(&layout, 120.0, sr, 0.0);
    let dur = audio.len() as f64 / 2.0 / sr as f64;
    let a = analyze(&job(audio, sr, Some(Grid::constant(120.0, 0.0, 4.0, dur))), &AtomicBool::new(false)).unwrap();
    assert_eq!(a.song_key(), Some((9, true)), "A minor: {:?}", a.key);
    let names: Vec<String> = a.chords.iter().take(8).map(|c| c.as_ref().map_or("-".into(), |c| c.name.clone())).collect();
    assert_eq!(names, ["Am", "Dm", "E", "Am", "Am", "Dm", "E", "Am"]);
    assert_eq!(a.chords_in(0, 8), ["Am", "Dm", "E", "Am"]);
}

#[test]
fn a_reference_without_a_grid_finds_its_tempo_downbeat_and_sections() {
    let sr = 22_050;
    let lead_in = 0.9; // the first downbeat is not at the start of the file
    let audio = song(&house_layout(), 126.0, sr, lead_in);
    let a = analyze(&job(audio, sr, None), &AtomicBool::new(false)).unwrap();
    assert!(a.tempo_measured);
    assert!((a.grid.bpm - 126.0).abs() < 0.5, "tempo {}", a.grid.bpm);
    let bar = 60.0 / 126.0 * 4.0;
    let beat = 60.0 / 126.0;
    // every section starts within a beat of one of the true section lines
    for s in &a.sections {
        let t = s.start_sec;
        let near = TRUE_EDGES.iter().map(|&b| (lead_in + b as f64 * bar - t).abs()).fold(f64::MAX, f64::min);
        assert!(near < beat || s.section.start_bar == 0, "section {:?} at {t:.2} s", s.section);
    }
    // and the drop is found
    let drop = a.sections.iter().find(|s| s.section.kind == SectionKind::Drop).expect("a drop");
    assert!((drop.start_sec - (lead_in + 32.0 * bar)).abs() < beat);
}

#[test]
fn results_are_cached_by_content_and_a_new_job_cancels_the_old() {
    let sr = 22_050;
    let layout: Vec<Parts> = (0..8).map(|_| Parts { kick: true, ..Default::default() }).collect();
    let audio = song(&layout, 128.0, sr, 0.0);
    let dur = audio.len() as f64 / 2.0 / sr as f64;
    let j = job(audio, sr, Some(Grid::constant(128.0, 0.0, 4.0, dur)));
    let cache = Arc::new(SongCache::default());
    let w = SongWorker::new(cache.clone());
    let k = w.submit(j.clone());
    let SongStatus::Ready(a) = w.wait(k, std::time::Duration::from_secs(120)) else { panic!("no result") };
    // a second ask is the same result, not a second analysis
    assert_eq!(w.submit(j.clone()), k);
    let SongStatus::Ready(b) = w.status(k) else { panic!("not cached") };
    assert!(Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&a, &cache.get_or_analyze(&j, &AtomicBool::new(true)).unwrap()));
    // the same analysis twice is identical
    assert_eq!(*a, analyze(&j, &AtomicBool::new(false)).unwrap());
    // a cancelled run says so
    assert_eq!(analyze(&j, &AtomicBool::new(true)).unwrap_err(), crate::errors::ERR_CANCELLED);
    // a different mix is a different key
    let mut other = (*j.audio).clone();
    other[1000] += 0.1;
    assert_ne!(job(other, sr, j.grid.clone()).key(), k);
}

#[test]
fn the_project_grid_follows_tempo_ramps_and_signatures() {
    let mut p = crate::model::Project::empty();
    p.bpm = 120.0;
    let g = Grid::of_project(&p, 32.0);
    assert_eq!(g.bars(), 8);
    assert!((g.secs[1] - 2.0).abs() < 1e-9 && (g.secs[8] - 16.0).abs() < 1e-9);
    // a 3/4 bar from beat 8 makes bars of three beats
    p.sig_points = vec![crate::model::SigPoint { beat: 8.0, num: 3, den: 4 }];
    let g = Grid::of_project(&p, 20.0);
    assert_eq!(&g.beats[..5], &[0.0, 4.0, 8.0, 11.0, 14.0]);
    assert_eq!(g.bar_of(g.secs[3] + 0.01), 3);
}
