//! One optional session. Unplaced candidates live until the session is discarded.
use crate::{actions, models, App};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::Manager;
use wave_engine::sources::Audio;
use wave_loop_sketchpad::{RepaintOptions, Request, Runtime};

#[derive(Clone)]
struct Take {
    dir: Arc<tempfile::TempDir>,
    file: Arc<tempfile::TempPath>,
    frames: usize,
    gain: f32,
    beats: f64,
    bpm: f64,
    seed: u32,
}
struct Session {
    id: String,
    takes: Vec<Arc<Take>>,
    vary: Option<Vary>,
    busy: Option<Arc<AtomicBool>>,
}
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
// Superseded jobs must exit before another model is loaded.
static RENDER: Mutex<()> = Mutex::new(());
static EXITING: AtomicBool = AtomicBool::new(false);
fn runtime_dir() -> PathBuf {
    std::env::var_os("SYNKOPA_SKETCHPAD_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::library::library_dir().with_file_name("Loop Sketchpad"))
}
struct VariationModel {
    label: &'static str,
    file: &'static str,
    url: &'static str,
    sha: &'static str,
    bytes: u64,
}
macro_rules! dit {
    ($label:literal,$file:literal,$sha:literal,$bytes:literal) => {
        VariationModel {
            label: $label,
            file: $file,
            url: concat!("https://huggingface.co/Serveurperso/ACE-Step-1.5-GGUF/resolve/666ac70204440867d8c01ba4b119cc79c95b370a/", $file),
            sha: $sha,
            bytes: $bytes,
        }
    };
}
const VARIATION_MODELS: &[VariationModel] = &[
    dit!("Turbo", "acestep-v15-turbo-Q4_K_M.gguf", "55b4d8514850f3d0f82536f37e99673aaf48df802b5ae5b153eea32a2e2daa5e", 1445710272),
    dit!("Base", "acestep-v15-base-Q4_K_M.gguf", "942ec6a7bc11a40809af5f337063f2af2acc63e4fcd4a92b0cb42dc2bc7c41e8", 1445710208),
    dit!("XL Turbo", "acestep-v15-xl-turbo-Q4_K_M.gguf", "475e60e8644b1f91eebc0cd25f24c060bed06e64a862b4e60ffafe634c740478", 2989922688),
    dit!("XL Base", "acestep-v15-xl-base-Q4_K_M.gguf", "13b08ac84e0cdca8ac770d6bc12842046113c9479ddcedd2672ac87ac458ff78", 2989922656),
];
pub fn variation_choices(gpu: Option<&std::path::Path>) -> Value {
    let (rt, devices) = Runtime::variation_runtime(&runtime_dir(), gpu);
    let models: Vec<_> = VARIATION_MODELS
        .iter()
        .map(|m| json!({"id":m.file,"name":m.label,"bytes":m.bytes,"installed":rt.models.join(m.file).is_file()}))
        .collect();
    json!({"models":models,"ready":!devices.is_empty() && wave_loop_sketchpad::MODELS[1..].iter().all(|f| rt.models.join(f).is_file()),"devices":devices})
}
// The one model download in flight; Cancel and app exit stop it between chunks.
static DOWNLOAD: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
pub fn download_variation_model(id: &str, progress: impl Fn(u64, u64)) -> Result<(), String> {
    let m = VARIATION_MODELS.iter().find(|m| m.file == id).ok_or("Unknown variation model.")?;
    let stop = Arc::new(AtomicBool::new(EXITING.load(Ordering::Acquire)));
    {
        let mut slot = DOWNLOAD.lock();
        if slot.is_some() {
            return Err("A model download is already running.".into());
        }
        *slot = Some(stop.clone());
    }
    let result = models::fetch(
        &models::Download { dst: runtime_dir().join("models").join(m.file), url: m.url, sha256: m.sha, bytes: m.bytes },
        Some(&stop),
        progress,
    );
    *DOWNLOAD.lock() = None;
    result
}
pub fn cancel_variation_download() {
    if let Some(stop) = &*DOWNLOAD.lock() {
        stop.store(true, Ordering::Release);
    }
}
pub fn packaged_gpu(app: &App) -> Option<PathBuf> {
    Some(app.handle.get()?.path().resource_dir().ok()?.join("sketchpad").join(format!("ace-synth-gpu{}", std::env::consts::EXE_SUFFIX)))
}
/// Repaints `input`'s range with ACE-Step. The file lives in the returned directory.
pub fn render_variation(
    input: &wave_engine::engine::VariationInput,
    direction: &str,
    options: &RepaintOptions,
    gpu: Option<&std::path::Path>,
    cancelled: impl Fn() -> bool,
) -> Result<(tempfile::TempDir, PathBuf), String> {
    let _worker = RENDER.lock();
    if cancelled() {
        return Err("Cancelled.".into());
    }
    let (runtime, devices) = Runtime::variation_runtime(&runtime_dir(), gpu);
    if !options.device.is_empty() && !devices.contains(&options.device) {
        return Err(format!("Device {} is unavailable. Select Auto or another device.", options.device));
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let context_gain = input.write_context(&dir.path().join("context.wav")).map_err(|e| e.to_string())?;
    let caption = if direction.trim().is_empty() { input.default_caption() } else { direction.trim().to_owned() };
    // a take the model dropped (nearly silent) is rendered again with a fresh seed, up to twice:
    // on a quiet bass line the Turbo models dropped about half the takes
    let mut attempt = 0;
    let take = loop {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_nanos();
        let raw = wave_loop_sketchpad::repaint(&runtime, dir.path(), &caption, input.duration, input.mask, seed, options, || {
            EXITING.load(Ordering::Acquire) || cancelled()
        })?;
        let mut take = Audio::load(&raw)?.content().to_vec();
        match input.match_level(&mut take, context_gain) {
            Ok(()) => break take,
            Err(_) if attempt < 2 && !cancelled() => attempt += 1,
            Err(e) => return Err(e.to_string()),
        }
    };
    let path = dir.path().join("variation-level.wav");
    wave_engine::sources::write_wav(&path, &take, 48000)?;
    Ok((dir, path))
}

/// The variation source of a session: the clip's range rendered once, the original as take 0.
struct Vary {
    input: Arc<wave_engine::engine::VariationInput>,
    takes: Vec<Arc<Take>>,
    gain: f32,
}

fn peaks_of(audio: &Audio) -> Vec<f32> {
    let data = audio.content();
    let n = 240usize;
    let frames = data.len() / 2;
    let peak = audio.peak().max(1e-4);
    (0..n)
        .map(|i| {
            let (a, b) = (i * frames / n, ((i + 1) * frames / n).max(i * frames / n + 1).min(frames));
            data[a * 2..b * 2].iter().fold(0f32, |m, v| m.max(v.abs())) / peak
        })
        .collect()
}

fn take_of(dir: tempfile::TempDir, file: PathBuf, beats: f64) -> Result<(Arc<Take>, Audio), String> {
    let file = Arc::new(tempfile::TempPath::try_from_path(file).map_err(|e| e.to_string())?);
    let audio = Audio::load(&file).map_err(|e| e.to_string())?;
    Ok((Arc::new(Take { dir: Arc::new(dir), file, frames: audio.frames, gain: 1.0, beats, bpm: 0.0, seed: 0 }), audio))
}

fn mark_busy(id: &str) -> Result<Arc<AtomicBool>, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let mut slot = SESSION.lock();
    let s = current(&mut slot, id)?;
    if s.busy.is_some() {
        return Err("A render is already running.".into());
    }
    s.busy = Some(stop.clone());
    Ok(stop)
}

/// Starts a new variation list and renders its original over `from..to` beats.
pub fn vary_source(app: &dyn actions::Host, id: &str, clip: u64, from: f64, to: f64) -> Result<Value, String> {
    let stop = mark_busy(id)?;
    let result = (|| {
        let input = app.engine().variation_input(clip, from, to, None, &stop).map_err(|e| e.to_string())?;
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("original.wav");
        wave_engine::sources::write_wav(&file, &input.original(), 48000)?;
        let (take, audio) = take_of(dir, file, input.to - input.from)?;
        Ok::<_, String>((input, take, audio))
    })();
    let mut slot = SESSION.lock();
    let s = current(&mut slot, id)?;
    s.busy = None;
    let (input, take, audio) = result?;
    if stop.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    let peaks = peaks_of(&audio);
    s.vary = Some(Vary { input: Arc::new(input), takes: vec![take], gain: preview_gain(&audio) });
    Ok(json!({"peaks": peaks, "takes": 0}))
}

/// One more variation of the session's source (call [`vary_source`] first).
pub fn vary(id: &str, direction: &str, options: &RepaintOptions, gpu: Option<&std::path::Path>) -> Result<Value, String> {
    let input = {
        let mut slot = SESSION.lock();
        let s = current(&mut slot, id)?;
        let v = s.vary.as_ref().ok_or("Choose a clip range first.")?;
        if v.takes.len() > 16 {
            return Err("All 16 take slots are used.".into());
        }
        v.input.clone()
    };
    let stop = mark_busy(id)?;
    let result = render_variation(&input, direction, options, gpu, || stop.load(Ordering::Acquire))
        .and_then(|(dir, file)| take_of(dir, file, input.to - input.from));
    let mut slot = SESSION.lock();
    let s = current(&mut slot, id)?;
    s.busy = None;
    let (take, audio) = result?;
    if stop.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    let v = s.vary.as_mut().filter(|v| Arc::ptr_eq(&v.input, &input)).ok_or("The range changed during generation.")?;
    v.takes.push(take);
    Ok(json!({"index": v.takes.len() - 1, "peaks": peaks_of(&audio)}))
}

/// Plays take `index` of the variations (0 = the original) alone, looped; `None` stops.
pub fn vary_audition(app: &dyn actions::Host, id: &str, index: Option<usize>) -> Result<(), String> {
    let Some(index) = index else {
        current(&mut SESSION.lock(), id)?;
        app.engine().preview_stop();
        return Ok(());
    };
    let (take, gain) = {
        let mut slot = SESSION.lock();
        let v = current(&mut slot, id)?.vary.as_ref().ok_or("Choose a clip range first.")?;
        (v.takes.get(index).cloned().ok_or("Unknown take")?, v.gain)
    };
    let audio = Audio::load(&take.file).map_err(|e| e.to_string())?;
    // one level for every take, so the original and its variations compare fairly
    let gain = gain.min(0.89 / audio.peak().max(1e-4));
    current(&mut SESSION.lock(), id)?;
    app.engine().preview_loop_at_gain(Arc::new(audio), take.beats, None, gain).map_err(|e| e.to_string())
}

/// Replaces the source range of the clip with variation `index` (one undo step).
pub fn vary_replace(app: &dyn actions::Host, id: &str, index: usize) -> Result<Value, String> {
    let (input, take) = {
        let mut slot = SESSION.lock();
        let v = current(&mut slot, id)?.vary.as_ref().ok_or("Choose a clip range first.")?;
        if index == 0 {
            return Err("Choose a variation.".into());
        }
        (v.input.clone(), v.takes.get(index).cloned().ok_or("Unknown take")?)
    };
    app.engine().preview_stop();
    let result = app.engine().replace_with_variation(&input, &take.file).map_err(|e| e.to_string());
    // replaced, or the clip changed under the takes: either way the next generate renders the range
    // again. Any other failure (a full disk, an edit in progress) keeps the takes for another try.
    if result.as_ref().map_or_else(|e| e.contains(wave_engine::errors::VARY_CLIP_CHANGED), |_| true) {
        if let Ok(s) = current(&mut SESSION.lock(), id) {
            s.vary = None;
        }
    }
    Ok(json!({"clipId": result?, "revision": app.engine().revision()}))
}
pub fn bundled(app: &App) -> Option<PathBuf> {
    let dir = app.handle.get()?.path().resource_dir().ok()?;
    Some(dir.join("sketchpad").join(format!("ace-synth{}", std::env::consts::EXE_SUFFIX))).filter(|p| p.is_file())
}

pub fn install(packaged: Option<PathBuf>, id: &str, progress: impl Fn(u64, u64)) -> Result<(), String> {
    let root = runtime_dir();
    let runtime = Runtime::from_dir(&root);

    if !runtime.exe.is_file() && packaged.is_none() {
        return Err("The CPU renderer is missing from this build.".into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut slot = SESSION.lock();
        let s = current(&mut slot, id)?;
        if s.busy.is_some() {
            return Err("Sketchpad is busy.".into());
        }
        s.busy = Some(stop.clone());
    }
    let result = (|| {
        let _worker = RENDER.lock();
        macro_rules! model {
            ($name:literal,$sha:literal,$bytes:literal) => {
                models::Download {
                    url: concat!(
                        "https://huggingface.co/Serveurperso/ACE-Step-1.5-GGUF/resolve/666ac70204440867d8c01ba4b119cc79c95b370a/",
                        $name
                    ),
                    dst: runtime.models.join($name),
                    sha256: $sha,
                    bytes: $bytes,
                }
            };
        }
        let files = [
            model!("acestep-v15-turbo-Q4_K_M.gguf", "55b4d8514850f3d0f82536f37e99673aaf48df802b5ae5b153eea32a2e2daa5e", 1445710272),
            model!("Qwen3-Embedding-0.6B-Q8_0.gguf", "972f23255e46adfe744a0eb9a0039f3c63988f65753b0968d776e8b27168c321", 784144960),
            model!("vae-BF16.gguf", "0599862ac5d15cd308e1d2e368373aea6c02e25ebd1737ad4a4562a0901b0ef8", 337420928),
        ];
        let total = files.iter().map(|d| d.bytes).sum();
        let mut done = 0;
        for d in files {
            if stop.load(Ordering::Acquire) {
                return Err(models::DOWNLOAD_CANCELLED.into());
            }
            models::fetch(&d, Some(&stop), |n, _| progress(done + n, total))?;
            done += d.bytes;
            progress(done, total);
        }
        if !runtime.exe.is_file() {
            let src = packaged.ok_or("CPU renderer unavailable")?;
            let tmp = tempfile::NamedTempFile::new_in(&root).map_err(|e| e.to_string())?;
            std::fs::copy(src, tmp.path()).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            tmp.persist(&runtime.exe).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    current(&mut SESSION.lock(), id)?.busy = None;
    result
}
fn current<'a>(s: &'a mut Option<Session>, id: &str) -> Result<&'a mut Session, String> {
    s.as_mut().filter(|s| s.id == id).ok_or_else(|| "Sketchpad session closed.".into())
}
pub fn open(app: &dyn actions::Host, id: String, packaged: Option<PathBuf>) -> Result<Value, String> {
    if id.is_empty() || id.len() > 80 {
        return Err("Invalid Sketchpad session.".into());
    }
    let root = runtime_dir();
    let mut slot = SESSION.lock();
    if slot.as_ref().is_none_or(|session| session.id != id) {
        if let Some(old) = slot.take() {
            if let Some(c) = old.busy {
                c.store(true, Ordering::Release);
            }
            app.engine().preview_stop();
        }
        *slot = Some(Session { id, takes: vec![], vary: None, busy: None });
    }
    Ok(
        json!({"ready":Runtime::from_dir(&root).ready(),"root": root,"installable":Runtime::from_dir(&root).exe.is_file() || packaged.is_some()}),
    )
}
pub fn close(app: &dyn actions::Host, id: &str) {
    let mut slot = SESSION.lock();
    if current(&mut slot, id).is_ok() {
        if let Some(c) = slot.take().and_then(|s| s.busy) {
            c.store(true, Ordering::Release);
        }
        app.engine().preview_stop();
    }
}
/// A normal desktop exit must reap the optional child before the process disappears.
pub fn shutdown() {
    EXITING.store(true, Ordering::Release);
    cancel_variation_download();
    let old = SESSION.lock().take();
    if let Some(flag) = old.and_then(|s| s.busy) {
        flag.store(true, Ordering::Release);
    }
    drop(RENDER.lock());
}

pub fn resume_after_failed_update() {
    EXITING.store(false, Ordering::Release);
}

pub fn cancel(id: &str) {
    if let Ok(s) = current(&mut SESSION.lock(), id) {
        if let Some(c) = &s.busy {
            c.store(true, Ordering::Release);
        }
    }
}
pub fn generate(id: &str, req: Request) -> Result<Value, String> {
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut slot = SESSION.lock();
        let s = current(&mut slot, id)?;
        if s.busy.is_some() || s.takes.len() >= 16 {
            return Err("A render is already running or all 16 take slots are used.".into());
        }
        s.busy = Some(stop.clone());
    }
    let result: Result<_, String> = (|| {
        let _worker = RENDER.lock();
        if stop.load(Ordering::Acquire) {
            return Err("Cancelled.".into());
        }
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let rendered = wave_loop_sketchpad::render(&Runtime::from_dir(&runtime_dir()), &req, dir.path(), || stop.load(Ordering::Acquire))?;
        let file = dir.path().join("loop.wav");
        let file = Arc::new(tempfile::TempPath::try_from_path(file).map_err(|e| e.to_string())?);
        let audio = Audio::load(&file).map_err(|e| e.to_string())?;
        Ok((
            Arc::new(Take {
                dir: Arc::new(dir),
                file,
                frames: rendered.frames,
                gain: preview_gain(&audio),
                beats: f64::from(req.bars) * 4.0,
                bpm: req.bpm,
                seed: rendered.seed,
            }),
            rendered,
        ))
    })();
    let mut slot = SESSION.lock();
    let s = current(&mut slot, id)?;
    s.busy = None;
    let (take, rendered) = result?;
    if stop.load(Ordering::Acquire) {
        return Err("Cancelled.".into());
    }
    let index = s.takes.len();
    s.takes.push(take);
    Ok(json!({"index":index, "peaks":rendered.peaks, "start":rendered.start, "maxStart":rendered.max_start}))
}
pub fn audition(app: &dyn actions::Host, id: &str, index: Option<usize>, anchor: Option<f64>) -> Result<(), String> {
    if let Some(index) = index {
        let take = current(&mut SESSION.lock(), id)?.takes.get(index).cloned().ok_or("Unknown take")?;
        let audio = Audio::load(&take.file).map_err(|e| e.to_string())?;
        let mut slot = SESSION.lock();
        current(&mut slot, id)?;
        app.engine().preview_loop_at_gain(Arc::new(audio), take.beats, anchor, take.gain).map_err(|e| e.to_string())
    } else {
        let mut slot = SESSION.lock();
        current(&mut slot, id)?;
        app.engine().preview_stop();
        Ok(())
    }
}

fn preview_gain(audio: &Audio) -> f32 {
    let loudness = wave_engine::autovocal::stereo_lufs(audio.content(), audio.sr);
    let peak = audio.peak().max(0.0001);
    (10_f32.powf((-18.0 - loudness as f32) / 20.0)).min(4.0).min(0.89 / peak)
}

pub fn slip(id: &str, index: usize, start: usize) -> Result<Value, String> {
    let take = current(&mut SESSION.lock(), id)?.takes.get(index).cloned().ok_or("Unknown take")?;
    let (pcm, peaks) = wave_loop_sketchpad::slip(take.dir.path(), take.frames, start)?;
    let temp = tempfile::Builder::new().suffix(".wav").tempfile_in(take.dir.path()).map_err(|e| e.to_string())?;
    let spec = hound::WavSpec { channels: 2, sample_rate: 48000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::new(std::io::BufWriter::new(temp.as_file()), spec).map_err(|e| e.to_string())?;
    for s in pcm {
        writer.write_sample(s).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;
    let audio = Audio::load(temp.path()).map_err(|e| e.to_string())?;
    let gain = preview_gain(&audio);
    let mut slot = SESSION.lock();
    let dest = current(&mut slot, id)?.takes.get_mut(index).ok_or("Unknown take")?;
    if !Arc::ptr_eq(dest, &take) {
        return Err("Take changed during edit.".into());
    }
    let file = Arc::new(temp.into_temp_path());
    *dest = Arc::new(Take { file, gain, ..(*take).clone() });
    Ok(json!({"peaks":peaks,"start":start}))
}

pub fn place(app: &dyn actions::Host, id: &str, index: usize, track: u32, beat: f64) -> Result<Value, String> {
    let take = current(&mut SESSION.lock(), id)?.takes.get(index).cloned().ok_or("Unknown take")?;
    let root = wave_engine::engine::scratch_dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    // The chosen file survives closing and undo/redo; Save copies it into the project audio folder.
    let prefix = format!("Loop {} BPM {:08x} ", take.bpm, take.seed);
    let mut dest = tempfile::Builder::new().prefix(&prefix).suffix(".wav").tempfile_in(root).map_err(|e| e.to_string())?;
    let mut src = std::fs::File::open(&**take.file).map_err(|e| e.to_string())?;
    std::io::copy(&mut src, &mut dest).map_err(|e| e.to_string())?;
    let (_, path) = dest.keep().map_err(|e| e.to_string())?;
    let placed = actions::import(app, &json!({"paths":[path],"track":track,"beat":beat}));
    if placed.is_err() {
        let _ = std::fs::remove_file(path);
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{actions::Host, headless::Headless};
    use wave_engine::Project;

    /// Run with the installed renderer and an isolated source WAV (at least four seconds).
    #[test]
    #[ignore = "requires SYNKOPA_SKETCHPAD_HOME and SYNKOPA_TEST_VARIATION_INPUT"]
    fn native_variation_replaces_the_range() {
        let wav = PathBuf::from(std::env::var_os("SYNKOPA_TEST_VARIATION_INPUT").unwrap());
        let host = Headless::new(Project::empty());
        let e = host.engine();
        let dir = tempfile::tempdir().unwrap();
        e.save(&dir.path().join("Variation.synkopa")).unwrap();
        let (_, clips, errors) = e.import_audio(&[wav], Some((0, 0.0))).unwrap();
        assert!(errors.is_empty());
        let id = clips[0];
        let before = e.project();
        let result = crate::actions::control(&host, "generate_variation", &json!({
            "clip":id,"from":4.0,"to":8.0,"direction":"Electric bass, syncopated phrase, same tone.",
            "options":{"model":std::env::var("SYNKOPA_TEST_MODEL").unwrap_or_default(),"device":std::env::var("SYNKOPA_TEST_DEVICE").unwrap_or_default()}
        }), None, None).unwrap();
        let new_id = result["clipId"].as_u64().unwrap();
        let p = e.project();
        assert!(p.comps.is_empty());
        let c = p.clips.iter().find(|c| c.id == new_id).unwrap();
        assert_eq!((c.start, c.len), (4.0, 4.0));
        assert!(e.undo());
        assert_eq!(e.project().clips, before.clips);
    }

    /// A starter-kit beat: bar 2 of an 8-bar pattern is replaced by a real ACE-Step variation.
    /// Writes `before.wav` and `after.wav` (bars 1–4) to `SYNKOPA_TEST_OUT` for listening.
    #[test]
    #[ignore = "requires SYNKOPA_SKETCHPAD_HOME and SYNKOPA_TEST_OUT"]
    fn native_pattern_variation_replaces_a_bar() {
        use wave_engine::ClipKind;
        let out = PathBuf::from(std::env::var_os("SYNKOPA_TEST_OUT").unwrap());
        let p = drum_project();
        let host = Headless::new(p);
        let e = host.engine();
        let dir = tempfile::tempdir().unwrap();
        e.save(&dir.path().join("Beat.synkopa")).unwrap();
        let before = e.render(0.0, 16.0, 0.0, 48000).unwrap();
        let result = crate::actions::control(&host, "generate_variation", &json!({
            "clip":1,"from":4.0,"to":8.0,"direction":"Drum break variation, busier hi-hats, same kit and groove.",
            "options":{"model":std::env::var("SYNKOPA_TEST_MODEL").unwrap_or_default(),"device":std::env::var("SYNKOPA_TEST_DEVICE").unwrap_or_default()}
        }), None, None).unwrap();
        let id = result["clipId"].as_u64().unwrap();
        let p = e.project();
        let mut lane: Vec<_> = p.clips.iter().map(|c| (c.start, c.len, c.kind)).collect();
        lane.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(lane, vec![(0.0, 4.0, ClipKind::Pat), (4.0, 4.0, ClipKind::Audio), (8.0, 24.0, ClipKind::Pat)]);
        assert!(p.clips.iter().any(|c| c.id == id));
        let after = e.render(0.0, 16.0, 0.0, 48000).unwrap();
        wave_engine::sources::write_wav(&out.join("before.wav"), &before, 48000).unwrap();
        wave_engine::sources::write_wav(&out.join("after.wav"), &after, 48000).unwrap();
        let bar2 = 2 * (48000.0 * 4.0 * 60.0 / p.bpm) as usize;
        assert!(after[bar2..bar2 * 2].iter().any(|v| v.abs() > 0.01), "the variation sounds");
    }

    /// Model comparison: bar 3 (beats 8–12) of each case is replaced by every model in
    /// `SYNKOPA_TEST_MODELS` (comma-separated GGUF names). Cases are the starter-kit beat and
    /// each `name=path@bpm` in `SYNKOPA_TEST_CASES` (`;`-separated). Writes
    /// `<case>-original.wav` and `<case>-<model>.wav` (beats 0–16) plus `timings.txt` to `SYNKOPA_TEST_OUT`.
    /// `SYNKOPA_TEST_DIRECTION` sets the prompt (empty: the default one).
    #[test]
    #[ignore = "requires SYNKOPA_SKETCHPAD_HOME, SYNKOPA_TEST_MODELS and SYNKOPA_TEST_OUT"]
    fn native_variation_model_comparison() {
        use std::io::Write;
        let out = PathBuf::from(std::env::var_os("SYNKOPA_TEST_OUT").unwrap());
        let models: Vec<String> = std::env::var("SYNKOPA_TEST_MODELS").unwrap().split(',').map(str::to_owned).collect();
        let device = std::env::var("SYNKOPA_TEST_DEVICE").unwrap_or_default();
        let direction = std::env::var("SYNKOPA_TEST_DIRECTION").unwrap_or_default();
        let mut log = std::fs::File::create(out.join("timings.txt")).unwrap();
        let mut cases: Vec<(String, Option<PathBuf>, f64)> = vec![("drums".into(), None, 128.0)];
        for c in std::env::var("SYNKOPA_TEST_CASES").unwrap_or_default().split(';').filter(|c| !c.is_empty()) {
            let (name, rest) = c.split_once('=').unwrap();
            let (path, bpm) = rest.rsplit_once('@').unwrap();
            cases.push((name.into(), Some(PathBuf::from(path)), bpm.parse().unwrap()));
        }
        for (name, path, bpm) in cases {
            let host = match &path {
                None => Headless::new(drum_project()),
                Some(_) => Headless::new(Project::empty()),
            };
            let e = host.engine();
            let dir = tempfile::tempdir().unwrap();
            e.save(&dir.path().join("Case.synkopa")).unwrap();
            e.apply(&[wave_engine::Op::SetBpm { bpm }], false, None).unwrap();
            let clip = match &path {
                None => 1,
                Some(p) => e.import_audio(std::slice::from_ref(p), Some((0, 0.0))).unwrap().1[0],
            };
            let before = e.render(0.0, 16.0, 0.0, 48000).unwrap();
            wave_engine::sources::write_wav(&out.join(format!("{name}-original.wav")), &before, 48000).unwrap();
            for model in &models {
                let started = std::time::Instant::now();
                let r = crate::actions::control(
                    &host,
                    "generate_variation",
                    &json!({"clip":clip,"from":8.0,"to":12.0,"direction":direction,"options":{"model":model,"device":device}}),
                    None,
                    None,
                );
                let secs = started.elapsed().as_secs_f64();
                let tag = model.trim_start_matches("acestep-v15-").trim_end_matches(".gguf");
                match r {
                    Ok(_) => {
                        let after = e.render(0.0, 16.0, 0.0, 48000).unwrap();
                        wave_engine::sources::write_wav(&out.join(format!("{name}-{tag}.wav")), &after, 48000).unwrap();
                        assert!(e.undo());
                    }
                    Err(err) => writeln!(log, "{name} {tag} FAILED: {err}").unwrap(),
                }
                writeln!(log, "{name} {tag} {secs:.1} s").unwrap();
            }
        }
    }

    fn drum_project() -> Project {
        use wave_engine::{Clip, Note, Pattern};
        let mut p = Project::routed();
        let ch = |n: &str| p.channels.iter().find(|c| c.name == n).unwrap().id;
        let (kick, clap, hat) = (ch("Kick"), ch("Clap"), ch("Hat"));
        let mut notes = vec![];
        for bar in 0..8 {
            let b = bar as f32 * 16.0;
            notes.extend([0.0, 6.0, 10.0].map(|s| Note::trigger(kick, b + s, None)));
            notes.extend([4.0, 12.0].map(|s| Note::trigger(clap, b + s, None)));
            notes.extend((0..8).map(|s| Note::trigger(hat, b + s as f32 * 2.0, None)));
        }
        p.patterns = vec![Pattern {
            id: 1,
            name: "Beat".into(),
            color: "#4f8ef7".into(),
            len: 32.0,
            min_len: 32.0,
            bar: 4.0,
            notes,
            swing: 0.0,
            channel_loops: Default::default(),
            channel_rates: Default::default(),
            channel_loop_modes: Default::default(),
            cc: Vec::new(),
            feel: Default::default(),
        }];
        let clip: Clip = serde_json::from_value(
            json!({"id":1,"track":0,"start":0.0,"len":32.0,"offset":0.0,"kind":"pat","ref":1,"muted":false,"gain":0.0}),
        )
        .unwrap();
        p.clips = vec![clip];
        p
    }

    // Opt-in: runs the actual packaged renderer and downloads any missing weights to the specified test cache.
    #[test]
    #[ignore = "requires SYNKOPA_SKETCHPAD_HOME and SYNKOPA_TEST_RENDERER, downloads up to 2.57 GB"]
    fn packaged_install_render_slip_and_place() {
        let home = std::env::var_os("SYNKOPA_SKETCHPAD_HOME").expect("dedicated test cache");
        let binary = PathBuf::from(std::env::var_os("SYNKOPA_TEST_RENDERER").expect("path to the packaged renderer"));
        assert!(binary.is_file() && PathBuf::from(home).is_absolute());
        let host = Headless::new(Project::sketch());
        let id = "test-real-renderer";
        open(&host, id.into(), Some(binary.clone())).unwrap();
        let pct = std::cell::Cell::new(0);
        install(Some(binary), id, |done, total| pct.set(100 * done / total)).unwrap();
        assert_eq!(pct.get(), 100);
        let req = Request {
            prompt: "Solo dry electric piano, D minor. No drums.".into(),
            bpm: 124.0,
            bars: 2,
            key: Some("D minor".into()),
            seed: 2019,
        };
        let r = generate(id, req).unwrap();
        assert_eq!(r["index"], 0);
        let mut rt = host.engine().create_rt(48000., 256);
        let mut l = [0.; 256];
        let mut rbuf = [0.; 256];
        let anchor = 12.;
        let rev = host.engine().revision();
        host.engine().play(anchor);
        audition(&host, id, Some(0), Some(anchor)).unwrap();
        for _ in 0..50 {
            rt.process(&mut l, &mut rbuf, None);
        }
        let new_start = if r["start"] == 0 { 480 } else { 0 };
        let adjusted = slip(id, 0, new_start).unwrap();
        assert_eq!(adjusted["start"], new_start);
        assert!(slip(id, 0, usize::MAX).is_err());
        audition(&host, id, Some(0), Some(anchor)).unwrap();
        for _ in 0..100 {
            rt.process(&mut l, &mut rbuf, None);
        }
        assert!(l.iter().any(|v| v.abs() > 1e-4));
        let take = current(&mut SESSION.lock(), id).unwrap().takes[0].clone();
        let expected = std::fs::read(&**take.file).unwrap();
        drop(take);
        audition(&host, id, None, None).unwrap();
        assert_eq!(rev, host.engine().revision());
        let inserted = place(&host, id, 0, 0, anchor).unwrap();
        assert_eq!(inserted["clipIds"].as_array().unwrap().len(), 1);
        close(&host, id);
        assert!(host.engine().undo() && host.engine().redo());
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("Groove.synkopa");
        host.engine().save(&project_path).unwrap();
        assert!(host.engine().open(&project_path).unwrap().is_empty());
        let project = host.engine().project();
        let clip = project.clips.iter().find(|c| c.id == inserted["clipIds"][0].as_u64().unwrap()).unwrap();
        assert_eq!(clip.start, anchor);
        assert_eq!(std::fs::read(&project.sources.last().unwrap().path).unwrap(), expected);
    }
}
