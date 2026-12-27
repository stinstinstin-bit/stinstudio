//! Self-update from GitHub Releases (the repository is public: no token).
//!
//! The release workflow publishes `latest.json` next to the installers, signed with the
//! project's minisign key (the public half is `plugins.updater.pubkey` in `tauri.conf.json`).
//! The flow is check → download (progress, signature verified) → install, in three steps so
//! the user can keep working while the installer downloads and decides when to restart.
//! Nothing here restarts the app by itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

pub use crate::links::REPO_URL;

/// Release notes are the CHANGELOG section; the release body continues after this line with
/// install tips that belong on the release page, not in the app.
const NOTES_END: &str = "\n---";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
    /// Publication date, `YYYY-MM-DD`.
    pub date: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    /// The version whose release notes were last shown (`None` on a fresh install).
    pub seen_version: Option<String>,
    pub auto_update: bool,
    /// Whether plugins can open their own editor windows in this session (Windows; Linux
    /// with an X11 display, XWayland under Wayland).
    pub plugin_editors: bool,
    /// Why not, when they cannot (no X11 display).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_editors_why: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

struct Pending {
    update: Update,
    /// The verified installer, once downloaded.
    bytes: Option<Arc<Vec<u8>>>,
    /// What a failed download got so far: "Try again" continues from here.
    partial: Vec<u8>,
}

/// The update found by the last check and, after `download`, its installer.
#[derive(Default)]
pub struct State {
    pending: Mutex<Option<Pending>>,
    busy: AtomicBool,
}

/// Holds `State::busy` so two downloads or installs never run at once.
struct Busy<'a>(&'a AtomicBool);
impl<'a> Busy<'a> {
    fn take(flag: &'a AtomicBool) -> Result<Self, String> {
        if flag.swap(true, Ordering::AcqRel) {
            Err("an update is already being downloaded or installed".into())
        } else {
            Ok(Busy(flag))
        }
    }
}
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The notes of a release body: everything before the `---` rule, trimmed; `None` when empty.
pub fn notes_of(body: Option<&str>) -> Option<String> {
    let body = body?.replace("\r\n", "\n");
    let body = body.trim_start_matches('\n');
    let cut = if body.starts_with("---") { 0 } else { body.find(NOTES_END).unwrap_or(body.len()) };
    let notes = body[..cut].trim();
    (!notes.is_empty()).then(|| notes.to_string())
}

/// Release page of `version` (`None` = the releases list). The version is checked so the
/// result can only ever point into this repository.
pub fn release_url(version: Option<&str>) -> Result<String, String> {
    let Some(v) = version else {
        return Ok(format!("{REPO_URL}/releases"));
    };
    let ok = !v.is_empty()
        && v.len() <= 32
        && v.starts_with(|c: char| c.is_ascii_digit())
        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+');
    if ok {
        Ok(format!("{REPO_URL}/releases/tag/v{v}"))
    } else {
        Err(format!("not a version: {v}"))
    }
}

/// Opens an https link into this repository in the system browser.
pub fn open_release(version: Option<&str>) -> Result<(), String> {
    crate::links::open_browser(&release_url(version)?)
}

/// Limits `update-progress` events: one per percent (or per 512 KiB when the size is
/// unknown), at most about every 80 ms, and always the last one.
pub struct Throttle {
    last_pct: i64,
    last_at: Option<Instant>,
}

impl Throttle {
    pub fn new() -> Self {
        Throttle { last_pct: -1, last_at: None }
    }
    pub fn due(&mut self, done: u64, total: u64, now: Instant) -> bool {
        let pct = done.saturating_mul(100).checked_div(total).unwrap_or(done / (512 * 1024)) as i64;
        let last = total > 0 && done >= total;
        let waited = self.last_at.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(80));
        if pct == self.last_pct && !last {
            return false;
        }
        if !waited && !last {
            return false;
        }
        self.last_pct = pct;
        self.last_at = Some(now);
        true
    }
}

/// Asks GitHub whether a newer release exists. The found update is kept for `download`.
pub async fn check(handle: &AppHandle, st: &State) -> Result<Option<UpdateInfo>, String> {
    // The passive NSIS installer should reopen the last project from settings. The
    // updater's default /ARGS would replay the project supplied to the original process.
    #[cfg(windows)]
    let updater = handle.updater_builder().restart_after_install(false).installer_arg("/R").build().map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let updater = handle.updater().map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let mut pending = st.pending.lock();
    Ok(match found {
        Some(update) => {
            let info = UpdateInfo {
                version: update.version.clone(),
                notes: notes_of(update.body.as_deref()),
                date: update.date.map(|d| d.date().to_string()),
            };
            // the same release found again keeps its downloaded installer
            let same = pending.as_ref().is_some_and(|p| p.update.version == update.version);
            if !same {
                *pending = Some(Pending { update, bytes: None, partial: Vec::new() });
            }
            Some(info)
        }
        None => {
            *pending = None;
            None
        }
    })
}

/// Downloads the installer announced by the last check (progress on `update-progress`) and
/// verifies its signature. A second call with the installer already here does nothing.
///
/// The installer is about 100 MB, and GitHub's download servers sometimes drop the connection
/// or refuse a request for a moment. The plugin's own download starts over from zero on any
/// such error, so this one continues where it stopped (see [`fetch_resumable`]), and keeps
/// what it got when it gives up, so "Try again" continues too.
pub async fn download(handle: &AppHandle, st: &State) -> Result<(), String> {
    let _busy = Busy::take(&st.busy)?;
    let (update, mut have) = {
        let mut p = st.pending.lock();
        let p = p.as_mut().ok_or("no update was found: check for updates first")?;
        if p.bytes.is_some() {
            return Ok(());
        }
        (p.update.clone(), std::mem::take(&mut p.partial))
    };
    let h = handle.clone();
    let url = update.download_url.to_string();
    let (have, got) = tauri::async_runtime::spawn_blocking(move || {
        let mut throttle = Throttle::new();
        let got = fetch_resumable(
            crate::net::agent(),
            &url,
            &mut have,
            |done, total| {
                if throttle.due(done, total, Instant::now()) {
                    let _ = h.emit("update-progress", Progress { done, total });
                }
            },
            std::thread::sleep,
        );
        (have, got)
    })
    .await
    .map_err(|e| e.to_string())?;
    let mut p = st.pending.lock();
    let p = match p.as_mut() {
        Some(p) if p.update.version == update.version => p,
        _ => return Err("the update changed while downloading: check again".into()),
    };
    if let Err(e) = got {
        p.partial = have;
        return Err(e);
    }
    // a corrupt or altered file is thrown away: the next try downloads it again
    update.verify(&have).map_err(|e| format!("the downloaded update is damaged ({e}); try again"))?;
    p.bytes = Some(Arc::new(have));
    Ok(())
}

/// Failed requests in a row, with no new bytes in between, before a download gives up.
const ATTEMPTS: u32 = 6;
/// No installer is anywhere near this: a broken server cannot fill the memory.
const MAX_BYTES: u64 = 1 << 30;

/// The wait before retry `n` (1-based): 1, 2, 4, 8, 16 s.
fn backoff(n: u32) -> Duration {
    Duration::from_secs(1 << (n.saturating_sub(1)).min(4))
}

/// Statuses that a later request may not get: GitHub's download servers answer a request with
/// 403 or 5xx for a moment now and then. A missing file (404) stays missing.
fn retryable(status: u16) -> bool {
    matches!(status, 403 | 408 | 425 | 429) || status >= 500
}

/// The first byte and the full size from a `Content-Range: bytes 100-199/1000` header.
fn content_range(v: &str) -> Option<(u64, Option<u64>)> {
    let (range, total) = v.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

/// Downloads `url` into `have`, continuing from `have.len()` with an HTTP range request. A
/// dropped connection or a passing refusal is retried after [`backoff`], from where it
/// stopped; it gives up after [`ATTEMPTS`] failures in a row that brought no new bytes. A
/// server that ignores the range sends the whole file again, which replaces `have`.
/// `progress(done, total)` gets `total = 0` while the size is unknown.
fn fetch_resumable(
    agent: &ureq::Agent,
    url: &str,
    have: &mut Vec<u8>,
    mut progress: impl FnMut(u64, u64),
    sleep: impl Fn(Duration),
) -> Result<(), String> {
    let mut failures = 0u32;
    let mut total = 0u64;
    loop {
        let before = have.len();
        let err = match fetch_once(agent, url, have, &mut total, &mut progress) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        failures = if have.len() > before { 1 } else { failures + 1 };
        if !err.retry || failures >= ATTEMPTS {
            let mb = |b: u64| b as f64 / 1e6;
            let at = if total > 0 { format!(" at {:.0} of {:.0} MB", mb(have.len() as u64), mb(total)) } else { String::new() };
            let again = if err.retry { "; Try again continues from there" } else { "" };
            return Err(format!("the download stopped{at}: {}{again}", err.msg));
        }
        sleep(backoff(failures));
    }
}

struct FetchError {
    msg: String,
    retry: bool,
}

impl FetchError {
    fn retry(msg: impl Into<String>) -> Self {
        FetchError { msg: msg.into(), retry: true }
    }
    fn fatal(msg: impl Into<String>) -> Self {
        FetchError { msg: msg.into(), retry: false }
    }
}

/// One request: appends what arrives to `have` and learns the full size into `total`.
fn fetch_once(
    agent: &ureq::Agent,
    url: &str,
    have: &mut Vec<u8>,
    total: &mut u64,
    progress: &mut impl FnMut(u64, u64),
) -> Result<(), FetchError> {
    use std::io::Read;
    let mut req = agent
        .get(url)
        .header("Accept", "application/octet-stream")
        .config()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build();
    if !have.is_empty() {
        req = req.header("Range", format!("bytes={}-", have.len()));
    }
    let mut resp = match req.call() {
        Ok(r) => r,
        // everything already arrived (the last try failed only after the final byte)
        Err(ureq::Error::StatusCode(416)) if *total > 0 && have.len() as u64 == *total => return Ok(()),
        Err(ureq::Error::StatusCode(416)) => {
            have.clear();
            return Err(FetchError::retry("the server refused to continue the download; starting over"));
        }
        Err(ureq::Error::StatusCode(s)) if retryable(s) => return Err(FetchError::retry(format!("the server answered {s}"))),
        Err(ureq::Error::StatusCode(s)) => return Err(FetchError::fatal(format!("the server answered {s}"))),
        Err(e) => return Err(FetchError::retry(crate::net::explain(&e))),
    };
    let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let length: Option<u64> = header("Content-Length").and_then(|v| v.parse().ok());
    if resp.status().as_u16() == 206 {
        let (start, full) = header("Content-Range")
            .as_deref()
            .and_then(content_range)
            .ok_or_else(|| FetchError::fatal("the server sent part of the file without saying which part"))?;
        if start != have.len() as u64 {
            have.clear();
            return Err(FetchError::retry("the server sent the wrong part of the file; starting over"));
        }
        if let Some(full) = full {
            *total = full;
        }
    } else {
        // the whole file: a server that ignores ranges starts it over
        have.clear();
        *total = length.unwrap_or(0);
    }
    if *total > MAX_BYTES {
        return Err(FetchError::fatal(format!("the update is {} MB, more than any installer", *total / 1_000_000)));
    }
    progress(have.len() as u64, *total);
    let mut body = resp.body_mut().with_config().limit(MAX_BYTES).reader();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return Err(FetchError::retry(format!("the connection dropped ({e})"))),
        };
        have.extend_from_slice(&buf[..n]);
        if have.len() as u64 > MAX_BYTES {
            have.clear();
            return Err(FetchError::fatal("the server sent more than any installer"));
        }
        progress(have.len() as u64, *total);
    }
    if *total > 0 && (have.len() as u64) < *total {
        return Err(FetchError::retry("the connection closed early"));
    }
    if *total > 0 && have.len() as u64 > *total {
        have.clear();
        return Err(FetchError::retry("the server sent more than it announced; starting over"));
    }
    Ok(())
}

/// The downloaded installer, ready to run. Marks the state busy until `Ready` drops.
pub struct Ready<'a> {
    pub update: Update,
    pub bytes: Arc<Vec<u8>>,
    _busy: Busy<'a>,
}

pub fn ready(st: &State) -> Result<Ready<'_>, String> {
    let busy = Busy::take(&st.busy)?;
    let p = st.pending.lock();
    let p = p.as_ref().ok_or("no update was found: check for updates first")?;
    let bytes = p.bytes.clone().ok_or("the update is not downloaded yet")?;
    Ok(Ready { update: p.update.clone(), bytes, _busy: busy })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_stop_at_the_rule() {
        let body = "### Added\n- Auto update\n\n---\nWAVE: a fast DAW.\n* installer tips";
        assert_eq!(notes_of(Some(body)).as_deref(), Some("### Added\n- Auto update"));
    }

    #[test]
    fn notes_handle_missing_empty_and_windows_line_ends() {
        assert_eq!(notes_of(None), None);
        assert_eq!(notes_of(Some("  \n ")), None);
        assert_eq!(notes_of(Some("---\nonly tips")), None);
        assert_eq!(notes_of(Some("- one\r\n- two\r\n\r\n---\r\ntips")).as_deref(), Some("- one\n- two"));
        assert_eq!(notes_of(Some("- no rule at all")).as_deref(), Some("- no rule at all"));
    }

    #[test]
    fn release_urls_stay_inside_the_repository() {
        assert_eq!(release_url(None).unwrap(), format!("{REPO_URL}/releases"));
        assert_eq!(release_url(Some("0.9.3")).unwrap(), format!("{REPO_URL}/releases/tag/v0.9.3"));
        assert!(release_url(Some("1.0.0-beta.1")).is_ok());
        for bad in ["", "v1", "../x", "1.0 && calc", "1.0/../../x", "https://evil", "1\n2"] {
            assert!(release_url(Some(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn progress_is_throttled_but_the_end_always_arrives() {
        let t0 = Instant::now();
        let mut th = Throttle::new();
        assert!(th.due(1, 1000, t0)); // first
        assert!(!th.due(5, 1000, t0 + Duration::from_millis(10))); // same percent
        assert!(!th.due(50, 1000, t0 + Duration::from_millis(20))); // new percent, too soon
        assert!(th.due(60, 1000, t0 + Duration::from_millis(100))); // new percent, waited
        assert!(th.due(1000, 1000, t0 + Duration::from_millis(101))); // the end is never skipped
    }

    #[test]
    fn progress_without_a_known_size_moves_per_chunk_of_512k() {
        let t0 = Instant::now();
        let mut th = Throttle::new();
        assert!(th.due(1000, 0, t0));
        assert!(!th.due(2000, 0, t0 + Duration::from_secs(1)));
        assert!(th.due(600 * 1024, 0, t0 + Duration::from_secs(2)));
    }

    #[test]
    fn only_one_download_or_install_at_a_time() {
        let st = State::default();
        let a = Busy::take(&st.busy).unwrap();
        assert!(Busy::take(&st.busy).is_err());
        drop(a);
        assert!(Busy::take(&st.busy).is_ok());
    }

    /// A local HTTP server for `fetch_resumable`. Each connection gets the next behaviour of
    /// `plan`; the file is `FILE`. Returns the URL and the requests' Range headers.
    fn serve(plan: Vec<Serve>) -> (String, Arc<Mutex<Vec<Option<String>>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/updater.exe", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (mut stream, how) in listener.incoming().flatten().zip(plan) {
                let mut range = None;
                let mut r = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        range = Some(v.trim().trim_end_matches('-').to_string());
                    }
                }
                log.lock().push(range.clone());
                let from: usize = range.and_then(|v| v.parse().ok()).unwrap_or(0);
                let n = FILE.len();
                let head = |status: &str, extra: String, len: usize| {
                    format!("HTTP/1.1 {status}\r\nContent-Length: {len}\r\n{extra}Connection: close\r\n\r\n")
                };
                let _ = match how {
                    Serve::Status(s) => stream.write_all(head(s, String::new(), 0).as_bytes()),
                    Serve::CutAfter(k) | Serve::Whole(k) => {
                        let (status, extra, body) = if from > 0 && matches!(how, Serve::CutAfter(_)) {
                            ("206 Partial Content", format!("Content-Range: bytes {from}-{}/{n}\r\n", n - 1), &FILE[from..])
                        } else {
                            ("200 OK", String::new(), FILE)
                        };
                        let k = k.min(body.len());
                        stream.write_all(head(status, extra, body.len()).as_bytes()).and_then(|_| stream.write_all(&body[..k]))
                    }
                };
            }
        });
        (url, seen)
    }

    #[derive(Clone, Copy)]
    enum Serve {
        /// Answers with this status and no body.
        Status(&'static str),
        /// Honours the range, then drops the connection after this many body bytes.
        CutAfter(usize),
        /// Ignores the range: the whole file from byte 0 (cut after this many bytes).
        Whole(usize),
    }

    const FILE: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

    fn agent() -> ureq::Agent {
        ureq::Agent::new_with_defaults()
    }

    #[test]
    fn a_dropped_connection_continues_where_it_stopped() {
        use Serve::*;
        let (url, seen) = serve(vec![Status("403 Forbidden"), CutAfter(30), CutAfter(20), CutAfter(usize::MAX)]);
        let mut have = Vec::new();
        let mut last = (0, 0);
        let waits = Mutex::new(Vec::new());
        fetch_resumable(&agent(), &url, &mut have, |d, t| last = (d, t), |w| waits.lock().push(w)).unwrap();
        assert_eq!(have, FILE);
        assert_eq!(last, (FILE.len() as u64, FILE.len() as u64));
        assert_eq!(*seen.lock(), vec![None, None, Some("30".into()), Some("50".into())]);
        // new bytes reset the count, so every wait after progress is the first one again
        assert_eq!(*waits.lock(), vec![backoff(1); 3]);
    }

    #[test]
    fn a_server_that_ignores_the_range_starts_the_file_over() {
        use Serve::*;
        let (url, _) = serve(vec![CutAfter(10), Whole(usize::MAX)]);
        let mut have = Vec::new();
        fetch_resumable(&agent(), &url, &mut have, |_, _| {}, |_| {}).unwrap();
        assert_eq!(have, FILE, "the restarted body replaced the first 10 bytes, not appended to them");
    }

    #[test]
    fn it_gives_up_after_failures_in_a_row_and_keeps_what_it_got() {
        use Serve::*;
        let mut plan = vec![CutAfter(25)];
        plan.extend(std::iter::repeat_n(Status("503 Service Unavailable"), ATTEMPTS as usize));
        let (url, seen) = serve(plan);
        let mut have = Vec::new();
        let waits = Mutex::new(Vec::new());
        let err = fetch_resumable(&agent(), &url, &mut have, |_, _| {}, |w| waits.lock().push(w)).unwrap_err();
        assert!(err.contains("503") && err.contains("Try again"), "{err}");
        assert_eq!(have, &FILE[..25], "kept for the next try");
        // the request that brought bytes counts as the first failure of the run
        assert_eq!(seen.lock().len(), ATTEMPTS as usize);
        assert_eq!(*waits.lock(), (1..ATTEMPTS).map(backoff).collect::<Vec<_>>());
    }

    #[test]
    fn a_missing_file_is_not_retried() {
        let (url, seen) = serve(vec![Serve::Status("404 Not Found")]);
        let err = fetch_resumable(&agent(), &url, &mut Vec::new(), |_, _| {}, |_| panic!("no retry")).unwrap_err();
        assert!(err.contains("404") && !err.contains("Try again"), "{err}");
        assert_eq!(seen.lock().len(), 1);
    }

    /// Needs the internet: GitHub redirects a release download to its file servers, and the
    /// range must survive that redirect, or every retry would fetch 100 MB from the start.
    #[test]
    #[ignore = "needs the internet"]
    fn github_continues_a_release_download_after_its_redirect() {
        const URL: &str = "https://github.com/stinstinstin-bit/stinstudio/releases/latest/download/latest.json";
        let mut whole = Vec::new();
        fetch_resumable(crate::net::agent(), URL, &mut whole, |_, _| {}, |_| {}).unwrap();
        let mut have = whole[..100].to_vec();
        let mut total = 0;
        fetch_once(crate::net::agent(), URL, &mut have, &mut total, &mut |_, _| {}).map_err(|e| e.msg).unwrap();
        assert_eq!(total, whole.len() as u64, "a 206 with the full size");
        assert_eq!(have, whole);
    }

    #[test]
    fn content_range_and_backoff() {
        assert_eq!(content_range("bytes 100-199/1000"), Some((100, Some(1000))));
        assert_eq!(content_range("bytes 5-9/*"), Some((5, None)));
        assert_eq!(content_range("items 1-2/3"), None);
        assert_eq!((1..=7).map(|n| backoff(n).as_secs()).collect::<Vec<_>>(), vec![1, 2, 4, 8, 16, 16, 16]);
        assert!(retryable(403) && retryable(503) && !retryable(404) && !retryable(401));
    }

    #[test]
    fn install_needs_a_checked_and_downloaded_update() {
        let st = State::default();
        assert!(ready(&st).is_err());
        // the failed call released the busy flag
        assert!(Busy::take(&st.busy).is_ok());
    }
}
