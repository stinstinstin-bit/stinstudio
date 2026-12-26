//! The suite effects' one-shot actions, run off the audio thread on the project: Carve's
//! Match (apply what Learn heard, save the reference) and Sketch (fit bands to a drawn curve).

use super::*;
use crate::dsp::suite::carve::{self, fit, params as cp};
use crate::dsp::suite::kit::choice;
use crate::dsp::suite::studio;

/// How long an action waits for a running device's answer.
const ANSWER: std::time::Duration = std::time::Duration::from_millis(500);

impl Engine {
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
