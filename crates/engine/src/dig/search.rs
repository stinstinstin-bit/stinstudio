//! Library and Match: search by words and auto tags, filters, and results ranked by how well
//! they fit the song (key, tempo) or the selected track.
//!
//! A [`Library`] is built once from the analysed files (lower-case words of each name and
//! folder, auto tags, and the timbre spread the map and "near this" standardise by); a query is
//! then one pass over it (about 10 ms for 50,000 files).

use serde::{Deserialize, Serialize};

use super::keys::{self, Fit, Key, KeyMode};
use super::{facts, Facts, Role, Song, Sound, TIMBRE};
use crate::sample_info::SampleKind;

/// The auto tags of a sound: role, loop or one-shot, tonal or noisy, bright or dark, short or
/// long, punchy or soft.
pub fn tags(s: &Sound) -> Vec<&'static str> {
    let mut t = vec![if s.info.kind == SampleKind::Loop { "loop" } else { "one-shot" }];
    if let Some(f) = s.facts() {
        t.push(f.role.word());
        if f.role.is_drum() {
            t.push("drum");
        }
        t.push(if f.tonal >= facts::TONAL { "tonal" } else { "noisy" });
        if f.bright >= 0.62 {
            t.push("bright");
        } else if f.bright <= 0.38 {
            t.push("dark");
        }
        if s.info.dur < 0.35 {
            t.push("short");
        } else if s.info.dur > 2.0 && s.info.kind == SampleKind::OneShot {
            t.push("long");
        }
        if f.attack < 0.006 {
            t.push("punchy");
        } else if f.attack > 0.05 {
            t.push("soft");
        }
    }
    t
}

/// A search: words and the filters of the face and the Library page. Every field optional.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    /// "dark clap", "garage organ", "124 loop", "8a", "am".
    pub text: String,
    /// Any of these roles (empty: all).
    pub roles: Vec<Role>,
    pub kind: Option<SampleKind>,
    pub key_mode: KeyMode,
    /// Loops only at tempos that fit the song (±6 %, half and double time).
    pub tempo_match: bool,
    /// Loop tempo range, BPM.
    pub bpm: Option<(f64, f64)>,
    /// Brightness range 0…1.
    pub bright: Option<(f32, f32)>,
    /// Length range, seconds.
    pub length: Option<(f64, f64)>,
    /// TONE: −1 darker first … +1 brighter first.
    pub tone: f32,
    /// PUNCH: −1 softer attacks first … +1 harder first.
    pub punch: f32,
    /// Most results (0: 200).
    pub limit: usize,
}

/// One result: the sound's index in the library, its score (higher is better), and how an
/// audition or a drop plays it in this song.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub index: usize,
    pub score: f32,
    /// Semitones to the song's key (loops) or tonic (pitched one-shots); 0 when not pitched.
    pub shift: i32,
    /// Stretch to the song's tempo (loops with a tempo); 1 otherwise.
    pub ratio: f64,
    /// How its key sits with the song's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<Fit>,
    /// Plain words: why it ranks where it does ("8A · same key", "125 → 126 BPM").
    pub why: Vec<String>,
}

/// The library's analysed files, ready to query.
pub struct Library {
    pub sounds: Vec<Sound>,
    hay: Vec<String>,
    /// Per-dimension mean and scale of the timbre vectors (for the map and "near this").
    pub mean: [f32; TIMBRE],
    pub scale: [f32; TIMBRE],
}

/// How much each timbre value counts: band shape, then attack and decay (envelope), tonal and
/// noise.
pub const TIMBRE_WEIGHTS: [f32; TIMBRE] = [0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 0.55, 1.3, 1.2, 1.1, 1.0];

impl Library {
    pub fn new(mut sounds: Vec<Sound>) -> Library {
        // one order everywhere (the map's layout and the rolls depend on it)
        sounds.sort_by(|a, b| a.path.cmp(&b.path));
        sounds.dedup_by(|a, b| a.path == b.path);
        let hay = sounds
            .iter()
            .map(|s| {
                let mut h = s.path.to_lowercase().replace(['_', '-', '.', '\\', '/'], " ");
                for t in tags(s) {
                    h.push(' ');
                    h.push_str(t);
                }
                h.push(' ');
                h
            })
            .collect();
        let mut mean = [0f32; TIMBRE];
        let mut sd = [0f32; TIMBRE];
        let vecs: Vec<&Facts> = sounds.iter().filter_map(Sound::facts).filter(|f| f.timbre.len() == TIMBRE).collect();
        let n = vecs.len().max(1) as f32;
        for f in &vecs {
            for (m, t) in mean.iter_mut().zip(&f.timbre) {
                *m += t / n;
            }
        }
        for f in &vecs {
            for ((v, t), m) in sd.iter_mut().zip(&f.timbre).zip(&mean) {
                *v += (t - m).powi(2) / n;
            }
        }
        let mut scale = [0f32; TIMBRE];
        for ((c, w), v) in scale.iter_mut().zip(TIMBRE_WEIGHTS).zip(sd) {
            *c = w / v.sqrt().max(0.05);
        }
        Library { sounds, hay, mean, scale }
    }

    pub fn len(&self) -> usize {
        self.sounds.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sounds.is_empty()
    }

    pub fn find(&self, path: &str) -> Option<usize> {
        self.sounds.binary_search_by(|s| s.path.as_str().cmp(path)).ok()
    }

    /// The standardised timbre of sound `i` (zeros when it has no facts).
    pub fn z(&self, i: usize) -> [f32; TIMBRE] {
        let mut z = [0f32; TIMBRE];
        if let Some(f) = self.sounds[i].facts().filter(|f| f.timbre.len() == TIMBRE) {
            for (d, v) in z.iter_mut().enumerate() {
                *v = (f.timbre[d] - self.mean[d]) * self.scale[d];
            }
        }
        z
    }

    /// The distance between two sounds' timbres, with `aspect` weights (tone, envelope, pitch,
    /// loudness; see [`Aspect`]).
    pub fn distance(&self, a: usize, b: usize, aspect: &Aspect) -> f32 {
        let (za, zb) = (self.z(a), self.z(b));
        let w = aspect.weights();
        let mut d2: f32 = (0..TIMBRE).map(|d| ((za[d] - zb[d]) * w[d]).powi(2)).sum();
        let (fa, fb) = (self.sounds[a].facts(), self.sounds[b].facts());
        if let (Some(fa), Some(fb)) = (fa, fb) {
            // pitch, as pitch classes apart (an octave is near), and loudness in 6 dB steps
            if let (Some(pa), Some(pb)) = (fa.pitch, fb.pitch) {
                let pc = (pa - pb).rem_euclid(12.0);
                d2 += (pc.min(12.0 - pc) / 3.0 * aspect.pitch).powi(2);
            }
            d2 += ((fa.loud - fb.loud) / 6.0 * aspect.loudness).powi(2);
        }
        d2.sqrt()
    }

    /// Runs `q` for `song`; best first.
    pub fn search(&self, q: &Query, song: &Song) -> Vec<Hit> {
        let terms = parse_terms(&q.text);
        let limit = if q.limit == 0 { 200 } else { q.limit };
        let mut hits: Vec<Hit> = vec![];
        for (i, s) in self.sounds.iter().enumerate() {
            let Some(text_score) = self.text_score(i, &terms) else { continue };
            if !self.passes(s, q, song) {
                continue;
            }
            let mut h = fit_hit(i, s, song);
            h.score += text_score + preference(s, q);
            hits.push(h);
        }
        sort_hits(&mut hits);
        hits.truncate(limit);
        hits
    }

    fn passes(&self, s: &Sound, q: &Query, song: &Song) -> bool {
        let f = s.facts();
        if !q.roles.is_empty() && !f.is_some_and(|f| q.roles.contains(&f.role)) {
            return false;
        }
        if q.kind.is_some_and(|k| k != s.info.kind) {
            return false;
        }
        if !keys::passes(q.key_mode, s.key(), song.key) {
            return false;
        }
        if s.info.kind == SampleKind::Loop {
            let bpm = s.info.tempo.map(|t| t.bpm);
            if q.tempo_match {
                if let Some(sb) = song.bpm {
                    if !bpm.is_some_and(|b| keys::tempo_fits(b, sb, 0.06)) {
                        return false;
                    }
                }
            }
            if let Some((lo, hi)) = q.bpm {
                if !bpm.is_some_and(|b| b >= lo - 1e-9 && b <= hi + 1e-9) {
                    return false;
                }
            }
        } else if q.bpm.is_some() {
            return false;
        }
        if let Some((lo, hi)) = q.bright {
            if !f.is_some_and(|f| f.bright >= lo && f.bright <= hi) {
                return false;
            }
        }
        if let Some((lo, hi)) = q.length {
            if s.info.dur < lo || s.info.dur > hi {
                return false;
            }
        }
        true
    }

    /// Every term must match the name, folder or tags (or the tempo / key it names). `None`: no
    /// match; otherwise a bonus for whole-word matches in the file's own name.
    fn text_score(&self, i: usize, terms: &[Term]) -> Option<f32> {
        let s = &self.sounds[i];
        let hay = &self.hay[i];
        let mut score = 0.0;
        for t in terms {
            match t {
                Term::Word(w) => {
                    let whole = format!(" {w} ");
                    if hay.contains(&whole) {
                        score += 0.2;
                        if s.stem().to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|x| x == w) {
                            score += 0.2;
                        }
                    } else if !hay.contains(w.as_str()) {
                        return None;
                    }
                }
                Term::Bpm(b) => {
                    let ok = s.info.tempo.is_some_and(|t| (t.bpm - b).abs() <= b * 0.02);
                    if !ok {
                        return None;
                    }
                    score += 0.3;
                }
                Term::Key(k) => {
                    let ok = s.key().is_some_and(|sk| sk == *k) || s.note() == Some(k.0) && !k.1;
                    if !ok {
                        return None;
                    }
                    score += 0.3;
                }
            }
        }
        Some(score)
    }
}

/// What a search term stands for.
#[derive(Clone, Debug, PartialEq)]
enum Term {
    Word(String),
    Bpm(f64),
    Key(Key),
}

fn parse_terms(text: &str) -> Vec<Term> {
    let mut out = vec![];
    let toks: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        let low = t.to_lowercase();
        let num = low.strip_suffix("bpm").unwrap_or(&low);
        if let Ok(b) = num.parse::<f64>() {
            if (40.0..=300.0).contains(&b) {
                out.push(Term::Bpm(b));
                i += 1;
                continue;
            }
        }
        if let Some(k) = keys::parse_code(t).filter(|_| t.chars().next().is_some_and(|c| c.is_ascii_digit())) {
            out.push(Term::Key(k));
            i += 1;
            continue;
        }
        let tags = crate::sample_info::name_tags(t, "");
        if let Some(k) = tags.key {
            out.push(Term::Key(k));
            i += 1;
            continue;
        }
        if low == "open" && toks.get(i + 1).is_some_and(|n| n.to_lowercase().starts_with("hat")) {
            out.push(Term::Word("open hat".into()));
            i += 2;
            continue;
        }
        let w = match low.as_str() {
            "oneshot" | "one-shot" | "shot" | "hit" => "one-shot".to_string(),
            "loops" => "loop".to_string(),
            "hats" | "hihat" | "hihats" | "hh" => "hat".to_string(),
            "claps" => "clap".to_string(),
            "kicks" => "kick".to_string(),
            "snares" => "snare".to_string(),
            "chord" => "chords".to_string(),
            "vox" | "vocals" => "vocal".to_string(),
            _ => low,
        };
        if !w.is_empty() {
            out.push(Term::Word(w));
        }
        i += 1;
    }
    out
}

/// TONE and PUNCH as a bonus: brighter (or darker) and harder (or softer) first.
fn preference(s: &Sound, q: &Query) -> f32 {
    let Some(f) = s.facts() else { return 0.0 };
    let tone = q.tone.clamp(-1.0, 1.0) * (f.bright - 0.5) * 2.0;
    let hard = (-(f.attack.max(0.0005)).log10() - 2.0).clamp(-1.0, 1.0); // 1 ms → +1, 100 ms → −1
    let punch = q.punch.clamp(-1.0, 1.0) * hard;
    tone + punch
}

/// A sound's fit with the song: key fit (or how far it has to shift), tempo fit, and the words
/// that say so.
pub fn fit_hit(i: usize, s: &Sound, song: &Song) -> Hit {
    let mut h = Hit { index: i, score: 0.0, shift: 0, ratio: 1.0, fit: None, why: vec![] };
    if let (Some(k), Some(sk)) = (s.key(), song.key) {
        let f = keys::fit(k, sk);
        h.fit = Some(f);
        h.score += match f {
            Fit::Same => 3.0,
            Fit::Friendly => 2.2,
            Fit::Lift => 1.6,
            Fit::Clash => 0.6,
        };
        h.shift = keys::shift_to(k, sk);
        h.why.push(match f {
            Fit::Same => format!("{} · same notes as the song", keys::code_text(k)),
            Fit::Friendly => format!("{} · friendly key", keys::code_text(k)),
            Fit::Lift => format!("{} · energy lift", keys::code_text(k)),
            Fit::Clash => format!("{} · pitched {:+} to fit", keys::code_text(k), keys::shift_to(k, sk)),
        });
    } else if let (Some(pc), Some(sk)) = (s.note(), song.key) {
        h.shift = keys::shift_note(pc, sk);
        let ok = keys::in_key(pc, sk);
        h.score += if ok { 2.6 } else { 1.2 };
        h.why.push(if ok { "note in key".to_string() } else { format!("tuned {:+} to the key", h.shift) });
    } else {
        // drums and noise fit any key
        h.score += 2.4;
    }
    if let (Some(t), Some(sb)) = (s.info.tempo.filter(|_| s.info.kind == SampleKind::Loop), song.bpm) {
        h.ratio = keys::tempo_ratio(t.bpm, sb);
        let off = (h.ratio - 1.0).abs();
        h.score += (1.0 - off as f32 * 8.0).max(-1.0);
        if off > 0.005 {
            h.why.push(format!("{:.0} → {:.0} BPM", t.bpm, sb));
        }
    }
    h
}

fn sort_hits(hits: &mut [Hit]) {
    hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.index.cmp(&b.index)));
}

/// What Match ranks against: the song alone, or the selected track too (its key, its role and
/// its band levels).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<Key>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// The track's octave band levels in dB ([`super::BAND_HZ`]).
    pub bands: Vec<f32>,
}

/// Match: the sounds that fit the song (and the selected track when given), best first. A
/// track brings its own key (which wins over the song's for the key fit) and its bands: sounds
/// strong where the track is weak rank higher, and sounds of the track's own role are left
/// out (a bass track looks for what goes with the bass, not another bass).
pub fn rank(lib: &Library, q: &Query, song: &Song, track: Option<&Track>) -> Vec<Hit> {
    let mut song = song.clone();
    if let Some(k) = track.and_then(|t| t.key) {
        song.key = Some(k);
    }
    let mut hits = lib.search(&Query { limit: usize::MAX, ..q.clone() }, &song);
    if let Some(t) = track {
        hits.retain(|h| t.role.is_none_or(|r| lib.sounds[h.index].role() != r));
        if t.bands.len() == super::BAND_HZ.len() {
            for h in &mut hits {
                if let Some(f) = lib.sounds[h.index].facts().filter(|f| f.bands.len() == super::BAND_HZ.len()) {
                    let c = super::pair::complement(&t.bands, &f.bands);
                    h.score += c * 2.0;
                    if c > 0.4 {
                        h.why.push("fills what the track leaves".into());
                    }
                }
            }
        }
    }
    sort_hits(&mut hits);
    hits.truncate(if q.limit == 0 { 200 } else { q.limit });
    hits
}

/// The weights of "near this" (the Map aspects page): tone (spectrum), envelope (attack and
/// decay), pitch and loudness. 1 is the default weight; 0 leaves the aspect out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Aspect {
    pub tone: f32,
    pub envelope: f32,
    pub pitch: f32,
    pub loudness: f32,
}

impl Default for Aspect {
    fn default() -> Aspect {
        Aspect { tone: 1.0, envelope: 1.0, pitch: 0.5, loudness: 0.0 }
    }
}

impl Aspect {
    fn weights(&self) -> [f32; TIMBRE] {
        let (t, e) = (self.tone.clamp(0.0, 4.0), self.envelope.clamp(0.0, 4.0));
        let mut w = [t; TIMBRE];
        w[12] = e;
        w[13] = e;
        w[14] = t;
        w[15] = t;
        w
    }
}

/// Facts' tonal and kind summary for a result row (what the UI shows beside the name).
pub fn badge(s: &Sound) -> String {
    let mut parts: Vec<String> = vec![];
    if let Some(k) = s.key() {
        parts.push(keys::label(k));
    } else if let Some(pc) = s.note() {
        parts.push(crate::music::NOTE_NAMES[usize::from(pc % 12)].to_string());
    }
    if let Some(t) = s.info.tempo.filter(|_| s.info.kind == SampleKind::Loop) {
        parts.push(format!("{:.0} BPM", t.bpm));
    }
    parts.join(" · ")
}
