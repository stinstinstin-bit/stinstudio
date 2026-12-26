//! The suite effects' one-shot actions, run off the audio thread on the project: Carve's
//! Match (apply what Learn heard, save the reference) and Sketch (fit bands to a drawn curve).

use super::*;
use crate::dsp::suite::carve::{self, fit, params as cp};
use crate::dsp::suite::kit::choice;
use crate::dsp::suite::studio;

/// How long an action waits for a running device's answer.
const ANSWER: std::time::Duration = std::time::Duration::from_millis(500);

impl Engine {
    /// Pulse's Perform Record: what was played on the pads since the last take, written as a new
    /// pattern (each hit on its lane's trigger key), one undo step. Answers the pattern, or
    /// `None` when nothing was recorded.
    pub fn pulse_take(&self, chan: Id) -> Result<Option<Id>, String> {
        use crate::dsp::suite::{pstudio, pulse::PulseTake};
        if self.core.lock().project.channel(chan).and_then(pstudio::full).is_none() {
            return Err(format!("channel {chan} does not play Pulse"));
        }
        let body = self.probe_inst(chan, Box::new(PulseTake::request()), ANSWER).ok_or("Pulse isn't running on this channel")?;
        let take = body.downcast::<PulseTake>().map_err(|_| "unexpected answer".to_string())?;
        let pattern = {
            let mut c = self.core.lock();
            let v = c.project.channel(chan).and_then(pstudio::full).cloned().ok_or("the channel left Pulse")?;
            let id = c.project.alloc_id();
            pstudio::take_pattern(&v, chan, id, &take.hits)
        };
        let Some(pattern) = pattern else { return Ok(None) };
        let id = pattern.id;
        self.apply_labeled(&[Op::PutPattern { pattern }], false, None, Some("Pulse take")).map_err(|e| e.to_string())?;
        Ok(Some(id))
    }

    fn carve_fx(&self, fx_id: Id) -> Result<(Id, Fx), String> {
        let c = self.core.lock();
        let (m, f) = c.project.find_fx(fx_id).ok_or_else(|| format!("no effect {fx_id}"))?;
        if f.kind != FxKind::Carve {
            return Err(format!("effect {fx_id} is not a Carve"));
        }
        Ok((m.id, f.clone()))
    }

    /// What the running Carve `fx_id`'s Learn has heard (Match mode with Learn on, while the
    /// song plays).
    fn carve_learned(&self, fx_id: Id) -> Result<carve::LearnState, String> {
        let body = self
            .probe(fx_id, Box::new(carve::LearnState::request()), ANSWER)
            .ok_or("Carve isn't running: play the song with Learn on first")?;
        body.downcast::<carve::LearnState>().map(|b| *b).map_err(|_| "unexpected answer".to_string())
    }

    /// Writes `bands` into Carve `f` (after turning every band off unless `over`) as one undo
    /// step named `label`; returns how many bands it placed.
    fn carve_write(&self, ins: Id, mut f: Fx, bands: &[fit::FitBand], over: bool, label: &str) -> Result<usize, String> {
        let t = studio::table(FxKind::Carve).unwrap();
        let mut v = studio::values(&f, None);
        if !over {
            for b in 0..cp::BANDS {
                v[cp::row(b, cp::F_ON)] = 0.0;
            }
        }
        let placed = fit::write_bands(&mut v, bands);
        for (d, x) in t.iter().zip(&v) {
            if d.id.starts_with('b') && d.id.contains('_') {
                f.params.insert(d.id.to_string(), *x as f64);
            }
        }
        self.apply_labeled(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None, Some(label)).map_err(|e| e.to_string())?;
        Ok(placed)
    }

    /// Carve's Match: fits bands that move this track's sound toward the reference Learn
    /// heard on the key input, or toward the saved curve ("Match to"), with Amount and band
    /// count as set. Replaces the bands; one undo step.
    pub fn carve_match(&self, fx_id: Id) -> Result<usize, String> {
        let (ins, f) = self.carve_fx(fx_id)?;
        let v = studio::values(&f, None);
        let smooth = choice(v[cp::idx::MATCH_SMOOTH], 3);
        let learned = self.carve_learned(fx_id)?;
        let (s, r) = if choice(v[cp::idx::MATCH_SOURCE], 2) == 1 {
            let saved = f.curve.as_ref().filter(|c| c.len() == fit::GRID).ok_or("no saved curve: use Save reference first")?;
            let s = learned.src_grid(smooth).ok_or("Learn hasn't heard this track yet")?;
            let mut r = [0.0f32; fit::GRID];
            r.copy_from_slice(saved);
            (s, r)
        } else {
            learned.grids(smooth).ok_or("Learn hasn't heard both this track and the key input yet")?
        };
        let bands = carve::match_fit(&s, &r, &v, learned.sr);
        self.carve_write(ins, f, &bands, false, "Match")
    }

    /// Carve's Save reference: keeps what Learn heard on the key input as the saved curve.
    pub fn carve_save_reference(&self, fx_id: Id) -> Result<(), String> {
        let (ins, mut f) = self.carve_fx(fx_id)?;
        let v = studio::values(&f, None);
        let learned = self.carve_learned(fx_id)?;
        let (_, r) = learned.grids(choice(v[cp::idx::MATCH_SMOOTH], 3)).ok_or("Learn hasn't heard the key input yet")?;
        f.curve = Some(r.to_vec());
        self.apply_labeled(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None, Some("Save reference"))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Carve's Sketch: fits bands to a drawn curve of (Hz, dB) points. Replaces the bands, or
    /// adds them to the free ones with Draw over on; one undo step.
    pub fn carve_sketch(&self, fx_id: Id, points: &[(f32, f32)]) -> Result<usize, String> {
        let (ins, f) = self.carve_fx(fx_id)?;
        let v = studio::values(&f, None);
        let (target, lo, hi) = fit::sketch_target(points);
        if hi <= lo {
            return Err("draw a curve across the frequencies first".into());
        }
        let over = choice(v[cp::idx::SKETCH_OVER], 2) == 1;
        let bands = fit::fit(&target, cp::BANDS, lo, hi);
        self.carve_write(ins, f, &bands, over, "Sketch")
    }
}

/// What Lens's panel draws (`Engine::lens_view`): the spectrum's traces over its band
/// centres and the K-system meter of each side.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LensView {
    /// band centres (Hz)
    pub freqs: Vec<f32>,
    /// the main trace, the second trace (−200 when off) and the held peaks, dB
    pub main: Vec<f32>,
    pub second: Vec<f32>,
    pub peak: Vec<f32>,
    /// K-system level of L and R (RMS now plus the K offset), dB on the K scale
    pub k: [f32; 2],
}

impl Engine {
    /// What the running Lens `fx_id` reads now, for its spectrum and K-meter; `None` when it
    /// isn't running.
    pub fn lens_view(&self, fx_id: Id) -> Option<LensView> {
        let body = self.probe(fx_id, Box::new(None::<crate::dsp::suite::lens::LensSnapshot>), ANSWER)?;
        let s = (*body.downcast::<Option<crate::dsp::suite::lens::LensSnapshot>>().ok()?)?;
        Some(LensView {
            freqs: s.spec.freqs.to_vec(),
            main: s.spec.main.to_vec(),
            second: s.spec.second.to_vec(),
            peak: s.spec.peak.to_vec(),
            k: [s.chans[0].k_level, s.chans[1].k_level],
        })
    }
}

/// What Crest's Master assistant did (`Engine::crest_assist`).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrestAssisted {
    /// a plain-words line for each module it set
    pub explain: Vec<String>,
    /// what the measured part reaches after the chain (integrated LUFS, true peak dBTP)
    pub lufs: f64,
    pub true_peak_db: f64,
}

impl Engine {
    /// Crest's Master assistant: renders what reaches Crest `fx_id` over the whole song, sets
    /// its Master chain for the Style target and finds the drive that hits the Target; with
    /// Drop-aware on, only the song's Drop markers (each up to the next marker) are measured.
    /// One undo step.
    pub fn crest_assist(&self, fx_id: Id, cancel: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<CrestAssisted, String> {
        use crate::dsp::suite::crest::{self, assistant, params::idx};
        let (ins, f, drops) = {
            let c = self.core.lock();
            let (m, f) = c.project.find_fx(fx_id).ok_or_else(|| format!("no effect {fx_id}"))?;
            if f.kind != FxKind::Crest {
                return Err(format!("effect {fx_id} is not a Crest"));
            }
            let p = &c.project;
            let mut marks: Vec<(f64, bool)> = p
                .markers
                .iter()
                .filter(|m| m.at.is_finite() && m.at >= 0.0)
                .map(|m| (m.at, crate::catalog::is_drop_marker(&m.name)))
                .collect();
            marks.sort_by(|a, b| a.0.total_cmp(&b.0));
            let end = p.song_end();
            let tm = p.tempo_map();
            let at = |beat: f64| (tm.seconds_at(beat) * 48000.0).max(0.0) as usize;
            let drops: Vec<(usize, usize)> = marks
                .iter()
                .enumerate()
                .filter(|(_, m)| m.1)
                .map(|(i, m)| (at(m.0), at(marks.get(i + 1).map_or(end, |n| n.0))))
                .filter(|(a, b)| b > a)
                .collect();
            (m.id, f.clone(), drops)
        };
        let v = studio::values(&f, None);
        if choice(v[idx::MODE], crest::params::MODES.len()) != crest::MASTER {
            return Err("switch Crest to Master first".into());
        }
        let drop_aware = choice(v[idx::M_DROP], 2) == 1;
        if drop_aware && drops.is_empty() {
            return Err("Drop-aware needs a marker named Drop in the song".into());
        }
        let mut on_render = |r: RenderProgress| {
            if let RenderProgress::Rendering { done, total, .. } = r {
                progress(0.4 * done as f32 / total.max(1) as f32);
            }
        };
        let x = self.render_fx_input(fx_id, cancel, &mut on_render).map_err(|e| e.to_string())?;
        let (l, r): (Vec<f32>, Vec<f32>) = x.as_chunks::<2>().0.iter().map(|s| (s[0], s[1])).unzip();
        let o = assistant::AssistOptions {
            style: choice(v[idx::M_STYLE_T], crest::params::STYLE_TARGETS.len()),
            target_lufs: v[idx::TARGET],
            ceiling_db: v[idx::CEIL],
            drops,
            drop_aware,
            ..Default::default()
        };
        let got = assistant::assist(&l, &r, 48000.0, &v, &o)?;
        progress(1.0);
        let mut f = f;
        for (d, x) in studio::table(FxKind::Crest).unwrap().iter().zip(&got.values) {
            f.params.insert(d.id.to_string(), *x as f64);
        }
        self.apply_labeled(&[Op::PutFx { insert_id: ins, fx: f, index: None }], false, None, Some("Master assistant"))
            .map_err(|e| e.to_string())?;
        Ok(CrestAssisted { explain: got.explain, lufs: got.lufs, true_peak_db: got.true_peak_db })
    }
}
