//! `.stinstyle` files and the Style library.
//!
//! A `.stinstyle` is a zip holding `style.json` (the [`Style`]) and, for an export, the audio of
//! the sounds that may travel (`audio/…`): your own recordings. Bundled sounds travel by their
//! library path (every StinStudio has them); audio marked third-party or no-redistribution, or
//! without a known licence, never goes inside: it travels as its hash and fingerprint, and the
//! receiver's Dig finds the nearest sound in their own library. A plain JSON `.stinstyle` reads
//! too.
//!
//! The library: one file per Style, `<name>.stinstyle`, in `Styles` next to the sound library.
//! A mixer FX chain (`.wavechain`) loads as a one-part Style ([`from_wavechain`]).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use zip::write::SimpleFileOptions;

use super::{check_name, InsertSound, Part, Role, Style, EXT};
use crate::model::Fx;

type R<T> = Result<T, String>;
/// Audio files inside a `.stinstyle`: their names there and their bytes.
pub type Audio = Vec<(String, Vec<u8>)>;

const DOC: &str = "style.json";
const AUDIO: &str = "audio/";
/// The largest `style.json` read (a Style is small; this guards against a hostile file).
const MAX_DOC: u64 = 32 << 20;
/// The largest audio file read from a `.stinstyle`.
const MAX_AUDIO: u64 = 512 << 20;

/// `Styles` next to the sound library (`~/.local/share/WAVE/Styles` and the like).
pub fn default_dir() -> PathBuf {
    crate::factory::library_dir().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("Styles")
}

fn path_of(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{EXT}"))
}

/// The file of Style `name` in `dir`, matched without regard to case.
pub fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let want = name.trim().to_lowercase();
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT))
            && p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == want)
    })
}

/// A Style written as a `.stinstyle` (zip) in memory. With `audio`, each sound that may travel
/// and whose file is readable goes inside, and its `file` names it; every other sound travels
/// without its audio (`left_out` lists those that had a file to leave out).
pub fn to_bytes(style: &Style, audio: bool) -> R<(Vec<u8>, Vec<String>)> {
    let mut s = style.clone();
    let mut left_out = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, snd) in s.sounds.iter_mut().enumerate() {
        snd.file = None;
        if !audio {
            continue;
        }
        let Some(path) = snd.path.clone() else { continue };
        if path.starts_with(crate::factory::SCHEME) {
            continue; // bundled: every StinStudio has it
        }
        if !snd.licence.may_travel() {
            left_out.push(snd.name.clone());
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if super::content_hash(&bytes) != snd.hash {
            continue; // the file changed since the Style was saved: it is not this sound
        }
        let ext = Path::new(&path).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_ascii_lowercase();
        let name = format!("{AUDIO}{i}.{ext}");
        snd.file = Some(name.clone());
        files.push((name, bytes));
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(DOC, opt).map_err(|e| e.to_string())?;
        z.write_all(s.to_json()?.as_bytes()).map_err(|e| e.to_string())?;
        let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in &files {
            z.start_file(name, stored).map_err(|e| e.to_string())?;
            z.write_all(bytes).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok((buf.into_inner(), left_out))
}

/// A Style from `.stinstyle` bytes (zip, or plain JSON), and the audio inside it by its name in
/// the file.
pub fn from_bytes(bytes: &[u8]) -> R<(Style, Audio)> {
    if !bytes.starts_with(b"PK") {
        let text = std::str::from_utf8(bytes).map_err(|_| "not a Style (the file is damaged)".to_string())?;
        return Ok((Style::from_json(text)?, Vec::new()));
    }
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "not a Style (the file is damaged)".to_string())?;
    let doc = {
        let f = z.by_name(DOC).map_err(|_| "not a Style (no style.json inside)".to_string())?;
        let mut s = String::new();
        f.take(MAX_DOC).read_to_string(&mut s).map_err(|_| "the Style is damaged".to_string())?;
        s
    };
    let style = Style::from_json(&doc)?;
    let mut audio = Vec::new();
    for snd in &style.sounds {
        let Some(name) = &snd.file else { continue };
        // only `audio/<plain name>`: nothing in a shared file may point elsewhere
        let plain = name.strip_prefix(AUDIO).filter(|n| !n.is_empty() && !n.contains(['/', '\\']) && !n.contains(".."));
        let Some(plain) = plain else { continue };
        let Ok(f) = z.by_name(name) else { continue };
        let mut b = Vec::new();
        if f.take(MAX_AUDIO).read_to_end(&mut b).is_ok() && super::content_hash(&b) == snd.hash {
            audio.push((plain.to_string(), b));
        }
    }
    Ok((style, audio))
}

/// Reads a Style file (its audio is not unpacked).
pub fn read(path: &Path) -> R<Style> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    from_bytes(&bytes).map(|(s, _)| s)
}

fn write_atomic(dir: &Path, final_path: &Path, bytes: &[u8]) -> R<()> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let tmp = final_path.with_extension(format!("{EXT}.tmp"));
    std::fs::write(&tmp, bytes).map_err(|e| format!("cannot write the Style: {e}"))?;
    std::fs::rename(&tmp, final_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write the Style: {e}")
    })
}

/// One row of the Style browser.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub name: String,
    pub summary: String,
    pub tags: Vec<String>,
    /// A factory "Start here" Style (not a file of yours).
    pub factory: bool,
    pub draft: bool,
    pub roles: Vec<Role>,
    pub macros: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Row {
    pub fn of(s: &Style, factory: bool) -> Row {
        Row {
            name: s.name.clone(),
            summary: s.summary(),
            tags: s.tags.clone(),
            factory,
            draft: s.draft,
            roles: s.parts.iter().map(|p| p.role).collect(),
            macros: s.macros.iter().map(|m| m.name.clone()).collect(),
            error: None,
        }
    }
}

/// The user's Styles in `dir` by name (a file that cannot be read is listed with its error, so it
/// can still be renamed or deleted).
pub fn list(dir: &Path) -> Vec<Row> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<Row> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT)))
        .map(|p| {
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            match read(&p) {
                Ok(s) => Row { name: name.clone(), ..Row::of(&s, false) },
                Err(e) => Row {
                    name,
                    summary: String::new(),
                    tags: vec![],
                    factory: false,
                    draft: false,
                    roles: vec![],
                    macros: vec![],
                    error: Some(e),
                },
            }
        })
        .collect();
    out.sort_by_key(|r| r.name.to_lowercase());
    out
}

/// Saves `style` to the library as `<name>.stinstyle` (its sounds by path and hash, no audio). An
/// existing Style of that name is replaced only with `overwrite`.
pub fn save(dir: &Path, style: &Style, overwrite: bool) -> R<PathBuf> {
    let name = check_name(&style.name)?;
    style.check()?;
    let existing = find(dir, &name);
    if existing.is_some() && !overwrite {
        return Err(format!("{} a Style called {name} already exists", crate::errors::ERR_EXISTS));
    }
    let mut s = style.clone();
    s.name = name.clone();
    s.draft = false;
    let (bytes, _) = to_bytes(&s, false)?;
    let to = path_of(dir, &name);
    write_atomic(dir, &to, &bytes)?;
    if let Some(old) = existing.filter(|old| *old != to) {
        let _ = std::fs::remove_file(old);
    }
    Ok(to)
}

/// Exports `style` to `path` with the audio that may travel; the names of sounds left out.
pub fn export(style: &Style, path: &Path) -> R<Vec<String>> {
    let (bytes, left_out) = to_bytes(style, true)?;
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    write_atomic(dir, path, &bytes)?;
    Ok(left_out)
}

/// Imports a `.stinstyle` into the library: its audio unpacked into `<dir>/<name> audio/` (the
/// sounds then point there), the Style saved under its name (replacing one of the same name
/// only with `overwrite`).
pub fn import(dir: &Path, path: &Path, overwrite: bool) -> R<Style> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let (mut style, audio) = from_bytes(&bytes)?;
    let name = check_name(&style.name)?;
    if !audio.is_empty() {
        let adir = dir.join(format!("{name} audio"));
        std::fs::create_dir_all(&adir).map_err(|e| format!("cannot create {}: {e}", adir.display()))?;
        for snd in style.sounds.iter_mut() {
            let Some(file) = snd.file.take() else { continue };
            let plain = file.strip_prefix(AUDIO).unwrap_or(&file).to_string();
            if let Some((_, b)) = audio.iter().find(|(n, _)| *n == plain) {
                let to = adir.join(&plain);
                std::fs::write(&to, b).map_err(|e| format!("cannot write {}: {e}", to.display()))?;
                snd.path = Some(to.to_string_lossy().into_owned());
            }
        }
    }
    save(dir, &style, overwrite)?;
    Ok(style)
}

/// Renames a Style file (changing only the case is allowed).
pub fn rename(dir: &Path, from: &str, to: &str) -> R<String> {
    let to = check_name(to)?;
    let src = find(dir, from).ok_or_else(|| format!("no Style called {}", from.trim()))?;
    if let Some(other) = find(dir, &to) {
        if other != src {
            return Err(format!("{} a Style called {to} already exists", crate::errors::ERR_EXISTS));
        }
    }
    let mut s = read(&src)?;
    s.name = to.clone();
    let (bytes, _) = to_bytes(&s, false)?;
    write_atomic(dir, &path_of(dir, &to), &bytes)?;
    if src != path_of(dir, &to) {
        let _ = std::fs::remove_file(&src);
    }
    Ok(to)
}

/// Deletes a Style file (for good: the UI asks first).
pub fn delete(dir: &Path, name: &str) -> R<String> {
    let path = find(dir, name).ok_or_else(|| format!("no Style called {}", name.trim()))?;
    std::fs::remove_file(&path).map_err(|e| format!("cannot delete the Style: {e}"))?;
    Ok(name.trim().to_string())
}

/// The format of the app's mixer FX chain presets (`app/src/fx_chains.rs`).
pub const WAVECHAIN_FORMAT: &str = "wave-fx-chain";
pub const WAVECHAIN_EXT: &str = "wavechain";

/// A `.wavechain` file's text as a one-part Style: a bus part holding the chain alone (it puts
/// the effects on an insert and leaves its fader, pan, width and EQ as they are, as loading the
/// chain does).
pub fn from_wavechain(name: &str, text: &str) -> R<Style> {
    let head: serde_json::Value = serde_json::from_str(text).map_err(|_| "not an FX chain preset (the file is damaged)".to_string())?;
    if head.get("format").and_then(serde_json::Value::as_str) != Some(WAVECHAIN_FORMAT) {
        return Err("not an FX chain preset".into());
    }
    let fx: Vec<Fx> =
        serde_json::from_value(head.get("fx").cloned().unwrap_or_default()).map_err(|e| format!("the preset is damaged: {e}"))?;
    if fx.is_empty() {
        return Err("the preset has no effects".into());
    }
    let mut s = Style::new(&check_name(name)?);
    s.tags = vec!["FX chain".into()];
    s.parts.push(Part {
        key: "bus".into(),
        role: Role::Bus,
        name: name.trim().into(),
        instrument: None,
        keystone: None,
        insert: Some(InsertSound {
            fx: fx.into_iter().map(|f| Fx { id: 0, key: None, ..f }).collect(),
            vol: crate::model::VOL_UNITY,
            pan: 0.0,
            width: 1.0,
            eq: Default::default(),
            fx_only: true,
        }),
        macros: Vec::new(),
    });
    s.check()?;
    Ok(s)
}
