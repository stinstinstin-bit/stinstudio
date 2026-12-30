//! Copied notes and clips on the system clipboard, for a second running copy of the app. They go
//! under StinStudio's own data type, never as text: pasting into another program gives nothing,
//! and passive reading never touches what another program copied (macOS would ask about that).
//! Explicit timeline Paste may separately read local file URLs, never the clipboard text.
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

/// Only invoked by an explicit timeline paste gesture. No passive clipboard polling.
#[cfg(target_os = "macos")]
pub fn read_audio_file_paths() -> Option<Vec<String>> {
    sys::read_audio_file_paths()
}

#[cfg(not(target_os = "macos"))]
pub fn read_audio_file_paths() -> Option<Vec<String>> {
    None
}

#[cfg(target_os = "macos")]
fn local_audio_url(value: &str) -> Option<String> {
    if value.len() > 16_384 {
        return None;
    }
    let url = tauri::Url::parse(value).ok()?;
    if url.scheme() != "file" || url.host_str().is_some_and(|host| host != "localhost") || url.query().is_some() || url.fragment().is_some()
    {
        return None;
    }
    let path = url.to_file_path().ok()?;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !path.is_absolute() || !wave_engine::AUDIO_EXTENSIONS.contains(&ext.as_str()) || !path.is_file() {
        return None;
    }
    path.to_str().map(str::to_owned)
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

    pub fn read_audio_file_paths() -> Option<Vec<String>> {
        let pb = NSPasteboard::generalPasteboard();
        let ty = NSString::from_str("public.file-url");
        pb.availableTypeFromArray(&NSArray::from_slice(&[&*ty]))?;
        let mut paths = Vec::new();
        let Some(items) = pb.pasteboardItems() else {
            return Some(paths);
        };
        for item in items.iter().take(64) {
            if let Some(path) = item.stringForType(&ty).and_then(|s| super::local_audio_url(&s.to_string())) {
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        Some(paths)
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

    #[cfg(target_os = "macos")]
    #[test]
    fn file_paste_validates_local_audio_urls_without_reading_clipboard() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/audio-file/tests/fixtures/sine997.mp4");
        let p = p.canonicalize().unwrap();
        let url = tauri::Url::from_file_path(&p).unwrap();
        assert_eq!(local_audio_url(url.as_str()).as_deref(), p.to_str());
        assert!(local_audio_url("https://example.com/file.mp4").is_none());
        assert!(local_audio_url("file://remote.example/file.mp4").is_none());
        assert!(local_audio_url("file:///does-not-exist.wav").is_none());
        assert!(local_audio_url("file:///etc/hosts").is_none());
    }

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
