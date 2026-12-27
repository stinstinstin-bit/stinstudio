//! Copied notes and clips on the system clipboard, for a second running copy of the app. They go
//! under StinStudio's own data type, never as text: pasting into another program gives nothing,
//! and reading never touches what another program copied (macOS would ask the user about that).
//! The text is the UI's (`ui/src/lib/songClip.ts`), which checks what it reads. Windows runs one
//! copy at a time (single-instance), so there is nothing to hand over there.

/// The type on the clipboard.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const TYPE: &str = "com.stinstudio.song-clip";
/// Longest text written or read: bigger than any sane selection, small enough not to stall a copy.
const MAX_BYTES: usize = 8 << 20;

/// The clipboard's bytes as the UI's text: `None` when they are too long or not text.
fn text_of(bytes: Vec<u8>) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Puts `text` on the clipboard. On the main thread.
pub fn write(text: &str) -> Result<(), String> {
    if text.len() > MAX_BYTES {
        return Err("the selection is too big for the system clipboard".into());
    }
    sys::write(text.as_bytes())
}

/// What a copy of StinStudio (this one or another) put on the clipboard last, while it is still
/// there. On the main thread.
pub fn read() -> Option<String> {
    sys::read().and_then(text_of)
}

#[cfg(target_os = "macos")]
mod sys {
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSArray, NSData, NSString};

    pub fn write(bytes: &[u8]) -> Result<(), String> {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let ok = pb.setData_forType(Some(&NSData::with_bytes(bytes)), &NSString::from_str(super::TYPE));
        ok.then_some(()).ok_or_else(|| "the system clipboard refused the data".into())
    }

    pub fn read() -> Option<Vec<u8>> {
        let pb = NSPasteboard::generalPasteboard();
        let ty = NSString::from_str(super::TYPE);
        // the types can be listed without the system telling the user; the data only when it is ours
        pb.availableTypeFromArray(&NSArray::from_slice(&[&*ty]))?;
        Some(pb.dataForType(&ty)?.to_vec())
    }
}

#[cfg(target_os = "linux")]
mod sys {
    use gtk::{gdk, Clipboard, TargetEntry, TargetFlags};

    pub fn write(bytes: &[u8]) -> Result<(), String> {
        let data = bytes.to_vec();
        let targets = [TargetEntry::new(super::TYPE, TargetFlags::empty(), 0)];
        let ok = Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_with_data(&targets, move |_, sel, _| sel.set(&sel.target(), 8, &data));
        ok.then_some(()).ok_or_else(|| "the system clipboard refused the data".into())
    }

    pub fn read() -> Option<Vec<u8>> {
        Some(Clipboard::get(&gdk::SELECTION_CLIPBOARD).wait_for_contents(&gdk::Atom::intern(super::TYPE))?.data())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod sys {
    pub fn write(_: &[u8]) -> Result<(), String> {
        Ok(())
    }

    pub fn read() -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the clipboard itself is the user's: tests never touch it
    #[test]
    fn only_bounded_text_is_taken() {
        assert_eq!(text_of(b"{\"a\":1}".to_vec()).as_deref(), Some("{\"a\":1}"));
        assert_eq!(text_of(vec![]), None);
        assert_eq!(text_of(vec![0xff, 0xfe]), None);
        assert_eq!(text_of(vec![b'x'; MAX_BYTES + 1]), None);
        assert!(write(&"x".repeat(MAX_BYTES + 1)).is_err());
    }
}
