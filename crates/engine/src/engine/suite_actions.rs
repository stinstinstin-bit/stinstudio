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

    /// Pulse's Extract: the groove of pattern `pattern`'s notes, or of recording `source`'s hits
    /// (at the song's tempo, from its start), as the channel's User groove; one undo step.
    /// Answers how many hits it read.
    pub fn pulse_extract_groove(&self, chan: Id, pattern: Option<Id>, source: Option<Id>) -> Result<usize, String> {
        use crate::dsp::suite::pstudio;
        let (mut ch, onsets) = {
            let c = self.core.lock();
            let ch = c.project.channel(chan).cloned().ok_or_else(|| format!("no channel {chan}"))?;
            let onsets: Vec<(f64, f32)> = match (pattern, source) {
                (Some(p), _) => {
                    let pt = c.project.patterns.iter().find(|x| x.id == p).ok_or_else(|| format!("no pattern {p}"))?;
                    pt.notes.iter().map(|n| (f64::from(n.step) / 4.0, n.v)).collect()
                }
                (None, Some(s)) => {
                    let a = c.sources.get(s).cloned().ok_or("that recording isn't loaded")?;
                    let secs = a.frames as f64 / f64::from(a.sr.max(1));
                    let bps = c.project.bpm / 60.0;
                    crate::slices::onsets(&a).into_iter().map(|o| (f64::from(o.pos) * secs * bps, o.strength)).collect()
                }
                (None, None) => return Err("pick a pattern or a recording to take the groove from".into()),
            };
            (ch, onsets)
        };
        if onsets.is_empty() {
            return Err("no hits to take a groove from".into());
        }
        let ChannelSrc::Synth { synth } = &mut ch.src else { return Err("this channel does not play Pulse".into()) };
        let v = synth.pulse.as_mut().ok_or("this channel does not play Pulse")?;
        v.user_groove = Some(pstudio::extract_groove(&onsets));
        // the extracted groove plays as the template "User"
        let row = pstudio::table()[crate::dsp::suite::pulse::params::GLOBAL + crate::dsp::suite::pulse::params::g::GROOVE].id;
        v.params.insert(row.to_owned(), crate::dsp::suite::pulse::groove::USER as f64);
        self.apply_labeled(&[Op::PutChannel { channel: ch, index: None }], false, None, Some("Extract groove"))
            .map_err(|e| e.to_string())?;
        Ok(onsets.len())
    }

    /// Chop's Scatter (Vocal): places the channel's slices as a new `bars`-bar pattern, the
    /// Scatter rows deciding which slices (Kind), how many (Density), where (Off-beats, And of 4,
    /// 16th pickups, Phrase ends, Phrase ends only; Avoid keeps clear of the other channels' notes
    /// in the song), and how much pitch and velocity vary. `seed` re-rolls it. One undo step;
    /// `None` when no hit landed.
    pub fn chop_scatter(&self, chan: Id, bars: u32, seed: u32) -> Result<Option<Id>, String> {
        use crate::dsp::suite::chop::analysis::{self, Scatter};
        use crate::dsp::suite::chop::params as chp;
        use crate::dsp::suite::cstudio;
        let bars = bars.clamp(1, 32);
        let (ch, v, audio, peak, bpm, avoid) = {
            let c = self.core.lock();
            let ch = c.project.channel(chan).cloned().ok_or_else(|| format!("no channel {chan}"))?;
            let st = cstudio::full(&ch).ok_or("this channel does not play Chop")?;
            let v = cstudio::values(st, Some(&c.project));
            let src = ch.sample_source().ok_or("this channel has no recording")?;
            let audio = c.sources.get(src).cloned().ok_or("the channel's recording isn't loaded")?;
            let peak = c.project.sources.iter().find(|s| s.id == src).map(|s| s.peak_db);
            // the other channels' notes in the song's first bars: Avoid keeps clear of them
            let span = f64::from(bars) * 4.0;
            let mut avoid = vec![];
            if v[chp::AVOID] >= 0.5 {
                for clip in c.project.clips.iter().filter(|x| x.kind == ClipKind::Pat && x.start < span && !x.muted) {
                    let Some(pt) = c.project.patterns.iter().find(|p| p.id == clip.source) else { continue };
                    for n in pt.notes.iter().filter(|n| n.ch != chan) {
                        let at = clip.start + f64::from(n.step) / 4.0 - clip.offset;
                        if at >= clip.start && at < (clip.start + clip.len).min(span) {
                            avoid.push((at, at + (f64::from(n.len) / 4.0).clamp(0.125, 0.5)));
                        }
                    }
                }
            }
            (ch, v, audio, peak, c.project.bpm, avoid)
        };
        let mut sv = v.clone();
        sv[chp::MODE] = chp::MODE_VOCAL as f32;
        let d = cstudio::build_data(&ch, audio, &sv, bpm, peak);
        if d.slices.is_empty() {
            return Err("the recording has no slices to place".into());
        }
        let on = |r: usize| v[r] >= 0.5;
        let s = Scatter {
            bars,
            tiles: analysis::kind_tiles(&d, crate::dsp::suite::kit::choice(v[chp::KIND_ROW], chp::KIND.len())),
            density: (v[chp::DENSITY] / 100.0).clamp(0.0, 1.0),
            pitch_range: v[chp::PITCH_RANGE].max(0.0),
            vel_range: (v[chp::VEL_RANGE] / 100.0).clamp(0.0, 1.0),
            seed,
            allow: [on(chp::ALLOW_OFF), on(chp::ALLOW_AND4), on(chp::ALLOW_PICKUP), on(chp::ALLOW_ENDS)],
            phrase_ends_only: on(chp::PHRASE_ENDS),
            avoid,
            ..Scatter::default()
        };
        let hits = analysis::scatter(&s);
        if hits.is_empty() {
            return Ok(None);
        }
        let base = i32::from(d.base_key);
        let notes: Vec<Note> = hits
            .iter()
            .map(|h| Note {
                v: h.vel.clamp(0.0, 1.0),
                fine: h.cents.clamp(-1200.0, 1200.0),
                ..Note::new(chan, (h.beat * 4.0) as f32, 1.0, Some((base + h.tile as i32).clamp(0, 127) as u8))
            })
            .collect();
        let pattern = {
            let mut c = self.core.lock();
            Pattern {
                id: c.project.alloc_id(),
                name: format!("{} scatter", ch.name),
                color: "#cfc4cc".into(),
                len: f64::from(bars) * 4.0,
                min_len: f64::from(bars) * 4.0,
                bar: 4.0,
                notes,
                swing: 0.0,
                channel_loops: Default::default(),
                channel_rates: Default::default(),
                channel_loop_modes: Default::default(),
                cc: Vec::new(),
                feel: Default::default(),
            }
        };
        let id = pattern.id;
        self.apply_labeled(&[Op::PutPattern { pattern }], false, None, Some("Chop scatter")).map_err(|e| e.to_string())?;
        Ok(Some(id))
    }

    /// Vertex's "Loaded table" tuning: reads a Scala `.scl` or `.tun` file into channel `chan`'s
    /// Vertex (one undo step); `None` takes it away. Answers the file's name.
    pub fn vertex_tuning(&self, chan: Id, path: Option<&std::path::Path>) -> Result<Option<String>, String> {
        use crate::dsp::suite::vstudio;
        let cents = match path {
            Some(p) => {
                let text = std::fs::read_to_string(p).map_err(|e| format!("couldn't read {}: {e}", p.display()))?;
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Some((vstudio::tuning_cents(&name, &text)?, name))
            }
            None => None,
        };
        let mut ch = self.core.lock().project.channel(chan).cloned().ok_or_else(|| format!("no channel {chan}"))?;
        let v = match &mut ch.src {
            ChannelSrc::Synth { synth } => synth.vertex.as_mut(),
            ChannelSrc::Hybrid { hybrid } => hybrid.synth.vertex.as_mut(),
            _ => None,
        }
        .ok_or("this channel does not play Vertex")?;
        v.tuning = cents.as_ref().map(|c| c.0.clone());
        let label = if cents.is_some() { "Load tuning" } else { "Clear tuning" };
        self.apply_labeled(&[Op::PutChannel { channel: ch, index: None }], false, None, Some(label)).map_err(|e| e.to_string())?;
        Ok(cents.map(|c| c.1))
    }

    /// Where in their tables the oscillators of channel `chan`'s Vertex are right now (0..1); `None`
    /// while it is silent or plays no Full engine. Cheap: the screen asks many times a second.
    pub fn vertex_live(&self, chan: Id) -> Option<Vec<f32>> {
        self.core.lock().vertex_live.get(&chan)?.get().map(|p| p.to_vec())
    }

    /// What channel `chan`'s Vertex draws: its oscillators' waveforms and its filters' curves
    /// (`layer_b`: Layer B's). Renders a synth of its own: call it off the audio and UI threads.
    pub fn vertex_view(&self, chan: Id, layer_b: bool) -> Result<crate::dsp::suite::vertex_view::VertexView, String> {
        use crate::dsp::suite::{vertex_view, vstudio};
        let (state, values, audio) = {
            let c = self.core.lock();
            let ch = c.project.channel(chan).ok_or_else(|| format!("no channel {chan}"))?;
            let v = vstudio::full(ch).ok_or("this channel does not play Vertex")?.clone();
            let layer = if layer_b { vstudio::layer_values_in(&v, Some(&c.project)) } else { None };
            let values = layer.unwrap_or_else(|| vstudio::values_in(&v, &c.project));
            let audio: std::collections::HashMap<Id, _> =
                v.sample.iter().chain(v.tables.values()).filter_map(|id| Some((*id, c.sources.get(*id).cloned()?))).collect();
            (v, values, audio)
        };
        Ok(vertex_view::view(&values, &state, &|id| audio.get(&id).cloned()))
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
    /// The current raw stereo scope and incremental native FFT history.
    pub fn lens_visual_view(
        &self,
        fx_id: Id,
        epoch: Option<u64>,
        after: Option<u64>,
    ) -> Option<Box<crate::dsp::suite::lens::LensVisualProbe>> {
        use crate::dsp::suite::lens::LensVisualProbe;
        self.probe(fx_id, Box::new(LensVisualProbe::new(epoch, after)), ANSWER)?.downcast::<LensVisualProbe>().ok()
    }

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
