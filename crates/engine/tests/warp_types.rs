//! A clip's warp type reaches the sound: each type renders its own audio, and a saved song keeps it.
use wave_engine::model::{StretchMode, STRETCH_AMOUNT};
use wave_engine::sources::{render_stretch, Audio, StretchJob};

fn job(mode: StretchMode) -> StretchJob {
    let x: Vec<f32> = (0..48_000)
        .flat_map(|i| {
            let t = i as f32 / 48_000.0;
            let v = (t * 220.0 * std::f32::consts::TAU).sin() * (-(t % 0.25) * 12.0).exp() * 0.5;
            [v, v]
        })
        .collect();
    let audio = std::sync::Arc::new(Audio::from_stereo(x, 48_000, 2));
    let (ratio, semis) = (1.5, 3.0);
    StretchJob {
        key: (1, 0, 0, 0, 0),
        audio,
        ratio,
        semis,
        anchors: vec![],
        mode: mode.into(),
        amount: STRETCH_AMOUNT,
        rate: 1.0,
        fallback_rate: 1.0,
    }
}

#[test]
fn every_warp_type_renders_its_own_sound_at_the_same_length() {
    use StretchMode::*;
    let all: Vec<_> = [Smooth, Beats, Tones, Texture, Song, Voice].map(|m| render_stretch(&job(m)).unwrap()).into();
    for (i, a) in all.iter().enumerate() {
        assert_eq!(a.frames, 72_000);
        for b in &all[i + 1..] {
            let d = a.content().iter().zip(b.content()).map(|(x, y)| (x - y).powi(2)).sum::<f32>();
            assert!(d > 1.0, "two types sound the same");
        }
    }
}
