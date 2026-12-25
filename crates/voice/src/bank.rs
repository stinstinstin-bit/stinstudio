//! Voicebank discovery and parsing. A bank is an OpenUtau DiffSinger folder:
//! `dsconfig.yaml` (acoustic model, phoneme/language maps, mel and embedding
//! parameters), `dsdur/dsconfig.yaml` + `dsvariance/dsconfig.yaml` (duration
//! and variance model paths), `character.txt` (display name), the ONNX files
//! and a bundled NSF-HiFiGAN vocoder. Banks are never bundled with StinStudio;
//! each one ships its own license text, which the bank manager (M1b) shows
//! before install.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A parsed voicebank. Cheap to build (no model is loaded); ONNX sessions live
/// in [`crate::render::Sessions`].
#[derive(Debug)]
pub struct Bank {
    pub dir: PathBuf,
    /// Display name from `character.txt`.
    pub name: String,
    pub sample_rate: u32,
    pub hop_size: usize,
    pub num_mel_bins: usize,
    pub hidden_size: usize,
    /// The bank's diffusion depth cap; a render feeds `min(1.0, this)` (M0,
    /// DiffSingerRenderer.cs:122).
    pub max_depth: f32,
    /// `files/phonemes.json`: phoneme name (`en/aa`, `SP`, `AP`) → token id.
    pub phonemes: HashMap<String, i64>,
    /// `files/languages.json`: language code (`en`) → language id.
    pub languages: HashMap<String, i64>,
    /// The acoustic stage's (single-)speaker embedding, `hidden_size` f32
    /// values (`embeds/<speaker>.emb`).
    pub embed: Vec<f32>,
    /// The dur package's own speaker embedding (`dsdur/embeds/…`). The stage
    /// packages ship different embeddings (Chiaki: norms 0.61 / 1.90 / 2.20)
    /// and OpenUtau feeds each model its own package's (M1, verified against
    /// OpenUtau's cached duration predictions). A package that does not
    /// declare `speakers` sings with the singer's embedding.
    pub dur_embed: Vec<f32>,
    /// The variance package's own speaker embedding (`dsvariance/embeds/…`).
    /// Empty for banks without a variance model.
    pub variance_embed: Vec<f32>,
    pub acoustic: PathBuf,
    /// The variance stage (`dsvariance/`): early banks sing the acoustic's
    /// default expression and ship none.
    pub variance_linguistic: Option<PathBuf>,
    pub variance: Option<PathBuf>,
    pub dur_linguistic: PathBuf,
    pub dur: PathBuf,
    /// The bank's bundled vocoder model.
    pub vocoder: PathBuf,
}

impl Bank {
    pub fn load(dir: &Path) -> Result<Bank, String> {
        let fail = |what: &str, e: String| format!("voicebank {}: {what}: {e}", dir.display());
        let root = yaml(dir.join("dsconfig.yaml")).map_err(|e| fail("dsconfig.yaml", e))?;
        let dur_cfg = yaml(dir.join("dsdur/dsconfig.yaml")).map_err(|e| fail("dsdur/dsconfig.yaml", e))?;
        // the variance stage is optional: early banks (Canary v110, and others
        // trained without expression prediction) ship no `dsvariance/` at all
        let var_cfg = yaml(dir.join("dsvariance/dsconfig.yaml")).ok();

        let need = |map: &Yaml, key: &str, file: &str| -> Result<String, String> {
            map.get(key).map(str::to_owned).ok_or(format!("{file} is missing `{key}`"))
        };
        // Model paths in a dsconfig are relative to the dsconfig's own folder
        // (dsdur/dsconfig.yaml writes `../files/dur.onnx`), and whatever they
        // say, the resolved file must stay inside the bank folder.
        let rel = |base: &str, value: &str| -> Result<PathBuf, String> { resolve_inside(dir, base, value) };

        let phonemes: HashMap<String, i64> = serde_json::from_str(
            &std::fs::read_to_string(rel("", &need(&root, "phonemes", "dsconfig.yaml")?)?)
                .map_err(|e| fail("phonemes.json", e.to_string()))?,
        )
        .map_err(|e| fail("phonemes.json", e.to_string()))?;
        let languages: HashMap<String, i64> = serde_json::from_str(
            &std::fs::read_to_string(rel("", &need(&root, "languages", "dsconfig.yaml")?)?)
                .map_err(|e| fail("languages.json", e.to_string()))?,
        )
        .map_err(|e| fail("languages.json", e.to_string()))?;

        // Single-speaker banks only: the M0-verified path broadcasts one
        // embedding. Multi-speaker banks are rejected loudly rather than sung
        // by the wrong speaker.
        let speakers = root.block("speakers").ok_or("dsconfig.yaml is missing `speakers`")?;
        if speakers.len() != 1 {
            return Err(format!(
                "voicebank {} declares {} speakers; StinStudio renders single-speaker banks",
                dir.display(),
                speakers.len()
            ));
        }
        let hidden_size: usize =
            need(&root, "hidden_size", "dsconfig.yaml")?.trim().parse::<usize>().map_err(|e| fail("hidden_size", e.to_string()))?;
        // Each stage model gets its own package's speaker embedding when the
        // package declares `speakers`; otherwise the singer's.
        let stage_embed = |cfg: Option<&Yaml>, pkg: &str| -> Result<Vec<f32>, String> {
            if let Some(list) = cfg.and_then(|c| c.block("speakers")) {
                if list.len() > 1 {
                    return Err(format!(
                        "voicebank {}: {pkg} declares {} speakers; StinStudio renders single-speaker banks",
                        dir.display(),
                        list.len()
                    ));
                }
            }
            let own = cfg.and_then(|c| c.block("speakers")).and_then(|s| s.first()).map(String::as_str);
            let (base, rel) = match own {
                Some(rel) => (dir.join(pkg), rel.to_owned()),
                None => (dir.to_path_buf(), speakers[0].clone()),
            };
            let bytes =
                std::fs::read(resolve_inside(&base, "", &format!("{rel}.emb"))?).map_err(|e| fail("speaker embedding", e.to_string()))?;
            if bytes.len() != hidden_size * 4 {
                return Err(format!("voicebank {}: embedding is {} bytes, expected {hidden_size} f32", dir.display(), bytes.len()));
            }
            Ok(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
        };
        let embed = stage_embed(None, "")?;
        let dur_embed = stage_embed(Some(&dur_cfg), "dsdur")?;
        let variance_embed = match var_cfg.as_ref() {
            Some(cfg) => stage_embed(Some(cfg), "dsvariance")?,
            None => Vec::new(),
        };

        let num = |map: &Yaml, key: &str, file: &str| -> Result<f64, String> {
            need(map, key, file)?.trim().parse::<f64>().map_err(|e| fail(key, e.to_string()))
        };
        // dimensions that frame lengths divide by must be whole and positive
        let dim = |map: &Yaml, key: &str, file: &str| -> Result<u64, String> {
            let raw = need(map, key, file)?;
            let v: u64 = raw.trim().parse().map_err(|_| fail(key, format!("`{raw}` is not a whole number")))?;
            if v == 0 {
                return Err(fail(key, "must be a positive whole number".into()));
            }
            Ok(v)
        };
        let hop = dim(&root, "hop_size", "dsconfig.yaml")?;
        let rate = dim(&root, "sample_rate", "dsconfig.yaml")?;
        if !(8000..=192_000).contains(&rate) {
            return Err(fail("sample_rate", format!("{rate} is outside 8000..192000")));
        }
        // a symlink inside the bank may name a model elsewhere: judge the file
        // the path resolves to, not the path's text (a missing file stays the
        // later open's problem — that one names it in its error)
        let canon_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let inside_on_disk = |what: &str, p: &Path| -> Result<PathBuf, String> {
            match std::fs::canonicalize(p) {
                Ok(real) => {
                    if !real.starts_with(&canon_dir) {
                        return Err(fail(what, format!("{} resolves outside the bank folder ({})", p.display(), real.display())));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(fail(what, format!("{}: {e}", p.display()))),
            }
            Ok(p.to_path_buf())
        };
        let bank = Bank {
            dir: dir.to_path_buf(),
            name: character_name(dir).unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            sample_rate: rate as u32,
            hop_size: hop as usize,
            // a tensor dimension: whole and positive (an `inf` or a float would
            // cast to a nonsense size and overflow the frame math later)
            num_mel_bins: dim(&root, "num_mel_bins", "dsconfig.yaml")? as usize,
            hidden_size,
            max_depth: num(&root, "max_depth", "dsconfig.yaml")? as f32,
            phonemes,
            languages,
            embed,
            dur_embed,
            variance_embed,
            acoustic: inside_on_disk("acoustic", &rel("", &need(&root, "acoustic", "dsconfig.yaml")?)?)?,
            variance_linguistic: var_cfg
                .as_ref()
                .map(|cfg| inside_on_disk("linguistic", &rel("dsvariance", &need(cfg, "linguistic", "dsvariance/dsconfig.yaml")?)?))
                .transpose()?,
            variance: var_cfg
                .as_ref()
                .map(|cfg| inside_on_disk("variance", &rel("dsvariance", &need(cfg, "variance", "dsvariance/dsconfig.yaml")?)?))
                .transpose()?,
            dur_linguistic: inside_on_disk("linguistic", &rel("dsdur", &need(&dur_cfg, "linguistic", "dsdur/dsconfig.yaml")?)?)?,
            dur: inside_on_disk("dur", &rel("dsdur", &need(&dur_cfg, "dur", "dsdur/dsconfig.yaml")?)?)?,
            vocoder: {
                let voc_dir = rel("", &need(&root, "vocoder", "dsconfig.yaml")?)?;
                let mut models: Vec<PathBuf> = std::fs::read_dir(&voc_dir)
                    .map_err(|e| fail("vocoder folder", e.to_string()))?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    // a directory named `x.onnx` is not a vocoder
                    .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "onnx"))
                    .collect();
                models.sort();
                let voc = models.into_iter().next().ok_or_else(|| fail("vocoder folder", "no .onnx model".into()))?;
                inside_on_disk("vocoder model", &voc)?
            },
        };
        Ok(bank)
    }

    /// Token id of a namespaced phoneme (`en/aa`) or one of `SP`/`AP`.
    pub fn token(&self, name: &str) -> Result<i64, String> {
        self.phonemes.get(name).copied().ok_or_else(|| format!("voicebank {} has no phoneme {name}", self.name))
    }

    /// The bank's language id for g2p output (`en` → 3 on Chiaki).
    pub fn language(&self, code: &str) -> Result<i64, String> {
        self.languages.get(code).copied().ok_or_else(|| format!("voicebank {} does not declare language {code}", self.name))
    }

    /// The ONNX Runtime frame length in ms (hop 512 at 44.1 kHz ≈ 11.61 ms).
    pub fn frame_ms(&self) -> f64 {
        self.hop_size as f64 / self.sample_rate as f64 * 1000.0
    }
}

/// Lexical `..` resolution without touching the file system (the model paths
/// ride `dsdur/../files/…` style references).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Resolves a dsconfig-declared path against its config's folder and refuses
/// anything that walks out of the bank (`..` past the bank root, absolute
/// paths elsewhere): a hostile or damaged config must not make StinStudio read
/// models from outside the folder the user installed.
fn resolve_inside(dir: &Path, base: &str, value: &str) -> Result<PathBuf, String> {
    let escape = || format!("config path {value:?} leaves the bank folder — refusing it");
    let p = Path::new(value);
    if p.is_absolute() {
        let norm = normalize(p);
        return if norm.starts_with(dir) { Ok(norm) } else { Err(escape()) };
    }
    let mut out = dir.join(base);
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
                if !out.starts_with(dir) {
                    return Err(escape());
                }
            }
            std::path::Component::CurDir => {}
            c => out.push(c.as_os_str()),
        }
    }
    if !out.starts_with(dir) {
        return Err(escape());
    }
    Ok(out)
}

/// The `name=` line of `character.txt`.
fn character_name(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("character.txt")).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("name=").map(str::to_owned))
}

/// The subset of a DiffSinger `dsconfig.yaml` StinStudio reads: top-level
/// `key: value` scalars and one-level `- item` blocks (speakers). Nested maps
/// are skipped. A real YAML subset hand-parsed like the kit loader parses SFZ;
/// anything the models actually need that fails to parse errors loudly in
/// [`Bank::load`].
fn yaml(path: PathBuf) -> Result<Yaml, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut scalars = HashMap::new();
    let mut blocks: HashMap<String, Vec<String>> = HashMap::new();
    let mut block: Option<String> = None;
    for line in text.lines() {
        let line = line.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            if let Some(key) = &block {
                blocks.entry(key.clone()).or_default().push(item.trim().to_string());
            }
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            if line.starts_with(char::is_whitespace) {
                continue; // nested map content StinStudio does not read
            }
            let key = key.trim().to_string();
            match value.trim() {
                "" => block = Some(key),
                v => {
                    // strip an inline comment outside quotes, then the quotes:
                    // `sample_rate: 44100 # Hz` stores 44100
                    let v = strip_comment(v).trim().to_string();
                    let v = if v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\''))) {
                        v[1..v.len() - 1].to_string()
                    } else {
                        v
                    };
                    if v.is_empty() {
                        // `speakers: # one singer` — a comment-only value opens
                        // the block; the list items below belong to this key
                        block = Some(key);
                    } else {
                        scalars.insert(key.clone(), v);
                        block = None;
                    }
                }
            }
        }
    }
    Ok(Yaml { scalars, blocks })
}

/// A YAML scalar's value without its inline comment (`44100 # Hz` → `44100`):
/// a `#` inside quotes is not a comment.
fn strip_comment(v: &str) -> &str {
    let bytes = v.as_bytes();
    let mut quote: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate() {
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'#' && (i == 0 || bytes[i - 1] == b' ') {
                    return v[..i].trim_end();
                }
            }
        }
    }
    v
}

/// The parsed subset of one `dsconfig.yaml`.
#[derive(Default)]
struct Yaml {
    scalars: HashMap<String, String>,
    blocks: HashMap<String, Vec<String>>,
}

impl Yaml {
    fn get(&self, key: &str) -> Option<&str> {
        self.scalars.get(key).map(String::as_str)
    }

    fn block(&self, key: &str) -> Option<&[String]> {
        self.blocks.get(key).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, content: impl AsRef<[u8]>) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    /// A miniature Chiaki-shaped bank (no ONNX files) for parser tests.
    pub(crate) fn fixture(dir: &Path) {
        write(
            dir,
            "dsconfig.yaml",
            "acoustic: files/acoustic.onnx\nphonemes: files/phonemes.json\nlanguages: \
             files/languages.json\nvocoder: dsvocoder\nhidden_size: 4\nmax_depth: 0.3\n\
             sample_rate: 44100\nhop_size: 512\nnum_mel_bins: 128\nspeakers:\n- embeds/test\n",
        );
        write(dir, "character.txt", "name=Test v1.0\nimage=icon.png\n");
        write(
            dir,
            "dsdur/dsconfig.yaml",
            "dur: ../files/dur.onnx\nlinguistic: ../files/linguistic-dur.onnx\nhidden_size: 4\nspeakers:\n- embeds/durspk\n",
        );
        write(dir, "dsvariance/dsconfig.yaml", "linguistic: ../files/linguistic-variance.onnx\nvariance: ../files/variance.onnx\n");
        write(dir, "files/phonemes.json", r#"{"SP": 2, "AP": 1, "en/aa": 10, "en/b": 11}"#);
        write(dir, "files/languages.json", r#"{"en": 3}"#);
        write(dir, "dsvocoder/vocoder.onnx", "placeholder");
        let embed: Vec<f32> = vec![0.25, -0.5, 1.0, -1.0];
        let bytes: Vec<u8> = embed.iter().flat_map(|v| v.to_le_bytes()).collect();
        write(dir, "embeds/test.emb", bytes);
        // The dur package carries its own embedding; the variance package
        // does not and falls back to the singer's.
        let dur_embed: Vec<f32> = vec![1.0, 0.5, -0.25, -1.0];
        let dur_bytes: Vec<u8> = dur_embed.iter().flat_map(|v| v.to_le_bytes()).collect();
        write(dir, "dsdur/embeds/durspk.emb", dur_bytes);
    }

    #[test]
    fn loads_a_bank_and_resolves_paths() {
        let dir = std::env::temp_dir().join(format!("wave-voice-bank-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        fixture(&dir);
        let bank = Bank::load(&dir).unwrap();
        assert_eq!(bank.name, "Test v1.0");
        assert_eq!(bank.sample_rate, 44100);
        assert_eq!(bank.hop_size, 512);
        assert_eq!(bank.max_depth, 0.3);
        assert_eq!(bank.embed, vec![0.25, -0.5, 1.0, -1.0]);
        // Per-stage embeddings: the dur package's own, the variance package
        // falls back to the singer's.
        assert_eq!(bank.dur_embed, vec![1.0, 0.5, -0.25, -1.0]);
        assert_eq!(bank.variance_embed, bank.embed);
        assert_eq!(bank.token("en/aa").unwrap(), 10);
        assert_eq!(bank.token("SP").unwrap(), 2);
        assert!(bank.token("en/zz").is_err());
        assert_eq!(bank.language("en").unwrap(), 3);
        assert_eq!(bank.acoustic, dir.join("files/acoustic.onnx"));
        // dsdur paths are written relative to dsdur/, i.e. `../files/…`.
        assert_eq!(bank.dur, dir.join("files/dur.onnx"));
        assert_eq!(bank.variance, Some(dir.join("files/variance.onnx")));
        assert_eq!(bank.vocoder, dir.join("dsvocoder/vocoder.onnx"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn loads_a_bank_without_a_variance_model() {
        // early banks ship no `dsvariance/` at all: the stage is absent, not
        // an error, and the rest of the bank loads untouched
        let dir = std::env::temp_dir().join(format!("wave-voice-bank5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        fixture(&dir);
        let _ = std::fs::remove_dir_all(dir.join("dsvariance"));
        let bank = Bank::load(&dir).unwrap();
        assert!(bank.variance.is_none() && bank.variance_linguistic.is_none());
        assert!(bank.variance_embed.is_empty());
        assert_eq!(bank.dur, dir.join("files/dur.onnx"));
        assert_eq!(bank.acoustic, dir.join("files/acoustic.onnx"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_multi_speaker_banks() {
        let dir = std::env::temp_dir().join(format!("wave-voice-bank2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        fixture(&dir);
        let cfg = dir.join("dsconfig.yaml");
        let text = std::fs::read_to_string(&cfg).unwrap().replace("- embeds/test\n", "- a\n- b\n");
        std::fs::write(&cfg, text).unwrap();
        let err = Bank::load(&dir).unwrap_err();
        assert!(err.contains("2 speakers"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_a_wrong_size_embedding() {
        let dir = std::env::temp_dir().join(format!("wave-voice-bank3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        fixture(&dir);
        write(&dir, "embeds/test.emb", "too short");
        let err = Bank::load(&dir).unwrap_err();
        assert!(err.contains("embedding is"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_paths_that_leave_the_bank() {
        let dir = std::env::temp_dir().join(format!("wave-voice-bank4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        fixture(&dir);
        let cfg = dir.join("dsconfig.yaml");
        let text = std::fs::read_to_string(&cfg).unwrap();
        // a relative `..` walk out of the bank, then an absolute path elsewhere
        std::fs::write(&cfg, text.replace("files/acoustic.onnx", "../../escape.onnx")).unwrap();
        let err = Bank::load(&dir).unwrap_err();
        assert!(err.contains("leaves the bank folder"), "{err}");
        std::fs::write(&cfg, text.replace("files/acoustic.onnx", "/etc/passwd")).unwrap();
        let err = Bank::load(&dir).unwrap_err();
        assert!(err.contains("leaves the bank folder"), "{err}");
        // a walk that stays inside resolves as before
        std::fs::write(&cfg, text).unwrap();
        let bank = Bank::load(&dir).unwrap();
        assert_eq!(bank.acoustic, dir.join("files/acoustic.onnx"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
