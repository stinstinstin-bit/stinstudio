//! An owned CoreAudio device workgroup. The HAL lookup runs on the control thread;
//! auxiliary render threads join once before processing and leave on that same thread.
//! Other platforms and devices without a workgroup retain their existing scheduling.
#[cfg(target_os = "macos")]
mod platform {
    use std::{
        ffi::c_void,
        marker::PhantomData,
        mem::size_of,
        ptr::{self, NonNull},
        rc::Rc,
        sync::Arc,
    };
    type Raw = *mut c_void;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }
    const fn address(selector: [u8; 4]) -> Address {
        Address { selector: u32::from_be_bytes(selector), scope: u32::from_be_bytes(*b"glob"), element: 0 }
    }

    // SDK os/workgroup_base.h: uint32_t sig, char opaque[36] on LP64.
    #[repr(C, align(8))]
    struct Token {
        sig: u32,
        opaque: [u8; 36],
    }
    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyData(
            id: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithBytes(allocator: Raw, bytes: *const u8, count: isize, encoding: u32, external: u8) -> Raw;
        fn CFRelease(value: Raw);
    }
    extern "C" {
        fn os_release(value: Raw);
        fn os_workgroup_join(group: Raw, token: *mut Token) -> i32;
        fn os_workgroup_leave(group: Raw, token: *mut Token);
    }

    struct Owned(NonNull<c_void>);
    // The retained OS object is safe to share; joins/leaves are per-thread.
    unsafe impl Send for Owned {}
    unsafe impl Sync for Owned {}
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { os_release(self.0.as_ptr()) }
        }
    }

    #[derive(Clone)]
    pub struct AudioWorkgroup(Arc<Owned>);
    impl AudioWorkgroup {
        /// Resolve CPAL's actual CoreAudio device UID, not the system default.
        pub fn from_device_uid(uid: &str) -> Option<Self> {
            if uid.is_empty() {
                return None;
            }
            unsafe {
                let cf = CFStringCreateWithBytes(ptr::null_mut(), uid.as_ptr(), uid.len().try_into().ok()?, 0x08000100, 0);
                if cf.is_null() {
                    return None;
                }
                let mut device = 0u32;
                let mut size = size_of::<u32>() as u32;
                let status = AudioObjectGetPropertyData(
                    1,
                    &address(*b"uidd"),
                    size_of::<Raw>() as u32,
                    (&cf as *const Raw).cast(),
                    &mut size,
                    (&mut device as *mut u32).cast(),
                );
                CFRelease(cf);
                if status != 0 || device == 0 || size != size_of::<u32>() as u32 {
                    log::warn!("audio workgroup: output UID lookup failed ({status})");
                    return None;
                }
                let mut raw: Raw = ptr::null_mut();
                let mut size = size_of::<Raw>() as u32;
                let status =
                    AudioObjectGetPropertyData(device, &address(*b"oswg"), 0, ptr::null(), &mut size, (&mut raw as *mut Raw).cast());
                if status != 0 || size != size_of::<Raw>() as u32 || raw.is_null() {
                    log::warn!("audio workgroup: device has no accessible workgroup ({status})");
                    return None;
                }
                // The HAL property returns an owned reference; release exactly once.
                Some(Self(Arc::new(Owned(NonNull::new(raw)?))))
            }
        }

        /// Join on the helper thread. The !Send guard guarantees a same-thread leave.
        pub fn join(&self) -> Option<Membership> {
            let mut token = Box::new(Token { sig: 0, opaque: [0; 36] });
            let status = unsafe { os_workgroup_join(self.0 .0.as_ptr(), &mut *token) };
            if status != 0 {
                log::warn!("audio workgroup: helper join failed ({status})");
                return None;
            }
            log::info!("audio workgroup: helper joined ({:?})", std::thread::current().name());
            Some(Membership { group: self.clone(), token, same_thread: PhantomData })
        }
    }

    pub struct Membership {
        group: AudioWorkgroup,
        token: Box<Token>,
        same_thread: PhantomData<Rc<()>>,
    }
    impl Drop for Membership {
        fn drop(&mut self) {
            unsafe { os_workgroup_leave(self.group.0 .0.as_ptr(), &mut *self.token) }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    #[derive(Clone)]
    pub struct AudioWorkgroup;
    pub struct Membership;
    impl AudioWorkgroup {
        pub fn from_device_uid(_: &str) -> Option<Self> {
            None
        }
        pub fn join(&self) -> Option<Membership> {
            None
        }
    }
}
pub use platform::{AudioWorkgroup, Membership};
