//! Chop's factory Multi instruments (Felt Keys, Choir Ahh; `dsp::suite::chop::kits`) on their
//! way into a project.
//!
//! A kit is rendered once, on first use, into the kits cache ([`kits_dir`]: `Chop Kits/<Kit> vN/`
//! in the app's cache folder, out of the sample browser's way; a portable `.sfz` and 16-bit WAVs; a few seconds on all cores, with
//! progress) and then loads like any SFZ instrument ([`Engine::chop_kit_load`]): its recordings
//! are hard-linked (copied where the disk cannot link) into the project's own media folder, and
//! linked again when an unsaved project is saved, so a project that plays a kit
//! carries its recordings with it, saves, archives and opens on another computer exactly as an
//! auto-sampled channel does, and Chop streams them from disk like an imported library. As with
//! an import, the new sources join the channel edit that follows as one undo step.
//!
//! The render is deterministic, so a missing or damaged cache renders the same bytes again. A
//! folder is published whole (rendered beside it, then renamed), and its `.sfz` is checked
//! against its files before use.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use serde::Serialize;

use super::chop_import::{write_wav_as, ChopImport};
use super::project_files::{audio_dir, fresh_path, sanitize};
use super::{Engine, EngineError};
use crate::dsp::suite::chop::import::{self as imp, SampleData};
use crate::dsp::suite::chop::kits::{self, Kit, SR};

/// Where rendered kits are kept: `WAVE_CHOP_KITS` when set (tests), else `Chop Kits` in the
/// app's cache folder (`~/Library/Caches/StinStudio/Chop Kits` on a Mac).
pub fn kits_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WAVE_CHOP_KITS") {
        return PathBuf::from(d);
    }
    // the app's cache (next to Chop's stream files), not the Library the browser lists: the
    // recordings are made again whenever they go missing, and a project keeps its own links
    crate::dsp::suite::chop::stream::cache_dir()
        .parent()
        .map_or_else(|| std::env::temp_dir().join("stinstudio-chop-kits"), |d| d.join("Chop Kits"))
}

/// Kit `k`'s folder in the cache.
pub fn kit_dir(k: &Kit) -> PathBuf {
    kits_dir().join(k.folder())
}

/// Kit `k`'s folder in cache `base`.
fn kit_dir_in(base: &Path, k: &Kit) -> PathBuf {
    base.join(k.folder())
}

/// What [`Engine::chop_kit_prepare`] found or made.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KitReady {
    pub kit: String,
    pub name: String,
    pub files: usize,
    pub bytes: u64,
    /// Rendered now (false: it was in the cache).
    pub rendered: bool,
}

/// The kit's `.sfz` when every recording it names is there; `None` otherwise.
fn cached(base: &Path, k: &Kit) -> Option<(PathBuf, usize, u64)> {
    let dir = kit_dir_in(base, k);
    let sfz = dir.join(k.sfz_name());
    let text = std::fs::read_to_string(&sfz).ok()?;
    let mut files = 0;
    let mut bytes = 0;
    for name in text.split_whitespace().filter_map(|t| t.strip_prefix("sample=")) {
        let m = std::fs::metadata(dir.join(name)).ok().filter(|m| m.is_file() && m.len() > 44)?;
        files += 1;
        bytes += m.len();
    }
    (files > 0).then_some((sfz, files, bytes))
}

/// One render at a time (two channels asking for the same kit wait for one render).
static RENDERING: Mutex<()> = Mutex::new(());

/// Kit `k` in the cache: rendered now when missing or incomplete. Its `.sfz`, file count and bytes,
/// and whether it was rendered.
fn ensure(
    base: &Path,
    k: &Kit,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(PathBuf, usize, u64, bool), String> {
    let _one = RENDERING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((sfz, n, b)) = cached(base, k) {
        let total = k.spec.roots().len();
        progress(total, total);
        return Ok((sfz, n, b, false));
    }
    let r = k.render(cancel, progress)?;
    let dir = kit_dir_in(base, k);
    let part = dir.with_file_name(format!("{}.part-{}", k.folder(), std::process::id()));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| format!("{}: {e}", part.display()))?;
    let written = (|| {
        for f in &r.files {
            let path = part.join(&f.file);
            if k.mono {
                let mono: Vec<f32> = f.data.iter().step_by(2).copied().collect();
                write_wav_as(&path, &mono, 1, SR, 16)?;
            } else {
                write_wav_as(&path, &f.data, 2, SR, 16)?;
            }
        }
        std::fs::write(part.join(k.sfz_name()), &r.sfz).map_err(|e| e.to_string())
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&part);
        return Err(e);
    }
    // publish the folder whole: an old or broken one goes first
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(e) = std::fs::rename(&part, &dir) {
        let _ = std::fs::remove_dir_all(&part);
        return Err(format!("{}: {e}", dir.display()));
    }
    let (sfz, n, b) = cached(base, k).ok_or("the rendered kit did not read back")?;
    Ok((sfz, n, b, true))
}

/// `src` into the project's media folder `dir` as `stem.wav`: the file already there when it is
/// the same recording (byte for byte), else a hard link (no extra disk), else a copy; a different
/// file of that name stays as it is.
fn link_into(src: &Path, dir: &Path, stem: &str) -> Result<PathBuf, String> {
    let len = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?.len();
    let want = dir.join(format!("{stem}.wav"));
    if std::fs::metadata(&want).is_ok_and(|m| m.is_file() && m.len() == len) {
        let same = match (std::fs::read(&want), std::fs::read(src)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if same {
            return Ok(want);
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let dst = fresh_path(dir, stem);
    if std::fs::hard_link(src, &dst).is_err() {
        std::fs::copy(src, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    }
    Ok(dst)
}

impl Engine {
    /// Kit `id` rendered into the cache if it is not there yet (see the module doc); the project
    /// does not change. `progress(done, total)` counts keys; `cancel` stops between keys.
    pub fn chop_kit_prepare(id: &str, cancel: &AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> Result<KitReady, EngineError> {
        Self::chop_kit_prepare_at(&kits_dir(), id, cancel, progress)
    }

    /// [`Engine::chop_kit_prepare`] with the kits cache at `base`.
    pub fn chop_kit_prepare_at(
        base: &Path,
        id: &str,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<KitReady, EngineError> {
        let k = kits::kit(id).ok_or_else(|| EngineError::Msg(format!("Chop has no factory instrument `{id}`")))?;
        let (_, files, bytes, rendered) = ensure(base, k, cancel, progress).map_err(EngineError::Msg)?;
        Ok(KitReady { kit: k.id.into(), name: k.name.into(), files, bytes, rendered })
    }

    /// Kit `id` as a Chop Multi for the channel edit that follows (rendered first when it is not
    /// in the cache): its recordings become project media (the ones the project already has are
    /// the same sources) and the answer is a Chop state in Multi mode whose zone map plays them,
    /// exactly as [`Engine::chop_import`] answers. Slow on first use: call off the UI thread.
    pub fn chop_kit_load(&self, id: &str, cancel: &AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> Result<ChopImport, EngineError> {
        let k = kits::kit(id).ok_or_else(|| EngineError::Msg(format!("Chop has no factory instrument `{id}`")))?;
        let (sfz, ..) = ensure(&kits_dir(), k, cancel, progress).map_err(EngineError::Msg)?;
        let mut read = imp::import_instrument(&sfz, None).map_err(EngineError::Msg)?;
        let dir = audio_dir(&self.core.lock());
        let base = sanitize(&k.folder());
        for s in read.samples.iter_mut() {
            let SampleData::File(src) = &s.data else { continue };
            let stem = format!("{base} {}", imp::stem(src));
            let dst = link_into(src, &dir, &stem).map_err(EngineError::Msg)?;
            s.name = format!("{} {}", k.name, imp::stem(src));
            s.data = SampleData::File(dst);
        }
        read.name = k.name.into();
        read.format = "StinStudio";
        self.chop_add(read, k.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_reuses_the_same_recording_and_never_replaces_another() {
        let d = std::env::temp_dir().join(format!("wave-kitlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("src.wav");
        std::fs::write(&src, vec![1u8; 100]).unwrap();
        let media = d.join("media");
        let a = link_into(&src, &media, "Kit a").unwrap();
        assert_eq!(a, media.join("Kit a.wav"));
        assert_eq!(link_into(&src, &media, "Kit a").unwrap(), a, "the same recording is reused");
        std::fs::write(media.join("Kit b.wav"), vec![2u8; 100]).unwrap();
        let b = link_into(&src, &media, "Kit b").unwrap();
        assert_eq!(b, media.join("Kit b (2).wav"), "another file of that name and size stays");
        assert_eq!(std::fs::read(&b).unwrap(), vec![1u8; 100]);
        assert_eq!(std::fs::read(media.join("Kit b.wav")).unwrap(), vec![2u8; 100]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
