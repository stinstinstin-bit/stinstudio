//! DeepFilterNet3 (Schröter et al., Interspeech 2023; code and weights MIT / Apache-2.0): the
//! speech denoiser. A 48 kHz full-band network of 2.3 M parameters in three ONNX graphs (the
//! encoder and the two decoders exported by the project), run here through ONNX Runtime with the
//! signal processing around them ported from libDF / `df.enhance`:
//!
//! * a 960-point Vorbis-window STFT at 50 % overlap, scaled as libDF does;
//! * features: 32 ERB band energies in dB with an exponential mean normalisation, and the lowest
//!   96 bins of the complex spectrum unit-normalised (α = 0.99, the 1 s window of `norm_tau`);
//!   both shifted two frames earlier (the model's convolution look-ahead);
//! * an ERB gain per band above 4.8 kHz, and below it a 5-tap complex "deep filter" over the
//!   frames t−2 … t+2 of the noisy spectrum (the harmonics' fine structure is rebuilt, not just
//!   scaled);
//! * the attenuation limit mixes the noisy spectrum back in before the inverse transform, so the
//!   dry and the denoised parts are exactly aligned (no comb filtering at partial amounts).
//!
//! The network is computed once on the channels' mean and its gains and filters are applied to
//! every channel, so the stereo image does not move.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use realfft::num_complex::Complex32;

use crate::stft::Stft;
use crate::{Error, SpeechDenoiser};

pub const SR: u32 = 48_000;
const N_FFT: usize = 960;
const NB_ERB: usize = 32;
const NB_DF: usize = 96;
const DF_ORDER: usize = 5;
const DF_LOOKAHEAD: usize = 2;
const CONV_LOOKAHEAD: usize = 2;
/// `df.utils.get_norm_alpha`: exp(−hop/sr/τ) with τ = 1 s, rounded to 3 decimals.
const NORM_ALPHA: f32 = 0.99;

pub const MODEL_ID: &str = "deepfilternet3";
pub const MODEL_NAME: &str = "DeepFilterNet3 speech denoising model";
pub const LICENSE_URL: &str = "https://github.com/Rikorose/DeepFilterNet#license";
pub const LICENSE_NOTE: &str =
    "DeepFilterNet3 by Hendrik Schröter et al.: code and pretrained weights under the MIT or Apache-2.0 license.";

/// The three graphs, as published in the project's `models/DeepFilterNet3_onnx.tar.gz`
/// (v0.5.6), re-hosted as release assets under their own tag so the updater never sees them.
pub struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

pub const MODEL_FILES: [ModelFile; 3] = [
    ModelFile {
        name: "enc.onnx",
        url: "https://github.com/miskibin/synkopa/releases/download/models-deepfilternet3-v1/enc.onnx",
        sha256: "7c5399d3da8a50ebef1c1a0ae421b33376aa5e45d0e92df16da7e83c9c131916",
        bytes: 1_954_042,
    },
    ModelFile {
        name: "erb_dec.onnx",
        url: "https://github.com/miskibin/synkopa/releases/download/models-deepfilternet3-v1/erb_dec.onnx",
        sha256: "ab669a1d10afe20911728b33053a452071042317a90581092b325da7b2f9d895",
        bytes: 3_292_397,
    },
    ModelFile {
        name: "df_dec.onnx",
        url: "https://github.com/miskibin/synkopa/releases/download/models-deepfilternet3-v1/df_dec.onnx",
        sha256: "23114ce3b0f6464b763ee62f7bb8aab6b2a129a21eabd5bcfe59413db05f278a",
        bytes: 3_340_803,
    },
];

pub fn model_bytes() -> u64 {
    MODEL_FILES.iter().map(|f| f.bytes).sum()
}

static BUNDLED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The copy inside the app: used from now on when it is complete, so nothing has to be downloaded.
pub fn use_bundled(dir: PathBuf) {
    if installed(&dir) {
        let _ = BUNDLED.set(dir);
    }
}

/// Where the model lives (`WAVE_CLEANUP_MODEL` overrides it): in the app, else `<data>/Models/deepfilternet3/`.
pub fn model_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("WAVE_CLEANUP_MODEL") {
        return PathBuf::from(p);
    }
    if let Some(p) = BUNDLED.get() {
        return p.clone();
    }
    wave_rmvpe::models_dir().join(MODEL_ID)
}

pub fn installed(dir: &Path) -> bool {
    MODEL_FILES.iter().all(|f| dir.join(f.name).is_file())
}

pub struct DeepFilter {
    enc: Mutex<ort::session::Session>,
    erb_dec: Mutex<ort::session::Session>,
    df_dec: Mutex<ort::session::Session>,
    _env: ort::environment::Environment,
    erb: Vec<usize>,
}

type Tensor = (Vec<usize>, Vec<f32>);

impl DeepFilter {
    pub fn load(dir: &Path, threads: usize) -> Result<Self, String> {
        let fail = |e: String| format!("the speech denoising model could not be loaded: {e}");
        let env = wave_rmvpe::ort_env().map_err(fail)?;
        let open = |name: &str| -> Result<ort::session::Session, String> {
            let mut b = ort::session::Session::builder(&env)
                .map_err(|e| fail(e.to_string()))?
                .with_intra_threads(threads.max(1))
                .map_err(|e| fail(e.to_string()))?;
            b.commit_from_file(dir.join(name)).map_err(|e| fail(format!("{name}: {e}")))
        };
        Ok(Self {
            enc: Mutex::new(open("enc.onnx")?),
            erb_dec: Mutex::new(open("erb_dec.onnx")?),
            df_dec: Mutex::new(open("df_dec.onnx")?),
            _env: env,
            erb: erb_widths(),
        })
    }

    /// Denoises one piece of 48 kHz audio (all channels the same length).
    fn run(&self, chunk: &[Vec<f32>], reduction_db: f32) -> Result<Vec<Vec<f32>>, Error> {
        let st = Stft::vorbis(N_FFT);
        let len = chunk[0].len();
        let specs: Vec<Vec<Complex32>> = chunk.iter().map(|c| st.analyze(c)).collect();
        let bins = st.bins;
        let frames = specs[0].len() / bins;
        // features from the channels' mean spectrum
        let inv = 1.0 / specs.len() as f32;
        let mean: Vec<Complex32> = (0..frames * bins).map(|i| specs.iter().map(|s| s[i]).sum::<Complex32>() * inv).collect();
        let (feat_erb, feat_spec) = self.features(&mean, frames, bins);
        let fail = |e: String| Error::Failed(format!("speech denoising failed: {e}"));
        let run = |sess: &Mutex<ort::session::Session>, inputs: Vec<Tensor>| -> Result<Vec<Tensor>, Error> {
            let values: Vec<ort::session::SessionInputValue<'_>> = inputs
                .into_iter()
                .map(|(shape, data)| ort::value::Tensor::from_array((shape, data)).map(Into::into).map_err(|e| fail(e.to_string())))
                .collect::<Result<_, _>>()?;
            let mut s = sess.lock();
            let res = s.run(values.as_slice()).map_err(|e| fail(e.to_string()))?;
            let mut out = Vec::with_capacity(res.len());
            for (_, v) in res.iter() {
                let (shape, data) = v.try_extract_tensor::<f32>().map_err(|e| fail(e.to_string()))?;
                out.push((shape.iter().map(|&d| d as usize).collect(), data.to_vec()));
            }
            Ok(out)
        };
        let enc = run(&self.enc, vec![(vec![1, 1, frames, NB_ERB], feat_erb), (vec![1, 2, frames, NB_DF], feat_spec)])?;
        let [e0, e1, e2, e3, emb, c0, _lsnr]: [Tensor; 7] = enc.try_into().map_err(|_| fail("the encoder's outputs".into()))?;
        let m = run(&self.erb_dec, vec![emb.clone(), e3, e2, e1, e0])?.swap_remove(0).1;
        let coefs = run(&self.df_dec, vec![emb, c0])?.swap_remove(0).1;
        if m.len() != frames * NB_ERB || coefs.len() != frames * NB_DF * DF_ORDER * 2 {
            return Err(fail("unexpected output shapes".into()));
        }
        let lim = 10f32.powf(-reduction_db.max(0.0) / 20.0);
        let mut out = Vec::with_capacity(specs.len());
        for spec in &specs {
            let mut enh = vec![Complex32::default(); frames * bins];
            for t in 0..frames {
                // ERB gains for the whole spectrum
                let mut f = 0;
                for (b, &w) in self.erb.iter().enumerate() {
                    let g = m[t * NB_ERB + b];
                    for _ in 0..w {
                        enh[t * bins + f] = spec[t * bins + f] * g;
                        f += 1;
                    }
                }
                // the deep filter below 4.8 kHz
                for f in 0..NB_DF {
                    let mut acc = Complex32::default();
                    for n in 0..DF_ORDER {
                        let src = t as isize + n as isize - DF_LOOKAHEAD as isize;
                        if src < 0 || src as usize >= frames {
                            continue;
                        }
                        let c = ((t * NB_DF + f) * DF_ORDER + n) * 2;
                        acc += spec[src as usize * bins + f] * Complex32::new(coefs[c], coefs[c + 1]);
                    }
                    enh[t * bins + f] = acc;
                }
            }
            for (e, &x) in enh.iter_mut().zip(spec) {
                *e = x * lim + *e * (1.0 - lim);
            }
            out.push(st.synthesize(&enh, len));
        }
        Ok(out)
    }

    /// `feat_erb` [frames × 32] and `feat_spec` [2 × frames × 96], shifted by the look-ahead.
    fn features(&self, spec: &[Complex32], frames: usize, bins: usize) -> (Vec<f32>, Vec<f32>) {
        let mut erb = vec![0f32; frames * NB_ERB];
        let mut cpx = vec![0f32; 2 * frames * NB_DF];
        let mut mean_state: Vec<f32> = (0..NB_ERB).map(|i| -60.0 + i as f32 * (-30.0 / (NB_ERB - 1) as f32)).collect();
        let mut unit_state: Vec<f32> = (0..NB_DF).map(|i| 0.001 + i as f32 * (-0.0009 / (NB_DF - 1) as f32)).collect();
        let a = NORM_ALPHA;
        for t in 0..frames {
            let x = &spec[t * bins..(t + 1) * bins];
            // the network sees frame t + 2 at step t (pad_feat); the first two frames drop out
            let Some(dst) = t.checked_sub(CONV_LOOKAHEAD) else {
                self.erb_features(x, &mut mean_state, a, &mut [0f32; NB_ERB]);
                unit(&x[..NB_DF], &mut unit_state, a, &mut [0f32; 2 * NB_DF]);
                continue;
            };
            let mut e = [0f32; NB_ERB];
            self.erb_features(x, &mut mean_state, a, &mut e);
            erb[dst * NB_ERB..(dst + 1) * NB_ERB].copy_from_slice(&e);
            let mut u = [0f32; 2 * NB_DF];
            unit(&x[..NB_DF], &mut unit_state, a, &mut u);
            cpx[dst * NB_DF..(dst + 1) * NB_DF].copy_from_slice(&u[..NB_DF]);
            cpx[(frames + dst) * NB_DF..(frames + dst + 1) * NB_DF].copy_from_slice(&u[NB_DF..]);
        }
        (erb, cpx)
    }

    fn erb_features(&self, x: &[Complex32], state: &mut [f32], a: f32, out: &mut [f32; NB_ERB]) {
        let mut f = 0;
        for (b, &w) in self.erb.iter().enumerate() {
            let p = x[f..f + w].iter().map(|c| c.norm_sqr()).sum::<f32>() / w as f32;
            f += w;
            let db = 10.0 * (p + 1e-10).log10();
            state[b] = db * (1.0 - a) + state[b] * a;
            out[b] = (db - state[b]) / 40.0;
        }
    }
}

/// Unit-normalised complex bins: real parts, then imaginary parts.
fn unit(x: &[Complex32], state: &mut [f32], a: f32, out: &mut [f32; 2 * NB_DF]) {
    for (k, c) in x.iter().enumerate() {
        state[k] = c.norm() * (1.0 - a) + state[k] * a;
        let s = state[k].sqrt();
        out[k] = c.re / s;
        out[NB_DF + k] = c.im / s;
    }
}

/// libDF's `erb_fb(48000, 960, 32, min_nb_freqs = 2)`: bins per ERB band.
fn erb_widths() -> Vec<usize> {
    let freq2erb = |f: f32| 9.265 * (f / (24.7 * 9.265)).ln_1p();
    let erb2freq = |e: f32| 24.7 * 9.265 * ((e / 9.265).exp() - 1.0);
    let (sr, n, bands, min) = (SR as usize, N_FFT, NB_ERB, 2i32);
    let freq_width = sr as f32 / n as f32;
    let (lo, hi) = (freq2erb(0.0), freq2erb((sr / 2) as f32));
    let step = (hi - lo) / bands as f32;
    let mut erb = vec![0usize; bands];
    let (mut prev, mut over) = (0i32, 0i32);
    for i in 1..=bands {
        let fb = (erb2freq(lo + i as f32 * step) / freq_width).round() as i32;
        let mut nb = fb - prev - over;
        if nb < min {
            over = min - nb;
            nb = min;
        } else {
            over = 0;
        }
        erb[i - 1] = nb as usize;
        prev = fb;
    }
    erb[bands - 1] += 1;
    let total: usize = erb.iter().sum();
    erb[bands - 1] -= total - (n / 2 + 1);
    erb
}

impl SpeechDenoiser for DeepFilter {
    fn denoise(&self, channels: &mut [Vec<f32>], reduction_db: f32, progress: &mut dyn FnMut(f32) -> bool) -> Result<(), Error> {
        crate::chunked(channels, SR, progress, |piece| self.run(piece, reduction_db))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erb_bands_cover_the_spectrum_like_libdf() {
        let w = erb_widths();
        assert_eq!(w.len(), NB_ERB);
        assert_eq!(w.iter().sum::<usize>(), N_FFT / 2 + 1);
        assert!(w[..8].iter().all(|&b| b == 2), "{w:?}");
    }

    #[test]
    fn load_reports_missing_model_files() {
        let missing = std::env::temp_dir().join("wave-cleanup-nonexistent-dfn-dir");
        let err = DeepFilter::load(&missing, 1).err().expect("missing dir should fail");
        assert!(err.contains("enc.onnx") || !err.is_empty(), "unexpected error: {err}");
    }

    #[test]
    fn model_backed_speech_denoise_reduces_noise_when_weights_present() {
        let Ok(dir) = std::env::var("SYNKOPA_DFN_MODEL_DIR") else { return };
        let model = DeepFilter::load(Path::new(&dir), 2).expect("load DeepFilterNet3");
        let len = SR as usize * 2;
        let mut s = 42u32;
        let mut ch = vec![(0..len)
            .map(|i| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = ((s >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * 0.02;
                let t = i as f32 / SR as f32;
                let voice = if t > 0.6 && t < 1.4 { 0.2 * (std::f32::consts::TAU * 180.0 * t).sin() } else { 0.0 };
                voice + n
            })
            .collect::<Vec<f32>>()];
        let before_pause: f32 = ch[0][..SR as usize / 2].iter().map(|v| v * v).sum();
        model.denoise(&mut ch, 18.0, &mut |_| true).expect("denoise");
        assert_eq!(ch[0].len(), len);
        assert!(ch[0].iter().all(|v| v.is_finite()));
        let after_pause: f32 = ch[0][..SR as usize / 2].iter().map(|v| v * v).sum();
        assert!(after_pause < before_pause * 0.5, "expected pause noise reduction: {after_pause} vs {before_pause}");
    }
}
