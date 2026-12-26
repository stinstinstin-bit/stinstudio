//! Singing-voice synthesis for StinStudio's Voice channels (issue #512): typed
//! lyrics on piano-roll notes render offline into a vocal waveform through a
//! DiffSinger voicebank (acoustic + variance + duration ONNX models and a
//! bundled vocoder), all via ONNX Runtime.
//!
//! The pipeline is a Rust port of OpenUtau's MIT DiffSinger runtime, validated
//! bit-for-bit against OpenUtau's own tensor caches (encoder cosine 0.9991,
//! mel L2 5.82) and by listening, in the M0 spike:
//!
//! 1. G2P — dictionary lookup per lyric syllable, neural fallback for unknown
//!    words (`g2p`).
//! 2. Phonemizer/timing — vowel groups, per-group duration-model predictions
//!    stretched to the note grid with one cumulative rounding pass, and the
//!    renderer's truncated head `[SP 8f][leading consonants][SP 8f tail]`
//!    (`phonemizer`).
//! 3. Acoustic — variance model (breathiness/tension curves), then the flat
//!    score melody as f0 on every frame (OpenUtau's untouched project never
//!    uses its pitch predictor's output), then mel-spectrogram (`render`).
//! 4. Vocoder — the bank's bundled NSF-HiFiGAN (`render`).
//!
//! Nothing here runs on the audio thread: a render takes seconds on CPU and is
//! called from the offline bake action, like the vocal-rider bake.

pub mod bank;
pub mod g2p;
pub mod install;
pub mod phonemizer;
pub mod render;

use std::path::Path;

pub use bank::Bank;
pub use g2p::G2pEn;
pub use install::{g2p_archive_path, unpack_bank, unpack_g2p, BANK_DOWNLOADS, G2P_PACK};
pub use render::{render_with, RenderOpts, Rendered, Renderer, Sessions, VoiceRenderer};

/// `<data>/WAVE`: the app's data root (banks and the g2p pack live beside the
/// downloaded models).
fn wave_root() -> std::path::PathBuf {
    let scratch = wave_engine::engine::scratch_dir();
    scratch.parent().unwrap_or(&scratch).to_path_buf()
}

/// `<data>/WAVE/Voicebanks`: where installed voicebanks live, one folder per
/// bank with its `dsconfig.yaml` (`WAVE_VOICE_BANKS` overrides it).
pub fn banks_dir() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("WAVE_VOICE_BANKS") {
        return std::path::PathBuf::from(p);
    }
    wave_root().join("Voicebanks")
}

/// The voicebanks installed in [`banks_dir`]: folder names that carry a
/// `dsconfig.yaml`, sorted.
/// Err names the folder and the access problem (a missing or unreadable
/// library); an existing but empty library is an empty list.
pub fn installed_banks() -> Result<Vec<String>, String> {
    installed_banks_in(&banks_dir())
}

pub(crate) fn installed_banks_in(dir: &Path) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    for e in rd {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let n = e.file_name().to_string_lossy().into_owned();
        // the installers' staging and rollback folders (`.Name.staging`,
        // `.Name.old`) live beside the banks and must never read as installed
        if n.starts_with('.') {
            continue;
        }
        // a bank whose dsconfig cannot be stat-ed (permissions) is an access
        // error, not a bank to hide: an empty list would send the default bake
        // after a bank that is actually there
        match std::fs::metadata(dir.join(&n).join("dsconfig.yaml")) {
            Ok(m) if m.is_file() => out.push(n),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", dir.join(&n).join("dsconfig.yaml").display())),
        }
    }
    out.sort();
    Ok(out)
}

/// The g2p pack folder the phonemizer needs (`WAVE_VOICE_G2P` overrides it):
/// `dict.txt`, `phones.txt` and `g2p.onnx` from OpenUtau's
/// g2p-arpabet-plus pack, unpacked here.
pub fn g2p_pack_dir() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("WAVE_VOICE_G2P") {
        return std::path::PathBuf::from(p);
    }
    wave_root().join("G2P").join("g2p-arpabet-plus")
}

/// Whether [`g2p_pack_dir`] holds the three files [`crate::g2p::G2pEn::open`]
/// needs; `Err` names what is missing (shown to the user until the bank
/// manager ships its installer).
pub fn g2p_ready_in(dir: &Path) -> Result<(), String> {
    for f in ["dict.txt", "phones.txt", "g2p.onnx"] {
        if !dir.join(f).is_file() {
            return Err(format!("the g2p pack is missing {f} (expected {}", dir.join(f).display().to_string() + ")"));
        }
    }
    Ok(())
}

/// Fixed head/tail silence around a phrase, in mel frames (OpenUtau's renderer
/// constants): the phonemizer's longer head padding is truncated to these.
pub const HEAD_FRAMES: i64 = 8;
pub const TAIL_FRAMES: i64 = 8;

/// Head padding the duration model aligns over, in ms (OpenUtau's phonemizer
/// pad). The renderer keeps only the truncated head of [`HEAD_FRAMES`] plus the
/// first word's predicted leading consonants.
pub const PAD_MS: f64 = 500.0;

/// Diffusion steps for the variance model. OpenUtau runs 20 (its shipped
/// pref, and its fresh reference render is literally named `…steps20.wav`);
/// the earlier "banks recommend 40" claim came from caches of a
/// misconfigured run. Per-bank overrides land with the bank manager (M1b).
pub const VARIANCE_STEPS: i64 = 20;
/// Diffusion steps for the acoustic model (OpenUtau's default).
pub const ACOUSTIC_STEPS: i64 = 20;

/// Banks whose ONNX sessions stay loaded for re-bakes. Chiaki-class banks are
/// ~500 MB resident, so the cache is small and evicts least-recently used.
pub(crate) const MAX_CACHED_BANKS: usize = 2;

/// A phrase note for rendering: the lyric syllable (or word chunk) g2p'd per
/// note, the score pitch in MIDI units, and the drawn length in seconds.
#[derive(Clone)]
pub struct VoiceNote {
    /// `None` carries the previous note's vowel (OpenUtau's `+`), `"-"` is a
    /// rest (silence), `"br"` a breath. Anything else is g2p'd.
    pub lyric: Option<String>,
    /// Score pitch including per-note fine offset, MIDI units.
    pub midi: f32,
    /// Drawn note length in seconds (grid spans use the cumulative rounding
    /// convention, so callers pass seconds and not frames).
    pub dur_s: f64,
}

/// C# `Math.Round(value, MidpointRounding.ToEven)` — half away from zero is
/// what `f64::round` does; the training data convention is banker's rounding,
/// and every ms→frame boundary shifts by one frame without it.
pub(crate) fn round_half_even(x: f64) -> i64 {
    let f = x.floor();
    let d = x - f;
    let r = f as i64;
    if d > 0.5 {
        r + 1
    } else if d < 0.5 {
        r
    } else {
        r + (r & 1)
    }
}

/// The cumulative ms→frames boundary convention of the phonemizer training
/// data: `round(cum_ms / frame_ms + 0.5)` with half-even ties (M0, ou6).
pub(crate) fn boundary(cum_ms: f64, frame_ms: f64) -> i64 {
    round_half_even(cum_ms / frame_ms + 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME_MS: f64 = 512.0 / 44100.0 * 1000.0;

    #[test]
    fn half_even_rounding_matches_csharp() {
        assert_eq!(round_half_even(0.5), 0);
        assert_eq!(round_half_even(1.5), 2);
        assert_eq!(round_half_even(2.5), 2);
        assert_eq!(round_half_even(43.566), 44);
        assert_eq!(round_half_even(43.4), 43);
        assert_eq!(round_half_even(-0.5), 0);
        assert_eq!(round_half_even(-1.5), -2);
    }

    /// The OpenUtau reference grid: quarter notes at 120 BPM, last note
    /// 750 ms — the exact frame spans the validated M0 render used.
    #[test]
    fn quarter_note_grid_frames() {
        let spans_ms = [500.0, 500.0, 500.0, 500.0, 750.0];
        let mut cum = 0.0;
        let mut prev = 0;
        let mut frames = Vec::new();
        for ms in spans_ms {
            cum += ms;
            let b = boundary(cum, FRAME_MS);
            frames.push(b - prev);
            prev = b;
        }
        assert_eq!(frames, [44, 43, 43, 43, 64]);
        // The 500 ms phonemizer pad rounds the same way.
        assert_eq!(boundary(PAD_MS, FRAME_MS), 44);
    }

    /// The installers' staging and rollback folders live beside the banks;
    /// discovery must never read them as installed banks.
    #[test]
    fn installed_banks_skip_the_installers_scratch_folders() {
        let dir = std::env::temp_dir().join(format!("wave-voice-lib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Chiaki")).unwrap();
        std::fs::write(dir.join("Chiaki/dsconfig.yaml"), "acoustic: files/a.onnx").unwrap();
        std::fs::create_dir_all(dir.join(".Chiaki.staging")).unwrap();
        std::fs::write(dir.join(".Chiaki.staging/dsconfig.yaml"), "acoustic: files/a.onnx").unwrap();
        std::fs::create_dir_all(dir.join(".Chiaki.old")).unwrap();
        std::fs::write(dir.join(".Chiaki.old/dsconfig.yaml"), "acoustic: files/a.onnx").unwrap();
        let found = installed_banks_in(&dir).unwrap();
        assert_eq!(found, ["Chiaki"], "staging and rollback folders are not banks");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
