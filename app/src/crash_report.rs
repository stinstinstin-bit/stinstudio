//! The crash report the "StinStudio closed unexpectedly" dialog copies or sends to a new GitHub
//! issue: what the last session's crash record says (how it crashed, on which thread, in which
//! module, the modules on that thread's stack), the plugins that were loaded, whether a project
//! was opening, and this build. The user's home folder is written as `~`, and only the file name
//! of the project appears, so a report can be posted publicly as it is.

use std::fmt::Write as _;
use std::path::Path;

use crate::plugins::CrashSuspect;

/// What the report is built from (all of it known at start, before the dialog shows).
pub struct Facts<'a> {
    pub version: &'a str,
    pub os: &'a str,
    pub arch: &'a str,
    pub record: Option<&'a wave_crash_record::Record>,
    pub suspects: &'a [CrashSuspect],
    /// The project that closed StinStudio while it was opening.
    pub opening: Option<&'a str>,
    /// The user's home folder, written as `~` wherever a path starts with it.
    pub home: Option<&'a str>,
    /// Size and modification date (`YYYY-MM-DD`) of a plugin's module, which tell its build apart.
    pub module_info: &'a dyn Fn(&str) -> Option<(u64, String)>,
}

/// How many stack modules a report lists (the nearest ones; the rest say little).
const MAX_STACK: usize = 12;

/// The report as Markdown, `None` when there is nothing to report (a clean exit).
pub fn build(f: &Facts) -> Option<String> {
    let crashed = f.record.is_some_and(|r| r.crashed());
    if !crashed && f.suspects.is_empty() && f.opening.is_none() {
        return None;
    }
    let home = |p: &str| redact(p, f.home);
    let mut s = String::new();
    let _ = writeln!(s, "- StinStudio {} ({} {})", f.version, f.os, f.arch);
    match f.record.filter(|r| r.crashed()) {
        Some(r) => {
            let _ = write!(s, "- Crash: {}", r.what.as_deref().unwrap_or("unknown"));
            if let Some(t) = &r.thread {
                let _ = write!(s, " on thread `{t}`");
            }
            s.push('\n');
            if let Some(site) = &r.site {
                let _ = writeln!(s, "- Crashed in: `{}`", home(site));
            }
            if !r.stack.is_empty() {
                let _ = writeln!(s, "- On the stack (nearest first):");
                for m in r.stack.iter().take(MAX_STACK) {
                    let _ = writeln!(s, "  - `{}`", home(m));
                }
                if r.stack.len() > MAX_STACK {
                    let _ = writeln!(s, "  - … {} more", r.stack.len() - MAX_STACK);
                }
            }
        }
        None => s.push_str("- Crash: not recorded (StinStudio did not exit cleanly)\n"),
    }
    if let Some(p) = f.opening {
        // either separator: a report reads the same whichever system wrote the path
        let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
        let _ = writeln!(s, "- While opening a project: `{name}`");
    }
    if !f.suspects.is_empty() {
        let _ = writeln!(s, "- Plugins loaded at the time:");
        let mut seen = std::collections::HashSet::new();
        // one line per plugin, however many slots it was loaded in (the cause comes first)
        for p in f.suspects.iter().filter(|p| seen.insert((&p.format, &p.cid, &p.path))) {
            let _ = write!(s, "  - {} ({})", p.name, p.format.to_uppercase());
            if let Some(c) = &p.cause {
                s.push_str(if c.certain { " **crashed**" } else { " **likely cause**" });
            }
            let _ = write!(s, " `{}`", home(&p.path));
            if let Some((size, date)) = (f.module_info)(&p.path) {
                let _ = write!(s, " ({size} bytes, {date})");
            }
            s.push('\n');
        }
    }
    Some(s)
}

/// `path` with the home folder at its start written as `~` (case-insensitive on Windows).
fn redact(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(|h| h.trim_end_matches(['/', '\\'])).filter(|h| !h.is_empty()) else {
        return path.to_owned();
    };
    let starts = if cfg!(windows) { path.get(..home.len()).is_some_and(|p| p.eq_ignore_ascii_case(home)) } else { path.starts_with(home) };
    let rest = path.get(home.len()..).unwrap_or("");
    if starts && (rest.is_empty() || rest.starts_with(['/', '\\'])) {
        format!("~{rest}")
    } else {
        path.to_owned()
    }
}

/// Size and modification date of a plugin's module: the file, or the binary inside a bundle.
pub fn module_info(path: &str) -> Option<(u64, String)> {
    let mut meta = std::fs::metadata(path).ok()?;
    if meta.is_dir() {
        // a VST3/CLAP bundle: the largest file is the binary
        meta = walk_largest(Path::new(path), 4)?;
    }
    let modified = meta.modified().ok()?;
    let days = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() / 86_400;
    Some((meta.len(), civil_date(days as i64)))
}

fn walk_largest(dir: &Path, depth: u32) -> Option<std::fs::Metadata> {
    let mut best: Option<std::fs::Metadata> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let candidate = if m.is_dir() { (depth > 0).then(|| walk_largest(&e.path(), depth - 1)).flatten() } else { Some(m) };
        if let Some(c) = candidate {
            if best.as_ref().is_none_or(|b| c.len() > b.len()) {
                best = Some(c);
            }
        }
    }
    best
}

/// `YYYY-MM-DD` of a day count since 1970-01-01 (Howard Hinnant's civil_from_days).
fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::CrashCause;

    fn record() -> wave_crash_record::Record {
        wave_crash_record::Record {
            pid: 1,
            what: Some("access violation".into()),
            thread: Some("audio".into()),
            site: Some(r"C:\Windows\System32\ntdll.dll".into()),
            stack: vec![
                r"D:\Producer\VST2\Analog Lab V\x64\Analog Lab V.vst3".into(),
                r"C:\Users\Ann\AppData\Local\StinStudio\wave-app.exe".into(),
            ],
        }
    }
    fn suspect() -> CrashSuspect {
        CrashSuspect {
            format: "vst3".into(),
            cid: "c".into(),
            name: "Analog Lab V".into(),
            path: r"D:\Producer\VST2\Analog Lab V\x64\Analog Lab V.vst3".into(),
            cause: Some(CrashCause { certain: false, what: "access violation".into(), thread: Some("audio".into()) }),
        }
    }
    fn facts<'a>(
        record: Option<&'a wave_crash_record::Record>,
        suspects: &'a [CrashSuspect],
        opening: Option<&'a str>,
        info: &'a dyn Fn(&str) -> Option<(u64, String)>,
    ) -> Facts<'a> {
        Facts {
            version: "0.9.60",
            os: "windows",
            arch: "x86_64",
            record,
            suspects,
            opening,
            home: Some(r"C:\Users\Ann"),
            module_info: info,
        }
    }

    #[test]
    fn a_clean_exit_has_nothing_to_report() {
        let none = |_: &str| None;
        assert_eq!(build(&facts(None, &[], None, &none)), None);
        let clean = wave_crash_record::Record { pid: 1, what: None, thread: None, site: None, stack: vec![] };
        assert_eq!(build(&facts(Some(&clean), &[], None, &none)), None);
    }

    #[test]
    fn the_report_names_the_crash_its_module_stack_plugins_and_project() {
        let r = record();
        let s = [suspect()];
        let info = |_: &str| Some((31_539_016, "2022-07-18".to_owned()));
        let text = build(&facts(Some(&r), &s, Some(r"C:\Users\Ann\Music\Song.synkopa"), &info)).unwrap();
        assert!(text.contains("- StinStudio 0.9.60 (windows x86_64)"), "{text}");
        assert!(text.contains("- Crash: access violation on thread `audio`"), "{text}");
        assert!(text.contains(r"- Crashed in: `C:\Windows\System32\ntdll.dll`"), "{text}");
        assert!(text.contains(r"  - `D:\Producer\VST2\Analog Lab V\x64\Analog Lab V.vst3`"), "{text}");
        assert!(text.contains("- While opening a project: `Song.synkopa`"), "{text}");
        assert!(text.contains("Analog Lab V (VST3) **likely cause**"), "{text}");
        assert!(text.contains("(31539016 bytes, 2022-07-18)"), "{text}");
    }

    #[test]
    fn a_plugin_in_several_slots_is_listed_once() {
        let r = record();
        let mut again = suspect();
        again.cause = None;
        let s = [suspect(), again];
        let none = |_: &str| None;
        let text = build(&facts(Some(&r), &s, None, &none)).unwrap();
        assert_eq!(text.matches("Analog Lab V (VST3)").count(), 1, "{text}");
    }

    #[test]
    fn the_home_folder_never_appears() {
        let r = record();
        let none = |_: &str| None;
        let text = build(&facts(Some(&r), &[], Some(r"C:\Users\Ann\Music\Song.synkopa"), &none)).unwrap();
        assert!(!text.contains("Ann"), "{text}");
        assert!(text.contains(r"`~\AppData\Local\StinStudio\wave-app.exe`"), "{text}");
    }

    #[test]
    fn redact_only_whole_folder_prefixes() {
        assert_eq!(redact("/home/ann/x.so", Some("/home/ann")), "~/x.so");
        assert_eq!(redact("/home/anna/x.so", Some("/home/ann")), "/home/anna/x.so");
        assert_eq!(redact("/opt/x.so", None), "/opt/x.so");
    }

    #[test]
    fn a_long_stack_is_cut() {
        let mut r = record();
        r.stack = (0..20).map(|i| format!("/lib/m{i}.so")).collect();
        let none = |_: &str| None;
        let text = build(&facts(Some(&r), &[], None, &none)).unwrap();
        assert!(text.contains("m11.so") && !text.contains("m12.so") && text.contains("… 8 more"), "{text}");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(19_191), "2022-07-18");
        assert_eq!(civil_date(11_016), "2000-02-29");
    }
}
