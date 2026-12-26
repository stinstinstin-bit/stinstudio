//! Which module the code that crashed StinStudio was in, for the next start to name the plugin.
//!
//! A plugin loaded inside StinStudio that crashes closes StinStudio. The next start knows which
//! plugins were loaded (the live marker), not which of them crashed. This records where:
//!
//! * **Linux**: a handler for the fatal signals writes the faulting address, the thread's
//!   name, a stretch of its stack and `/proc/self/maps` to a file opened at start. Only
//!   async-signal-safe system calls, no allocation; the next start resolves the addresses to
//!   modules. The signal then goes on to whoever had it before (Rust's stack-overflow check,
//!   or the default action), so the crash itself is unchanged.
//! * **Windows**: an unhandled-exception filter writes the module of the faulting address and
//!   the modules seen on the crashing thread's stack, then calls the filter set before it.
//! * **macOS**: the system's own crash report (`~/Library/Logs/DiagnosticReports/*.ips`) of
//!   the process the file names.
//!
//! The file starts with the session's process id; a crash appends a `--- crash` section.

use std::path::Path;

/// What one session left behind.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    pub pid: u32,
    /// How it crashed ("segmentation fault", "access violation"…); `None`: no crash recorded.
    pub what: Option<String>,
    /// The crashing thread's name, when it had one.
    pub thread: Option<String>,
    /// The module (shared library, DLL, bundle executable) the crashing instruction was in.
    pub site: Option<String>,
    /// Modules seen on the crashing thread's stack, nearest first, each once, `site` excluded:
    /// callers, usually, though a stale value on the stack can name a module too.
    pub stack: Vec<String>,
}

impl Record {
    pub fn crashed(&self) -> bool {
        self.what.is_some()
    }
}

/// Starts recording this process's crashes in `file`, and returns what the previous session
/// that used `file` recorded (`None` when there was none). Call once, early, in the process
/// that hosts plugins; worker processes keep their own crashes.
pub fn install(file: &Path) -> Option<Record> {
    let previous = std::fs::read_to_string(file).ok().and_then(|t| parse(&t));
    #[cfg(target_os = "macos")]
    let previous = previous.map(|r| if r.crashed() { r } else { macos::from_reports(r.pid).unwrap_or(r) });
    if write_private(file, format!("pid {}\n", std::process::id()).as_bytes()).is_ok() {
        platform::arm(file);
    }
    previous
}

/// Writes `file` readable by its owner alone: a crash appends raw stack words to it, which can
/// hold any of the process's data. A file left by an older version is narrowed first.
fn write_private(file: &Path, text: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        o.mode(0o600);
        if file.exists() {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    o.open(file)?.write_all(text)
}

/// Reads a record file (see the crate docs).
pub fn parse(text: &str) -> Option<Record> {
    let mut lines = text.lines();
    let pid = lines.next()?.strip_prefix("pid ")?.trim().parse().ok()?;
    let mut r = Record { pid, ..Record::default() };
    let (mut pc, mut words, mut maps, mut in_maps) = (None, Vec::new(), Vec::new(), false);
    for line in lines {
        if in_maps {
            maps.push(line);
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "signal" => r.what = Some(signal_name(value.trim().parse().unwrap_or(0))),
            "code" => r.what = Some(exception_name(u32::from_str_radix(value.trim(), 16).unwrap_or(0))),
            "thread" => r.thread = Some(value.trim().to_owned()).filter(|t| !t.is_empty()),
            "pc" => pc = usize::from_str_radix(value.trim(), 16).ok(),
            "stack" => words.extend(value.split_whitespace().filter_map(|w| usize::from_str_radix(w, 16).ok())),
            "site" => r.site = Some(value.to_owned()).filter(|s| !s.is_empty()),
            "stackmodule" => push_unique(&mut r.stack, value),
            "maps" => in_maps = true,
            _ => {}
        }
    }
    if !maps.is_empty() {
        let maps = Maps::parse(&maps);
        if let Some(pc) = pc {
            r.site = maps.module(pc).map(str::to_owned);
        }
        for w in words {
            if let Some(m) = maps.module(w) {
                push_unique(&mut r.stack, m);
            }
        }
    }
    let site = r.site.clone();
    r.stack.retain(|m| Some(m) != site.as_ref());
    Some(r)
}

/// Reads a macOS crash report (`.ips`: a JSON header line, then the JSON report).
pub fn parse_ips(text: &str) -> Option<Record> {
    let (_, body) = text.split_once('\n')?;
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let pid = u32::try_from(v["pid"].as_u64()?).ok()?;
    let images: Vec<Option<&str>> = v["usedImages"].as_array()?.iter().map(|i| i["path"].as_str()).collect();
    let thread = &v["threads"][v["faultingThread"].as_u64()? as usize];
    let mut modules = Vec::new();
    for f in thread["frames"].as_array()? {
        let m = f["imageIndex"].as_u64().and_then(|i| images.get(i as usize).copied().flatten());
        modules.push(m);
    }
    let exc = &v["exception"];
    let what = match (exc["type"].as_str(), exc["signal"].as_str()) {
        (Some(t), Some(s)) => format!("{t} ({s})"),
        (Some(t), None) => t.to_owned(),
        _ => "crash".to_owned(),
    };
    let mut r = Record {
        pid,
        what: Some(what),
        thread: thread["name"].as_str().or(thread["queue"].as_str()).map(str::to_owned),
        site: modules.first().copied().flatten().map(str::to_owned),
        stack: Vec::new(),
    };
    for m in modules.into_iter().skip(1).flatten() {
        if Some(m) != r.site.as_deref() {
            push_unique(&mut r.stack, m);
        }
    }
    Some(r)
}

fn push_unique(list: &mut Vec<String>, m: &str) {
    if !m.is_empty() && !list.iter().any(|x| x == m) {
        list.push(m.to_owned());
    }
}

/// The executable mappings of `/proc/self/maps`, by address.
struct Maps<'a>(Vec<(usize, usize, &'a str)>);

impl<'a> Maps<'a> {
    fn parse(lines: &[&'a str]) -> Self {
        let mut v = Vec::new();
        for l in lines {
            let mut f = l.split_whitespace();
            let (Some(range), Some(perms)) = (f.next(), f.next()) else { continue };
            // offset, device, inode, then the path (which may hold spaces)
            let path = l.splitn(6, char::is_whitespace).filter(|s| !s.is_empty()).nth(5).map(str::trim);
            let Some(path) = path.filter(|p| p.starts_with('/')) else { continue };
            let Some((lo, hi)) = range.split_once('-') else { continue };
            if let (Ok(lo), Ok(hi), true) = (usize::from_str_radix(lo, 16), usize::from_str_radix(hi, 16), perms.contains('x')) {
                v.push((lo, hi, path.trim_end_matches(" (deleted)")));
            }
        }
        Maps(v)
    }

    fn module(&self, addr: usize) -> Option<&'a str> {
        self.0.iter().find(|(lo, hi, _)| (*lo..*hi).contains(&addr)).map(|m| m.2)
    }
}

fn signal_name(sig: i32) -> String {
    match sig {
        11 => "segmentation fault".into(),
        7 | 10 => "bus error".into(),
        4 => "illegal instruction".into(),
        8 => "arithmetic exception".into(),
        6 => "abort".into(),
        n => format!("signal {n}"),
    }
}

fn exception_name(code: u32) -> String {
    match code {
        0xC000_0005 => "access violation".into(),
        0xC000_00FD => "stack overflow".into(),
        0xC000_001D => "illegal instruction".into(),
        0xC000_0094 => "integer division by zero".into(),
        0xC000_0409 => "stack buffer overrun".into(),
        0xC000_0374 => "heap corruption".into(),
        0x8000_0003 => "breakpoint".into(),
        c => format!("exception 0x{c:08X}"),
    }
}

/// A fixed buffer written out in pieces: what a crash handler may use (no allocation).
#[cfg(any(target_os = "linux", windows))]
struct Out<'a, W: FnMut(&[u8])> {
    buf: &'a mut [u8],
    len: usize,
    sink: W,
}

#[cfg(any(target_os = "linux", windows))]
impl<W: FnMut(&[u8])> Out<'_, W> {
    fn bytes(&mut self, b: &[u8]) {
        for chunk in b.chunks(self.buf.len()) {
            if self.len + chunk.len() > self.buf.len() {
                self.flush();
            }
            self.buf[self.len..self.len + chunk.len()].copy_from_slice(chunk);
            self.len += chunk.len();
        }
    }

    fn hex(&mut self, v: usize) {
        let mut d = [0u8; 16];
        let (mut i, mut x) = (d.len(), v);
        loop {
            i -= 1;
            d[i] = b"0123456789abcdef"[x & 15];
            x >>= 4;
            if x == 0 {
                break;
            }
        }
        self.bytes(&d[i..]);
    }

    #[cfg_attr(windows, allow(dead_code))] // the Windows record has no decimal field
    fn dec(&mut self, v: u32) {
        let mut d = [0u8; 10];
        let (mut i, mut x) = (d.len(), v);
        loop {
            i -= 1;
            d[i] = b'0' + (x % 10) as u8;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        self.bytes(&d[i..]);
    }

    fn flush(&mut self) {
        if self.len > 0 {
            (self.sink)(&self.buf[..self.len]);
            self.len = 0;
        }
    }
}

/// Scratch memory for the handler, used by the first crash only (see `BUSY`).
#[cfg(any(target_os = "linux", windows))]
struct Scratch<const N: usize>(std::cell::UnsafeCell<[u8; N]>);
// SAFETY: touched only by the one thread that won `BUSY`
#[cfg(any(target_os = "linux", windows))]
unsafe impl<const N: usize> Sync for Scratch<N> {}

/// Stack words read from the crashing thread.
#[cfg(any(target_os = "linux", windows))]
const STACK_BYTES: usize = 4096;

#[cfg(target_os = "linux")]
mod platform {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

    use super::{Out, Scratch, STACK_BYTES};

    const SIGNALS: [libc::c_int; 5] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT];

    static FD: AtomicI32 = AtomicI32::new(-1);
    /// Set by the first crash: only it is written, and the scratch memory is its own.
    static BUSY: AtomicBool = AtomicBool::new(false);
    static ARMED: AtomicBool = AtomicBool::new(false);
    static OUT: Scratch<4096> = Scratch(std::cell::UnsafeCell::new([0; 4096]));
    static STACK: Scratch<STACK_BYTES> = Scratch(std::cell::UnsafeCell::new([0; STACK_BYTES]));
    static MAPS: Scratch<4096> = Scratch(std::cell::UnsafeCell::new([0; 4096]));
    struct Old(std::cell::UnsafeCell<[std::mem::MaybeUninit<libc::sigaction>; 5]>);
    // SAFETY: written once by `arm` before any handler can run; read-only afterwards
    unsafe impl Sync for Old {}
    static OLD: Old = Old(std::cell::UnsafeCell::new([std::mem::MaybeUninit::uninit(); 5]));

    pub fn arm(file: &Path) {
        if ARMED.swap(true, Ordering::AcqRel) {
            return;
        }
        let Ok(c) = CString::new(file.as_os_str().as_bytes()) else { return };
        // SAFETY: plain system calls on our own file and our own signal dispositions
        unsafe {
            let fd = libc::open(c.as_ptr(), libc::O_WRONLY | libc::O_APPEND | libc::O_CLOEXEC);
            if fd < 0 {
                return;
            }
            FD.store(fd, Ordering::Release);
            let old = &mut *OLD.0.get();
            for (i, &sig) in SIGNALS.iter().enumerate() {
                let mut sa: libc::sigaction = std::mem::zeroed();
                sa.sa_sigaction = handler as *const () as usize;
                sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigemptyset(&mut sa.sa_mask);
                libc::sigaction(sig, &sa, old[i].as_mut_ptr());
            }
        }
    }

    extern "C" fn handler(sig: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
        // SAFETY: async-signal-safe system calls on memory this handler owns (BUSY)
        unsafe {
            if !BUSY.swap(true, Ordering::AcqRel) {
                record(sig, ctx);
            }
            // the signal goes on as if this handler had not been there
            if let Some(i) = SIGNALS.iter().position(|&s| s == sig) {
                libc::sigaction(sig, (*OLD.0.get())[i].as_ptr(), std::ptr::null_mut());
            }
            // a fault comes back when the instruction runs again; a signal that was sent
            // (kill, abort) is raised again, delivered once this handler returns
            if !info.is_null() && (*info).si_code <= 0 {
                libc::raise(sig);
            }
        }
    }

    unsafe fn record(sig: libc::c_int, ctx: *mut libc::c_void) {
        let fd = FD.load(Ordering::Acquire);
        if fd < 0 {
            return;
        }
        let mut out = Out {
            buf: &mut *OUT.0.get(),
            len: 0,
            sink: |b: &[u8]| {
                libc::write(fd, b.as_ptr().cast(), b.len());
            },
        };
        out.bytes(b"--- crash\nsignal ");
        out.dec(sig as u32);
        let (pc, sp) = registers(ctx);
        out.bytes(b"\npc ");
        out.hex(pc);
        let mut name = [0u8; 17];
        if libc::prctl(libc::PR_GET_NAME, name.as_mut_ptr()) == 0 {
            let n = name.iter().position(|&b| b == 0).unwrap_or(16);
            out.bytes(b"\nthread ");
            out.bytes(&name[..n]);
        }
        // the stack may end before STACK_BYTES: process_vm_readv reports what it could read
        // instead of faulting
        let stack = &mut *STACK.0.get();
        let local = libc::iovec { iov_base: stack.as_mut_ptr().cast(), iov_len: stack.len() };
        let remote = libc::iovec { iov_base: sp as *mut libc::c_void, iov_len: stack.len() };
        let got = if sp == 0 { -1 } else { libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) };
        out.bytes(b"\nstack");
        if got > 0 {
            for w in stack[..got as usize].as_chunks::<{ std::mem::size_of::<usize>() }>().0 {
                let v = usize::from_ne_bytes(*w);
                if v > 0x10000 {
                    out.bytes(b" ");
                    out.hex(v);
                }
            }
        }
        out.bytes(b"\nmaps\n");
        out.flush();
        let maps = libc::open(c"/proc/self/maps".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if maps >= 0 {
            let buf = &mut *MAPS.0.get();
            loop {
                let n = libc::read(maps, buf.as_mut_ptr().cast(), buf.len());
                if n <= 0 {
                    break;
                }
                libc::write(fd, buf.as_ptr().cast(), n as usize);
            }
            libc::close(maps);
        }
    }

    /// The faulting instruction and the stack pointer.
    unsafe fn registers(ctx: *mut libc::c_void) -> (usize, usize) {
        if ctx.is_null() {
            return (0, 0);
        }
        let uc = &*(ctx as *const libc::ucontext_t);
        #[cfg(target_arch = "x86_64")]
        {
            let g = &uc.uc_mcontext.gregs;
            (g[libc::REG_RIP as usize] as usize, g[libc::REG_RSP as usize] as usize)
        }
        #[cfg(target_arch = "aarch64")]
        {
            (uc.uc_mcontext.pc as usize, uc.uc_mcontext.sp as usize)
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = uc;
            (0, 0)
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

    use windows_sys::Win32::Foundation::{HMODULE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, WriteFile, FILE_APPEND_DATA, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetThreadStackGuarantee};

    use super::{Out, Scratch, STACK_BYTES};

    static FILE: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
    static PREV: AtomicUsize = AtomicUsize::new(0);
    static BUSY: AtomicBool = AtomicBool::new(false);
    static ARMED: AtomicBool = AtomicBool::new(false);
    static OUT: Scratch<4096> = Scratch(std::cell::UnsafeCell::new([0; 4096]));
    static STACK: Scratch<STACK_BYTES> = Scratch(std::cell::UnsafeCell::new([0; STACK_BYTES]));

    type Filter = unsafe extern "system" fn(*const EXCEPTION_POINTERS) -> i32;

    pub fn arm(file: &Path) {
        if ARMED.swap(true, Ordering::AcqRel) {
            return;
        }
        let wide: Vec<u16> = file.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: our own file, and the process's top-level filter (the previous one is chained)
        unsafe {
            let h = CreateFileW(
                wide.as_ptr(),
                FILE_APPEND_DATA,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h == INVALID_HANDLE_VALUE || h.is_null() {
                return;
            }
            FILE.store(h, Ordering::Release);
            // room for the filter on this thread after a stack overflow
            let mut guarantee = 64 * 1024;
            SetThreadStackGuarantee(&mut guarantee);
            let prev = SetUnhandledExceptionFilter(Some(filter));
            PREV.store(prev.map_or(0, |f| f as usize), Ordering::Release);
        }
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        if !BUSY.swap(true, Ordering::AcqRel) {
            record(info);
        }
        match PREV.load(Ordering::Acquire) {
            0 => 0, // EXCEPTION_CONTINUE_SEARCH: the default (Windows Error Reporting, exit)
            p => std::mem::transmute::<usize, Filter>(p)(info),
        }
    }

    unsafe fn module_of(addr: usize) -> HMODULE {
        let mut h: HMODULE = std::ptr::null_mut();
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        if GetModuleHandleExW(flags, addr as *const u16, &mut h) == 0 {
            return std::ptr::null_mut();
        }
        h
    }

    unsafe fn write_module<W: FnMut(&[u8])>(out: &mut Out<'_, W>, h: HMODULE) {
        let mut w = [0u16; 1024];
        let n = GetModuleFileNameW(h, w.as_mut_ptr(), w.len() as u32) as usize;
        for c in char::decode_utf16(w[..n.min(w.len())].iter().copied()) {
            let mut b = [0u8; 4];
            out.bytes(c.unwrap_or('?').encode_utf8(&mut b).as_bytes());
        }
    }

    unsafe fn record(info: *const EXCEPTION_POINTERS) {
        let file = FILE.load(Ordering::Acquire);
        if file.is_null() || info.is_null() || (*info).ExceptionRecord.is_null() {
            return;
        }
        let mut out = Out {
            buf: &mut *OUT.0.get(),
            len: 0,
            sink: |b: &[u8]| {
                let mut written = 0;
                WriteFile(file, b.as_ptr(), b.len() as u32, &mut written, std::ptr::null_mut());
            },
        };
        let rec = &*(*info).ExceptionRecord;
        out.bytes(b"--- crash\ncode ");
        out.hex(rec.ExceptionCode as u32 as usize);
        let site = module_of(rec.ExceptionAddress as usize);
        if !site.is_null() {
            out.bytes(b"\nsite ");
            write_module(&mut out, site);
        }
        let sp = if (*info).ContextRecord.is_null() { 0 } else { stack_pointer(&*(*info).ContextRecord) };
        let stack = &mut *STACK.0.get();
        let mut got = 0usize;
        if sp != 0 {
            ReadProcessMemory(GetCurrentProcess(), sp as *const _, stack.as_mut_ptr().cast(), stack.len(), &mut got);
        }
        let mut seen = [std::ptr::null_mut(); 32];
        let mut n_seen = 0;
        for w in stack[..got].as_chunks::<{ std::mem::size_of::<usize>() }>().0 {
            let v = usize::from_ne_bytes(*w);
            if v < 0x10000 {
                continue;
            }
            let h = module_of(v);
            if h.is_null() || h == site || seen[..n_seen].contains(&h) {
                continue;
            }
            if n_seen == seen.len() {
                break;
            }
            seen[n_seen] = h;
            n_seen += 1;
            out.bytes(b"\nstackmodule ");
            write_module(&mut out, h);
        }
        out.bytes(b"\n");
        out.flush();
    }

    #[cfg(target_arch = "x86_64")]
    fn stack_pointer(c: &windows_sys::Win32::System::Diagnostics::Debug::CONTEXT) -> usize {
        c.Rsp as usize
    }
    #[cfg(target_arch = "aarch64")]
    fn stack_pointer(c: &windows_sys::Win32::System::Diagnostics::Debug::CONTEXT) -> usize {
        c.Sp as usize
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    fn stack_pointer(_: &windows_sys::Win32::System::Diagnostics::Debug::CONTEXT) -> usize {
        0
    }
}

/// macOS writes its own report; nothing to arm.
#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    pub fn arm(_file: &std::path::Path) {}
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{parse_ips, Record};

    /// The system's crash report of process `pid` (written within a few seconds of the crash).
    pub fn from_reports(pid: u32) -> Option<Record> {
        let dir = std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library/Logs/DiagnosticReports");
        let week = std::time::Duration::from_secs(7 * 24 * 3600);
        let mut found: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "ips"))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                let t = m.modified().ok()?;
                (m.len() < 16 << 20 && t.elapsed().map_or(true, |age| age < week)).then(|| (t, e.path()))
            })
            .collect();
        found.sort_by_key(|x| std::cmp::Reverse(x.0));
        found.into_iter().take(50).find_map(|(_, p)| parse_ips(&std::fs::read_to_string(p).ok()?).filter(|r| r.pid == pid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_record_file_is_readable_by_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("crash-record-perm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mode = |f: &Path| std::fs::metadata(f).unwrap().permissions().mode() & 0o777;
        let fresh = dir.join("fresh.txt");
        let _ = std::fs::remove_file(&fresh);
        write_private(&fresh, b"pid 1\n").unwrap();
        assert_eq!(mode(&fresh), 0o600);
        // one an older version left world-readable is narrowed
        let old = dir.join("old.txt");
        std::fs::write(&old, "pid 2\n--- crash\n").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&old, b"pid 3\n").unwrap();
        assert_eq!(mode(&old), 0o600);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "pid 3\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_linux_record_names_the_module_of_the_faulting_address_and_the_callers() {
        let text = "pid 42\n--- crash\nsignal 11\npc 7f0000001234\nthread Work Thread 5\n\
            stack 10 7f0000002000 5500000010 7f0000001000 7f0000009999\nmaps\n\
            550000000000-550000100000 r-xp 00000000 08:01 1 /opt/StinStudio/wave-app\n\
            7f0000000000-7f0000003000 r-xp 00000000 08:01 2 /home/u/.vst3/BBC Symphony Orchestra.vst3/Contents/x86_64-linux/BBC Symphony Orchestra.so\n\
            7f0000003000-7f0000004000 rw-p 00003000 08:01 2 /home/u/.vst3/BBC Symphony Orchestra.vst3/Contents/x86_64-linux/BBC Symphony Orchestra.so\n\
            7f0000009000-7f000000a000 r-xp 00000000 08:01 3 /usr/lib/libc.so.6\n\
            7ffc00000000-7ffc00021000 rw-p 00000000 00:00 0 [stack]\n";
        let r = parse(text).unwrap();
        assert_eq!(r.pid, 42);
        assert_eq!(r.what.as_deref(), Some("segmentation fault"));
        assert_eq!(r.thread.as_deref(), Some("Work Thread 5"));
        let bbc = "/home/u/.vst3/BBC Symphony Orchestra.vst3/Contents/x86_64-linux/BBC Symphony Orchestra.so";
        assert_eq!(r.site.as_deref(), Some(bbc));
        // the site is not repeated; a word that is not code is no module
        assert_eq!(r.stack, vec!["/usr/lib/libc.so.6".to_owned()]);
    }

    #[test]
    fn a_session_without_a_crash_records_none() {
        let r = parse("pid 7\n").unwrap();
        assert!(!r.crashed());
        assert_eq!(parse(""), None);
        assert_eq!(parse("garbage\n"), None);
    }

    #[test]
    fn a_windows_record_lists_the_site_and_stack_modules() {
        let text = "pid 9\n--- crash\ncode c0000005\nsite C:\\Program Files\\Common Files\\VST3\\X.vst3\\Contents\\x86_64-win\\X.vst3\n\
            stackmodule C:\\Windows\\System32\\ntdll.dll\nstackmodule C:\\Program Files\\StinStudio\\StinStudio.exe\n";
        let r = parse(text).unwrap();
        assert_eq!(r.what.as_deref(), Some("access violation"));
        assert!(r.site.unwrap().ends_with("X.vst3"));
        assert_eq!(r.stack.len(), 2);
    }

    #[test]
    fn a_macos_crash_report_names_the_faulting_threads_modules() {
        // the shape of the report StinStudio 0.9.56 left when BBC Symphony Orchestra crashed in
        // its own worker thread (trimmed)
        let ips = r#"{"app_name":"wave-app","timestamp":"2026-12-12 21:04:10.00 +0100","bug_type":"309","os_version":"macOS 27.2.1","name":"wave-app"}
{
  "pid" : 51234,
  "procName" : "wave-app",
  "exception" : {"codes":"0x0000000000000001, 0xfffffffffffffff0","type":"EXC_BAD_ACCESS","signal":"SIGSEGV","subtype":"KERN_INVALID_ADDRESS at 0xfffffffffffffff0"},
  "faultingThread" : 38,
  "threads" : [ {"id":1,"queue":"com.apple.main-thread","frames":[{"imageIndex":0,"imageOffset":100}]} ]
}"#;
        // 38 threads before the faulting one
        let mut v: serde_json::Value = serde_json::from_str(ips.split_once('\n').unwrap().1).unwrap();
        let threads = v["threads"].as_array_mut().unwrap();
        for _ in 1..38 {
            threads.push(serde_json::json!({"frames":[{"imageIndex":0}]}));
        }
        threads.push(serde_json::json!({"name":"Work Thread 5","triggered":true,"frames":[
            {"imageIndex":1,"imageOffset":1},{"imageIndex":1,"imageOffset":2},{"imageIndex":2},{"imageIndex":1}]}));
        v["usedImages"] = serde_json::json!([
            {"path":"/Applications/StinStudio.app/Contents/MacOS/wave-app"},
            {"path":"/Library/Audio/Plug-Ins/VST3/BBC Symphony Orchestra.vst3/Contents/MacOS/BBC Symphony Orchestra"},
            {"path":"/usr/lib/system/libsystem_pthread.dylib"}
        ]);
        let text = format!("{}\n{}", ips.lines().next().unwrap(), serde_json::to_string_pretty(&v).unwrap());
        let r = parse_ips(&text).unwrap();
        assert_eq!(r.pid, 51234);
        assert_eq!(r.what.as_deref(), Some("EXC_BAD_ACCESS (SIGSEGV)"));
        assert_eq!(r.thread.as_deref(), Some("Work Thread 5"));
        assert!(r.site.as_deref().unwrap().contains("BBC Symphony Orchestra.vst3"));
        assert_eq!(r.stack, vec!["/usr/lib/system/libsystem_pthread.dylib".to_owned()]);
    }
}
