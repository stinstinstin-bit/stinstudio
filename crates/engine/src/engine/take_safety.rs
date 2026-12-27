//! The safety copy of a running recording: what has been captured is on disk within a moment,
//! so a take survives the app being killed, a crash or a power cut. It is written by its own
//! thread (never the audio thread, never under the project lock), as the raw stream the audio
//! thread sent, beside a small description. A take that landed in the project deletes it; one
//! that is still there at the next start is given back by [`Engine::recover_take`], through the
//! same code that lands any take.

use super::*;
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Instant;

/// What is needed to land the take later.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Meta {
    track: usize,
    /// `None` until the audio thread has punched in.
    start: Option<f64>,
    skip: usize,
    pdc: usize,
    lap: Option<(f64, f64)>,
    sr: u32,
    resample: bool,
    #[serde(default)]
    keep: Option<Keep>,
}

impl Meta {
    pub fn of(t: &RecBuf) -> Self {
        let start = Some(t.start).filter(|b| b.is_finite());
        Self { track: t.track, start, skip: t.skip, pdc: t.pdc, lap: t.lap, sr: t.sr, resample: t.resample, keep: t.keep }
    }
}

enum Msg {
    Meta(Meta),
    Samples(Vec<f32>),
    /// Everything is in the project: the copy goes.
    Drop(mpsc::Sender<()>),
}

pub(crate) struct Safety {
    /// Files are `<stem>.take` (the stream) and `<stem>.take.json`.
    pub stem: Option<PathBuf>,
    tx: Option<mpsc::Sender<Msg>>,
    sent: Option<Meta>,
    /// The copies of the tracks recorded beside the first, `<stem>-2.take` and on.
    more: Vec<Safety>,
    /// Where in the ring's frame the next sample belongs (as `TakeLanes::at`).
    at: usize,
}

/// The stem of the `k`th track recorded at once (0 = the first).
fn stem_of(stem: &Path, k: usize) -> PathBuf {
    if k == 0 {
        return stem.to_path_buf();
    }
    let mut name = stem.file_name().unwrap_or_default().to_os_string();
    name.push(format!("-{}", k + 1));
    stem.with_file_name(name)
}

fn files(stem: &Path) -> (PathBuf, PathBuf) {
    (stem.with_extension("take"), stem.with_extension("take.json"))
}

fn remove(stem: &Path) {
    let (a, b) = files(stem);
    let _ = std::fs::remove_file(a);
    let _ = std::fs::remove_file(b);
}

fn writer(stem: PathBuf, rx: mpsc::Receiver<Msg>) {
    let (stream, meta) = files(&stem);
    let mut file = std::fs::File::create(&stream).inspect_err(|e| log::error!("no safety copy of the take: {e}")).ok();
    let mut synced = Instant::now();
    let mut bytes = vec![];
    while let Ok(m) = rx.recv() {
        match m {
            Msg::Meta(m) => {
                let tmp = stem.with_extension("take.tmp");
                let text = serde_json::to_vec(&m).unwrap_or_default();
                if let Err(e) = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &meta)) {
                    log::error!("safety copy of the take: {e}");
                }
            }
            Msg::Samples(v) => {
                let Some(f) = file.as_mut() else { continue };
                bytes.clear();
                bytes.extend(v.iter().flat_map(|x| x.to_le_bytes()));
                // a full disk keeps what fitted; the take itself goes on in memory
                if let Err(e) = f.write_all(&bytes) {
                    log::error!("safety copy of the take stopped: {e}");
                    file = None;
                } else if synced.elapsed() > Duration::from_secs(2) {
                    let _ = f.sync_data();
                    synced = Instant::now();
                }
            }
            Msg::Drop(done) => {
                drop(file.take());
                remove(&stem);
                let _ = done.send(());
                return;
            }
        }
    }
}

impl Safety {
    pub fn new() -> Self {
        Self { stem: None, tx: None, sent: None, more: vec![], at: 0 }
    }

    /// A take is running: its description when it changed, and what came in since.
    pub fn feed(&mut self, meta: Meta, new: Vec<f32>) {
        let Some(stem) = self.stem.as_ref() else { return };
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let stem = stem.clone();
            if let Err(e) = std::thread::Builder::new().name("wave-take-copy".into()).spawn(move || writer(stem, rx)) {
                log::error!("no safety copy of the take: {e}");
            }
            tx
        });
        if self.sent != Some(meta) {
            self.sent = Some(meta);
            let _ = tx.send(Msg::Meta(meta));
        }
        if !new.is_empty() {
            let _ = tx.send(Msg::Samples(new));
        }
    }

    /// [`Self::feed`] for every track being recorded; `new` holds their samples side by side.
    pub fn feed_all(&mut self, first: &RecBuf, more: &[RecBuf], new: Vec<f32>) {
        if more.is_empty() {
            return self.feed(Meta::of(first), new);
        }
        let Some(stem) = self.stem.clone() else { return };
        while self.more.len() < more.len() {
            let k = self.more.len() + 1;
            self.more.push(Safety { stem: Some(stem_of(&stem, k)), ..Safety::new() });
        }
        let lanes = more.len() + 1;
        let mut split: Vec<Vec<f32>> = (0..lanes).map(|_| Vec::with_capacity(new.len() / lanes + 2)).collect();
        for x in new {
            split[self.at / 2].push(x);
            self.at = (self.at + 1) % (2 * lanes);
        }
        let mut split = split.into_iter();
        self.feed(Meta::of(first), split.next().unwrap_or_default());
        for ((s, t), x) in self.more.iter_mut().zip(more).zip(split) {
            s.feed(Meta::of(t), x);
        }
    }

    /// The take is over and safe (or there was nothing in it).
    pub fn done(&mut self) {
        for mut m in std::mem::take(&mut self.more) {
            m.done();
        }
        self.at = 0;
        self.sent = None;
        if let Some(tx) = self.tx.take() {
            let (a, b) = mpsc::channel();
            // waits for the file to go: the next take starts a new one under the same name
            if tx.send(Msg::Drop(a)).is_ok() {
                let _ = b.recv_timeout(Duration::from_secs(2));
            }
        }
    }
}

impl Engine {
    /// Keeps a safety copy of every take from now on, as `stem` + `.take` and `.take.json`.
    pub fn set_take_safety(&self, stem: PathBuf) {
        self.take_safety.lock().stem = Some(stem);
    }

    /// A take is being recorded, or one has not reached the disk yet.
    pub fn taking(&self) -> bool {
        let c = self.core.lock();
        c.take.is_some() || !c.unwritten.is_empty()
    }

    /// Lands the take whose safety copy lies at `stem` in the open project, where it was being
    /// recorded, and deletes the copy. `Ok(false)`: there is none, or nothing usable in it.
    pub fn recover_take(&self, stem: &Path) -> Result<bool, EngineError> {
        let mut any = false;
        for k in 0..LANES {
            any |= self.recover_lane(&stem_of(stem, k))?;
        }
        Ok(any)
    }

    fn recover_lane(&self, stem: &Path) -> Result<bool, EngineError> {
        let (stream, meta) = files(stem);
        let Ok(text) = std::fs::read(&meta) else { return Ok(false) };
        let Ok(m) = serde_json::from_slice::<Meta>(&text) else { return Ok(false) };
        let Some(start) = m.start.filter(|_| m.sr > 0) else { return Ok(false) };
        let mut bytes = vec![];
        std::fs::File::open(&stream).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| format!("{}: {e}", stream.display()))?;
        let mut c = self.core.lock();
        if c.take.is_some() {
            return Err(EngineError::Msg("recording: stop it first".into()));
        }
        let mut buf = RecBuf::empty(m.track.min(c.project.tracks.len().saturating_sub(1)), start, m.skip, m.pdc, m.lap, m.sr, m.resample);
        buf.keep = m.keep;
        c.lanes = TakeLanes::default();
        for x in bytes.chunks_exact(4) {
            buf.push(f32::from_le_bytes([x[0], x[1], x[2], x[3]]));
        }
        let before = c.revision;
        c.take = Some(buf);
        self.finalize_take(&mut c)?;
        let landed = c.revision != before;
        self.changed(c);
        remove(stem);
        Ok(landed)
    }

    /// Takes whose file could not be written (a full disk) are tried again until they are.
    pub(crate) fn write_waiting_takes(&self) {
        let waiting = self.core.lock().unwritten.clone();
        if waiting.is_empty() {
            return;
        }
        let done: Vec<PathBuf> = waiting.into_iter().filter(|(p, a, sr)| write_wav(p, a.samples(), *sr).is_ok()).map(|(p, ..)| p).collect();
        let mut c = self.core.lock();
        c.unwritten.retain(|(p, ..)| !done.contains(p));
        if c.unwritten.is_empty() && c.take.is_none() && !done.is_empty() {
            self.take_safety.lock().done();
        }
    }
}
