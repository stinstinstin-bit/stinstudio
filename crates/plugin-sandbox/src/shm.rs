//! A named shared-memory region both processes map: the parent creates it, the plugin host
//! opens it by name.
//!
//! Unix: `shm_open` + `mmap`. The parent unlinks the name once the host has mapped it (or when
//! the region is dropped), so nothing is left in `/dev/shm` after a session. macOS caps names
//! at 31 bytes, hence the short `/snk-<pid>-<n>` names.
//!
//! Windows: a pagefile-backed file mapping in the session's `Local\` namespace; it goes away
//! when the last handle closes.

use std::sync::atomic::{AtomicU32, Ordering};

/// A unique name for a new region of this process.
pub fn unique_name() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    #[cfg(unix)]
    return format!("/snk-{:x}-{n:x}", std::process::id());
    #[cfg(windows)]
    return format!("Local\\synkopa-host-{}-{n}", std::process::id());
}

pub struct Region {
    ptr: *mut u8,
    len: usize,
    #[cfg(unix)]
    name: Option<std::ffi::CString>,
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
}

// SAFETY: the region is plain memory; who may write what, when, is the block protocol's job
// (see `block.rs`), and every access goes through raw pointers.
unsafe impl Send for Region {}
unsafe impl Sync for Region {}

impl Region {
    pub fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[cfg(unix)]
mod imp {
    use super::Region;
    use std::ffi::CString;
    use std::io;

    fn cname(name: &str) -> io::Result<CString> {
        CString::new(name).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "shared memory name with a NUL"))
    }

    unsafe fn map(fd: libc::c_int, len: usize) -> io::Result<*mut u8> {
        let p = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0);
        if p == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(p.cast())
    }

    impl Region {
        /// A new zeroed region of `len` bytes under `name` (which must not exist yet).
        pub fn create(name: &str, len: usize) -> io::Result<Region> {
            let c = cname(name)?;
            // SAFETY: plain libc calls on a name we own; every failure is checked
            unsafe {
                let fd = libc::shm_open(c.as_ptr(), libc::O_CREAT | libc::O_EXCL | libc::O_RDWR, 0o600 as libc::c_uint);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                let fail = |fd| {
                    let e = io::Error::last_os_error();
                    libc::close(fd);
                    libc::shm_unlink(c.as_ptr());
                    e
                };
                if libc::ftruncate(fd, len as libc::off_t) != 0 {
                    return Err(fail(fd));
                }
                // tmpfs hands out pages on first touch: a full /dev/shm would be a SIGBUS in
                // StinStudio then, not an error for the slot now
                #[cfg(target_os = "linux")]
                {
                    let r = libc::posix_fallocate(fd, 0, len as libc::off_t);
                    if r != 0 {
                        libc::close(fd);
                        libc::shm_unlink(c.as_ptr());
                        return Err(io::Error::from_raw_os_error(r));
                    }
                }
                let ptr = match map(fd, len) {
                    Ok(p) => p,
                    Err(_) => return Err(fail(fd)),
                };
                libc::close(fd);
                Ok(Region { ptr, len, name: Some(c) })
            }
        }

        /// The region another process created under `name`.
        pub fn open(name: &str, len: usize) -> io::Result<Region> {
            let c = cname(name)?;
            // SAFETY: as in `create`
            unsafe {
                let fd = libc::shm_open(c.as_ptr(), libc::O_RDWR, 0);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut st: libc::stat = std::mem::zeroed();
                if libc::fstat(fd, &mut st) != 0 || (st.st_size as usize) < len {
                    libc::close(fd);
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "the shared memory region is smaller than expected"));
                }
                let r = map(fd, len);
                libc::close(fd);
                Ok(Region { ptr: r?, len, name: None })
            }
        }

        /// Remove the name (the mapping stays valid in both processes). Idempotent.
        pub fn unlink(&mut self) {
            if let Some(c) = self.name.take() {
                // SAFETY: a name this process created
                unsafe { libc::shm_unlink(c.as_ptr()) };
            }
        }
    }

    impl Drop for Region {
        fn drop(&mut self) {
            self.unlink();
            // SAFETY: the mapping made in create/open, unmapped once
            unsafe { libc::munmap(self.ptr.cast(), self.len) };
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Region;
    use std::io;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS,
        PAGE_READWRITE,
    };

    pub(crate) fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    impl Region {
        pub fn create(name: &str, len: usize) -> io::Result<Region> {
            let w = wide(name);
            // SAFETY: Win32 calls with a NUL-terminated name; failures checked
            unsafe {
                let h = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE,
                    ((len as u64) >> 32) as u32,
                    len as u32,
                    w.as_ptr(),
                );
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                if io::Error::last_os_error().raw_os_error() == Some(183) {
                    // ERROR_ALREADY_EXISTS: somebody else's region
                    CloseHandle(h);
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, "shared memory name in use"));
                }
                let v = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, len);
                if v.Value.is_null() {
                    let e = io::Error::last_os_error();
                    CloseHandle(h);
                    return Err(e);
                }
                Ok(Region { ptr: v.Value.cast(), len, handle: h })
            }
        }

        pub fn open(name: &str, len: usize) -> io::Result<Region> {
            let w = wide(name);
            // SAFETY: as in `create`
            unsafe {
                let h = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, w.as_ptr());
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let v = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, len);
                if v.Value.is_null() {
                    let e = io::Error::last_os_error();
                    CloseHandle(h);
                    return Err(e);
                }
                Ok(Region { ptr: v.Value.cast(), len, handle: h })
            }
        }

        /// Windows names go away with their last handle: nothing to do.
        pub fn unlink(&mut self) {}
    }

    impl Drop for Region {
        fn drop(&mut self) {
            // SAFETY: the view and handle made in create/open, released once
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr.cast() });
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(windows)]
pub(crate) use imp::wide;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_mapping_sees_what_the_first_wrote() {
        let name = unique_name();
        let a = Region::create(&name, 4096).unwrap();
        let b = Region::open(&name, 4096).unwrap();
        unsafe {
            assert_eq!(*a.as_ptr().add(100), 0, "a new region is zeroed");
            *a.as_ptr().add(100) = 42;
            assert_eq!(*b.as_ptr().add(100), 42);
        }
        drop(b);
        drop(a);
    }

    #[cfg(unix)]
    #[test]
    fn the_name_is_gone_once_unlinked_but_the_mapping_stays() {
        let name = unique_name();
        let mut a = Region::create(&name, 4096).unwrap();
        let b = Region::open(&name, 4096).unwrap();
        a.unlink();
        assert!(Region::open(&name, 4096).is_err(), "the name was removed");
        unsafe {
            *a.as_ptr() = 7;
            assert_eq!(*b.as_ptr(), 7);
        }
    }

    #[test]
    fn opening_a_missing_region_is_an_error() {
        assert!(Region::open(&unique_name(), 4096).is_err());
    }
}
