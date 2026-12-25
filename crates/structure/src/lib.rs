//! Full-song beat, downbeat and functional-section analysis with the eight
//! Harmonix all-in-one folds and the existing StinStudio HTDemucs separator.

mod attention;
mod decode;
mod spectrogram;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ort::{session::Session, value::Tensor};
use parking_lot::Mutex;
use wave_engine::sources::Audio;
use wave_engine::structure::{report, Progress, SourceStructure, StructureModel, StructureStems};

pub const MODEL_ID: &str = "allin1";
pub const MODEL_NAME: &str = "All-in-one song structure model";
pub const MODEL_URL: &str = "https://github.com/miskibin/synkopa/releases/download/models-allin1-v1/allin1.onnx";
pub const MODEL_SHA256: &str = "b5a3e59974a96d3956925dba277689450cd220f1a9ed53c05f92e8342d893f62";
pub const MODEL_BYTES: u64 = 11_051_257;
pub const LICENSE_URL: &str = "https://huggingface.co/taejunkim/allinone";
pub const LICENSE_NOTE: &str = "All-in-one by Taejun Kim et al. The code is MIT. The checkpoint repository is tagged MIT; distribution of the converted weights is pending confirmation.";

pub fn model_path() -> PathBuf {
    std::env::var_os("WAVE_STRUCTURE_MODEL").map_or_else(|| wave_rmvpe::models_dir().join("allin1.onnx"), PathBuf::from)
}

pub const INPUT_STEMS: [&str; 4] = ["bass", "drums", "other", "vocals"];

/// The sink used by both extraction and analysis. Input is interleaved stereo.
pub fn append_mono(dest: &mut Vec<f32>, stereo: &[f32]) {
    dest.extend(stereo.as_chunks::<2>().0.iter().map(|[left, right]| (left + right) * 0.5));
}

pub struct AllInOne {
    session: Mutex<Session>,
    _env: ort::environment::Environment,
    downbeat_threshold: f32,
}

impl AllInOne {
    pub fn load(path: &Path) -> Result<Self, String> {
        let env = wave_rmvpe::ort_env()?;
        let fail = |e: ort::Error| format!("the structure model could not be loaded: {e}");
        let session = Session::builder(&env)
            .map_err(fail)?
            .with_operators(attention::domain().map_err(fail)?)
            .map_err(|e| format!("the structure model could not register its attention kernel: {e}"))?
            .with_intra_threads(wave_stems::default_threads().min(6))
            .map_err(|e| e.to_string())?
            // Fuse the remaining standard operators without machine-specific
            // layout rewriting on the first analysis.
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level2)
            .map_err(|e| e.to_string())?
            .with_memory_pattern(false)
            .map_err(|e| e.to_string())?
            .commit_from_file(path)
            .map_err(fail)?;
        let downbeat_threshold: f32 = session
            .metadata()
            .map_err(fail)?
            .custom("threshold_downbeat")
            .and_then(|v| v.parse().ok())
            .filter(|v| (0.0..1.0).contains(v))
            .ok_or("the structure model has no valid downbeat threshold")?;
        Ok(Self { session: Mutex::new(session), _env: env, downbeat_threshold })
    }
}

impl StructureModel for AllInOne {
    fn name(&self) -> &'static str {
        MODEL_ID
    }

    fn separate(&self, audio: &Audio, progress: &Progress<'_>) -> Result<Arc<StructureStems>, String> {
        separate(audio, progress)
    }

    fn analyze(&self, stems: &StructureStems, progress: &Progress<'_>) -> Result<SourceStructure, String> {
        let n = stems[0].len();
        if n == 0 || !stems.iter().all(|stem| stem.len() == n) {
            return Err("structure analysis requires four aligned, non-empty stems".into());
        }
        report(progress, "spectrogram", 0.0)?;
        let features = std::thread::scope(|scope| {
            let workers = stems.each_ref().map(|stem| scope.spawn(move || spectrogram::spectrogram(stem)));
            workers.into_iter().flat_map(|worker| worker.join().expect("spectrogram worker")).collect::<Vec<_>>()
        });
        let frames = features.len() / (4 * spectrogram::BINS);
        let input = Tensor::from_array(([1usize, 4, frames, spectrogram::BINS], features)).map_err(|e| e.to_string())?;
        report(progress, "infer", 0.0)?;
        let mut session = self.session.lock();
        let outputs = session.run(ort::inputs!["spectrogram" => input]).map_err(|e| format!("structure inference failed: {e}"))?;
        let get = |name, shape: &[i64]| {
            let (dims, values) = outputs
                .get(name)
                .ok_or_else(|| format!("structure model has no {name} output"))?
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            if **dims != *shape || values.iter().any(|v| !v.is_finite()) {
                return Err(format!("invalid {name} output from the structure model"));
            }
            Ok(values)
        };
        let time = frames as i64;
        report(progress, "decode", 0.0)?;
        Ok(decode::decode(
            get("beat", &[1, time])?,
            get("downbeat", &[1, time])?,
            get("boundary", &[1, time])?,
            get("function", &[1, decode::CLASSES as i64, time])?,
            self.downbeat_threshold,
        ))
    }
}

fn separate(audio: &Audio, progress: &Progress<'_>) -> Result<Arc<StructureStems>, String> {
    let path = wave_stems::model_path();
    if !path.is_file() {
        return Err(format!(
            "{} structure analysis needs the HTDemucs model to separate this audio",
            wave_engine::errors::ERR_NO_STEM_MODEL
        ));
    }
    let _one = wave_stems::separation_slot()?;
    report(progress, "prepare", 0.0)?;
    let (mut left, mut right): (Vec<_>, Vec<_>) = audio.content().as_chunks::<2>().0.iter().map(|&[l, r]| (l, r)).unzip();
    if audio.sr != wave_stems::SR {
        let sr = f64::from(audio.sr);
        let target = f64::from(wave_stems::SR);
        (left, right) = std::thread::scope(|scope| {
            let worker = scope.spawn(|| wave_stems::resample(&left, sr, target));
            (worker.join().expect("resample worker"), wave_stems::resample(&right, sr, target))
        });
    }
    let separator = wave_stems::Separator::load(&path, wave_stems::default_threads())?;
    let order = INPUT_STEMS.map(|name| {
        separator.sources().iter().position(|s| s == name).ok_or_else(|| format!("the installed separation model has no {name} stem"))
    });
    let [bass, drums, other, vocals] = order;
    let order = [bass?, drums?, other?, vocals?];
    let mut stems: StructureStems = std::array::from_fn(|_| Vec::with_capacity(left.len()));
    separator
        .separate(
            &left,
            &right,
            |frac| progress("separate", f64::from(frac)),
            |chunks| {
                for (dest, index) in stems.iter_mut().zip(order) {
                    append_mono(dest, &chunks[index]);
                }
                Ok(())
            },
        )
        .map_err(|e| match e {
            wave_stems::Error::Cancelled => wave_engine::errors::ERR_CANCELLED.into(),
            other => other.to_string(),
        })?;
    Ok(Arc::new(stems))
}
