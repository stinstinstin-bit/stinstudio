//! Plugin Store: free VST3 plugins from the awesome-free-vst catalog, installed with one click.
//!
//! The catalog (<https://github.com/miskibin/awesome-free-vst>) pins every installable archive
//! to a URL, a size and a SHA-256, and records how each plugin did in StinStudio's plugin check per
//! OS. StinStudio reads it, caches it for a day (and keeps the copy for offline use), and installs an
//! archive into the per-user VST3 folder, under `StinStudio Store/<id>/`, which the plugin scan
//! already covers. Only what the store installed is ever removed by it.
//!
//! Installing: download to a work folder in StinStudio's data folder, outside every folder the
//! plugin scan reads (checked against the catalog's size and checksum), unpack with every path
//! kept inside it, move the listed `.vst3` bundles into a fresh folder, then swap that folder into
//! place and record it. A failure at any step, recording included, leaves the previous install as
//! it was. Removing moves the plugin out of the VST3 folder before forgetting it; what could not
//! be deleted yet is deleted at the next store change. A lock file keeps the store's changes one
//! at a time across processes (several app windows on Linux, the CLI).
//!
//! The catalog is only downloaded with the certificate checked, even when "Ignore certificate
//! errors" is on: it names the checksums the archives are checked against, so it is the root of
//! trust. The archives themselves follow the setting, as every other download does.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The catalog the store reads.
pub const CATALOG_URL: &str = "https://raw.githubusercontent.com/miskibin/awesome-free-vst/main/catalog.json";
/// The catalog's own page (the store's "About this list" link).
pub const LIST_URL: &str = "https://miskibin.github.io/awesome-free-vst/";
/// How long a downloaded catalog is used before it is fetched again.
const FRESH: Duration = Duration::from_secs(24 * 3600);
const MAX_CATALOG: u64 = 8 << 20;
/// The largest archive the store downloads (and the most it unpacks from one).
const MAX_ARCHIVE: u64 = 1 << 30;
const MAX_UNPACKED: u64 = 4 << 30;
/// The folder under the per-user VST3 folder that holds what the store installed.
pub const STORE_DIR: &str = "StinStudio Store";
/// What [`install`] returns when its `cancel` flag was raised.
pub const CANCELLED: &str = "install cancelled";

// ---------------------------------------------------------------------------------------------
// the catalog as published (read leniently: an entry this version cannot read is skipped)

#[derive(Deserialize, Clone, Debug)]
struct RawPlugin {
    id: String,
    name: String,
    developer: String,
    description: String,
    #[serde(default)]
    notes: Option<String>,
    kind: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    license: String,
    #[serde(default)]
    open_source: bool,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    donate: Option<String>,
    version: String,
    #[serde(default)]
    released: Option<String>,
    #[serde(default)]
    downloads: BTreeMap<String, RawDownload>,
    #[serde(default)]
    verified: BTreeMap<String, RawVerified>,
    #[serde(default)]
    screenshot: Option<Screenshot>,
    #[serde(default)]
    stars: Option<u32>,
}

#[derive(Deserialize, Clone, Debug)]
struct RawDownload {
    #[serde(rename = "type")]
    kind: String,
    url: String,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    bundles: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
struct RawVerified {
    status: String,
    #[serde(default)]
    synkopa: Option<String>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    checks: Vec<RawCheck>,
}

#[derive(Deserialize, Clone, Debug)]
struct RawCheck {
    check: String,
    #[serde(default)]
    detail: String,
    ok: bool,
    #[serde(default)]
    warn: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Screenshot {
    pub url: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

// ---------------------------------------------------------------------------------------------
// what the UI gets

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StorePlugin {
    pub id: String,
    pub name: String,
    pub developer: String,
    pub description: String,
    pub notes: Option<String>,
    /// `instrument`, `effect` or `bundle`.
    pub kind: String,
    pub category: String,
    pub tags: Vec<String>,
    pub license: String,
    pub open_source: bool,
    pub has_homepage: bool,
    pub has_source: bool,
    pub has_donate: bool,
    /// GitHub stars of its source repository, as the catalog last counted them.
    pub stars: Option<u32>,
    pub version: String,
    pub released: Option<String>,
    pub screenshot: Option<Screenshot>,
    /// How it installs on this computer; `None`: not available for this OS.
    pub download: Option<StoreDownload>,
    /// StinStudio's plugin check on this OS; `None`: not checked yet.
    pub check: Option<StoreCheck>,
    /// The version the store installed here, when it did and the files are still there.
    pub installed: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoreDownload {
    /// `archive`: one click; `installer` or `page`: the user installs it from the developer.
    pub kind: &'static str,
    pub size: Option<u64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoreCheck {
    /// `works`, `issues` or `fails`.
    pub status: String,
    pub synkopa: Option<String>,
    pub date: Option<String>,
    /// The failed or warned checks, as "check: detail".
    pub problems: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoreCatalog {
    pub plugins: Vec<StorePlugin>,
    /// When the catalog shown was downloaded (Unix seconds); 0: never.
    pub fetched: u64,
    /// The catalog could not be downloaded: why. The list shown is the saved copy.
    pub offline: Option<String>,
    /// The catalog's name for this OS (`windows-x64`, `linux-x64`, `macos-arm64`, ...).
    pub platform: String,
    /// Where the store installs plugins.
    pub folder: String,
}

/// The catalog's keys for this OS, best first.
pub fn platforms() -> &'static [&'static str] {
    if cfg!(all(windows, target_arch = "x86_64")) {
        &["windows-x64"]
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        &["linux-x64"]
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        &["macos-arm64", "macos-universal"]
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        &["macos-x64", "macos-universal"]
    } else {
        &[]
    }
}

/// The per-user VST3 folder's `StinStudio Store` folder (a standard scan location).
pub fn store_root() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join("Common").join("VST3")
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Audio/Plug-Ins/VST3")
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".vst3")
    };
    Some(base.join(STORE_DIR))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The plugins of a catalog file; entries this version cannot read (or with an unsafe id) are skipped.
fn parse(bytes: &[u8]) -> Result<Vec<RawPlugin>, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("the plugin catalog is not valid JSON: {e}"))?;
    let list = v.get("plugins").and_then(Value::as_array).ok_or("the plugin catalog has no plugin list")?;
    Ok(list.iter().filter_map(|p| serde_json::from_value::<RawPlugin>(p.clone()).ok()).filter(|p| valid_id(&p.id)).collect())
}

fn download_for<'a>(p: &'a RawPlugin, plats: &[&str]) -> Option<(&'a str, &'a RawDownload)> {
    plats.iter().find_map(|k| p.downloads.get_key_value(*k).map(|(k, d)| (k.as_str(), d)))
}

fn is_archive(kind: &str) -> bool {
    matches!(kind, "zip" | "tar.gz" | "tar.xz")
}

fn https(url: &Option<String>) -> bool {
    url.as_deref().is_some_and(|u| u.starts_with("https://"))
}

fn view(raw: &[RawPlugin], installed: &Installed, root: Option<&Path>, plats: &[&str]) -> Vec<StorePlugin> {
    let mut list: Vec<StorePlugin> = raw
        .iter()
        .map(|p| {
            let dl = download_for(p, plats);
            let download = dl.map(|(_, d)| StoreDownload {
                kind: if is_archive(&d.kind) && d.sha256.is_some() && d.size.is_some() {
                    "archive"
                } else if d.kind == "installer" {
                    "installer"
                } else {
                    "page"
                },
                size: d.size,
            });
            let check = dl.and_then(|(k, _)| p.verified.get(k)).map(|v| StoreCheck {
                status: v.status.clone(),
                synkopa: v.synkopa.clone(),
                date: v.date.clone(),
                problems: v.checks.iter().filter(|c| !c.ok || c.warn).map(|c| format!("{}: {}", c.check, c.detail)).collect(),
            });
            let here = installed.get(&p.id).filter(|_| root.is_some_and(|r| r.join(&p.id).is_dir()));
            StorePlugin {
                id: p.id.clone(),
                name: p.name.clone(),
                developer: p.developer.clone(),
                description: p.description.clone(),
                notes: p.notes.clone(),
                kind: p.kind.clone(),
                category: p.category.clone(),
                tags: p.tags.clone(),
                license: p.license.clone(),
                open_source: p.open_source,
                has_homepage: https(&p.homepage),
                has_source: https(&p.source),
                has_donate: https(&p.donate),
                stars: p.stars,
                version: p.version.clone(),
                released: p.released.clone(),
                screenshot: p.screenshot.clone().filter(|s| s.url.starts_with("https://")),
                download,
                check,
                installed: here.map(|i| i.version.clone()),
            }
        })
        .collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

// ---------------------------------------------------------------------------------------------
// the catalog: downloaded once a day, the saved copy when offline

fn cache_file() -> Option<PathBuf> {
    wave_plugin_scan::data_file("store-catalog.json")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The saved catalog and when it was downloaded.
fn cached() -> Option<(Vec<u8>, u64)> {
    let f = cache_file()?;
    let bytes = std::fs::read(&f).ok()?;
    let when = std::fs::metadata(&f).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some((bytes, when))
}

fn download_catalog() -> Result<Vec<u8>, String> {
    let mut resp = crate::net::verified_agent()
        .get(CATALOG_URL)
        .call()
        .map_err(|e| format!("the plugin catalog could not be downloaded: {}", crate::net::explain(&e)))?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .with_config()
        .limit(MAX_CATALOG)
        .reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("the plugin catalog could not be downloaded: {e}"))?;
    parse(&bytes)?; // never replace a good saved copy with a broken one
    if let Some(f) = cache_file() {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = f.with_extension("part");
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
    Ok(bytes)
}

/// The raw catalog: the saved copy while it is fresh (unless `refresh`), else a new download;
/// a failed download falls back to the saved copy and says why.
fn raw_catalog(refresh: bool) -> Result<(Vec<RawPlugin>, u64, Option<String>), String> {
    let saved = cached();
    if !refresh {
        if let Some((bytes, when)) = &saved {
            if now().saturating_sub(*when) < FRESH.as_secs() {
                if let Ok(list) = parse(bytes) {
                    return Ok((list, *when, None));
                }
            }
        }
    }
    match download_catalog() {
        Ok(bytes) => Ok((parse(&bytes)?, now(), None)),
        Err(e) => match saved.and_then(|(b, when)| parse(&b).ok().map(|l| (l, when))) {
            Some((list, when)) => Ok((list, when, Some(e))),
            None => Err(e),
        },
    }
}

/// The store's view of the catalog for this computer.
pub fn catalog(refresh: bool) -> Result<StoreCatalog, String> {
    let (raw, fetched, offline) = raw_catalog(refresh)?;
    let root = store_root();
    let installed = load_installed();
    Ok(StoreCatalog {
        plugins: view(&raw, &installed, root.as_deref(), platforms()),
        fetched,
        offline,
        platform: platforms().first().copied().unwrap_or("unsupported").to_string(),
        folder: root.map(|r| r.display().to_string()).unwrap_or_default(),
    })
}

/// The developer's site, the source code, the donation page or the download page of a plugin:
/// the link comes from the catalog, never from the UI, and only `https://` links are opened.
pub fn link(id: &str, which: &str) -> Result<String, String> {
    if which == "list" {
        return Ok(LIST_URL.to_string());
    }
    let (raw, _, _) = raw_catalog(false)?;
    let p = raw.iter().find(|p| p.id == id).ok_or_else(|| format!("{id} is not in the plugin catalog"))?;
    let url = match which {
        "homepage" => p.homepage.clone(),
        "source" => p.source.clone(),
        "donate" => p.donate.clone(),
        "download" => download_for(p, platforms()).map(|(_, d)| d.url.clone()).or_else(|| p.homepage.clone()),
        other => return Err(format!("unknown link `{other}`")),
    };
    url.filter(|u| u.starts_with("https://")).ok_or_else(|| format!("{} has no {which} link", p.name))
}

// ---------------------------------------------------------------------------------------------
// what the store installed

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct InstalledPlugin {
    version: String,
    bundles: Vec<String>,
}

type Installed = BTreeMap<String, InstalledPlugin>;

fn installed_file() -> Option<PathBuf> {
    wave_plugin_scan::data_file("store-installed.json")
}

fn load_installed() -> Installed {
    installed_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_installed(list: &Installed) -> Result<(), String> {
    let f = installed_file().ok_or("no folder for StinStudio's plugin data")?;
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = f.with_extension("part");
    std::fs::write(&tmp, serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &f).map_err(|e| e.to_string())
}

/// One store change at a time: the GUI's buttons and the CLI write the same folders.
static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Where installs are unpacked and removals wait to be deleted: StinStudio's data folder, which
/// no plugin scan reads.
fn work_dir() -> Result<PathBuf, String> {
    let dir = wave_plugin_scan::data_file("store-work").ok_or("no folder for StinStudio's plugin data")?;
    std::fs::create_dir_all(dir.join("trash")).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Holds the store for one change: this process's mutex and a lock file every process takes.
struct Held {
    _thread: std::sync::MutexGuard<'static, ()>,
    _file: std::fs::File,
    work: PathBuf,
}

fn hold() -> Result<Held, String> {
    let thread = BUSY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let work = work_dir()?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(work.join(".lock"))
        .map_err(|e| format!("cannot open the store's lock file: {e}"))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err("another StinStudio is installing or removing a plugin: try again when it is done".into())
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(format!("cannot lock the store: {e}")),
    }
    // what an earlier removal could not delete (a file that was still open) goes now
    if let Ok(rd) = std::fs::read_dir(work.join("trash")) {
        for e in rd.flatten() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    Ok(Held { _thread: thread, _file: file, work })
}

/// Moves a folder, across drives too (the work folder and the VST3 folder may differ).
fn move_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => return Ok(()),
        // Only a move across drives may copy. Any other failure (on Windows, a folder whose
        // plugin is loaded) leaves both sides as they were.
        Err(e) if e.kind() != std::io::ErrorKind::CrossesDevices => return Err(e),
        Err(_) => {}
    }
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let t = e.file_type()?;
            let dst = to.join(e.file_name());
            if t.is_dir() {
                copy(&e.path(), &dst)?;
            } else if t.is_file() {
                std::fs::copy(e.path(), dst)?;
            }
        }
        Ok(())
    }
    if let Err(e) = copy(from, to) {
        let _ = std::fs::remove_dir_all(to);
        return Err(e);
    }
    // The source must go as a whole: a folder that cannot be renamed holds open files, and
    // deleting what can be deleted would leave half of it. Renaming it first proves it can go.
    let mut doomed = from.as_os_str().to_owned();
    doomed.push(".moved");
    let doomed = PathBuf::from(doomed);
    if let Err(e) = std::fs::rename(from, &doomed) {
        let _ = std::fs::remove_dir_all(to);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&doomed);
    Ok(())
}

/// A name in the trash no other removal uses.
fn trash_slot(work: &Path, id: &str) -> PathBuf {
    let mut n = 0u32;
    loop {
        let p = work.join("trash").join(format!("{id}-{n}"));
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Downloads, checks and installs `id` (or updates it), then returns the new view. `progress`
/// gets (bytes done, bytes total) of the download.
pub fn install(id: &str, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> Result<StoreCatalog, String> {
    let held = hold()?;
    let (raw, _, _) = raw_catalog(false)?;
    let p = raw.iter().find(|p| p.id == id).ok_or_else(|| format!("{id} is not in the plugin catalog"))?;
    let (_, d) = download_for(p, platforms()).ok_or_else(|| format!("{} is not available for this computer", p.name))?;
    let (Some(sha), Some(size)) = (d.sha256.as_deref(), d.size) else {
        return Err(format!("{} installs with its own installer: open its download page", p.name));
    };
    if !is_archive(&d.kind) {
        return Err(format!("{} installs with its own installer: open its download page", p.name));
    }
    if size > MAX_ARCHIVE {
        return Err(format!("{} is too large to install from the store", p.name));
    }
    let root = store_root().ok_or("the VST3 folder for this user is unknown")?;
    std::fs::create_dir_all(&root).map_err(|e| format!("cannot create {}: {e}", root.display()))?;
    let staging = held.work.join("staging");
    std::fs::create_dir_all(&staging).map_err(|e| format!("cannot create {}: {e}", staging.display()))?;
    let archive = staging.join(format!("{id}.download"));
    let unpacked = staging.join(id);
    let fresh = staging.join(format!("{id}.new"));
    let old = staging.join(format!("{id}.old"));
    let clean = || {
        let _ = std::fs::remove_file(&archive);
        let _ = std::fs::remove_dir_all(&unpacked);
        let _ = std::fs::remove_dir_all(&fresh);
        let _ = std::fs::remove_dir_all(&old);
    };
    clean();
    let res = (|| {
        fetch(&d.url, sha, size, &archive, cancel, progress)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.to_string());
        }
        unpack(&archive, &d.kind, &unpacked)?;
        let _ = std::fs::remove_file(&archive);
        let bundles = bundles_in(&unpacked, &d.bundles)?;
        std::fs::create_dir_all(&fresh).map_err(|e| e.to_string())?;
        let mut names = Vec::new();
        for b in &bundles {
            let name = b.file_name().ok_or("a bundle without a name")?.to_owned();
            let to = fresh.join(&name);
            if to.exists() {
                return Err(format!("the archive has two bundles named {}", name.to_string_lossy()));
            }
            std::fs::rename(b, &to).map_err(|e| format!("cannot move {}: {e}", name.to_string_lossy()))?;
            names.push(name.to_string_lossy().to_string());
        }
        let dest = root.join(id);
        let had = dest.exists();
        if had {
            move_dir(&dest, &old).map_err(|e| in_use(&p.name, e))?;
        }
        let put_back = || {
            if had {
                let _ = move_dir(&old, &dest);
            }
        };
        if let Err(e) = move_dir(&fresh, &dest) {
            put_back();
            return Err(format!("cannot install {}: {e}", p.name));
        }
        let mut list = load_installed();
        list.insert(id.to_string(), InstalledPlugin { version: p.version.clone(), bundles: names });
        if let Err(e) = save_installed(&list) {
            // not recorded means not installed: the new files go, the previous version returns
            let _ = move_dir(&dest, &trash_slot(&held.work, id));
            put_back();
            return Err(format!("cannot record the install of {}: {e}", p.name));
        }
        Ok(())
    })();
    clean();
    let _ = std::fs::remove_dir(&staging); // only when empty
    res?;
    catalog(false)
}

fn in_use(name: &str, e: std::io::Error) -> String {
    format!("{name} is in use ({e}): remove it from the project, or restart StinStudio, and try again")
}

/// Removes a plugin the store installed (and nothing else), then returns the new view.
pub fn uninstall(id: &str) -> Result<StoreCatalog, String> {
    let held = hold()?;
    if !valid_id(id) {
        return Err(format!("`{id}` is not a plugin id"));
    }
    let mut list = load_installed();
    let Some(_) = list.get(id) else {
        return Err(format!("{id} was not installed by the Plugin Store"));
    };
    let root = store_root().ok_or("the VST3 folder for this user is unknown")?;
    let dir = root.join(id);
    // out of the scanned folder first (a loaded plugin cannot move, and then nothing changes),
    // forgotten second, deleted last: what cannot be deleted now goes at the next store change
    let gone = trash_slot(&held.work, id);
    if dir.exists() {
        move_dir(&dir, &gone).map_err(|e| in_use(id, e))?;
    }
    list.remove(id);
    if let Err(e) = save_installed(&list) {
        if gone.exists() {
            let _ = move_dir(&gone, &dir);
        }
        return Err(format!("cannot record the removal of {id}: {e}"));
    }
    let _ = std::fs::remove_dir_all(&gone);
    catalog(false)
}

/// Streams `url` to `dst`, failing unless exactly `size` bytes with SHA-256 `sha` arrive.
fn fetch(url: &str, sha: &str, size: u64, dst: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("the download link is not https".into());
    }
    let mut resp = crate::net::agent().get(url).call().map_err(|e| format!("download failed: {}", crate::net::explain(&e)))?;
    let mut body = resp.body_mut().with_config().limit(size + 1).reader();
    let mut file = std::fs::File::create(dst).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let (mut done, mut told) = (0u64, 0u64);
    progress(0, size);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return Err(format!("download failed: {e}")),
        };
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if done - told >= 1 << 19 {
            told = done;
            progress(done, size);
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != size || !got.eq_ignore_ascii_case(sha) {
        return Err("the download does not match the catalog's checksum (changed or damaged): nothing was installed".into());
    }
    progress(size, size);
    Ok(())
}

/// `name` as a relative path that stays inside the folder it is unpacked to; `None` otherwise.
fn safe_rel(name: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in name.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn unpack(archive: &Path, kind: &str, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let f = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let bad = |e: &dyn std::fmt::Display| format!("the archive cannot be unpacked: {e}");
    let mut total = 0u64;
    let mut budget = |n: u64| -> Result<(), String> {
        total += n;
        if total > MAX_UNPACKED {
            Err("the archive unpacks to more than 4 GB".into())
        } else {
            Ok(())
        }
    };
    match kind {
        "zip" => {
            let mut z = zip::ZipArchive::new(f).map_err(|e| bad(&e))?;
            for i in 0..z.len() {
                let mut e = z.by_index(i).map_err(|e| bad(&e))?;
                let Some(rel) = e.enclosed_name().and_then(|p| safe_rel(&p)) else { continue };
                let out = to.join(rel);
                if e.is_dir() {
                    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                    continue;
                }
                if e.is_symlink() {
                    continue;
                }
                budget(e.size())?;
                if let Some(dir) = out.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                std::io::copy(&mut (&mut e).take(MAX_UNPACKED), &mut w).map_err(|e| bad(&e))?;
                #[cfg(unix)]
                if let Some(mode) = e.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode & 0o755));
                }
            }
        }
        "tar.gz" | "tar.xz" => {
            let reader: Box<dyn Read> = if kind == "tar.gz" {
                Box::new(flate2::read::GzDecoder::new(std::io::BufReader::new(f)))
            } else {
                Box::new(xz2::read::XzDecoder::new(std::io::BufReader::new(f)))
            };
            let mut t = tar::Archive::new(reader);
            for e in t.entries().map_err(|e| bad(&e))? {
                let mut e = e.map_err(|e| bad(&e))?;
                let path = e.path().map_err(|e| bad(&e))?.into_owned();
                let Some(rel) = safe_rel(&path) else { continue };
                let out = to.join(rel);
                match e.header().entry_type() {
                    tar::EntryType::Directory => std::fs::create_dir_all(&out).map_err(|e| e.to_string())?,
                    tar::EntryType::Regular | tar::EntryType::Continuous => {
                        budget(e.size())?;
                        if let Some(dir) = out.parent() {
                            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                        }
                        let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                        std::io::copy(&mut (&mut e).take(MAX_UNPACKED), &mut w).map_err(|e| bad(&e))?;
                        #[cfg(unix)]
                        if let Ok(mode) = e.header().mode() {
                            use std::os::unix::fs::PermissionsExt;
                            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode & 0o755));
                        }
                    }
                    _ => {} // links and devices are not plugin files
                }
            }
        }
        other => return Err(format!("`{other}` archives are not supported")),
    }
    Ok(())
}

/// The `.vst3` bundles to install: the catalog's list (paths inside the archive), or every
/// bundle in it when the catalog lists none.
fn bundles_in(dir: &Path, listed: &[String]) -> Result<Vec<PathBuf>, String> {
    let found: Vec<PathBuf> = if listed.is_empty() {
        let mut all = Vec::new();
        fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3")) {
                    out.push(p);
                } else if depth < 6 && e.file_type().is_ok_and(|t| t.is_dir()) {
                    walk(&p, depth + 1, out);
                }
            }
        }
        walk(dir, 0, &mut all);
        all.sort();
        all
    } else {
        listed
            .iter()
            .map(|b| safe_rel(Path::new(b)).map(|r| dir.join(r)).ok_or_else(|| format!("the catalog lists an unsafe bundle path: {b}")))
            .collect::<Result<_, _>>()?
    };
    if let Some(missing) = found.iter().find(|b| !b.exists()) {
        return Err(format!("the archive has no {}", missing.file_name().unwrap_or_default().to_string_lossy()));
    }
    if found.is_empty() {
        return Err("the archive holds no VST3 plugin".into());
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"{"schema":1,"plugins":[
      {"id":"surge-xt","name":"Surge XT","developer":"Surge Synth Team","description":"A synth.","kind":"instrument",
       "category":"synth","tags":["wavetable"],"license":"GPL-3.0","open_source":true,
       "source":"https://github.com/surge-synthesizer/surge","homepage":"https://surge-synthesizer.github.io/",
       "version":"1.3.4","downloads":{
         "windows-x64":{"type":"zip","url":"https://x/s.zip","sha256":"ab","size":10,"bundles":["Surge XT.vst3"]},
         "linux-x64":{"type":"installer","url":"https://x/s.deb"}},
       "verified":{"windows-x64":{"status":"issues","synkopa":"0.9.50","date":"2026-12-09","checks":[
         {"check":"scan","detail":"1 class","ok":true,"warn":false},
         {"check":"audio","detail":"silent","ok":true,"warn":true}]}},
       "screenshot":{"url":"https://x/s.png","width":800,"height":600},"stars":3712},
      {"id":"Bad Id","name":"x","developer":"x","description":"x","kind":"effect","license":"MIT","version":"1"},
      {"id":"broken","name":"no developer or version"},
      {"id":"aaa","name":"Aaa","developer":"d","description":"x","kind":"effect","license":"freeware","version":"2",
       "homepage":"http://insecure.example"}
    ]}"#;

    #[test]
    fn entries_it_cannot_read_or_with_unsafe_ids_are_skipped() {
        let list = parse(CATALOG.as_bytes()).unwrap();
        assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["surge-xt", "aaa"]);
        assert!(parse(b"{}").is_err());
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn the_view_is_per_os_and_sorted_by_name() {
        let raw = parse(CATALOG.as_bytes()).unwrap();
        let win = view(&raw, &Installed::new(), None, &["windows-x64"]);
        assert_eq!(win[0].id, "aaa");
        assert!(win[0].download.is_none() && !win[0].has_homepage, "http links are not offered");
        let s = &win[1];
        assert_eq!(s.download, Some(StoreDownload { kind: "archive", size: Some(10) }));
        let c = s.check.as_ref().unwrap();
        assert_eq!(c.status, "issues");
        assert_eq!(c.problems, ["audio: silent"]);
        assert!(s.has_homepage && s.has_source && !s.has_donate);
        assert_eq!((s.stars, win[0].stars), (Some(3712), None), "stars only where the catalog counted them");
        let linux = view(&raw, &Installed::new(), None, &["linux-x64"]);
        assert_eq!(linux[1].download.as_ref().unwrap().kind, "installer");
        assert!(linux[1].check.is_none(), "not checked on this OS");
        assert!(view(&raw, &Installed::new(), None, &["macos-arm64"])[1].download.is_none());
    }

    #[test]
    fn installed_needs_the_files_too() {
        let raw = parse(CATALOG.as_bytes()).unwrap();
        let root = tempfile::tempdir().unwrap();
        let mut inst = Installed::new();
        inst.insert("surge-xt".into(), InstalledPlugin { version: "1.3.3".into(), bundles: vec![] });
        assert_eq!(view(&raw, &inst, Some(root.path()), &["windows-x64"])[1].installed, None, "deleted by hand");
        std::fs::create_dir(root.path().join("surge-xt")).unwrap();
        assert_eq!(view(&raw, &inst, Some(root.path()), &["windows-x64"])[1].installed.as_deref(), Some("1.3.3"));
    }

    #[test]
    fn unsafe_paths_never_leave_the_folder() {
        assert_eq!(safe_rel(Path::new("a/b.vst3")), Some(PathBuf::from("a/b.vst3")));
        assert_eq!(safe_rel(Path::new("./a")), Some(PathBuf::from("a")));
        assert_eq!(safe_rel(Path::new("../evil")), None);
        assert_eq!(safe_rel(Path::new("a/../../evil")), None);
        assert_eq!(safe_rel(Path::new("/etc/passwd")), None);
        assert_eq!(safe_rel(Path::new("")), None);
    }

    fn zip_with(files: &[(&str, &[u8])]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
        (dir, p)
    }

    #[test]
    fn a_zip_unpacks_inside_and_its_bundles_are_found() {
        let (dir, zip) =
            zip_with(&[("Pack/Thing.vst3/Contents/x86_64-win/Thing.vst3", b"dll"), ("Pack/readme.txt", b"hi"), ("../escape.txt", b"no")]);
        let out = dir.path().join("out");
        unpack(&zip, "zip", &out).unwrap();
        assert!(out.join("Pack/Thing.vst3/Contents/x86_64-win/Thing.vst3").is_file());
        assert!(!dir.path().join("escape.txt").exists());
        let all = bundles_in(&out, &[]).unwrap();
        assert_eq!(all, [out.join("Pack").join("Thing.vst3")]);
        assert_eq!(bundles_in(&out, &["Pack/Thing.vst3".into()]).unwrap(), [out.join("Pack/Thing.vst3")]);
        assert!(bundles_in(&out, &["Pack/Other.vst3".into()]).unwrap_err().contains("Other.vst3"));
        assert!(bundles_in(&out, &["../x.vst3".into()]).is_err());
        assert!(unpack(&zip, "rar", &out).is_err());
    }

    #[test]
    fn a_tar_gz_unpacks_and_skips_links() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.tar.gz");
        {
            let gz = flate2::write::GzEncoder::new(std::fs::File::create(&p).unwrap(), flate2::Compression::fast());
            let mut t = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(3);
            h.set_mode(0o644);
            h.set_cksum();
            t.append_data(&mut h, "X.vst3/Contents/x86_64-linux/X.so", &b"elf"[..]).unwrap();
            let mut l = tar::Header::new_gnu();
            l.set_entry_type(tar::EntryType::Symlink);
            l.set_size(0);
            t.append_link(&mut l, "evil", "/etc/passwd").unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.path().join("out");
        unpack(&p, "tar.gz", &out).unwrap();
        assert!(out.join("X.vst3/Contents/x86_64-linux/X.so").is_file());
        assert!(!out.join("evil").exists());
    }

    /// The whole install against the published catalog. Run it with LOCALAPPDATA (Windows) or
    /// HOME (Linux) pointing at an empty folder: `cargo test -p wave-app --lib live_install -- --ignored`.
    #[test]
    #[ignore = "downloads from the network and writes the user VST3 folder"]
    fn live_install() {
        let id = std::env::var("STORE_ID").unwrap_or_else(|_| "dragonfly-reverb".into());
        let c = catalog(true).unwrap();
        assert!(c.offline.is_none());
        let p = c.plugins.iter().find(|p| p.id == id).unwrap();
        assert_eq!(p.download.as_ref().unwrap().kind, "archive");
        let calls = std::sync::atomic::AtomicU32::new(0);
        let after = install(&id, &AtomicBool::new(false), &|_, _| {
            calls.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        assert!(calls.load(Ordering::Relaxed) >= 2);
        let dir = store_root().unwrap().join(&id);
        let bundles: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        eprintln!("installed {bundles:?} into {}", dir.display());
        assert!(!bundles.is_empty() && bundles.iter().all(|b| b.to_string_lossy().ends_with(".vst3")));
        assert_eq!(after.plugins.iter().find(|p| p.id == id).unwrap().installed.as_deref(), Some(p.version.as_str()));
        assert!(!store_root().unwrap().join(".staging").exists(), "nothing is unpacked in the scanned folder");
        // reinstalling over it swaps the folder and keeps the record
        install(&id, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert!(dir.is_dir());
        let work = wave_plugin_scan::data_file("store-work").unwrap();
        assert!(std::fs::read_dir(work.join("staging")).map_or(true, |mut d| d.next().is_none()), "the work folder is cleaned up");
        // a cancelled reinstall leaves the install as it was
        let stop = AtomicBool::new(true);
        assert_eq!(install(&id, &stop, &|_, _| {}).unwrap_err(), CANCELLED);
        assert!(dir.is_dir());
        let gone = uninstall(&id).unwrap();
        assert!(!dir.exists());
        assert!(gone.plugins.iter().find(|p| p.id == id).unwrap().installed.is_none());
        assert!(uninstall(&id).is_err(), "only what the store installed");
    }

    #[test]
    fn a_folder_moves_whole_and_trash_slots_never_collide() {
        let t = tempfile::tempdir().unwrap();
        let from = t.path().join("a");
        std::fs::create_dir_all(from.join("X.vst3/Contents")).unwrap();
        std::fs::write(from.join("X.vst3/Contents/bin"), b"plugin").unwrap();
        let to = t.path().join("b");
        move_dir(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read(to.join("X.vst3/Contents/bin")).unwrap(), b"plugin");

        std::fs::create_dir_all(t.path().join("trash")).unwrap();
        let first = trash_slot(t.path(), "dexed");
        std::fs::create_dir_all(&first).unwrap();
        let second = trash_slot(t.path(), "dexed");
        assert_ne!(first, second);
        assert!(second.starts_with(t.path().join("trash")));
    }

    #[test]
    fn ids_are_plain() {
        assert!(valid_id("surge-xt"));
        for bad in ["", "Surge", "a/b", "..", "a b", &"x".repeat(65)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }
}
