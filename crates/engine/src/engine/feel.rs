//! Taking a groove from what an audio clip plays (see `crate::feel`).

use super::*;
use crate::feel::{self, Groove, GrooveBase, Hit};

impl Engine {
    /// The groove of an audio clip's transients (on the Playlist or in the Session view), read
    /// where they play: through the clip's stretch and warp markers and the song's tempo.
    /// `threshold`: the weakest transient that counts, of the file's strongest. Slow on a long
    /// file: call off the UI thread; the project is not locked while it listens.
    pub fn extract_groove(&self, clip: Id, base: GrooveBase, bars: Option<u32>, threshold: Option<f32>) -> Result<Groove, String> {
        let (p, mut c, audio) = {
            let mut core = self.core.lock();
            let p = core.project.clone();
            let c = p
                .clips
                .iter()
                .chain(p.stin.session.slots.iter().map(|s| &s.clip))
                .find(|c| c.id == clip)
                .cloned()
                .ok_or_else(|| format!("no clip with id {clip}"))?;
            if c.kind != ClipKind::Audio {
                return Err("pick an audio clip to take the groove from".into());
            }
            let audio = core.sources.variant(c.source, false, c.rev).ok_or("that recording isn't loaded")?;
            (p, c, audio)
        };
        if !c.warp_active() {
            c.warp.clear();
        }
        let threshold = feel::fit(threshold.unwrap_or(feel::HIT_THRESHOLD), (0.0, 1.0), feel::HIT_THRESHOLD);
        let dur = audio.frames as f64 / f64::from(audio.sr.max(1));
        let spb = 60.0 / p.bpm.max(1.0);
        let (sig, tempo) = (p.sig_map(), p.tempo_map());
        let (anchor, bar_beats) = (sig.beat_at_bar(sig.bar_at(c.start)), sig.bar_beats_at(c.start));
        let from = tempo.seconds_between(0.0, c.start);
        // onsets are handed out a millisecond before the attack, so a slice never cuts it
        const LEAD: f64 = 0.001;
        let hits: Vec<Hit> = crate::slices::onsets(&audio)
            .into_iter()
            .filter(|o| o.strength >= threshold)
            .filter_map(|o| {
                // seconds after the clip's start, then the beat the song is at by then
                let at = c.warped_to(f64::from(o.pos) * dur + LEAD, dur) - c.offset * spb;
                let beat = tempo.beat_at(from + at);
                (at > -0.005 && beat < c.start + c.len).then_some(Hit { step: (beat - anchor) * 4.0, strength: o.strength })
            })
            .collect();
        let whole = (c.len / bar_beats + 1e-6).floor();
        let bars = bars.unwrap_or_else(|| feel::default_bars(whole, base, bar_beats * 4.0));
        let name = p.sources.iter().find(|s| s.id == c.source).map_or("Audio", |s| s.name.as_str());
        // a file's own extension goes, a dot inside a name ("Loop 90.5") stays
        let name = match name.rsplit_once('.') {
            Some((stem, ext)) if crate::AUDIO_EXTENSIONS.iter().any(|x| ext.eq_ignore_ascii_case(x)) => stem,
            _ => name,
        };
        feel::extract(&hits, base, bars, bar_beats * 4.0, &format!("{name} groove"))
    }
}
