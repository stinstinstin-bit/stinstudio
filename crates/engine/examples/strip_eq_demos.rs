//! Listening demos for the mixer insert's built-in EQ (`dsp::strip_eq`):
//! `cargo run -p wave-engine --release --example strip_eq_demos -- <out dir>`
//!
//! Renders 8 beats of the sketch song three ways, as WAVs: flat; a typical track EQ on the
//! master (high-pass at 30 Hz 24 dB/oct, +3 dB low shelf, −2 dB at 400 Hz, +2.5 dB air); and an
//! automated low-pass sweep on the master (48 dB/oct, 20 kHz down to 250 Hz and back up), the
//! "filter into the drop" move the strip EQ exists for.

use std::path::PathBuf;
use std::sync::Arc;

use wave_engine::*;

const SR: u32 = 48000;
const BEATS: f64 = 16.0;

fn render(p: Project) -> Vec<f32> {
    Engine::new(p, Arc::new(NoPlugins)).render(0.0, BEATS, 0.0, SR).unwrap()
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    let base = Project::sketch();

    let flat = render(base.clone());
    wave_engine::sources::write_wav(&out.join("1-flat.wav"), &flat, SR).unwrap();

    let mut p = base.clone();
    p.inserts[0].eq = StripEq { lo: 3.0, lo_f: 90.0, mid: -2.0, mid_f: 400.0, hi: 2.5, hi_f: 9000.0, hp: 30.0, ..StripEq::default() };
    wave_engine::sources::write_wav(&out.join("2-track-eq.wav"), &render(p), SR).unwrap();

    let mut p = base;
    p.inserts[0].eq.slope = FilterSlope::Hard;
    let lp = StripEq::param_index("lp").unwrap();
    let low = StripEq::norm(lp, 250.0);
    p.automations.push(Automation {
        id: 9000,
        name: "Master · LP".into(),
        color: "#eba9cf".into(),
        target: AutoTarget::InsertEq { id: 0, param: "lp".into() },
        points: vec![
            AutoPoint::at(0.0, 1.0),
            AutoPoint::at(2.0, 1.0),
            AutoPoint::at(8.0, low),
            AutoPoint::at(10.0, low),
            AutoPoint::at(14.0, 1.0),
        ],
    });
    let mut clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat).unwrap().clone();
    clip.id = 9001;
    clip.kind = ClipKind::Auto;
    clip.source = 9000;
    clip.track = 7;
    clip.start = 0.0;
    clip.len = BEATS;
    clip.offset = 0.0;
    p.clips.push(clip);
    wave_engine::sources::write_wav(&out.join("3-lp-sweep.wav"), &render(p), SR).unwrap();
    println!("wrote {}", out.display());
}
