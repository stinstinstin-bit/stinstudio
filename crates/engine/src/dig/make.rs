//! Make: when nothing in the library fits, make the sound.
//!
//! - **With the suite's own synths** ([`render`]): a drum hit from Pulse (the kit of a genre
//!   style, tuned to the song's key, the hit of the lane the role plays) or a note or chord
//!   from Vertex (a factory preset tagged for the role, played on the song's tonic), rendered
//!   offline and written as a WAV into the library, where it is analysed like any other file
//!   and lands back in Dig.
//! - **Generate audio** ([`request`]): the prompt for the loop generator, prefilled from the
//!   search words, the role, the song's tempo and key.

use serde::{Deserialize, Serialize};

use super::{Role, Song};
use crate::dsp::suite::pulse::genres::{self, ROLE_KEYS};
use crate::dsp::suite::pulse::Pulse;
use crate::dsp::suite::vertex::{presets as vpre, Vertex};
use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};

/// What Generate audio opens with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub prompt: String,
    pub bpm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub bars: u8,
}

/// The Generate audio prompt for a search that found nothing: the words, the role when the
/// words don't say it, the song's tempo (124 without one) and key, four bars.
pub fn request(text: &str, role: Option<Role>, song: &Song) -> Request {
    let mut prompt = text.trim().to_string();
    if let Some(r) = role {
        if !prompt.to_lowercase().contains(r.word()) {
            prompt = format!("{} {}", prompt, r.word()).trim().to_string();
        }
    }
    if prompt.is_empty() {
        prompt = "house groove".into();
    }
    Request { prompt, bpm: song.bpm.unwrap_or(124.0).clamp(60.0, 200.0), key: song.key.map(|(r, m)| crate::music::key_name(r, m)), bars: 4 }
}

/// A made sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// A file name for it (no folder): "Dig Kick - Rolling tech house 3.wav".
    pub name: String,
    /// Interleaved stereo.
    pub pcm: Vec<f32>,
    pub sr: u32,
}

const BLOCK: usize = 256;

fn play(inst: &mut dyn Instrument, notes: &[(u8, usize)], frames: usize, sr: f32) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
    let mut at = 0;
    let mut evs: Vec<InstEvent> = Vec::with_capacity(notes.len() * 2);
    while at < frames {
        let end = (at + BLOCK).min(frames);
        evs.clear();
        for (k, &(key, len)) in notes.iter().enumerate() {
            if at == 0 {
                evs.push(InstEvent { offset: 0, msg: InstMsg::NoteOn { key, vel: 0.85, id: k as i32 + 1, tuning: 0.0 } });
            }
            if len >= at && len < end {
                evs.push(InstEvent { offset: (len - at) as u32, msg: InstMsg::NoteOff { key, id: k as i32 + 1 } });
            }
        }
        let ctx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: at as f64 / f64::from(sr) * 2.0, playing: false };
        inst.process(&evs, &mut l[at..end], &mut r[at..end], &ctx);
        at = end;
    }
    l.into_iter().zip(r).flat_map(|(a, b)| [a, b]).collect()
}

/// Cuts the silent end (below −60 dB of the peak, with a 20 ms fade) and normalises to
/// −1 dBFS peak.
fn tidy(mut pcm: Vec<f32>, sr: u32) -> Vec<f32> {
    let peak = pcm.iter().fold(0f32, |m, v| m.max(v.abs()));
    if peak <= 1e-9 {
        return pcm;
    }
    let floor = peak * 1e-3;
    let last = pcm.iter().rposition(|v| v.abs() > floor).map_or(0, |i| i / 2 + 1);
    let fade = (sr as usize / 50).max(1);
    let end = (last + fade).min(pcm.len() / 2);
    pcm.truncate(end * 2);
    for k in 0..fade.min(end) {
        let g = k as f32 / fade as f32;
        let i = end - 1 - k;
        pcm[i * 2] *= g;
        pcm[i * 2 + 1] *= g;
    }
    let gain = 10f32.powf(-1.0 / 20.0) / peak;
    pcm.iter_mut().for_each(|v| *v *= gain);
    pcm
}

/// The Pulse lane a drum role plays.
fn drum_lane(r: Role) -> Option<usize> {
    use genres::role as lane;
    Some(match r {
        Role::Kick => lane::KICK,
        Role::Snare => lane::SNARE,
        Role::Clap => lane::CLAP,
        Role::Hat => lane::CH,
        Role::OpenHat => lane::OH,
        Role::Ride => lane::RIDE,
        Role::Crash => lane::CRASH,
        Role::Perc => lane::PERC,
        Role::Fx => lane::FX,
        _ => return None,
    })
}

/// The Vertex preset tags that suit a tonal role.
fn preset_tags(r: Role) -> &'static [&'static str] {
    match r {
        Role::Bass => &["bass", "sub", "reese", "808"],
        Role::Chord => &["chords", "keys", "stab", "organ", "piano"],
        Role::Pad => &["pad", "pads", "atmos"],
        Role::Lead | Role::Vocal => &["lead", "pluck", "arp", "bell"],
        _ => &[],
    }
}

/// Renders a one-shot for `role` with the suite's synths: a Pulse hit (`style`: a Pulse style
/// name; the first house style without one) or a Vertex note (a chord for chords and pads),
/// on the song's tonic, `seed` choosing among the fitting kits or presets. At `sr`.
pub fn render(role: Role, style: Option<&str>, song: &Song, seed: u32, sr: u32) -> Result<Made, String> {
    let srf = sr.clamp(8_000, 384_000) as f32;
    let root = song.key.map_or(0, |k| k.0 % 12);
    if let Some(lane) = drum_lane(role) {
        let si = style.and_then(genres::style_index).unwrap_or(0);
        let mut p = Pulse::new();
        p.set_values(&genres::kit_values(si, seed, song.key.map(|k| usize::from(k.0 % 12))));
        p.prepare(srf, BLOCK);
        let secs = if matches!(role, Role::Crash | Role::Ride | Role::Fx) { 3.0 } else { 1.5 };
        let key = ROLE_KEYS[lane];
        let pcm = play(&mut p, &[(key, (srf * 0.1) as usize)], (srf * secs) as usize, srf);
        let style_name = genres::STYLES[si].name;
        return Ok(Made { name: format!("Dig {} - {} {}.wav", role_title(role), style_name, seed), pcm: tidy(pcm, sr), sr });
    }
    let tags = preset_tags(if role == Role::Other || role == Role::Drums { Role::Lead } else { role });
    let fitting: Vec<&vpre::VertexPreset> =
        vpre::list().filter(|p| p.preset.tags.iter().any(|t| tags.iter().any(|w| t.eq_ignore_ascii_case(w)))).collect();
    let pick = fitting.get(seed as usize % fitting.len().max(1)).copied().or_else(|| vpre::list().next()).ok_or("no Vertex presets")?;
    let mut values = vec![0.0f32; Vertex::params().len()];
    crate::dsp::suite::kit::preset_values(Vertex::params(), &pick.preset, &mut values)?;
    let mut v = Vertex::new();
    v.set_values(&values);
    v.set_layer_b(vpre::layer_b(pick.preset.name).as_deref());
    v.prepare(srf, BLOCK);
    let minor = song.key.is_some_and(|k| k.1);
    let (base, hold, secs) = match role {
        Role::Bass => (36u8, 0.5, 1.2),
        Role::Pad => (48, 2.5, 4.0),
        Role::Chord => (48, 0.6, 1.6),
        _ => (60, 0.4, 1.4),
    };
    let tonic = base + root;
    let chord: Vec<u8> =
        if matches!(role, Role::Chord | Role::Pad) { vec![tonic, tonic + if minor { 3 } else { 4 }, tonic + 7] } else { vec![tonic] };
    let notes: Vec<(u8, usize)> = chord.iter().map(|k| (*k, (srf * hold) as usize)).collect();
    let pcm = play(&mut v, &notes, (srf * secs) as usize, srf);
    let note = crate::music::NOTE_NAMES[usize::from(root)];
    Ok(Made {
        name: format!("Dig {} - {} {}{}.wav", role_title(role), pick.preset.name, note, if minor { "m" } else { "" }),
        pcm: tidy(pcm, sr),
        sr,
    })
}

fn role_title(r: Role) -> String {
    let w = r.word();
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Writes a made sound as a 32-bit float WAV into `dir` (made if missing) without replacing a
/// file of the same name (" 2", " 3" … added). Returns the path written.
pub fn write(dir: &std::path::Path, m: &Made) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = m.name.trim_end_matches(".wav").replace(['/', '\\', ':'], "-");
    let mut path = dir.join(format!("{stem}.wav"));
    let mut k = 2;
    while path.exists() {
        path = dir.join(format!("{stem} {k}.wav"));
        k += 1;
    }
    let spec = hound::WavSpec { channels: 2, sample_rate: m.sr, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let tmp = path.with_extension("tmp");
    {
        let mut w = hound::WavWriter::create(&tmp, spec).map_err(|e| e.to_string())?;
        for v in &m.pcm {
            w.write_sample(*v).map_err(|e| e.to_string())?;
        }
        w.finalize().map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}
