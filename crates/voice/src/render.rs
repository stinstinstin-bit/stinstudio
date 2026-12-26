//! The render pipeline: the phrase layout from the phonemizer runs through the
//! bank's variance model (breathiness/tension curves), the acoustic model (mel
//! spectrogram) and the bundled NSF-HiFiGAN vocoder (waveform). The pitch is
//! the flat score melody on every frame — OpenUtau's untouched project never
//! uses its pitch predictor's output, and the M0 spike measured our flat-melody
//! f0 as an exact match of the reference contour. ONNX sessions are expensive
//! (~6 s of model loading for a Chiaki-class bank), so they are cached per
//! bank directory, bounded, and reloaded when the bank's `dsconfig.yaml`
//! changes on disk.
//!
//! All of it runs off the audio thread (the offline bake calls it), a few
//! seconds of CPU per phrase.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;

use crate::bank::Bank;
use crate::g2p::G2pEn;
use crate::phonemizer::{self, GroupPhone, NotePhones};
use crate::{VoiceNote, ACOUSTIC_STEPS, PAD_MS, VARIANCE_STEPS};

/// Diffusion-step overrides and future expression knobs. The defaults are the
/// M0-validated constants; the bank manager (M1b) carries per-bank variance
/// steps as data.
pub struct RenderOpts {
    pub variance_steps: i64,
    pub acoustic_steps: i64,
}

impl Default for RenderOpts {
    fn default() -> Self {
        Self { variance_steps: VARIANCE_STEPS, acoustic_steps: ACOUSTIC_STEPS }
    }
}

/// A rendered phrase: mono f32 samples at the bank's sample rate, and how far
/// into the audio the first sung note's grid position sits (the truncated
/// head's pad lead) — a bake places the audio so that point lands on the
/// note's timeline position.
pub struct Rendered {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub head_seconds: f64,
}

/// The ONNX sessions of one bank. Each is behind a mutex so one render at a
/// time drives it (they run sequentially inside a render).
pub struct Sessions {
    acoustic: Mutex<ort::session::Session>,
    variance_linguistic: Option<Mutex<ort::session::Session>>,
    variance: Option<Mutex<ort::session::Session>>,
    dur_linguistic: Mutex<ort::session::Session>,
    dur: Mutex<ort::session::Session>,
    vocoder: Mutex<ort::session::Session>,
    _env: ort::environment::Environment,
}

impl Sessions {
    /// Load every model of the bank. Slow (seconds); callers go through
    /// [`Renderer::sessions`] to reuse the cache.
    pub fn load(bank: &Bank) -> Result<Sessions, String> {
        let fail = |what: &str, e: String| format!("voicebank {}: {what}: {e}", bank.name);
        let env = wave_rmvpe::ort_env().map_err(|e| fail("ONNX Runtime", e))?;
        let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
        let one = |path: &Path| -> Result<ort::session::Session, String> {
            let mut b = ort::session::Session::builder(&env)
                .map_err(|e| fail("session builder", e.to_string()))?
                .with_intra_threads(threads)
                .map_err(|e| fail("session builder", e.to_string()))?;
            b.commit_from_file(path).map_err(|e| fail(&format!("model {}", path.display()), e.to_string()))
        };
        Ok(Sessions {
            acoustic: Mutex::new(one(&bank.acoustic)?),
            variance_linguistic: match bank.variance_linguistic.as_ref() {
                Some(p) => Some(Mutex::new(one(p)?)),
                None => None,
            },
            variance: match bank.variance.as_ref() {
                Some(p) => Some(Mutex::new(one(p)?)),
                None => None,
            },
            dur_linguistic: Mutex::new(one(&bank.dur_linguistic)?),
            dur: Mutex::new(one(&bank.dur)?),
            vocoder: Mutex::new(one(&bank.vocoder)?),
            _env: env,
        })
    }
}

/// The bank's cache identity: the mtimes of every file under the bank dir.
/// A model hot-swap without a `dsconfig.yaml` touch must still miss.
fn bank_generation(dir: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, SystemTime)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = format!("{rel}/{}", e.file_name().to_string_lossy());
            // symlink_metadata, not is_dir(): a directory symlink must not be
            // walked (aliases would hash the same subtree once per alias, and
            // a link back to an ancestor would not terminate)
            match e.file_type() {
                Ok(ft) if ft.is_symlink() => {
                    if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                        out.push((name, t));
                    }
                }
                Ok(ft) if ft.is_dir() => walk(&p, &name, out),
                _ => {
                    if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                        out.push((name, t));
                    }
                }
            }
        }
    }
    let mut files: Vec<(String, SystemTime)> = Vec::new();
    walk(dir, "", &mut files);
    files.sort();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (n, t) in files {
        n.hash(&mut h);
        t.hash(&mut h);
    }
    h.finish()
}

/// Bounded cache with explicit (directory, generation) keys: hits move to the back,
/// the front evicts once over [`crate::MAX_CACHED_BANKS`], and a changed mtime
/// misses (the bank was reinstalled or edited), so stale sessions are never
/// served.
struct Cache<V> {
    entries: Vec<(PathBuf, u64, Arc<V>)>,
    bound: usize,
}

impl<V> Cache<V> {
    fn new(bound: usize) -> Self {
        Self { entries: Vec::new(), bound: bound.max(1) }
    }

    fn get(&mut self, dir: &Path, generation: u64) -> Option<Arc<V>> {
        let i = self.entries.iter().position(|(d, t, _)| d == dir && *t == generation)?;
        let e = self.entries.remove(i);
        self.entries.push(e);
        self.entries.last().map(|(_, _, s)| s.clone())
    }

    fn put(&mut self, dir: PathBuf, generation: u64, sessions: Arc<V>) -> Arc<V> {
        self.entries.push((dir, generation, sessions));
        if self.entries.len() > self.bound {
            self.entries.remove(0);
        }
        self.entries.last().unwrap().2.clone()
    }
}

/// Loads bank sessions on demand and keeps up to [`crate::MAX_CACHED_BANKS`]
/// banks warm for re-bakes.
pub struct Renderer {
    cache: Mutex<Cache<Sessions>>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Renderer {
        Renderer { cache: Mutex::new(Cache::new(crate::MAX_CACHED_BANKS)) }
    }

    /// The sessions for a bank, loaded once and cached until the bank's
    /// files change on disk (any model, not just the config).
    pub fn sessions(&self, bank: &Bank) -> Result<Arc<Sessions>, String> {
        let generation = bank_generation(&bank.dir);
        let mut cache = self.cache.lock();
        if let Some(hit) = cache.get(&bank.dir, generation) {
            return Ok(hit);
        }
        let sessions = Arc::new(Sessions::load(bank)?);
        // a file swapped while the models were loading: do not label what was
        // loaded with the new generation
        if bank_generation(&bank.dir) == generation {
            cache.put(bank.dir.clone(), generation, sessions.clone());
        }
        Ok(sessions)
    }

    /// Render one phrase: lyrics → g2p → duration/timing → variance → acoustic
    /// → vocoder. A few seconds of CPU on a Chiaki-class bank; never call from
    /// the audio thread.
    pub fn render(&self, bank: &Bank, g2p: &G2pEn, notes: &[VoiceNote], opts: &RenderOpts) -> Result<Rendered, String> {
        let loaded = self.sessions(bank)?;
        render_with(&loaded, bank, g2p, notes, opts)
    }
}

/// The process-wide bake front end: ONNX sessions (per bank, via [`Renderer`]),
/// the g2p pack and the rendered phrases are cached and shared by every
/// caller (the app's bake verb, the CLI, re-bakes). The phrase cache is what
/// makes re-bakes deterministic — the diffusion models draw fresh randomness
/// every run, so an unchanged phrase is served from the cache instead of
/// being re-drawn.
pub struct VoiceRenderer {
    renderer: Renderer,
    g2p: Mutex<Option<G2pCached>>,
    phrases: Mutex<PhraseCache>,
    /// One render at a time across the process: simultaneous callers with the
    /// same phrase queue here, and the second one hits the phrase cache
    /// instead of drawing its own diffusion take.
    serial: Mutex<()>,
}

struct G2pCached {
    /// mtimes of dict.txt / phones.txt / g2p.onnx when it was opened — any of
    /// them changing misses.
    mtimes: [SystemTime; 3],
    g2p: Arc<G2pEn>,
}

/// The phrase cache key. Every component that could change the audio is in
/// it: the bank (folder + its `dsconfig.yaml` mtime), the language, the
/// phrase (hashed), the diffusion steps and the sample rate.
#[derive(Clone, PartialEq)]
struct PhraseKey {
    bank: PathBuf,
    /// The bank's generation (all file mtimes hashed) — a model swap misses.
    generation: u64,
    /// The g2p pack's generation — a pack swap changes the phonemes the same
    /// notes produce, so the cached audio is stale.
    pack: u64,
    language: String,
    phrase: u64,
    steps: (i64, i64),
}

/// Bounded LRU of rendered phrases: hits move to the back, the front evicts
/// once the byte budget is over. A render larger than the whole budget is
/// kept (bounded work beats a cache that refuses to cache).
struct PhraseCache {
    entries: Vec<(PhraseKey, Arc<Rendered>)>,
    bytes: usize,
}

const PHRASE_CACHE_BUDGET: usize = 256 * 1024 * 1024;

impl PhraseCache {
    fn bytes_of(r: &Rendered) -> usize {
        r.samples.len() * std::mem::size_of::<f32>()
    }

    fn get(&mut self, key: &PhraseKey) -> Option<Arc<Rendered>> {
        let i = self.entries.iter().position(|(k, _)| k == key)?;
        let e = self.entries.remove(i);
        self.entries.push(e);
        self.entries.last().map(|(_, r)| r.clone())
    }

    fn put(&mut self, key: PhraseKey, r: Arc<Rendered>) {
        self.bytes += Self::bytes_of(&r);
        self.entries.push((key, r));
        while self.entries.len() > 1 && self.bytes > PHRASE_CACHE_BUDGET {
            let (k, evicted) = self.entries.remove(0);
            self.bytes -= Self::bytes_of(&evicted);
            // the key leaves with the entry
            let _ = k;
        }
    }
}

fn phrase_hash(notes: &[VoiceNote]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in notes {
        n.lyric.hash(&mut h);
        n.midi.to_bits().hash(&mut h);
        n.dur_s.to_bits().hash(&mut h);
    }
    h.finish()
}

impl VoiceRenderer {
    /// The one renderer for the process (models are expensive; bakes are rare
    /// and sequential).
    pub fn shared() -> &'static VoiceRenderer {
        static SHARED: std::sync::OnceLock<VoiceRenderer> = std::sync::OnceLock::new();
        SHARED.get_or_init(|| VoiceRenderer {
            renderer: Renderer::new(),
            g2p: Mutex::new(None),
            phrases: Mutex::new(PhraseCache { entries: Vec::new(), bytes: 0 }),
            serial: Mutex::new(()),
        })
    }

    /// Renders (or serves from the phrase cache) the phrase for an installed
    /// bank: `bank` is a folder name under [`crate::banks_dir`].
    pub fn render_installed(&self, bank: &str, language: &str, notes: &[VoiceNote], opts: &RenderOpts) -> Result<Arc<Rendered>, String> {
        // a bank name is one library folder: no separators, no parent walks
        if bank.contains('/') || bank.contains('\\') || bank.contains("..") || bank.is_empty() {
            return Err(format!("\"{bank}\" is not a voicebank folder name under {}", crate::banks_dir().display()));
        }
        // English is the only implemented dictionary; the field exists so a
        // bank with its own languages can select one later
        if language != "en" {
            return Err(format!("language \"{language}\" is not supported yet (the g2p pack and token maps here are English)"));
        }
        let dir = crate::banks_dir().join(bank);
        if !dir.join("dsconfig.yaml").is_file() {
            let known = crate::installed_banks()?;
            let hint = if known.is_empty() {
                format!("no voicebank is installed (library folder: {})", crate::banks_dir().display())
            } else {
                format!("installed voicebanks: {}", known.join(", "))
            };
            return Err(format!("voicebank \"{bank}\" is not installed ({hint})"));
        }
        self.render_bank(&dir, language, notes, opts)
    }

    /// The same against an explicit bank folder (the bank tests, imported
    /// zips before they are filed into the library).
    pub fn render_bank(&self, dir: &Path, language: &str, notes: &[VoiceNote], opts: &RenderOpts) -> Result<Arc<Rendered>, String> {
        // The sample rate rides the key through the bank folder + generation
        // (a bank's rate comes from its files).
        let generation = bank_generation(dir);
        let key = PhraseKey {
            bank: dir.to_path_buf(),
            generation,
            pack: bank_generation(&crate::g2p_pack_dir()),
            language: language.to_owned(),
            phrase: phrase_hash(notes),
            steps: (opts.variance_steps, opts.acoustic_steps),
        };
        if let Some(hit) = self.phrases.lock().get(&key) {
            return Ok(hit);
        }
        let g2p = self.g2p_for(&crate::g2p_pack_dir())?;
        let bank = Bank::load(dir)?;
        let rendered = {
            let _one = self.serial.lock();
            // an identical phrase rendered while this call waited for the
            // lock: serve that take instead of drawing a second one
            if let Some(hit) = self.phrases.lock().get(&key) {
                return Ok(hit);
            }
            let rendered = Arc::new(self.renderer.render(&bank, &g2p, notes, opts)?);
            // publish BEFORE the lock releases: a twin waiting on the lock
            // must find this take in its own lookup, not draw another
            // a file swapped while the models were loading: serve it, but do
            // not label it with the new generation
            if bank_generation(dir) == generation {
                self.phrases.lock().put(key, rendered.clone());
            }
            rendered
        };
        Ok(rendered)
    }

    /// The pack's `G2pEn`, opened once and cached until one of its files
    /// changes on disk.
    fn g2p_for(&self, pack: &Path) -> Result<Arc<G2pEn>, String> {
        crate::g2p_ready_in(pack)?;
        let mtime = |f: &str| -> Result<SystemTime, String> {
            std::fs::metadata(pack.join(f)).and_then(|m| m.modified()).map_err(|e| format!("{}: {e}", pack.join(f).display()))
        };
        let mtimes = [mtime("dict.txt")?, mtime("phones.txt")?, mtime("g2p.onnx")?];
        let mut g = self.g2p.lock();
        if let Some(c) = g.as_ref() {
            if c.mtimes == mtimes {
                return Ok(c.g2p.clone());
            }
        }
        let g2p = G2pEn::open(&pack.join("dict.txt"), &pack.join("phones.txt"), Some(&pack.join("g2p.onnx")))?;
        *g = Some(G2pCached { mtimes, g2p: Arc::new(g2p) });
        Ok(g.as_ref().unwrap().g2p.clone())
    }
}

/// Render against already-loaded sessions (the #[ignore] bank test and the
/// bake action's progress staging use this shape).
pub fn render_with(sessions: &Sessions, bank: &Bank, g2p: &G2pEn, notes: &[VoiceNote], opts: &RenderOpts) -> Result<Rendered, String> {
    if notes.is_empty() {
        return Err("the phrase has no notes".to_string());
    }
    let frame_ms = bank.frame_ms();
    let lang = bank.language("en")?;
    let resolve = |p: &GroupPhone| -> Result<(i64, i64), String> {
        let token = if p.special { bank.token(&p.symbol)? } else { bank.token(&format!("en/{}", p.symbol))? };
        Ok((token, if p.special { 0 } else { lang }))
    };

    let mut per_note: Vec<NotePhones> = Vec::with_capacity(notes.len());
    // replacements must land on phones the BANK can name: the g2p pack
    // knowing a symbol is not enough (the bake would fail at token lookup)
    let has = |s: &str| resolve(&GroupPhone { symbol: s.to_string(), special: false }).is_ok();
    for n in notes {
        let entry = match n.lyric.as_deref() {
            None => NotePhones { phones: Vec::new(), rest: false, breath: false },
            Some("-") => NotePhones { phones: Vec::new(), rest: true, breath: false },
            Some("br") => NotePhones { phones: Vec::new(), rest: false, breath: true },
            Some(text) => {
                let phones = phonemizer::replace_phonemes(g2p.query_lyric(text)?, &has);
                if phones.is_empty() {
                    return Err(format!("\"{text}\" produced no phonemes"));
                }
                NotePhones { phones, rest: false, breath: false }
            }
        };
        per_note.push(entry);
    }
    let groups = phonemizer::build_groups(&per_note, &|p| g2p.is_vowel(p))?;

    // Duration model: the encoder embeds the phone sequence (grouped, with the
    // 500 ms pad context the phonemizer aligns over), then dur.onnx predicts
    // per-phone lengths (in the model's own frames — used as relative
    // proportions only).
    let frames = phonemizer::note_frames(notes, frame_ms);
    let mut tokens: Vec<i64> = Vec::new();
    let mut langs: Vec<i64> = Vec::new();
    for group in &groups {
        for p in &group.phones {
            let (t, l) = resolve(p)?;
            tokens.push(t);
            langs.push(l);
        }
    }
    let ph_midi = dur_ph_midi(&groups, notes);
    let word_div: Vec<i64> = groups.iter().map(|g| g.phones.len() as i64).collect();
    let word_dur = dur_word_dur(&groups, notes, frame_ms);
    let n_phones = tokens.len();
    let pred = {
        let (enc, masks) = {
            let mut encoder = sessions.dur_linguistic.lock();
            let out = encoder
                .run(ort::inputs![tensor_i64_2(&tokens)?, tensor_i64_2(&langs)?, tensor_i64_2(&word_div)?, tensor_i64_2(&word_dur)?])
                .map_err(|e| format!("duration encoder failed: {e}"))?;
            let enc = take_f32(&out, 0, "duration encoder")?;
            if out.len() < 2 {
                return Err("duration encoder: the model returned 1 output, expected a mask too".to_string());
            }
            let (_, mask_data) = out[1].try_extract_tensor::<bool>().map_err(|e| format!("duration masks: {e}"))?;
            (enc, mask_data.to_vec())
        };
        let spk = broadcast(&bank.dur_embed, n_phones)?;
        let mut dur = sessions.dur.lock();
        let out = dur
            .run(ort::inputs![
                tensor_f32_3(&enc, n_phones, bank.hidden_size)?,
                tensor_bool_2(&masks)?,
                tensor_i64_2(&ph_midi)?,
                tensor_f32_3(&spk, n_phones, bank.hidden_size)?
            ])
            .map_err(|e| format!("duration model failed: {e}"))?;
        take_f32(&out, 0, "duration predictor")?
    };

    let alignment = phonemizer::align(&pred, &groups, &frames, frame_ms, &resolve)?;
    let n_tokens = alignment.segs.len();
    let n_frames: usize = alignment.segs.iter().map(|s| s.frames as usize).sum();
    let tokens: Vec<i64> = alignment.segs.iter().map(|s| s.token).collect();
    let langs: Vec<i64> = alignment.segs.iter().map(|s| s.lang).collect();
    let ph_dur: Vec<i64> = alignment.segs.iter().map(|s| s.frames).collect();
    // the melody input reads 0 as a rest: a drawn note at MIDI key 0 has
    // no singable pitch — refuse it rather than silently resting
    if notes.iter().zip(&per_note).any(|(n, p)| !p.rest && !p.breath && n.midi <= 0.0) {
        return Err("a note at MIDI key 0 cannot be sung (that value is a rest)".to_string());
    }
    let note_melody: Vec<f32> = notes.iter().zip(&per_note).map(|(n, p)| if p.rest { 0.0 } else { n.midi }).collect();
    let melody = phonemizer::flat_melody(&note_melody, &frames, alignment.head_total, n_frames);
    // f0 in Hz of the flat melody; 0.0 stays silent (rest spans).
    let f0: Vec<f32> = melody.iter().map(|m| if *m == 0.0 { 0.0 } else { (440.0 * 2f64.powf((*m - 69.0) as f64 / 12.0)) as f32 }).collect();

    // Each stage model takes its own package's speaker embedding (see Bank).
    let acoustic_spk = |frames: usize| -> Result<Vec<f32>, String> { broadcast(&bank.embed, frames) };

    // 1. variance: breathiness + tension curves conditioned on the flat melody.
    // Banks without a variance model sing the acoustic's default expression:
    // zero tension and breathiness (their acoustic was trained without those
    // embeds, so nothing is lost).
    let (breathiness, tension) = match (sessions.variance.as_ref(), sessions.variance_linguistic.as_ref()) {
        (Some(variance), Some(encoder)) => {
            let enc = {
                let mut encoder = encoder.lock();
                let out = encoder
                    .run(ort::inputs![tensor_i64_2(&tokens)?, tensor_i64_2(&langs)?, tensor_i64_2(&ph_dur)?])
                    .map_err(|e| format!("variance encoder failed: {e}"))?;
                take_f32(&out, 0, "variance encoder")?
            };
            let variance_spk = broadcast(&bank.variance_embed, n_frames)?;
            let mut variance = variance.lock();
            let out = variance
                .run(ort::inputs![
                    tensor_f32_3(&enc, n_tokens, bank.hidden_size)?,
                    tensor_i64_2(&ph_dur)?,
                    tensor_f32_2(&melody)?,
                    tensor_f32_2(&vec![0.0; n_frames])?,
                    tensor_f32_2(&vec![0.0; n_frames])?,
                    tensor_bool_3(&vec![true; n_frames * 2], n_frames, 2)?,
                    tensor_f32_3(&variance_spk, n_frames, bank.hidden_size)?,
                    scalar_i64(opts.variance_steps)?
                ])
                .map_err(|e| format!("variance model failed: {e}"))?;
            (take_f32(&out, 0, "variance model")?, take_f32(&out, 1, "variance model")?)
        }
        _ => (vec![0.0; n_frames], vec![0.0; n_frames]),
    };

    // 2. acoustic: mel spectrogram. Depth is capped by the bank's max_depth
    // (OpenUtau's pref default 1.0 → min(1.0, max_depth)). Fed by the model's
    // own declared inputs: banks choose which conditioning they were trained
    // with (tension/breathiness/voicing embeds are all optional in the
    // dsconfig), and a positional list would bind the wrong tensors on a bank
    // with fewer inputs.
    let depth = 1.0f32.min(bank.max_depth);
    let mel = {
        let mut acoustic = sessions.acoustic.lock();
        let declares = |name: &str| acoustic.inputs().iter().any(|i| i.name() == name);
        let mut feeds: Vec<(std::borrow::Cow<'static, str>, ort::session::SessionInputValue<'static>)> = Vec::new();
        let mut add = |name: &'static str, t: ort::value::DynValue| {
            feeds.push((name.into(), t.into()));
        };
        add("tokens", tensor_i64_2(&tokens)?.into_dyn());
        add("languages", tensor_i64_2(&langs)?.into_dyn());
        add("durations", tensor_i64_2(&ph_dur)?.into_dyn());
        add("f0", tensor_f32_2(&f0)?.into_dyn());
        if declares("tension") {
            add("tension", tensor_f32_2(&tension)?.into_dyn());
        }
        if declares("breathiness") {
            add("breathiness", tensor_f32_2(&breathiness)?.into_dyn());
        }
        if declares("voicing") {
            add("voicing", tensor_f32_2(&vec![0.0; n_frames])?.into_dyn());
        }
        add("gender", tensor_f32_2(&vec![0.0; n_frames])?.into_dyn());
        add("velocity", tensor_f32_2(&vec![1.0; n_frames])?.into_dyn());
        add("spk_embed", tensor_f32_3(&acoustic_spk(n_frames)?, n_frames, bank.hidden_size)?.into_dyn());
        add("depth", scalar_f32(depth)?.into_dyn());
        add("steps", scalar_i64(opts.acoustic_steps)?.into_dyn());
        let unexpected: Vec<&str> = acoustic
            .inputs()
            .iter()
            .map(|i| i.name())
            .filter(|n| {
                !matches!(
                    *n,
                    "tokens"
                        | "languages"
                        | "durations"
                        | "f0"
                        | "tension"
                        | "breathiness"
                        | "voicing"
                        | "gender"
                        | "velocity"
                        | "spk_embed"
                        | "depth"
                        | "steps"
                )
            })
            .collect();
        if !unexpected.is_empty() {
            return Err(format!("acoustic model needs inputs StinStudio cannot provide: {}", unexpected.join(", ")));
        }
        let out = acoustic.run(feeds).map_err(|e| format!("acoustic model failed: {e}"))?;
        let mel = take_f32(&out, 0, "acoustic model")?;
        if mel.len() != n_frames * bank.num_mel_bins {
            return Err(format!("acoustic model returned {} values, expected {} × {}", mel.len(), n_frames, bank.num_mel_bins));
        }
        mel
    };

    // 3. vocoder: waveform.
    let samples = {
        let mut vocoder = sessions.vocoder.lock();
        let out = vocoder
            .run(ort::inputs![tensor_f32_3(&mel, n_frames, bank.num_mel_bins)?, tensor_f32_2(&f0)?])
            .map_err(|e| format!("vocoder failed: {e}"))?;
        take_f32(&out, 0, "vocoder")?
    };

    Ok(Rendered { samples, sample_rate: bank.sample_rate, head_seconds: alignment.head_total as f64 * frame_ms / 1000.0 })
}

/// The duration-model's `word_dur` budgets: each group's ms span floored to
/// frames — the head group spans the pad, every sung group spans its note's
/// start to the next group's note's start, the last runs to the phrase end
/// (carried notes extend the previous group). This is OpenUtau's
/// DurationsMsToFrames as executed; the cumulative-rounding convention is off
/// by one frame on the pad, and that single frame changes the duration
/// predictions and with them the whole voice character (verified bit-exact
/// against OpenUtau's cached duration-encoder output, M1).
fn dur_word_dur(groups: &[phonemizer::Group], notes: &[VoiceNote], frame_ms: f64) -> Vec<i64> {
    let note_ms: Vec<f64> = notes.iter().map(|n| n.dur_s * 1000.0).collect();
    let mut word_dur = Vec::with_capacity(groups.len());
    let mut start_ms = 0.0;
    for (g, group) in groups.iter().enumerate() {
        let end_ms = match (group.note, groups.get(g + 1).and_then(|n| n.note)) {
            (None, _) => PAD_MS,
            (Some(_), Some(next_w)) => PAD_MS + note_ms[..next_w].iter().sum::<f64>(),
            (Some(_), None) => PAD_MS + note_ms.iter().sum::<f64>(),
        };
        word_dur.push(((end_ms - start_ms) / frame_ms) as i64);
        start_ms = end_ms;
    }
    word_dur
}

/// The duration-model's per-phone score tones. OpenUtau assigns ONE tone per
/// group — the note whose vowel started it, the first note for the head
/// group — so a later note's pre-vowel consonants sing inside the previous
/// group and carry its tone, not their own note's
/// (DiffSingerBasePhonemizer.ProcessWord: one `phonemesPerNote` tone
/// repeated over the group's phones). Verified against OpenUtau's cached
/// duration predictions, M1.
fn dur_ph_midi(groups: &[phonemizer::Group], notes: &[VoiceNote]) -> Vec<i64> {
    let mut out = Vec::new();
    for g in groups {
        let tone = match g.note {
            Some(w) => notes[w].midi as i64,
            None => notes[0].midi as i64,
        };
        out.extend(std::iter::repeat_n(tone, g.phones.len()));
    }
    out
}

/// The per-frame speaker embedding: the bank's (single) embedding repeated
/// for every frame/phone.
fn broadcast(embed: &[f32], frames: usize) -> Result<Vec<f32>, String> {
    let mut v = Vec::with_capacity(frames * embed.len());
    for _ in 0..frames {
        v.extend_from_slice(embed);
    }
    Ok(v)
}

fn tensor_i64_2(data: &[i64]) -> Result<ort::value::Tensor<i64>, String> {
    ort::value::Tensor::from_array(([1usize, data.len()], data.to_vec())).map_err(|e| e.to_string())
}

fn tensor_f32_2(data: &[f32]) -> Result<ort::value::Tensor<f32>, String> {
    ort::value::Tensor::from_array(([1usize, data.len()], data.to_vec())).map_err(|e| e.to_string())
}

fn tensor_f32_3(data: &[f32], rows: usize, cols: usize) -> Result<ort::value::Tensor<f32>, String> {
    ort::value::Tensor::from_array(([1usize, rows, cols], data.to_vec())).map_err(|e| e.to_string())
}

fn tensor_bool_2(data: &[bool]) -> Result<ort::value::Tensor<bool>, String> {
    ort::value::Tensor::from_array(([1usize, data.len()], data.to_vec())).map_err(|e| e.to_string())
}

fn tensor_bool_3(data: &[bool], rows: usize, cols: usize) -> Result<ort::value::Tensor<bool>, String> {
    ort::value::Tensor::from_array(([1usize, rows, cols], data.to_vec())).map_err(|e| e.to_string())
}

fn scalar_i64(value: i64) -> Result<ort::value::Tensor<i64>, String> {
    ort::value::Tensor::from_array(([1usize], vec![value])).map_err(|e| e.to_string())
}

fn scalar_f32(value: f32) -> Result<ort::value::Tensor<f32>, String> {
    ort::value::Tensor::from_array(([1usize], vec![value])).map_err(|e| e.to_string())
}

fn take_f32(out: &ort::session::SessionOutputs, idx: usize, stage: &str) -> Result<Vec<f32>, String> {
    if idx >= out.len() {
        return Err(format!("{stage}: the model returned {} outputs, expected {}", out.len(), idx + 1));
    }
    let (_, data) = out[idx].try_extract_tensor::<f32>().map_err(|e| format!("{stage}: {e}"))?;
    Ok(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME_MS: f64 = 512.0 / 44100.0 * 1000.0;

    /// The reference phrase's budgets are the M1-proven ground truth
    /// [43, 43, 43, 43, 43, 64] (pad floors to 43, quarter notes to 43, the
    /// 750 ms last note to 64): OpenUtau's cached duration-encoder output is
    /// reproduced at cosine 1.000000 with exactly these, every other variant
    /// lands ≤ 0.99997. The cumulative-rounding variant fed 44 on the pad and
    /// shifted the duration predictions — and the whole voice character.
    #[test]
    fn dur_word_dur_floors_each_group_span() {
        let notes: Vec<VoiceNote> = [("you", 0.5), ("are", 0.5), ("my", 0.5), ("sun", 0.5), ("shine", 0.75)]
            .into_iter()
            .map(|(lyric, dur_s)| VoiceNote { lyric: Some(lyric.into()), midi: 60.0, dur_s })
            .collect();
        let vowels = ["uw", "aa", "ay", "ah"];
        let is_vowel = |p: &str| vowels.contains(&p);
        let per_note: Vec<NotePhones> = [vec!["y", "uw"], vec!["aa", "r"], vec!["m", "ay"], vec!["s", "ah", "n"], vec!["sh", "ay", "n"]]
            .into_iter()
            .map(|phones| NotePhones { phones: phones.into_iter().map(String::from).collect(), rest: false, breath: false })
            .collect();
        let groups = phonemizer::build_groups(&per_note, &is_vowel).unwrap();
        // One group per note plus the head, in note order.
        assert_eq!(groups.iter().map(|g| g.note).collect::<Vec<_>>(), [None, Some(0), Some(1), Some(2), Some(3), Some(4)]);
        assert_eq!(dur_word_dur(&groups, &notes, FRAME_MS), [43, 43, 43, 43, 43, 64]);
        // "shine"'s leading consonant sings inside "sun"'s group, so it keeps
        // sun's tone (64) — with the per-phone convention it got 60 and every
        // duration prediction drifted (G4/E4 tones here).
        let notes_midi: Vec<VoiceNote> = [("you", 67.0), ("are", 64.0), ("my", 64.0), ("sun", 64.0), ("shine", 60.0)]
            .into_iter()
            .map(|(lyric, midi)| VoiceNote { lyric: Some(lyric.into()), midi, dur_s: 0.5 })
            .collect();
        assert_eq!(dur_ph_midi(&groups, &notes_midi), [67, 67, 67, 64, 64, 64, 64, 64, 64, 64, 64, 60, 60]);
    }

    fn phrase_key(bank: &Path, generation: u64, phrase: u64) -> PhraseKey {
        PhraseKey { bank: bank.to_path_buf(), generation, pack: 0, language: "en".into(), phrase, steps: (20, 20) }
    }

    fn cached_render(frames: usize) -> Arc<Rendered> {
        Arc::new(Rendered { samples: vec![0.0; frames], sample_rate: 44100, head_seconds: 0.09 })
    }

    /// The phrase cache serves an unchanged span (a re-bake must not re-draw
    /// the diffusion), misses on any key change, and evicts least-recently
    /// used over its byte budget.
    #[test]
    fn phrase_cache_is_deterministic_keyed_and_bounded() {
        let mut c = PhraseCache { entries: Vec::new(), bytes: 0 };
        let (b1, b2) = (Path::new("/banks/a"), Path::new("/banks/b"));
        c.put(phrase_key(b1, 1, 1), cached_render(100));
        assert!(c.get(&phrase_key(b1, 1, 1)).is_some(), "unchanged span is a hit");
        assert!(c.get(&phrase_key(b1, 1, 2)).is_none(), "a different phrase misses");
        assert!(c.get(&phrase_key(b1, 2, 1)).is_none(), "a reinstalled bank misses");
        assert!(c.get(&phrase_key(b2, 1, 1)).is_none(), "a different bank misses");
        // bytes are accounted, and the front evicts once over the budget.
        assert_eq!(c.bytes, 400);
        let big = cached_render(PHRASE_CACHE_BUDGET / 4 + 1);
        c.put(phrase_key(b2, 1, 3), big);
        assert!(c.get(&phrase_key(b2, 1, 3)).is_some(), "the fresh entry stays");
        assert!(c.get(&phrase_key(b1, 1, 1)).is_none(), "the old entry was evicted");
        assert_eq!(c.bytes, c.entries.iter().map(|(_, r)| PhraseCache::bytes_of(r)).sum::<usize>(), "byte accounting matches");
    }

    /// Every component of the phrase identity changes the hash: a lyric edit,
    /// a pitch nudge or a length change must not be served a stale render.
    #[test]
    fn phrase_hash_covers_every_component() {
        let base = [VoiceNote { lyric: Some("sun".into()), midi: 64.0, dur_s: 0.5 }];
        let h = |notes: &[VoiceNote]| phrase_hash(notes);
        let changed = [
            vec![VoiceNote { lyric: Some("shine".into()), ..base[0].clone() }],
            vec![VoiceNote { lyric: None, ..base[0].clone() }],
            vec![VoiceNote { midi: 65.0, ..base[0].clone() }],
            vec![VoiceNote { dur_s: 0.75, ..base[0].clone() }],
        ];
        for other in &changed {
            assert_ne!(h(&base), h(other));
        }
        assert_eq!(h(&base), h(&base), "the same phrase hashes equal");
    }

    #[test]
    fn session_cache_is_bounded_and_stale_keys_miss() {
        let mut c: Cache<()> = Cache::new(2);
        let (d1, d2, d3) = (Path::new("/1"), Path::new("/2"), Path::new("/3"));
        c.put(d1.to_path_buf(), 1, Arc::new(()));
        c.put(d2.to_path_buf(), 1, Arc::new(()));
        assert!(c.get(d1, 1).is_some(), "fresh hit");
        c.put(d3.to_path_buf(), 1, Arc::new(()));
        assert_eq!(c.entries.len(), 2, "bound");
        // d1 was touched last, so d2 is the one evicted.
        assert!(c.get(d2, 1).is_none(), "least-recently-used evicted");
        assert!(c.get(d1, 1).is_some());
        assert!(c.get(d3, 1).is_some());
        // A changed generation (bank reinstalled/edited) misses: stale
        // sessions are never served.
        assert!(c.get(d1, 7).is_none(), "stale key misses");
    }
}
