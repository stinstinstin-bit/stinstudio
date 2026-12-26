//! Stream mode and Purge for Chop Multi (chop.md §5, §4 "Stream big libraries from disk" and
//! "Purge unused samples").
//!
//! **Stream.** A streamed recording keeps only its head in RAM: the first [`HEAD_FRAMES`] frames
//! after every zone's start offset, and every loop whole (a loop never reads from disk). The
//! rest is read from a [`FrameSource`] (the recording's 16-bit stream file, [`StreamFile`]) by a
//! worker thread into a lock-free ring per voice slot of the multisample voice pool, ahead of
//! the voice's read point. Past its head a voice only ever reads forward (loops live in the head),
//! so a ring is a sliding window: the voice publishes the oldest frame it may still read, the
//! worker fills up to [`RING_FRAMES`] past it and publishes how far it filled. The audio thread
//! never touches a file, a lock or the allocator: it binds a ring when a note starts (a few
//! atomic stores) and reads cells. A frame that has not arrived plays silence for that voice and
//! counts one underrun ([`Stats::underruns`], shown on Chop's Multi page); the worker then
//! catches up at the voice's position, so a slow disk drops out, it never stalls.
//!
//! Offline (a bounce) there is no worker: the rendering thread fills a ring itself when it
//! needs frames, so a bounce never drops out, however fast it runs.
//!
//! Both paths read the same 16-bit values an in-RAM [`Pcm`] holds ([`Pcm::from_audio`]'s
//! quantisation, written by [`StreamFile::write`]), through the same cubic taps, so streamed
//! playback is bit-identical to in-RAM playback whenever no underrun happens.
//!
//! **Purge.** A purged recording holds nothing at all ([`Pcm::purged`]): the map keeps every
//! zone (so zone numbers, round robins and keyswitches stay as they are) but only the
//! recordings the song's notes can reach are loaded ([`super::multi::Plan::keep`]). A note
//! that reaches a purged recording plays nothing and asks for its key ([`Stats::take_wanted`]);
//! the studio then loads what that key needs and swaps the map in, as Kontakt's purge does.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI16, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::keys::{KeysBank, Pcm, Zone};
use crate::sources::Audio;

/// Frames kept in RAM after each zone's start (chop.md §5: "the first 64k frames of each zone").
pub const HEAD_FRAMES: usize = 1 << 16;
/// Frames of one voice's ring (0.34 s at 48 kHz: hundreds of worker passes of headroom).
pub const RING_FRAMES: usize = 1 << 14;
/// One ring per voice slot of the multisample voice pool.
pub const RINGS: usize = crate::synth::MAX_VOICES;
/// Stream mode Auto streams a map whose recordings come to more than this as 16-bit PCM
/// (chop.md §12: "Stream mode by default for imported libraries over 500 MB").
pub const AUTO_BYTES: u64 = 500 << 20;
/// Most frames the worker reads in one go.
const CHUNK: usize = 4096;
/// The worker's nap when no ring needs filling.
const IDLE: Duration = Duration::from_millis(1);
/// Ring generations are 24 bits, packed above a 40-bit frame number.
const GEN_MASK: u32 = 0x00FF_FFFF;
const FRAME_BITS: u32 = 40;
const NO_SAMPLE: u32 = u32::MAX;
/// How far a voice reads past its last told mark before it tells the worker again.
const ADVANCE: u64 = 256;

/// Bytes one voice's ring takes (made the first time a voice of the map streams on that slot).
pub const RING_BYTES: u64 = (RING_FRAMES * 2 * 2) as u64;
/// A recording streams only when it is at least this much longer than its head (a ring's worth:
/// streaming less would hold more than it saves).
pub const MIN_STREAMED: usize = RING_FRAMES;

/// Where a recording's 16-bit frames are read from: a stream file, or (tests) a generated or
/// slowed reader. Interleaved, `channels()` values a frame (1 or 2).
pub trait FrameSource: Send + Sync {
    fn frames(&self) -> usize;
    fn sr(&self) -> u32;
    fn channels(&self) -> u16;
    /// Reads `out.len() / channels()` frames from frame `at` into `out`; returns the frames
    /// read (fewer at the end of the recording). Must not allocate.
    fn read(&self, at: usize, out: &mut [i16]) -> io::Result<usize>;
}

/// The 16-bit value an in-RAM [`Pcm`] holds for `x` (its quantisation, exactly).
#[inline]
pub fn quantize(x: f32) -> i16 {
    (x * 32767.0).round().clamp(-32768.0, 32767.0) as i16
}

// ------------------------------------------------------------------ stream files

const MAGIC: &[u8; 8] = b"STINPCM1";
const HEADER: u64 = 32;

/// A recording as raw interleaved 16-bit little-endian frames on disk, behind a 32-byte header
/// (magic, rate, channels, frames, the key it was made for). Read with positioned reads, so the
/// worker and an offline render can share it without a lock.
pub struct StreamFile {
    file: std::fs::File,
    path: PathBuf,
    frames: usize,
    sr: u32,
    channels: u16,
}

#[cfg(unix)]
fn pread(f: &std::fs::File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, buf, at)
}

#[cfg(windows)]
fn pread(f: &std::fs::File, buf: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, buf, at)
}

fn pread_exact(f: &std::fs::File, mut buf: &mut [u8], mut at: u64) -> io::Result<usize> {
    let mut done = 0;
    while !buf.is_empty() {
        match pread(f, buf, at) {
            Ok(0) => break,
            Ok(n) => {
                done += n;
                at += n as u64;
                buf = &mut buf[n..];
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

impl StreamFile {
    /// Writes `a` as a stream file at `path` (through a temporary file, so a crash never leaves
    /// a half file under the real name). Mono recordings are stored once, as [`Pcm`] holds them.
    pub fn write(path: &Path, a: &Audio, key: u64) -> io::Result<StreamFile> {
        use std::io::Write;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let ch: u16 = if a.channels == 1 { 1 } else { 2 };
        // a name of its own: two writers of one file (two sources of one recording) never mix
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let tmp = path.with_extension(format!("tmp{}-{}", std::process::id(), WRITES.fetch_add(1, Ordering::Relaxed)));
        {
            let mut w = io::BufWriter::with_capacity(1 << 16, std::fs::File::create(&tmp)?);
            w.write_all(MAGIC)?;
            w.write_all(&a.sr.to_le_bytes())?;
            w.write_all(&ch.to_le_bytes())?;
            w.write_all(&0u16.to_le_bytes())?;
            w.write_all(&(a.frames as u64).to_le_bytes())?;
            w.write_all(&key.to_le_bytes())?;
            let mut buf = Vec::with_capacity(8192);
            for f in a.content().as_chunks::<2>().0 {
                buf.extend_from_slice(&quantize(f[0]).to_le_bytes());
                if ch == 2 {
                    buf.extend_from_slice(&quantize(f[1]).to_le_bytes());
                }
                if buf.len() >= 8000 {
                    w.write_all(&buf)?;
                    buf.clear();
                }
            }
            w.write_all(&buf)?;
            w.flush()?;
            w.get_ref().sync_all()?;
        }
        std::fs::rename(&tmp, path)?;
        Self::open(path, Some(key)).ok_or_else(|| io::Error::other("the stream file did not read back"))
    }

    /// Opens a stream file; `None` when it is missing, damaged, or made for another `key`.
    pub fn open(path: &Path, key: Option<u64>) -> Option<StreamFile> {
        let file = std::fs::File::open(path).ok()?;
        let mut h = [0u8; HEADER as usize];
        if pread_exact(&file, &mut h, 0).ok()? != h.len() || &h[..8] != MAGIC {
            return None;
        }
        let sr = u32::from_le_bytes(h[8..12].try_into().ok()?);
        let channels = u16::from_le_bytes(h[12..14].try_into().ok()?);
        let frames = u64::from_le_bytes(h[16..24].try_into().ok()?);
        let k = u64::from_le_bytes(h[24..32].try_into().ok()?);
        let len = file.metadata().ok()?.len();
        if !(1..=2).contains(&channels) || sr == 0 || key.is_some_and(|key| key != k) || len != HEADER + frames * channels as u64 * 2 {
            return None;
        }
        Some(StreamFile { file, path: path.to_path_buf(), frames: frames as usize, sr, channels })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Bytes of 16-bit frames on disk.
    pub fn bytes(&self) -> u64 {
        self.frames as u64 * self.channels as u64 * 2
    }

    /// The whole recording as [`Audio`] (for a source the rest of the studio needs again).
    pub fn to_audio(&self) -> io::Result<Audio> {
        let ch = self.channels as usize;
        let mut out = Vec::with_capacity(self.frames * 2);
        let mut buf = vec![0i16; CHUNK * ch];
        let mut at = 0;
        while at < self.frames {
            let n = self.read(at, &mut buf)?;
            if n == 0 {
                return Err(io::Error::other("the stream file is shorter than its header says"));
            }
            for f in buf[..n * ch].chunks_exact(ch) {
                let l = f[0] as f32 / 32767.0;
                let r = f[ch - 1] as f32 / 32767.0;
                out.push(l);
                out.push(r);
            }
            at += n;
        }
        Ok(Audio::from_stereo(out, self.sr, self.channels))
    }
}

impl StreamFile {
    /// The frames `[a, e)` as f32 pairs (what [`Self::to_audio`] gives), `f` called per frame.
    fn each(&self, a: usize, e: usize, mut f: impl FnMut(usize, f32, f32)) {
        let ch = self.channels as usize;
        let mut buf = [0i16; CHUNK * 2];
        let mut at = a;
        while at < e {
            let n = (e - at).min(CHUNK);
            let got = self.read(at, &mut buf[..n * ch]).unwrap_or(0);
            if got == 0 {
                return;
            }
            for (i, fr) in buf[..got * ch].chunks_exact(ch).enumerate() {
                f(at + i, fr[0] as f32 / 32767.0, fr[ch - 1] as f32 / 32767.0);
            }
            at += got;
        }
    }

    /// [min,max] pairs at 100 per second, as `Audio::peaks` holds them, read from the file (a
    /// held source's overview without decoding it).
    pub fn peaks(&self) -> Vec<f32> {
        let per = ((self.sr as f64 / crate::sources::PEAK_RATE) as usize).max(1);
        let bins = self.frames.div_ceil(per);
        let mut out = vec![0f32; bins * 2];
        self.each(0, self.frames, |i, l, r| {
            let b = i / per * 2;
            out[b] = out[b].min(l).min(r);
            out[b + 1] = out[b + 1].max(l).max(r);
        });
        out
    }

    /// `Audio::wave_tile` of the recording, read from the file (only the frames the tile covers).
    pub fn wave_tile(&self, level: u32, tile: usize) -> Vec<f32> {
        let level = level.min(crate::sources::MAX_WAVE_LEVEL);
        let per = ((self.sr as f64 / crate::sources::PEAK_RATE) as usize).max(1);
        let first = tile.saturating_mul(crate::sources::WAVE_TILE);
        let mut cols = vec![];
        for g in first..first.saturating_add(crate::sources::WAVE_TILE) {
            let a = g.saturating_mul(per) >> level;
            if a >= self.frames {
                break;
            }
            let e = (g.saturating_add(1).saturating_mul(per) >> level).max(a + 1).min(self.frames);
            cols.push((a, e));
        }
        let mut out = vec![0f32; cols.len() * 2];
        let (Some(&(a, _)), Some(&(_, e))) = (cols.first(), cols.last()) else { return out };
        let mut k = 0;
        self.each(a, e, |i, l, r| {
            while k + 1 < cols.len() && i >= cols[k].1 {
                k += 1;
            }
            // a column narrower than a frame repeats it: every column the frame lies in
            let mut j = k;
            while j < cols.len() && cols[j].0 <= i && i < cols[j].1 {
                out[j * 2] = out[j * 2].min(l).min(r);
                out[j * 2 + 1] = out[j * 2 + 1].max(l).max(r);
                j += 1;
            }
        });
        out
    }
}

impl FrameSource for StreamFile {
    fn frames(&self) -> usize {
        self.frames
    }

    fn sr(&self) -> u32 {
        self.sr
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn read(&self, at: usize, out: &mut [i16]) -> io::Result<usize> {
        let ch = self.channels as usize;
        let want = (out.len() / ch).min(self.frames.saturating_sub(at));
        let mut buf = [0u8; 8192];
        let mut done = 0; // frames
        while done < want {
            let n = (want - done).min(buf.len() / (2 * ch));
            let bytes = n * ch * 2;
            let off = HEADER + ((at + done) * ch * 2) as u64;
            let got = pread_exact(&self.file, &mut buf[..bytes], off)? / (2 * ch);
            for (i, s) in buf[..got * ch * 2].as_chunks::<2>().0.iter().enumerate() {
                out[done * ch + i] = i16::from_le_bytes(*s);
            }
            done += got;
            if got < n {
                break;
            }
        }
        Ok(done)
    }
}

/// Folder the stream files live in: `WAVE_STREAM_CACHE` when set (tests), else the user's cache
/// folder (`~/Library/Caches/StinStudio/stream` on a Mac), else the temporary folder.
pub fn cache_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WAVE_STREAM_CACHE") {
        return PathBuf::from(d);
    }
    #[cfg(target_os = "macos")]
    if let Some(h) = std::env::var_os("HOME") {
        return PathBuf::from(h).join("Library/Caches/StinStudio/stream");
    }
    std::env::temp_dir().join("stinstudio-stream")
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0100_0000_01b3);
    }
}

/// The key a recording file's stream file is made for: its path, length and change time, so an
/// edited or replaced file makes a new one. `None` for a path that is not a file.
pub fn file_key(path: &Path) -> Option<u64> {
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    fnv(&mut h, path.to_string_lossy().as_bytes());
    fnv(&mut h, &m.len().to_le_bytes());
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    fnv(&mut h, &t.to_le_bytes());
    Some(h)
}

/// The stream file for key `key` in [`cache_dir`].
pub fn cache_path(key: u64) -> PathBuf {
    cache_dir().join(format!("{key:016x}.pcm"))
}

/// The stream file of recording `path`, made from its decoded audio (`decode`, called only when
/// no valid file exists yet). `None` for a path that is not a file.
pub fn for_file(path: &Path, decode: impl FnOnce() -> Result<Arc<Audio>, String>) -> Option<Result<StreamFile, String>> {
    let key = file_key(path)?;
    let at = cache_path(key);
    if let Some(f) = StreamFile::open(&at, Some(key)) {
        touch(&at);
        return Some(Ok(f));
    }
    Some(decode().and_then(|a| StreamFile::write(&at, &a, key).map_err(|e| format!("{}: {e}", at.display()))))
}

/// Marks a stream file as used now (the cache prune keeps it).
fn touch(path: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new().append(true).open(path) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

/// Removes stream files no project used for `max_age` (they are made again when needed).
pub fn prune_cache(max_age: Duration) {
    let Ok(dir) = std::fs::read_dir(cache_dir()) else { return };
    let now = std::time::SystemTime::now();
    for e in dir.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "pcm") {
            continue;
        }
        let old =
            e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age > max_age);
        if old {
            let _ = std::fs::remove_file(p);
        }
    }
}

// ------------------------------------------------------------------ in-RAM parts

impl Pcm {
    /// The whole recording in RAM, read from `src` (the values [`Pcm::from_audio`] gives).
    pub fn read_whole(src: &dyn FrameSource) -> io::Result<Pcm> {
        Self::read_prefix(src, src.frames())
    }

    /// The first `resident` frames in RAM (and the two after them, for the interpolation taps);
    /// the rest streams. `resident` = every frame: the whole recording.
    pub fn read_prefix(src: &dyn FrameSource, resident: usize) -> io::Result<Pcm> {
        let frames = src.frames();
        let ch = src.channels().clamp(1, 2) as usize;
        let whole = resident + 2 >= frames;
        let held = if whole { frames } else { resident + 2 };
        // one frame of lead pad; two of trail pad when the whole recording is held
        let mut data = vec![0i16; (held + 1 + if whole { 2 } else { 0 }) * ch];
        let mut at = 0;
        while at < held {
            let end = (at + CHUNK).min(held);
            let n = src.read(at, &mut data[(at + 1) * ch..(end + 1) * ch])?;
            if n == 0 {
                return Err(io::Error::other("the recording is shorter than it says"));
            }
            at += n;
        }
        Ok(Pcm::from_parts(data.into_boxed_slice(), frames, if whole { frames } else { resident }, src.sr(), ch as u16))
    }

    /// A purged recording: its length (zones keep their offsets and ends), no frames.
    pub fn purged(frames: usize, sr: u32, channels: u16) -> Pcm {
        let mut p = Pcm::from_parts(Box::new([]), frames, 0, sr, channels.clamp(1, 2));
        p.purged = true;
        p
    }

    /// Frames held in RAM (the rest streams).
    pub fn resident(&self) -> usize {
        self.resident
    }

    pub fn is_purged(&self) -> bool {
        self.purged
    }

    /// Bytes the whole recording takes as 16-bit PCM (in RAM or on disk).
    pub fn full_bytes(&self) -> u64 {
        self.frames as u64 * self.channels as u64 * 2
    }
}

// ------------------------------------------------------------------ figures

/// What a map holds and how its streaming goes: figures fixed when the map is built, the
/// underrun count and the keys purged recordings were asked for since the last look.
#[derive(Debug, Default)]
pub struct Stats {
    /// Bytes in RAM: the recordings' heads and whole recordings ([`Stats::ram_now`] adds the rings).
    pub ram: u64,
    /// Bytes streamed from disk (the recordings' parts past their heads).
    pub disk: u64,
    /// Bytes every recording of the map takes whole (what Stream Off and no Purge would hold).
    pub full: u64,
    pub samples: u32,
    pub streamed: u32,
    pub purged: u32,
    pub zones: u32,
    /// A voice reached frames the disk had not delivered (each time it starts going silent).
    pub underruns: AtomicU64,
    /// Rings made so far (one per voice slot a streaming voice has played on).
    pub rings: AtomicU64,
    pub(crate) want: [AtomicU64; 2],
}

impl Stats {
    /// A note reached a purged recording on `key`.
    #[inline]
    fn want(&self, key: u8) {
        let k = key as usize & 127;
        self.want[k / 64].fetch_or(1 << (k % 64), Ordering::Relaxed);
    }

    /// The keys purged recordings were asked for since the last call (bit `k` of word `k / 64`).
    pub fn take_wanted(&self) -> [u64; 2] {
        [self.want[0].swap(0, Ordering::Relaxed), self.want[1].swap(0, Ordering::Relaxed)]
    }

    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    /// Bytes in RAM now: [`Stats::ram`] and the rings made so far.
    pub fn ram_now(&self) -> u64 {
        self.ram + self.rings.load(Ordering::Relaxed) * RING_BYTES
    }
}

// ------------------------------------------------------------------ rings and the worker

#[inline]
fn pack(gen: u32, frame: u64) -> u64 {
    ((gen & GEN_MASK) as u64) << FRAME_BITS | (frame & ((1 << FRAME_BITS) - 1))
}

#[inline]
fn unpack(x: u64) -> (u32, u64) {
    ((x >> FRAME_BITS) as u32, x & ((1 << FRAME_BITS) - 1))
}

/// One voice slot's window on its recording. The voice side writes `gen`, `sample`, `start`
/// and `lo`; the filling side makes the cells (the first time it fills the ring, so only slots
/// that stream hold memory), writes them and `hi` (its generation and filled end).
struct Ring {
    cells: std::sync::OnceLock<Box<[AtomicI16]>>,
    gen: AtomicU32,
    sample: AtomicU32,
    start: AtomicU64,
    lo: AtomicU64,
    hi: AtomicU64,
    /// The voice side's copy of `hi` as it last saw it ready (saves a look each sample).
    seen: AtomicU64,
    starving: AtomicBool,
}

impl Ring {
    fn new() -> Ring {
        Ring {
            cells: std::sync::OnceLock::new(),
            gen: AtomicU32::new(0),
            sample: AtomicU32::new(NO_SAMPLE),
            start: AtomicU64::new(0),
            lo: AtomicU64::new(0),
            hi: AtomicU64::new(0),
            seen: AtomicU64::new(0),
            starving: AtomicBool::new(false),
        }
    }
}

/// The filling side's place in one ring.
#[derive(Clone, Copy)]
struct Cursor {
    gen: u32,
    sample: u32,
    next: u64,
}

const IDLE_CURSOR: Cursor = Cursor { gen: u32::MAX, sample: NO_SAMPLE, next: 0 };

struct Shared {
    rings: Box<[Ring]>,
    /// Per recording of the map: where its streamed part comes from (`None`: held whole).
    files: Box<[Option<Arc<dyn FrameSource>>]>,
    /// Per recording: the first frame read from disk (the head holds every frame before it).
    start: Box<[u64]>,
    stop: AtomicBool,
    stats: Arc<Stats>,
}

/// Fills ring `i` a chunk further; false when there is nothing to do.
fn fill(sh: &Shared, i: usize, c: &mut Cursor, buf: &mut [i16]) -> bool {
    let r = &sh.rings[i];
    let g = r.gen.load(Ordering::Acquire) & GEN_MASK;
    if g != c.gen {
        c.gen = g;
        c.sample = r.sample.load(Ordering::Relaxed);
        c.next = r.start.load(Ordering::Relaxed);
        r.hi.store(pack(g, c.next), Ordering::Release);
    }
    let Some(src) = sh.files.get(c.sample as usize).and_then(|f| f.as_deref()) else { return false };
    let lo = r.lo.load(Ordering::Acquire);
    if lo > c.next {
        // the voice ran past what had arrived (an underrun): catch up where it is
        c.next = lo;
        r.hi.store(pack(g, c.next), Ordering::Release);
    }
    let end = src.frames() as u64;
    let room = (lo + RING_FRAMES as u64).saturating_sub(c.next);
    let wrap = RING_FRAMES as u64 - c.next % RING_FRAMES as u64;
    let n = room.min(wrap).min(CHUNK as u64).min(end.saturating_sub(c.next)) as usize;
    if n == 0 {
        return false;
    }
    let ch = src.channels().clamp(1, 2) as usize;
    let got = match src.read(c.next as usize, &mut buf[..n * ch]) {
        Ok(g) => g.min(n),
        Err(_) => 0,
    };
    if got == 0 {
        // a read error: the voice underruns (counted) rather than waits
        return false;
    }
    let cells = r.cells.get_or_init(|| {
        sh.stats.rings.fetch_add(1, Ordering::Relaxed);
        (0..RING_FRAMES * 2).map(|_| AtomicI16::new(0)).collect()
    });
    let base = (c.next % RING_FRAMES as u64) as usize * 2;
    for f in 0..got {
        cells[base + f * 2].store(buf[f * ch], Ordering::Relaxed);
        cells[base + f * 2 + 1].store(buf[f * ch + ch - 1], Ordering::Relaxed);
    }
    c.next += got as u64;
    r.hi.store(pack(g, c.next), Ordering::Release);
    true
}

fn worker(sh: Arc<Shared>) {
    let mut cur = vec![IDLE_CURSOR; sh.rings.len()];
    let mut buf = vec![0i16; CHUNK * 2];
    while !sh.stop.load(Ordering::Acquire) {
        let mut busy = false;
        for (i, c) in cur.iter_mut().enumerate() {
            busy |= fill(&sh, i, c, &mut buf);
        }
        if !busy {
            std::thread::sleep(IDLE);
        }
    }
}

/// A map's streaming: the rings, and either the worker thread (live) or the cursors the
/// rendering thread fills with (offline). Dropping it (off the audio thread, as banks retire)
/// stops the worker.
pub struct Streamer {
    sh: Arc<Shared>,
    offline: Option<Mutex<(Vec<Cursor>, Vec<i16>)>>,
}

impl Drop for Streamer {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
    }
}

impl Streamer {
    /// Streaming for the recordings `files` names (`start`: each one's first frame from disk).
    /// `offline`: no worker; the rendering thread reads what it needs (a bounce).
    pub fn new(files: Vec<Option<Arc<dyn FrameSource>>>, start: Vec<u64>, stats: Arc<Stats>, offline: bool) -> Result<Streamer, String> {
        let sh = Arc::new(Shared {
            rings: (0..RINGS).map(|_| Ring::new()).collect(),
            files: files.into_boxed_slice(),
            start: start.into_boxed_slice(),
            stop: AtomicBool::new(false),
            stats,
        });
        let offline = if offline {
            Some(Mutex::new((vec![IDLE_CURSOR; RINGS], vec![0i16; CHUNK * 2])))
        } else {
            let w = sh.clone();
            std::thread::Builder::new().name("chop-stream".into()).spawn(move || worker(w)).map_err(|e| format!("stream worker: {e}"))?;
            None
        };
        Ok(Streamer { sh, offline })
    }

    /// Points ring `slot` at recording `s` from frame `from` (a few atomic stores; audio thread).
    #[inline]
    fn bind_at(&self, slot: usize, s: u32, from: u64) {
        let r = &self.sh.rings[slot];
        r.sample.store(s, Ordering::Relaxed);
        r.start.store(from, Ordering::Relaxed);
        r.lo.store(from, Ordering::Relaxed);
        r.seen.store(0, Ordering::Relaxed);
        r.starving.store(false, Ordering::Relaxed);
        r.gen.store(r.gen.load(Ordering::Relaxed).wrapping_add(1) & GEN_MASK, Ordering::Release);
    }

    /// A note of recording `s` starts on voice slot `slot`: its ring starts filling past the head.
    #[inline]
    pub fn bind(&self, slot: usize, s: u32) {
        if slot < self.sh.rings.len() && self.sh.files.get(s as usize).is_some_and(|f| f.is_some()) {
            self.bind_at(slot, s, self.sh.start[s as usize]);
        }
    }

    /// Frame `pos` of recording `s` (at or past its head), cubic-interpolated as [`Pcm::sample`]
    /// interpolates. Silence (and one counted underrun) when the frames have not arrived.
    #[inline]
    pub fn read(&self, slot: usize, s: u32, p: &Pcm, pos: f64) -> (f32, f32) {
        let Some(r) = self.sh.rings.get(slot) else { return (0.0, 0.0) };
        let Some(&start) = self.sh.start.get(s as usize) else { return (0.0, 0.0) };
        let i = pos as usize;
        let frames = p.frames as u64;
        let first = (i as u64).saturating_sub(1).max(start);
        if r.sample.load(Ordering::Relaxed) != s {
            // a voice that started on another map (the map was swapped in under it): bind here
            self.bind_at(slot, s, first);
        }
        let need = ((i + 3) as u64).min(frames);
        // what this voice already saw arrive needs no new look at the filling side's mark (`seen`
        // is the voice side's own: a bind clears it, so a mark in it is this binding's)
        let seen = r.seen.load(Ordering::Relaxed);
        if seen == 0 || unpack(seen).1 < need {
            let gen = r.gen.load(Ordering::Relaxed) & GEN_MASK;
            let ready = |r: &Ring| {
                let h = r.hi.load(Ordering::Acquire);
                let (g, hi) = unpack(h);
                let ok = g == gen && hi >= need;
                if ok {
                    r.seen.store(h, Ordering::Relaxed);
                }
                ok
            };
            if !ready(r) {
                if let Some(m) = &self.offline {
                    // offline: fill it now (a bounce never drops out)
                    if let Ok(mut g) = m.lock() {
                        let (cur, buf) = &mut *g;
                        while !ready(r) && fill(&self.sh, slot, &mut cur[slot], buf) {}
                    }
                }
                if !ready(r) {
                    if !r.starving.swap(true, Ordering::Relaxed) {
                        self.sh.stats.underruns.fetch_add(1, Ordering::Relaxed);
                    }
                    self.advance(r, first, true);
                    return (0.0, 0.0);
                }
            }
            if r.starving.load(Ordering::Relaxed) {
                r.starving.store(false, Ordering::Relaxed);
            }
        }
        // filled frames: the filling side made the cells before it published them
        let Some(cells) = r.cells.get() else { return (0.0, 0.0) };
        let ch = p.channels as usize;
        let x = (pos - i as f64) as f32;
        const S: f32 = 1.0 / 32768.0;
        const M: usize = RING_FRAMES - 1;
        let out = if i as u64 > start && need == (i + 3) as u64 {
            // all four taps in the ring (the usual case)
            let b = i - 1;
            let (f0, f1, f2, f3) = ((b & M) * 2, ((b + 1) & M) * 2, ((b + 2) & M) * 2, ((b + 3) & M) * 2);
            let at = |k: usize| cells[k].load(Ordering::Relaxed) as f32 * S;
            let l = wave_audio_file::cubic([at(f0), at(f1), at(f2), at(f3)], x);
            (l, if ch == 2 { wave_audio_file::cubic([at(f0 + 1), at(f1 + 1), at(f2 + 1), at(f3 + 1)], x) } else { l })
        } else {
            // near the head's end (taps in RAM) or the recording's end (taps past it are 0)
            let tap = |k: usize, c: usize| {
                let f = i - 1 + k;
                let v = if (f as u64) < start {
                    p.data[(f + 1) * ch + c]
                } else if f as u64 >= frames {
                    0
                } else {
                    cells[(f & M) * 2 + c].load(Ordering::Relaxed)
                };
                v as f32 * S
            };
            let side = |c: usize| wave_audio_file::cubic([tap(0, c), tap(1, c), tap(2, c), tap(3, c)], x);
            let l = side(0);
            (l, if ch == 2 { side(1) } else { l })
        };
        self.advance(r, first, false);
        out
    }

    /// [`Self::read`] read with Eco (linear, `q` 0) or Best (8-point sinc, `q` 2): the same ring,
    /// with the taps those need (the sinc's three frames back and four ahead). Audio thread.
    pub fn read_taps(&self, slot: usize, s: u32, p: &Pcm, pos: f64, q: u8) -> (f32, f32) {
        let Some(r) = self.sh.rings.get(slot) else { return (0.0, 0.0) };
        let Some(&start) = self.sh.start.get(s as usize) else { return (0.0, 0.0) };
        let i = pos as usize;
        let frames = p.frames as u64;
        let (lead, trail) = if q == crate::keys_chop::Q_ECO { (0usize, 2usize) } else { (3, 5) };
        let first = (i as u64).saturating_sub(lead as u64).max(start);
        if r.sample.load(Ordering::Relaxed) != s {
            self.bind_at(slot, s, first);
        }
        let need = ((i + trail) as u64).min(frames);
        let gen = r.gen.load(Ordering::Relaxed) & GEN_MASK;
        let ready = |r: &Ring| {
            let (g, hi) = unpack(r.hi.load(Ordering::Acquire));
            g == gen && hi >= need
        };
        if !ready(r) {
            if let Some(m) = &self.offline {
                if let Ok(mut g) = m.lock() {
                    let (cur, buf) = &mut *g;
                    while !ready(r) && fill(&self.sh, slot, &mut cur[slot], buf) {}
                }
            }
            if !ready(r) {
                if !r.starving.swap(true, Ordering::Relaxed) {
                    self.sh.stats.underruns.fetch_add(1, Ordering::Relaxed);
                }
                self.advance(r, first, true);
                return (0.0, 0.0);
            }
        }
        if r.starving.load(Ordering::Relaxed) {
            r.starving.store(false, Ordering::Relaxed);
        }
        let Some(cells) = r.cells.get() else { return (0.0, 0.0) };
        let ch = p.channels as usize;
        const S: f32 = 1.0 / 32768.0;
        const M: usize = RING_FRAMES - 1;
        let tap = |f: i64, c: usize| -> f32 {
            if f < 0 || f as u64 >= frames {
                return 0.0;
            }
            let f = f as usize;
            let v = if (f as u64) < start {
                p.data.get((f + 1) * ch + c).copied().unwrap_or(0)
            } else {
                cells[(f & M) * 2 + c].load(Ordering::Relaxed)
            };
            v as f32 * S
        };
        let x = (pos - i as f64) as f32;
        let i = i as i64;
        let side = |c: usize| -> f32 {
            if q == crate::keys_chop::Q_ECO {
                let (a, b) = (tap(i, c), tap(i + 1, c));
                a + (b - a) * x
            } else {
                let w = crate::keys_chop::sinc().row(x);
                w.iter().enumerate().map(|(k, wk)| wk * tap(i - 3 + k as i64, c)).sum()
            }
        };
        let l = side(0);
        let out = (l, if ch == 2 { side(1) } else { l });
        self.advance(r, first, false);
        out
    }

    /// The voice no longer needs frames before `first`: the worker may refill their cells. Told
    /// every [`ADVANCE`] frames (it fills as far past the mark as the ring holds), or at once
    /// after an underrun (`now`: it catches up where the voice is).
    #[inline]
    fn advance(&self, r: &Ring, first: u64, now: bool) {
        let lo = r.lo.load(Ordering::Relaxed);
        if first >= lo + ADVANCE || (now && first > lo) {
            r.lo.store(first, Ordering::Release);
        }
    }
}

// ------------------------------------------------------------------ the bank's side

/// A Multi map's streaming and purge state, carried by its [`KeysBank`].
pub struct BankStream {
    pub streamer: Option<Streamer>,
    pub stats: Arc<Stats>,
}

impl KeysBank {
    /// The map's figures (a Multi map built by `multi::build_with`; `None` for other banks).
    pub fn stream_stats(&self) -> Option<&Arc<Stats>> {
        self.stream.as_ref().map(|s| &s.stats)
    }

    /// Whether a note may start zone `z`: false (and key `key` asked for) when its recording is
    /// purged. Audio thread.
    #[inline]
    pub fn playable(&self, z: &Zone, key: u8) -> bool {
        let Some(s) = &self.stream else { return true };
        if self.samples[z.sample as usize].purged {
            s.stats.want(key);
            return false;
        }
        true
    }

    /// Zone `z` starts on voice slot `slot` (its recording's ring starts filling). Audio thread.
    #[inline]
    pub fn bind(&self, slot: usize, z: &Zone) {
        if let Some(st) = self.stream.as_ref().and_then(|s| s.streamer.as_ref()) {
            if self.samples[z.sample as usize].resident < self.samples[z.sample as usize].frames {
                st.bind(slot, z.sample);
            }
        }
    }

    /// [`Self::read`] with interpolation `q` (`keys_chop::Q_*`). Audio thread.
    #[inline]
    pub fn read_q(&self, z: &Zone, p: &Pcm, slot: usize, pos: f64, q: u8) -> (f32, f32) {
        if q == crate::keys_chop::Q_QUALITY {
            return self.read(z, p, slot, pos);
        }
        if pos >= p.resident as f64 && pos < p.frames as f64 {
            if let Some(st) = self.stream.as_ref().and_then(|s| s.streamer.as_ref()) {
                return st.read_taps(slot, z.sample, p, pos, q);
            }
        }
        p.sample_q(pos, q)
    }

    /// Frame `pos` of zone `z`'s recording `p` for the voice on slot `slot`: from RAM, or past a
    /// streamed recording's head from that slot's ring. Audio thread.
    #[inline]
    pub fn read(&self, z: &Zone, p: &Pcm, slot: usize, pos: f64) -> (f32, f32) {
        if pos >= p.resident as f64 && pos < p.frames as f64 {
            if let Some(st) = self.stream.as_ref().and_then(|s| s.streamer.as_ref()) {
                return st.read(slot, z.sample, p, pos);
            }
        }
        p.sample(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generated recording: frame `f`, channel `c` is a fixed pattern (no disk).
    pub struct Gen {
        pub frames: usize,
        pub channels: u16,
    }

    pub fn gen_value(f: usize, c: usize) -> i16 {
        let x = (f as u32).wrapping_mul(2_654_435_761).wrapping_add(c as u32 * 40503);
        ((x >> 16) as i16) / 4
    }

    impl FrameSource for Gen {
        fn frames(&self) -> usize {
            self.frames
        }
        fn sr(&self) -> u32 {
            48000
        }
        fn channels(&self) -> u16 {
            self.channels
        }
        fn read(&self, at: usize, out: &mut [i16]) -> io::Result<usize> {
            let ch = self.channels as usize;
            let n = (out.len() / ch).min(self.frames.saturating_sub(at));
            for f in 0..n {
                for c in 0..ch {
                    out[f * ch + c] = gen_value(at + f, c);
                }
            }
            Ok(n)
        }
    }

    #[test]
    fn a_stream_file_holds_what_pcm_holds() {
        let n = 10_000;
        let d: Vec<f32> = (0..n).flat_map(|i| [((i as f32) * 0.01).sin() * 0.7, ((i as f32) * 0.013).cos() * 0.5]).collect();
        let a = Audio::from_stereo(d, 44100, 2);
        let dir = std::env::temp_dir().join(format!("chop-stream-unit-{}", std::process::id()));
        let f = StreamFile::write(&dir.join("a.pcm"), &a, 7).unwrap();
        assert_eq!((f.frames(), f.sr(), f.channels()), (n, 44100, 2));
        assert!(StreamFile::open(&dir.join("a.pcm"), Some(8)).is_none(), "a file made for another key is refused");
        let mem = Pcm::from_audio(&a);
        let disk = Pcm::read_whole(&f).unwrap();
        for k in 0..2000 {
            let pos = k as f64 * 4.37;
            assert_eq!(mem.sample(pos), disk.sample(pos));
        }
        let back = f.to_audio().unwrap();
        assert_eq!(back.frames, n);
        // a held source draws from its file exactly as its decoded audio would
        assert_eq!(f.peaks(), back.peaks);
        for (level, tile) in [(0, 0), (3, 0), (6, 1), (10, 0), (10, 9), (2, 50)] {
            assert_eq!(f.wave_tile(level, tile), back.wave_tile(level, tile), "level {level} tile {tile}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_prefix_reads_like_the_whole_up_to_its_end_and_the_ring_after_it() {
        let g = Gen { frames: 100_000, channels: 2 };
        let whole = Pcm::read_whole(&g).unwrap();
        let head = Pcm::read_prefix(&g, 1000).unwrap();
        assert_eq!(head.resident(), 1000);
        for k in 0..999 {
            let pos = k as f64 + 0.25;
            assert_eq!(whole.sample(pos), head.sample(pos));
        }
        let src: Arc<dyn FrameSource> = Arc::new(Gen { frames: 100_000, channels: 2 });
        let stats = Arc::new(Stats::default());
        let st = Streamer::new(vec![Some(src)], vec![1002], stats.clone(), true).unwrap();
        st.bind(3, 0);
        let mut pos = 1000.0;
        while pos < 99_990.0 {
            assert_eq!(st.read(3, 0, &head, pos), whole.sample(pos), "at {pos}");
            pos += 1.37;
        }
        assert_eq!(stats.underruns(), 0, "offline reads never drop out");
    }
}
