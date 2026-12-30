//! macOS native MPEG-4 audio decoder (no extra registry crates or ffmpeg install).
//! AudioToolbox ExtAudioFile extracts audio even from an MP4 with an image/video track;
//! all reads are bounded chunks, only source PCM at its native rate, never a real-time callback.
use super::{DecodeError, DecodedAudio, CHANNELS};
use std::{
    ffi::c_void,
    mem::size_of,
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::{self, NonNull},
};
type Raw = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Format {
    rate: f64,
    id: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
#[repr(C)]
struct AudioBuffer {
    channels: u32,
    bytes: u32,
    data: Raw,
}
#[repr(C)]
struct AudioBufferList {
    count: u32,
    buffer: AudioBuffer,
}
const FMT: u32 = u32::from_be_bytes(*b"ffmt");
const CLIENT: u32 = u32::from_be_bytes(*b"cfmt");
const LENGTH: u32 = u32::from_be_bytes(*b"#frm");
const PCM: u32 = u32::from_be_bytes(*b"lpcm");
const FLOAT_PACKED_NATIVE: u32 = 1 | 8; // Native endian macOS (both supported architectures are LE).

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(allocator: Raw, bytes: *const u8, length: isize, is_dir: u8) -> Raw;
    fn CFRelease(value: Raw);
}
#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn ExtAudioFileOpenURL(url: Raw, out: *mut Raw) -> i32;
    fn ExtAudioFileDispose(file: Raw) -> i32;
    fn ExtAudioFileGetProperty(file: Raw, id: u32, size: *mut u32, value: Raw) -> i32;
    fn ExtAudioFileSetProperty(file: Raw, id: u32, size: u32, value: *const c_void) -> i32;
    fn ExtAudioFileRead(file: Raw, frames: *mut u32, buffers: *mut AudioBufferList) -> i32;
}
struct File(NonNull<c_void>);
impl Drop for File {
    fn drop(&mut self) {
        unsafe {
            ExtAudioFileDispose(self.0.as_ptr());
        }
    }
}
fn explain(code: i32) -> String {
    let b = code.to_be_bytes();
    if b.iter().all(|c| c.is_ascii_graphic() || *c == b' ') {
        format!("CoreAudio code '{}'", String::from_utf8_lossy(&b))
    } else {
        format!("CoreAudio code {code}")
    }
}
fn format_error(path: &Path, why: &str, code: i32) -> DecodeError {
    DecodeError::Format { path: path.to_path_buf(), reason: format!("{why}: {}", explain(code)) }
}
pub fn decode(path: &Path, max_frames_for: &impl Fn(f64) -> Option<usize>) -> Result<DecodedAudio, DecodeError> {
    let meta = std::fs::metadata(path).map_err(|source| DecodeError::Open { path: path.to_path_buf(), source })?;
    if !meta.is_file() {
        return Err(DecodeError::Format { path: path.to_path_buf(), reason: "not a regular file".into() });
    }
    let bytes = path.as_os_str().as_bytes();
    let len = isize::try_from(bytes.len()).map_err(|_| DecodeError::Format { path: path.to_path_buf(), reason: "path too long".into() })?;
    let url = unsafe { CFURLCreateFromFileSystemRepresentation(ptr::null_mut(), bytes.as_ptr(), len, 0) };
    let Some(url) = NonNull::new(url) else {
        return Err(DecodeError::Format { path: path.to_path_buf(), reason: "could not make a local file URL".into() });
    };
    let mut raw: Raw = ptr::null_mut();
    let code = unsafe {
        let c = ExtAudioFileOpenURL(url.as_ptr(), &mut raw);
        CFRelease(url.as_ptr());
        c
    };
    if code != 0 {
        return Err(format_error(path, "could not find a supported audio track", code));
    }
    let file = File(NonNull::new(raw).ok_or_else(|| DecodeError::NoTrack { path: path.to_path_buf() })?);
    let mut src = Format::default();
    let mut size = size_of::<Format>() as u32;
    let code = unsafe { ExtAudioFileGetProperty(file.0.as_ptr(), FMT, &mut size, (&mut src as *mut Format).cast()) };
    if code != 0 || size != size_of::<Format>() as u32 {
        return Err(format_error(path, "could not read the audio track format", code));
    }
    if !src.rate.is_finite() || src.rate <= 0.0 || src.rate > u32::MAX as f64 {
        return Err(DecodeError::BadRate { path: path.to_path_buf(), rate: src.rate as u32 });
    }
    if src.channels == 0 {
        return Err(DecodeError::NoTrack { path: path.to_path_buf() });
    }
    if src.channels > 256 {
        return Err(DecodeError::Format { path: path.to_path_buf(), reason: "unsupported channel count".into() });
    }
    let stride = src.channels * 4;
    let fmt = Format {
        rate: src.rate,
        id: PCM,
        flags: FLOAT_PACKED_NATIVE,
        bytes_per_packet: stride,
        frames_per_packet: 1,
        bytes_per_frame: stride,
        channels: src.channels,
        bits: 32,
        reserved: 0,
    };
    let code = unsafe { ExtAudioFileSetProperty(file.0.as_ptr(), CLIENT, size_of::<Format>() as u32, (&fmt as *const Format).cast()) };
    if code != 0 {
        return Err(format_error(path, "could not decode audio to native float PCM", code));
    }
    let mut stated = 0i64;
    let mut size = size_of::<i64>() as u32;
    let length = unsafe { ExtAudioFileGetProperty(file.0.as_ptr(), LENGTH, &mut size, (&mut stated as *mut i64).cast()) };
    let total = (length == 0 && size == size_of::<i64>() as u32 && stated >= 0).then_some(stated as u64);
    let cap = max_frames_for(src.rate);
    let mut content = Vec::new();
    let nchan = src.channels as usize;
    let mut buffer = vec![0f32; 4096 * nchan];
    let mut truncated = false;
    loop {
        let already = content.len() / CHANNELS;
        let want = cap.map_or(4096, |c| c.saturating_sub(already).saturating_add(1).min(4096));
        let mut frames = want as u32;
        let mut list = AudioBufferList {
            count: 1,
            buffer: AudioBuffer { channels: src.channels, bytes: frames * stride, data: buffer.as_mut_ptr().cast() },
        };
        let code = unsafe { ExtAudioFileRead(file.0.as_ptr(), &mut frames, &mut list) };
        if code != 0 {
            return Err(DecodeError::Decode { path: path.to_path_buf(), reason: explain(code) });
        }
        if frames == 0 {
            break;
        }
        if frames > want as u32 || list.count != 1 || list.buffer.channels != src.channels || list.buffer.bytes < frames * stride {
            return Err(DecodeError::Decode { path: path.to_path_buf(), reason: "invalid PCM buffer layout".into() });
        }
        let keep = cap.map_or(frames as usize, |c| c.saturating_sub(already).min(frames as usize));
        for frame in buffer[..keep * nchan].chunks_exact(nchan) {
            content.push(frame[0]);
            content.push(if nchan == 1 { frame[0] } else { frame[1] });
        }
        if keep < frames as usize {
            truncated = true;
            break;
        }
    }
    if content.is_empty() {
        return Err(DecodeError::Empty { path: path.to_path_buf() });
    }
    let frames = content.len() / CHANNELS;
    Ok(DecodedAudio {
        data: content,
        frames,
        sample_rate: src.rate,
        truncated,
        total_frames: if truncated { total } else { Some(frames as u64) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_aac_import_keeps_rate_duration_mono_and_frame_cap() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sine997.mp4");
        let whole = crate::decode_stereo(&path, |_| None).unwrap();
        assert_eq!(whole.sample_rate, 44_100.0);
        assert_eq!(whole.frames, 8820);
        assert_eq!(whole.total_frames, Some(8820));
        assert!(!whole.truncated);
        assert!(whole.data.iter().all(|s| s.is_finite()));
        assert!(whole.data.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
        assert!(whole.data.iter().any(|s| s.abs() > 0.1));
        let cap = crate::decode_stereo(&path, |_| Some(4097)).unwrap();
        assert!(cap.truncated);
        assert_eq!(cap.frames, 4097);
        // Independent Apple AAC decoder invocations can vary by a few f32 ULPs.
        // Keep the exact frame count and sample alignment gate, while bounding the
        // maximum numerical difference at -120 dBFS (1e-6 full scale).
        let prefix = &whole.data[..4097 * CHANNELS];
        assert_eq!(cap.data.len(), prefix.len());
        let max_diff = cap.data.iter().zip(prefix).map(|(a, b)| (*a - *b).abs()).fold(0.0_f32, f32::max);
        assert!(cap.data.iter().all(|s| s.is_finite()));
        assert!(max_diff <= 1e-6, "AAC prefix sample error {max_diff} exceeds -120 dBFS");
        assert!(crate::AUDIO_EXTENSIONS.contains(&"mp4") && crate::AUDIO_EXTENSIONS.contains(&"m4a"));
    }
}
