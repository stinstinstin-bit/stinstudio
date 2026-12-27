//! Measurements and demo renders of the built-in synth (`crate::poly`).
//!
//!   cargo run --release -p wave-engine --example synth_lab -- alias
//!   cargo run --release -p wave-engine --example synth_lab -- levels
//!   cargo run --release -p wave-engine --example synth_lab -- clicks
//!   cargo run --release -p wave-engine --example synth_lab -- cpu
//!   cargo run --release -p wave-engine --example synth_lab -- demos <dir>
//!   cargo run --release -p wave-engine --example synth_lab -- filters
//!   cargo run --release -p wave-engine --example synth_lab -- analog <dir>

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use wave_engine::poly::params::{ix, Patch};
use wave_engine::poly::{lab, presets, tables, voice, SynthInst};
use wave_engine::synth::Dest;
use wave_engine::*;

const SR: f32 = 48000.0;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str).unwrap_or("") {
        "alias" => alias(),
        "warps" => warps(),
        "levels" => levels(),
        "clicks" => clicks(),
        "cpu" => cpu(),
        "clickdbg" => clickdbg(&args[1]),
        "demos" => demos(Path::new(args.get(1).map(String::as_str).unwrap_or("synth_demos"))),
        "filters" => filters(),
        "sweep" => sweep(Path::new(args.get(1).map(String::as_str).unwrap_or("synth_sweep"))),
        "analog" => analog(Path::new(args.get(1).map(String::as_str).unwrap_or("synth_analog"))),
        "expressive" => expressive(Path::new(args.get(1).map(String::as_str).unwrap_or("synth_expressive"))),
        "poly_leads" => poly_leads(Path::new(args.get(1).map(String::as_str).unwrap_or("synth_poly_leads"))),
        _ => eprintln!("usage: synth_lab alias|filters|levels|clicks|cpu|demos <dir>|analog <dir>|expressive <dir>|poly_leads <dir>"),
    }
}

fn mtof(k: f64) -> f64 {
    440.0 * 2f64.powf((k - 69.0) / 12.0)
}

fn alias() {
    println!("| MIDI | Hz | saw full | saw ≤20k | square full | square ≤20k | pulse 25% full |");
    println!("|---|---|---|---|---|---|---|");
    let mut worst = [f64::INFINITY; 5];
    for k in 24..=108 {
        let f = mtof(k as f64);
        let saw = voice::render_osc(tables::SAW, 0.0, f as f32, SR, SR as usize);
        let sq = voice::render_osc(tables::SQUARE, 0.0, f as f32, SR, SR as usize);
        let pw = voice::render_osc(tables::SQUARE, 0.555, f as f32, SR, SR as usize);
        let v = [
            lab::alias_snr(&saw, f, SR as f64, SR as f64 / 2.0),
            lab::alias_snr(&saw, f, SR as f64, 20000.0),
            lab::alias_snr(&sq, f, SR as f64, SR as f64 / 2.0),
            lab::alias_snr(&sq, f, SR as f64, 20000.0),
            lab::alias_snr(&pw, f, SR as f64, SR as f64 / 2.0),
        ];
        for (w, x) in worst.iter_mut().zip(v) {
            *w = w.min(x);
        }
        if k % 12 == 0 || k == 108 {
            println!("| {k} | {f:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |", v[0], v[1], v[2], v[3], v[4]);
        }
    }
    println!("| worst 24–108 | | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |", worst[0], worst[1], worst[2], worst[3], worst[4]);
}

/// Alias SNR (≤ 20 kHz) of the wavetables across their positions and of every warp, worst
/// over MIDI 36–96 (`synth_lab warps`).
fn warps() {
    println!("| wave / warp | pos 0 | pos 0.5 | pos 1 |");
    println!("|---|---|---|---|");
    let worst = |w: u8, sh: f32, mode: u8, amt: f32| {
        (36..=96)
            .step_by(4)
            .map(|k| {
                let f = mtof(k as f64);
                let x = voice::render_warped(w, sh, mode, amt, f as f32, SR, SR as usize);
                lab::alias_snr(&x, f, SR as f64, 20000.0)
            })
            .fold(f64::INFINITY, f64::min)
    };
    for (w, name) in [(8u8, "Basic"), (9, "Formant"), (10, "Harmonics"), (11, "Sync"), (12, "Growl"), (13, "Comb")] {
        println!("| {name} | {:.1} | {:.1} | {:.1} |", worst(w, 0.0, 0, 0.0), worst(w, 0.5, 0, 0.0), worst(w, 1.0, 0, 0.0));
    }
    for (m, name) in [(1u8, "Sync"), (2, "Bend"), (3, "Asym"), (4, "FM")] {
        println!(
            "| saw + {name} warp (amt 0.25/0.6/1) | {:.1} | {:.1} | {:.1} |",
            worst(2, 0.0, m, 0.25),
            worst(2, 0.0, m, 0.6),
            worst(2, 0.0, m, 1.0)
        );
    }
}

/// Loudness target per category (basses and pads a little lower).
fn target(cat: &str) -> f64 {
    match cat {
        "808" | "Bas" | "Pad" => -19.0,
        _ => -18.0,
    }
}

fn levels() {
    println!("| preset | category | key | LUFS-I | dBTP | trim now | trim suggested |");
    println!("|---|---|---|---|---|---|---|");
    for p in presets::all() {
        let (l, r) = lab::probe(p, SR);
        let (lu, tp) = lab::loudness(&l, &r, SR);
        let now = p.patch[ix::FX_OUT] as f64;
        // polyphonic patches play POLY_HEADROOM (−12 dB) lower so chords fit
        let hr = if p.patch[ix::V_MODE] == 0.0 { 20.0 * (wave_engine::poly::POLY_HEADROOM as f64).log10() } else { 0.0 };
        let mut delta = target(p.category) + hr - lu;
        if tp + delta > -3.0 + hr {
            delta = -3.0 + hr - tp;
        }
        println!("| {} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} |", p.name, p.category, p.probe_key(), lu, tp, now, now + delta);
    }
}

fn count_clicks(l: &[f32], r: &[f32]) -> usize {
    let (a, b) = (lab::click_flags(l, SR, 3.0), lab::click_flags(r, SR, 3.0));
    if std::env::var("SYNTH_DBG").is_ok() {
        for &i in &a {
            let ctx: Vec<String> = l[i.saturating_sub(4)..(i + 4).min(l.len())].iter().map(|v| format!("{v:+.4}")).collect();
            eprintln!("  flag L at {:.2} ms: {}", i as f32 / SR * 1000.0, ctx.join(" "));
        }
    }
    a.len() + b.len()
}

/// The click scenarios; returns flags per scenario.
fn click_scenarios(p: &Patch, next: &Patch, key: u8) -> [usize; 6] {
    let ms = |x: f32| (x * SR / 1000.0) as u32;
    let mut out = [0usize; 6];
    // a) note on/off
    let mut s = SynthInst::new(1, *p, SR);
    for i in 0..4 {
        s.note(ms(400.0 * i as f32), ms(300.0), key + (i * 3) as u8, 0.8, Dest::Click);
    }
    let (l, r) = lab::run(&mut s, 3.5, SR);
    out[0] = count_clicks(&l, &r);
    // b) retrigger the same key, short gaps and overlaps
    let mut s = SynthInst::new(1, *p, SR);
    for i in 0..8 {
        s.note(ms(120.0 * i as f32), ms(if i % 2 == 0 { 100.0 } else { 200.0 }), key, 0.8, Dest::Click);
    }
    let (l, r) = lab::run(&mut s, 3.0, SR);
    out[1] = count_clicks(&l, &r);
    // c) voice stealing: 20 notes stacked
    let mut s = SynthInst::new(1, *p, SR);
    for i in 0..20u32 {
        s.note(ms(30.0 * i as f32), ms(1500.0), (key as u32 - 12 + 2 * i) as u8, 0.8, Dest::Click);
    }
    let (l, r) = lab::run(&mut s, 4.0, SR);
    out[2] = count_clicks(&l, &r);
    // d) mono legato with glide (overlapping notes)
    let mut q = *p;
    q[ix::V_MODE] = 2.0;
    q[ix::V_GLIDE] = 80.0;
    let mut s = SynthInst::new(1, q, SR);
    for (i, k) in [0u8, 7, 3, 12, 5].iter().enumerate() {
        s.note(ms(250.0 * i as f32), ms(320.0), key + k, 0.8, Dest::Click);
    }
    let (l, r) = lab::run(&mut s, 3.0, SR);
    out[3] = count_clicks(&l, &r);
    // e) mono (retrigger) with glide
    q[ix::V_MODE] = 1.0;
    let mut s = SynthInst::new(1, q, SR);
    for (i, k) in [0u8, 7, 3, 12, 5].iter().enumerate() {
        s.note(ms(250.0 * i as f32), ms(320.0), key + k, 0.8, Dest::Click);
    }
    let (l, r) = lab::run(&mut s, 3.0, SR);
    out[4] = count_clicks(&l, &r);
    // f) preset change mid-note
    let mut s = SynthInst::new(1, *p, SR);
    s.note(0, ms(1500.0), key, 0.8, Dest::Click);
    s.note(ms(100.0), ms(1400.0), key + 7, 0.8, Dest::Click);
    let (mut l, mut r) = lab::run(&mut s, 0.7, SR);
    s.set_patch(next);
    let (l2, r2) = lab::run(&mut s, 2.0, SR);
    l.extend(l2);
    r.extend(r2);
    out[5] = count_clicks(&l, &r);
    out
}

fn clickdbg(name: &str) {
    let p = presets::all().iter().find(|p| p.name == name).unwrap();
    let ms = |x: f32| (x * SR / 1000.0) as u32;
    let key = p.probe_key();
    let mut s = SynthInst::new(1, p.patch, SR);
    for i in 0..4 {
        s.note(ms(400.0 * i as f32), ms(300.0), key + (i * 3) as u8, 0.8, Dest::Click);
    }
    let (l, _r) = lab::run(&mut s, 3.5, SR);
    for i in lab::click_flags(&l, SR, 3.0) {
        println!("on/off flag at {:.2} ms: {:?}", i as f32 / SR * 1000.0, &l[i - 3..i + 3]);
    }
    let mut s = SynthInst::new(1, p.patch, SR);
    for i in 0..8 {
        s.note(ms(120.0 * i as f32), ms(if i % 2 == 0 { 100.0 } else { 200.0 }), key, 0.8, Dest::Click);
    }
    let (l, _r) = lab::run(&mut s, 3.0, SR);
    for i in lab::click_flags(&l, SR, 3.0) {
        println!("retrig flag at {:.2} ms: {:?}", i as f32 / SR * 1000.0, &l[i - 3..i + 3]);
    }
}

fn clicks() {
    // the detector itself: a hard cut and a step must be caught, a clean sine must not
    let sine: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.0137).sin() * 0.5).collect();
    let mut cut = sine.clone();
    cut[24000..].fill(0.0);
    let mut step = sine.clone();
    step[30000..].iter_mut().for_each(|v| *v += 0.05);
    let saw: Vec<f32> = voice::render_osc(tables::SAW, 0.0, 110.0, SR, 48000).iter().map(|v| v * 0.5).collect();
    let mut saw_cut = saw.clone();
    saw_cut[24011..].fill(0.0);
    let mut faded = sine.clone();
    for (i, v) in faded[24000..].iter_mut().enumerate() {
        *v *= (1.0 - i as f32 / 192.0).max(0.0);
    }
    let f = |x: &[f32]| lab::click_flags(x, SR, 3.0).len();
    println!(
        "detector check: clean sine {}, hard cut {}, +0.05 step {}, 4 ms fade-out {}, clean saw {}, saw cut mid-ramp {}",
        f(&sine),
        f(&cut),
        f(&step),
        f(&faded),
        f(&saw),
        f(&saw_cut)
    );
    println!("| preset | on/off | retrigger | steal (20 notes) | legato+glide | mono+glide | preset change |");
    println!("|---|---|---|---|---|---|---|");
    let all = presets::all();
    let mut total = [0usize; 6];
    for (i, p) in all.iter().enumerate() {
        let next = &all[(i + 1) % all.len()].patch;
        if std::env::var("SYNTH_DBG").is_ok() {
            eprintln!("{}", p.name);
        }
        let c = click_scenarios(&p.patch, next, p.probe_key());
        for (t, v) in total.iter_mut().zip(c) {
            *t += v;
        }
        println!("| {} | {} | {} | {} | {} | {} | {} |", p.name, c[0], c[1], c[2], c[3], c[4], c[5]);
    }
    println!("| total | {} | {} | {} | {} | {} | {} |", total[0], total[1], total[2], total[3], total[4], total[5]);
}

fn cpu() {
    for (model, name) in [(0.0, "Clean"), (1.0, "Ladder"), (2.0, "Cascade"), (3.0, "Bite")] {
        let mut patch = lab::heaviest_patch();
        patch[ix::FLT_MODEL] = model;
        if model > 0.0 {
            patch[ix::AN_DRIFT] = 50.0;
            patch[ix::AN_VAR] = 50.0;
        }
        cpu_run(patch, name);
    }
}

fn cpu_run(patch: Patch, name: &str) {
    let block = 64usize;
    let secs = 10.0;
    let mut s = lab::heaviest_instance_with(patch, SR, secs);
    let (mut l, mut r) = (vec![0f32; block], vec![0f32; block]);
    let blocks = (secs * SR) as usize / block;
    let mut worst = 0f64;
    let mut times = Vec::with_capacity(blocks);
    let t0 = Instant::now();
    for _ in 0..blocks {
        l.fill(0.0);
        r.fill(0.0);
        let t = Instant::now();
        s.render_into(&mut l, &mut r, 120.0);
        let us = t.elapsed().as_secs_f64() * 1e6;
        worst = worst.max(us);
        times.push(us);
    }
    let total = t0.elapsed().as_secs_f64();
    let first: Vec<String> = times.iter().take(4).map(|t| format!("{t:.0}")).collect();
    let worst_after = times.iter().skip(1).fold(0f64, |m, &t| m.max(t));
    times.sort_by(|a, b| a.total_cmp(b));
    let budget = block as f64 / SR as f64 * 1e6;
    println!("voices sounding: {}", s.active_voices());
    println!(
        "16 voices × (2 osc × 7 unison), LP24 {name} + drive (analog models: drift and variance 50 %), all FX, 48 kHz, 64-sample blocks:"
    );
    println!("  mean load {:.1} % of one core, median block {:.1} µs, p99 {:.1} µs, worst {:.1} µs (budget {:.0} µs = {:.1} %), worst after the first block {:.1} µs; first blocks µs: {}", total / secs as f64 * 100.0, times[times.len() / 2], times[times.len() * 99 / 100], worst, budget, worst / budget * 100.0, worst_after, first.join(", "));
}

// ---------------------------------------------------------------- demos

struct Song {
    bpm: f64,
    beats: f64,
    notes: Vec<(f32, f32, u8, f32)>,
    hats: bool,
}

fn synth_chan(id: Id, preset: &str, root: u8, overrides: &[(&str, f64)]) -> Channel {
    let mut synth = wave_engine::poly::preset_state(preset).unwrap();
    for &(k, v) in overrides {
        synth.params.insert(k.to_string(), v);
    }
    Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: preset.into(),
        color: "#9b7cf8".into(),
        src: ChannelSrc::Synth { synth },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root,
        group: None,
        harmony_of: None,
    }
}

fn render_song(preset: &str, song: &Song) -> Vec<f32> {
    render_song_with(preset, song, &[])
}

/// [`render_song`] with some of the preset's parameters replaced.
fn render_song_with(preset: &str, song: &Song, overrides: &[(&str, f64)]) -> Vec<f32> {
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    p.bpm = song.bpm;
    let id = p.alloc_id();
    p.channels.push(synth_chan(id, preset, 60, overrides));
    let mut notes: Vec<Note> = song
        .notes
        .iter()
        .map(|&(step, len, key, v)| {
            let mut n = Note::new(id, step, len, Some(key));
            n.v = v;
            n
        })
        .collect();
    if song.hats {
        let hat = p.channels.iter().find(|c| c.name == "Hat").unwrap().id;
        let kick = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
        let clap = p.channels.iter().find(|c| c.name == "Clap").unwrap().id;
        let bars = (song.beats / 4.0) as usize;
        for b in 0..bars {
            let o = b as f32 * 16.0;
            for s in (0..16).step_by(2) {
                notes.push(Note::new(hat, o + s as f32, 1.0, None));
            }
            if b % 2 == 1 {
                // a trap hat roll
                for k in 0..6 {
                    let mut n = Note::new(hat, o + 12.0 + k as f32 * 0.6667, 0.5, None);
                    n.v = 0.7;
                    notes.push(n);
                }
            }
            notes.push(Note::new(clap, o + 8.0, 1.0, None));
            notes.push(Note::new(kick, o, 1.0, None));
        }
    }
    p.patterns = vec![Pattern {
        id: p.alloc_id(),
        name: "Demo".into(),
        color: "#e0a3da".into(),
        len: song.beats,
        min_len: song.beats,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    let pid = p.patterns[0].id;
    let cid = p.alloc_id();
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: cid,
        track: 0,
        start: 0.0,
        len: song.beats,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pid,
        muted: false,
        gain: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        pan: 0.0,
        norm: false,
        rev: false,
        tune: None,
        stretch: 1.0,
        resample: false,
        stretch_mode: Default::default(),
        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
        follow_tempo: false,
        pitch: 0.0,
        insert: None,
        root: 60,
        group: None,
    }];
    Engine::new(p, Arc::new(NoPlugins)).render(0.0, song.beats, 2.5, SR as u32).unwrap()
}

/// (step, len, key, velocity) helpers
fn n(step: f32, len: f32, key: u8) -> (f32, f32, u8, f32) {
    (step, len, key, 0.85)
}

fn song_for(cat: &str) -> Song {
    let mut v = vec![];
    match cat {
        "808" => {
            // 4 bars at 140: long 808s, slides where notes overlap
            let line: [(f32, f32, u8); 10] = [
                (0.0, 6.0, 36),
                (6.0, 4.0, 36),
                (10.0, 6.0, 43),
                (16.0, 8.0, 34),
                (23.0, 3.0, 46),
                (26.0, 6.0, 34),
                (32.0, 6.0, 36),
                (38.0, 6.0, 41),
                (43.0, 5.0, 39),
                (48.0, 16.0, 31),
            ];
            for (s, l, k) in line {
                v.push(n(s, l, k));
            }
            return Song { bpm: 140.0, beats: 16.0, notes: v, hats: true };
        }
        "Bas" => {
            let line = [36u8, 36, 48, 36, 39, 36, 43, 41];
            for bar in 0..4 {
                for (i, k) in line.iter().enumerate() {
                    v.push(n(bar as f32 * 16.0 + i as f32 * 2.0, 1.6, *k - if bar >= 2 { 4 } else { 0 }));
                }
            }
            return Song { bpm: 124.0, beats: 16.0, notes: v, hats: true };
        }
        "Pluck" | "Arp" | "Dzwonki" => {
            let arp = [60u8, 63, 67, 70, 72, 70, 67, 63];
            let roots = [0i8, -4, -7, -2];
            for (bar, r) in roots.iter().enumerate() {
                for s in 0..16 {
                    let k = (arp[s % 8] as i8 + r) as u8;
                    let step = bar as f32 * 16.0 + s as f32;
                    if cat == "Dzwonki" && s % 2 == 1 {
                        continue;
                    }
                    v.push((step, if cat == "Dzwonki" { 2.0 } else { 1.0 }, k, if s % 4 == 0 { 0.95 } else { 0.75 }));
                }
            }
        }
        "Lead" => {
            let mel: [(f32, f32, u8); 12] = [
                (0.0, 3.0, 72),
                (3.0, 3.0, 75),
                (6.0, 2.0, 77),
                (8.0, 6.0, 79),
                (16.0, 2.0, 79),
                (18.0, 2.0, 77),
                (20.0, 4.0, 75),
                (24.0, 8.0, 72),
                (32.0, 3.0, 70),
                (35.0, 5.0, 72),
                (40.0, 8.0, 75),
                (48.0, 14.0, 74),
            ];
            for (s, l, k) in mel {
                v.push(n(s, l + 0.3, k));
            }
        }
        "Pad" | "Dęte/Smyczki" | "Klawisze" | "Lo-fi" => {
            let chords: [[u8; 4]; 4] = [[48, 58, 62, 63], [44, 55, 60, 63], [51, 58, 62, 67], [46, 55, 58, 62]];
            for (bar, c) in chords.iter().enumerate() {
                for &k in c {
                    if cat == "Klawisze" || cat == "Lo-fi" {
                        for hit in [0.0f32, 6.0, 10.0] {
                            v.push(n(bar as f32 * 16.0 + hit, 3.5, k + 12));
                        }
                    } else {
                        v.push(n(bar as f32 * 16.0, 15.5, k + 12));
                    }
                }
            }
            if cat == "Lo-fi" {
                return Song { bpm: 82.0, beats: 16.0, notes: v, hats: false };
            }
        }
        _ => {
            v.push(n(0.0, 30.0, 60));
            return Song { bpm: 120.0, beats: 8.0, notes: v, hats: false };
        }
    }
    Song { bpm: 120.0, beats: 16.0, notes: v, hats: false }
}

fn write_mp3(dir: &Path, name: &str, x: &[f32]) {
    let wav = dir.join(format!("{name}.wav"));
    wave_engine::sources::write_wav(&wav, x, SR as u32).unwrap();
    let mp3 = dir.join(format!("{name}.mp3"));
    let ok = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&wav)
        .args(["-codec:a", "libmp3lame", "-b:a", "192k"])
        .arg(&mp3)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        let _ = std::fs::remove_file(&wav);
        println!("{}", mp3.display());
    } else {
        println!("{} (ffmpeg failed; kept WAV)", wav.display());
    }
}

fn slug(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect()
}

/// Alias SNR (≤ 20 kHz) of one held saw through each filter model, open-ish and resonant with
/// drive, at C4 / C5 / C6 / C7: what the 2× oversampled models fold back.
fn filters() {
    println!("| model | res % | drive % | C4 | C5 | C6 | C7 |");
    println!("|---|---|---|---|---|---|---|");
    for (model, name) in [(0.0, "Clean"), (1.0, "Ladder"), (2.0, "Cascade"), (3.0, "Bite")] {
        for (res, drive) in [(0.0, 0.0), (70.0, 35.0), (95.0, 60.0)] {
            let mut row = vec![];
            for k in [60u8, 72, 84, 96] {
                let mut p = wave_engine::poly::params::defaults();
                p[ix::O1_WAVE] = tables::SAW as f32;
                p[ix::O1_LEVEL] = 80.0;
                p[ix::FLT_MODEL] = model;
                p[ix::FLT_TYPE] = if model == 3.0 { 0.0 } else { 1.0 };
                p[ix::FLT_CUTOFF] = 2.0 * mtof(k as f64) as f32;
                p[ix::FLT_RES] = res;
                p[ix::FLT_DRIVE] = drive;
                p[ix::V_MODE] = 1.0;
                let mut s = SynthInst::new(1, p, SR);
                s.note(0, (2.0 * SR) as u32, k, 0.8, Dest::Click);
                let (l, _) = lab::run(&mut s, 2.0, SR);
                let x = &l[(0.5 * SR) as usize..(1.5 * SR) as usize];
                row.push(format!("{:.1}", lab::alias_snr(x, mtof(k as f64), SR as f64, 20000.0)));
            }
            println!("| {name} | {res} | {drive} | {} |", row.join(" | "));
        }
    }
}

/// Resonance sweeps like the ones u-he publishes for Diva's filters: a saw at F#1 (46 Hz) held
/// for 12.5 s at 100 % resonance while the cutoff falls from 18 kHz to 60 Hz (1.3–6 s) and
/// rises back (7–12 s), log-linear. One WAV per model and mode.
fn sweep(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let cut = |t: f32| -> f32 {
        let (hi, lo) = (18000f32.ln(), 60f32.ln());
        let x = if t < 1.3 {
            hi
        } else if t < 6.0 {
            hi + (lo - hi) * (t - 1.3) / 4.7
        } else if t < 7.0 {
            lo
        } else {
            lo + (hi - lo) * ((t - 7.0) / 5.0).min(1.0)
        };
        x.exp()
    };
    for (model, mode, name) in [
        (0.0, 1.0, "clean_lp24"),
        (0.0, 3.0, "clean_hp"),
        (1.0, 1.0, "ladder_lp24"),
        (1.0, 0.0, "ladder_lp12"),
        (2.0, 1.0, "cascade_lp24"),
        (2.0, 3.0, "cascade_hp"),
        (3.0, 0.0, "bite_lp12"),
        (3.0, 3.0, "bite_hp"),
    ] {
        let mut p = wave_engine::poly::params::defaults();
        p[ix::O1_WAVE] = tables::SAW as f32;
        p[ix::O1_LEVEL] = 80.0;
        p[ix::FLT_MODEL] = model;
        p[ix::FLT_TYPE] = mode;
        p[ix::FLT_RES] = 100.0;
        p[ix::FLT_CUTOFF] = cut(0.0);
        p[ix::AMP_R] = 300.0;
        p[ix::V_MODE] = 1.0;
        let mut s = SynthInst::new(1, p, SR);
        s.note(0, (12.5 * SR) as u32, 30, 0.8, Dest::Click);
        let (mut l, mut r) = (vec![], vec![]);
        let step = 256usize;
        let total = (13.5 * SR) as usize;
        let mut done = 0;
        while done < total {
            s.set_param(ix::FLT_CUTOFF, cut(done as f32 / SR));
            let (mut a, mut b) = (vec![0f32; step], vec![0f32; step]);
            s.render_into(&mut a, &mut b, 120.0);
            l.extend(a);
            r.extend(b);
            done += step;
        }
        let x: Vec<f32> = l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]).collect();
        let pk = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        let x: Vec<f32> = x.iter().map(|v| v * 0.28 / pk.max(1e-9)).collect();
        wave_engine::sources::write_wav(&dir.join(format!("ours_{name}.wav")), &x, SR as u32).unwrap();
        println!("{name}: raw peak {pk:.3}");
    }
}

/// The analog presets in their category's phrase, each followed by the same phrase with the
/// analog character off (Clean filter, no drift or variance, phase reset): an A/B per preset.
fn analog(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let flat: [(&str, f64); 4] = [("flt_model", 0.0), ("an_drift", 0.0), ("an_var", 0.0), ("an_phase", 0.0)];
    for p in presets::all().iter().filter(|p| p.patch[ix::FLT_MODEL] != 0.0) {
        let song = song_for(p.category);
        let mut out = render_song(p.name, &song);
        let len = out.len() as f32 / 2.0 / SR;
        out.extend(std::iter::repeat_n(0.0, (SR * 0.5) as usize * 2));
        out.extend(render_song_with(p.name, &song, &flat));
        let pk = out.iter().fold(0f32, |m, v| m.max(v.abs()));
        if pk > 0.97 {
            out.iter_mut().for_each(|v| *v *= 0.97 / pk);
        }
        println!("{}: analog 0–{len:.1} s, flat from {:.1} s", p.name, len + 0.5);
        write_mp3(dir, &slug(p.name), &out);
    }
}

fn demos(dir: &Path) {
    let probes: PathBuf = dir.join("probes");
    std::fs::create_dir_all(&probes).unwrap();
    let all = presets::all();
    for p in all {
        let (l, r) = lab::probe(p, SR);
        let x: Vec<f32> = l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]).collect();
        wave_engine::sources::write_wav(&probes.join(format!("{}.wav", slug(p.name))), &x, SR as u32).unwrap();
    }
    println!("probes: {}", probes.display());
    // where each preset starts in its category's file (for listening notes)
    let mut index = String::new();
    for cat in presets::CATEGORIES {
        let song = song_for(cat);
        let mut out: Vec<f32> = vec![];
        for p in all.iter().filter(|p| p.category == *cat) {
            index.push_str(&format!(
                "{:02}_{} {:>5.1}s {}
",
                presets::CATEGORIES.iter().position(|c| c == cat).unwrap() + 1,
                slug(cat),
                out.len() as f32 / 2.0 / SR,
                p.name
            ));
            let x = render_song(p.name, &song);
            out.extend_from_slice(&x);
            out.extend(std::iter::repeat_n(0.0, (SR * 0.5) as usize * 2));
        }
        let pk = out.iter().fold(0f32, |m, v| m.max(v.abs()));
        if pk > 0.97 {
            let g = 0.97 / pk;
            out.iter_mut().for_each(|v| *v *= g);
            eprintln!("{cat}: peak {pk:.2}, scaled to 0.97");
        }
        write_mp3(dir, &format!("{:02}_{}", presets::CATEGORIES.iter().position(|c| c == cat).unwrap() + 1, slug(cat)), &out);
    }
    std::fs::write(dir.join("index.txt"), index).unwrap();
}

/// Velocity-sensitive musical MIDI phrases for evaluating the Synth 2.0 subtle/expressive presets.
fn expressive_song(cat: &str) -> Song {
    match cat {
        "Keys" | "Klawisze" | "Lo-fi" => Song {
            bpm: 84.0,
            beats: 16.0,
            hats: false,
            notes: vec![
                // Bar 1: pp delicate Dm9 arpeggio -> mp chord
                (0.0, 6.0, 50, 0.28),
                (0.5, 5.5, 57, 0.30),
                (1.0, 5.0, 60, 0.34),
                (1.5, 4.5, 64, 0.38),
                (4.0, 4.0, 69, 0.44),
                (6.0, 3.0, 67, 0.36),
                // Bar 2: mf expressive G13 voicing with top melody
                (8.0, 7.0, 43, 0.66),
                (8.0, 7.0, 53, 0.62),
                (8.0, 7.0, 59, 0.68),
                (8.0, 7.0, 64, 0.74),
                (10.0, 3.0, 67, 0.78),
                (12.0, 3.5, 64, 0.56),
                // Bar 3: f rich Cmaj9 swell
                (16.0, 8.0, 48, 0.88),
                (16.0, 8.0, 55, 0.84),
                (16.0, 8.0, 59, 0.90),
                (16.0, 8.0, 62, 0.94),
                (18.0, 4.0, 67, 0.92),
                (22.0, 3.0, 64, 0.62),
                // Bar 4: pp intimate resolving whisper
                (24.0, 7.0, 45, 0.30),
                (24.5, 6.5, 52, 0.28),
                (25.0, 6.0, 55, 0.32),
                (25.5, 5.5, 60, 0.35),
                (28.0, 4.0, 64, 0.26),
            ],
        },
        "Pad" | "Textures" => Song {
            bpm: 76.0,
            beats: 16.0,
            hats: false,
            notes: vec![
                // Soft pp chord
                (0.0, 14.0, 48, 0.30),
                (0.0, 14.0, 55, 0.30),
                (0.0, 14.0, 59, 0.32),
                (0.0, 14.0, 62, 0.34),
                // Rich f blooming chord
                (16.0, 14.0, 45, 0.86),
                (16.0, 14.0, 52, 0.84),
                (16.0, 14.0, 55, 0.88),
                (16.0, 14.0, 60, 0.92),
                (16.0, 14.0, 64, 0.90),
            ],
        },
        "Pluck" | "Bells" | "Dzwonki" => Song {
            bpm: 102.0,
            beats: 16.0,
            hats: false,
            notes: vec![
                // Dynamic pentatonic arpeggio: pp -> mp -> mf -> f -> pp
                (0.0, 2.0, 60, 0.26),
                (2.0, 2.0, 64, 0.34),
                (4.0, 2.0, 67, 0.48),
                (6.0, 2.0, 71, 0.62),
                (8.0, 3.0, 74, 0.86),
                (11.0, 1.5, 71, 0.50),
                (13.0, 2.0, 67, 0.36),
                (16.0, 2.0, 57, 0.72),
                (18.0, 2.0, 64, 0.84),
                (20.0, 2.0, 69, 0.94),
                (22.0, 2.0, 72, 0.90),
                (24.0, 3.0, 76, 0.95),
                (27.0, 2.0, 71, 0.44),
                (29.0, 3.0, 64, 0.28),
            ],
        },
        "Bass" | "Bas" => Song {
            bpm: 96.0,
            beats: 16.0,
            hats: false,
            notes: vec![
                // Groovy bass with ghost notes (0.28-0.36) and strong accents (0.86-0.94)
                (0.0, 3.5, 36, 0.92),
                (4.0, 1.5, 36, 0.32),
                (6.0, 2.0, 39, 0.68),
                (8.0, 3.5, 41, 0.88),
                (12.0, 1.5, 41, 0.30),
                (14.0, 1.5, 43, 0.74),
                (16.0, 3.5, 36, 0.94),
                (20.0, 1.5, 38, 0.36),
                (22.0, 2.0, 39, 0.76),
                (24.0, 4.0, 34, 0.86),
                (29.0, 2.0, 36, 0.28),
            ],
        },
        "Arp" => {
            // Held lush chords (Cmaj9 -> Am9 -> Fmaj7 -> G6) with velocity swell so the built-in arpeggiator sparkles
            let mut notes = vec![];
            for (step, keys, vel) in [
                (0.0, &[60u8, 64, 67, 71][..], 0.42),
                (8.0, &[57, 60, 64, 67][..], 0.68),
                (16.0, &[53, 57, 60, 64][..], 0.90),
                (24.0, &[55, 59, 62, 67][..], 0.56),
            ] {
                for &k in keys {
                    notes.push((step, 7.8, k, vel));
                }
            }
            Song { bpm: 112.0, beats: 16.0, hats: false, notes }
        }
        _ => Song {
            // Lead / Brass/Strings: lyrical legato phrase with soft breathy starts & expressive peaks
            bpm: 88.0,
            beats: 16.0,
            hats: false,
            notes: vec![
                (0.0, 4.5, 62, 0.32),
                (4.0, 4.5, 64, 0.56),
                (8.0, 4.5, 69, 0.86),
                (12.0, 4.5, 67, 0.72),
                (16.0, 5.0, 71, 0.94),
                (20.5, 3.5, 69, 0.64),
                (24.0, 4.5, 64, 0.42),
                (28.0, 4.0, 62, 0.28),
            ],
        },
    }
}

/// Spectral centroid estimate via zero-crossing rate / HF energy ratio (quick, deterministic).
fn hf_ratio(buf: &[f32]) -> f64 {
    if buf.len() < 4 {
        return 0.0;
    }
    let mut e_tot = 0.0f64;
    let mut e_diff = 0.0f64;
    for i in 1..buf.len() {
        let x = buf[i] as f64;
        let d = x - buf[i - 1] as f64;
        e_tot += x * x;
        e_diff += d * d;
    }
    if e_tot < 1e-12 {
        0.0
    } else {
        (e_diff / e_tot).sqrt()
    }
}

fn expressive(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let new_names = [
        "Felt Tines",
        "Velvet Rhodes",
        "Intimate Wurlie",
        "Celesta Mist",
        "Breathing Silk",
        "Velvet Choir",
        "Amber Horizon",
        "Dusk Tape Pad",
        "Woodland Pluck",
        "Harp Whisper",
        "Koto Mist",
        "Pizzicato Felt",
        "Velvet Sub",
        "Intimate Upright",
        "Moog Whisper",
        "Silk Mono",
        "Bowed Solo",
        "Glass Flute",
        "Music Box Dew",
        "Gamelan Mist",
        "Cassette Felt",
        "Rainy Rhodes",
        "Glass Shimmer",
        "Cloud Drift",
        "Starlight Keys",
        "Microcosm Pad",
        "Fred Garage",
        "Flutter Glass",
        "Crystal Cascade",
        "Robyn Pulse",
        "Midnight Seq",
        "Flume Shimmer",
        "Boards VHS",
        "Espresso Cloud",
        "Chrysalis Pad",
        "Detune Dream",
        "Rave Anthem",
        "Hyper Detune",
        "Fifth Stack",
        "Razor Brass",
        "Neon Screamer",
        "Crystal Saw",
    ];
    println!("| preset | cat | LUFS | dBTP | Δvel dB (0.28→0.92) | Δbright% | stereo% |");
    println!("|---|---|---|---|---|---|---|");
    for name in new_names {
        let p = presets::all().iter().find(|p| p.name == name).unwrap_or_else(|| panic!("missing preset {name}"));
        let song = expressive_song(p.category);
        let stereo = render_song(p.name, &song);
        let l: Vec<f32> = stereo.iter().step_by(2).copied().collect();
        let r: Vec<f32> = stereo.iter().skip(1).step_by(2).copied().collect();
        let (lufs, tp) = lab::loudness(&l, &r, SR);

        // Stereo width: side RMS / mid RMS
        let mut mid_e = 0.0f64;
        let mut side_e = 0.0f64;
        for (&a, &b) in l.iter().zip(&r) {
            let m = 0.5 * (a as f64 + b as f64);
            let s = 0.5 * (a as f64 - b as f64);
            mid_e += m * m;
            side_e += s * s;
        }
        let stereo_pct = if mid_e > 1e-12 { (side_e / mid_e).sqrt() * 100.0 } else { 0.0 };

        // Velocity dynamics probe: soft (0.28) vs loud (0.92) single note
        let probe_note = |vel: f32| -> (f64, f64) {
            let mut s = SynthInst::new(1, p.patch, SR);
            let k = p.probe_key();
            s.note(0, (SR * 0.9) as u32, k, vel, Dest::Click);
            let (mut bl, mut br) = (vec![0.0; (SR * 1.1) as usize], vec![0.0; (SR * 1.1) as usize]);
            s.render_into(&mut bl, &mut br, 120.0);
            let rms = (bl.iter().zip(&br).map(|(&a, &b)| (a * a + b * b) as f64 * 0.5).sum::<f64>() / bl.len() as f64).sqrt();
            let brt = hf_ratio(&bl);
            (20.0 * rms.max(1e-9).log10(), brt)
        };
        let (db_soft, br_soft) = probe_note(0.28);
        let (db_loud, br_loud) = probe_note(0.92);
        let delta_db = db_loud - db_soft;
        let delta_br = if br_soft > 1e-6 { (br_loud / br_soft - 1.0) * 100.0 } else { 0.0 };

        println!("| {} | {} | {:.1} | {:.1} | +{:.1} | {:+.0}% | {:.0}% |", p.name, p.category, lufs, tp, delta_db, delta_br, stereo_pct);
        write_mp3(dir, &slug(p.name), &stereo);
    }
}

fn poly_leads(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    // Polyphonic chords + wide octave/fifth glide leaps at 126 BPM
    let mut notes = vec![];
    for (step, len, keys, vel) in [
        // Bar 1-2: lush wide poly chords gliding into each other
        (0.0, 5.5, &[53u8, 60, 63, 68][..], 0.88),
        (6.0, 5.5, &[61, 65, 68, 72][..], 0.92),
        (12.0, 3.5, &[56, 63, 67, 72][..], 0.85),
        (16.0, 5.5, &[58, 63, 67, 70][..], 0.90),
        // Bar 3-4: high poly dyads & big glide jumps + final massive chord
        (22.0, 2.5, &[60, 67][..], 0.82),
        (24.5, 2.5, &[72, 79][..], 0.95),
        (27.0, 2.0, &[68, 75][..], 0.88),
        (29.0, 3.0, &[53, 60, 63, 68, 72][..], 0.95),
    ] {
        for &k in keys {
            notes.push((step, len, k, vel));
        }
    }
    let song = Song { bpm: 126.0, beats: 16.0, hats: false, notes };
    for name in ["Rave Anthem", "Hyper Detune", "Fifth Stack", "Razor Brass", "Neon Screamer", "Crystal Saw"] {
        let stereo = render_song(name, &song);
        write_mp3(dir, &format!("{}_poly_glide", slug(name)), &stereo);
    }
}
