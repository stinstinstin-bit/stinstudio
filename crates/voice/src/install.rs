//! Curated voicebank downloads and archive unpacking. The list is short and
//! permissive-only: every entry carries its own licence, which the Library
//! shows before the download starts, and the credit the bank asks sung
//! renditions to carry. Banks are never bundled with StinStudio.

use std::path::{Path, PathBuf};

/// A downloadable voicebank (the archive extracts to `<banks dir>/<name>/`).
pub struct BankDownload {
    /// The bank's folder name under the banks dir — the archive's own top
    /// folder, and the name `render_voice` takes.
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    /// The bank's own terms, summarised for the install button. The full text
    /// rides in the bank (its `terms.txt`) and at `licence_url`.
    pub licence_note: &'static str,
    pub licence_url: &'static str,
    /// The credit the bank asks sung renditions to carry (written beside the
    /// bank as `ATTRIBUTION.txt`, like the sample kits').
    pub attribution: &'static str,
}

/// The downloadable banks. CHiAKI first: permissive, and the bank the render
/// pipeline is verified against.
pub const BANK_DOWNLOADS: &[BankDownload] = &[BankDownload {
    name: "Chiaki",
    // a revision, not `main`: the re-published archive on main no longer
    // matches the checksum below, and an immutable revision keeps the pin true
    url: "https://huggingface.co/chiakic/chiaki-diffsinger/resolve/5b161e662396ff9d2a770d01e97e762169975f1b/Chiaki.zip",
    sha256: "c948c1faad088fad358a7227018a7d096d530cbf86840b53eb606278f9eb8cd9",
    bytes: 451_343_533,
    licence_note: "Works made with CHiAKI may be used commercially; credit \"Vocal: Chiaki\" in the work (its description or credits are fine). The bundled vocoder is Apache-2.0.",
    licence_url: "https://huggingface.co/chiakic/chiaki-diffsinger",
    attribution: "Vocal: Chiaki (DiffSinger)",
}];

/// The phonemizer's g2p pack — OpenUtau's dictionary + phoneme map + neural
/// model (MIT). English lyrics need it; it unpacks to
/// [`crate::g2p_pack_dir`].
pub struct PackDownload {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

pub const G2P_PACK: PackDownload = PackDownload {
    name: "g2p-arpabet-plus",
    url: "https://github.com/stakira/OpenUtau/raw/master/OpenUtau.Core/G2p/Data/g2p-arpabet-plus.zip",
    sha256: "9fc73c72a112084820cccbe1ddecdd36b8c20a757428c16f0a8bacf758f88733",
    bytes: 4_327_034,
};

/// Where a pack's downloaded archive sits while it unpacks (beside the pack
/// dir, in the G2P folder).
pub fn g2p_archive_path() -> PathBuf {
    crate::g2p_pack_dir().with_file_name(format!("{}.zip", G2P_PACK.name))
}

/// Extracts a bank archive — the zip's top-level `<Name>/` folder — into
/// `banks_dir`, returning the installed bank's folder. Entries whose path
/// escapes that folder (a hostile or damaged archive) are refused. The
/// caller has verified the archive's SHA-256 before unpacking.
///
/// Everything extracts into a staging folder that is published with two
/// renames only after the whole archive is out: a failed or partial unpack
/// must not leave a half-written bank behind (the Library would count it
/// installed), and a failed reinstall keeps the previous bank.
pub fn unpack_bank(archive: &Path, banks_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let fail = |e: String| format!("{}: {e}", archive.display());
    let f = std::fs::File::open(archive).map_err(|e| fail(e.to_string()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| fail(e.to_string()))?;
    let bank_dir = banks_dir.join(name);
    let staging = banks_dir.join(format!(".{name}.staging"));
    let old = banks_dir.join(format!(".{name}.old"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| fail(e.to_string()))?;
    let mut extract = || -> Result<(), String> {
        for i in 0..z.len() {
            let mut entry = z.by_index(i).map_err(|e| fail(e.to_string()))?;
            let raw = entry.name().map_err(|e| fail(e.to_string()))?.into_owned();
            if raw.ends_with('/') {
                continue; // folder entries: created on demand below
            }
            let rel =
                relative_inside(&raw, name).ok_or_else(|| fail(format!("{} does not live inside {name}/ — refusing the archive", raw)))?;
            let dst = staging.join(&rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| fail(e.to_string()))?;
            }
            let part = dst.with_extension("part");
            let mut out = std::fs::File::create(&part).map_err(|e| fail(e.to_string()))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| fail(format!("{}: {e}", rel.display())))?;
            drop(out);
            std::fs::rename(&part, &dst).map_err(|e| fail(e.to_string()))?;
        }
        Ok(())
    };
    if let Err(e) = extract() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    // publish: the previous bank (a reinstall) stays until the new one is in place
    let _ = std::fs::remove_dir_all(&old);
    let had_previous = bank_dir.exists();
    if had_previous {
        std::fs::rename(&bank_dir, &old).map_err(|e| fail(e.to_string()))?;
    }
    if let Err(e) = std::fs::rename(&staging, &bank_dir) {
        let mut msg = fail(e.to_string());
        if had_previous {
            // put the previous bank back; if even that fails, say where it is
            if let Err(rb) = std::fs::rename(&old, &bank_dir) {
                msg = format!("{msg}; restoring the previous bank failed too ({rb}) — it is left in {}", old.display());
            }
        }
        return Err(msg);
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(bank_dir)
}

/// The zip entry's path inside the bank folder, when it belongs there:
/// `Chiaki/files/acoustic.onnx` → `files/acoustic.onnx`. The archive's first
/// real component must be the bank folder itself — a name nested under
/// another top folder and a leading separator are not this bank's layout —
/// and `..` components return nothing (they escape the bank folder).
fn relative_inside(raw: &str, name: &str) -> Option<PathBuf> {
    let raw = raw.replace('\\', "/");
    if raw.starts_with('/') {
        return None;
    }
    let mut parts = raw.split('/').filter(|&c| !c.is_empty() && c != ".");
    if parts.next()? != name {
        return None;
    }
    let mut rel = PathBuf::new();
    for c in parts {
        // Reject Windows drive prefixes, alternate data streams and names
        // that Win32 can normalize to a different component.
        if c == ".." || c.contains(':') || c.ends_with(' ') || c.ends_with('.') {
            return None;
        }
        rel.push(c);
    }
    if rel.as_os_str().is_empty() {
        None
    } else {
        Some(rel)
    }
}

/// Extracts the g2p pack's three files (`dict.txt`, `g2p.onnx`, `phones.txt`)
/// into the pack dir.
pub fn unpack_g2p(archive: &Path, pack_dir: &Path) -> Result<(), String> {
    let fail = |e: String| format!("{}: {e}", archive.display());
    let f = std::fs::File::open(archive).map_err(|e| fail(e.to_string()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| fail(e.to_string()))?;
    std::fs::create_dir_all(pack_dir).map_err(|e| fail(e.to_string()))?;
    for file in ["dict.txt", "g2p.onnx", "phones.txt"] {
        let mut src = z.by_name(file).map_err(|e| format!("{file} is missing from the archive: {e}"))?;
        let part = pack_dir.join(format!("{file}.part"));
        let mut out = std::fs::File::create(&part).map_err(|e| fail(e.to_string()))?;
        std::io::copy(&mut src, &mut out).map_err(|e| fail(format!("{file}: {e}")))?;
        drop(out);
        std::fs::rename(&part, pack_dir.join(file)).map_err(|e| fail(e.to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal zip for the unpack tests, written with the same crate that
    /// reads it.
    fn fixture_zip(path: &Path, entries: &[(&str, &str)]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        for (name, content) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, content.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wave-voice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn unpack_bank_extracts_the_bank_folder_and_refuses_escapes() {
        let d = dir("unpack");
        let zip = d.join("bank.zip");
        let banks = d.join("Voicebanks");
        // a first install refuses a hostile archive and still publishes the good one
        fixture_zip(&zip, &[("Chiaki/dsconfig.yaml", "acoustic: files/a.onnx"), ("Chiaki/files/a.onnx", "v1")]);
        fixture_zip(&d.join("hostile.zip"), &[("Chiaki/dsconfig.yaml", "x"), ("../escape.txt", "no")]);
        assert!(unpack_bank(&d.join("hostile.zip"), &banks, "Chiaki").is_err(), "a path that escapes is refused");
        assert!(!banks.join("Chiaki").exists(), "the refused archive was never published");
        let installed = unpack_bank(&zip, &banks, "Chiaki").unwrap();
        assert_eq!(installed, banks.join("Chiaki"));
        assert_eq!(std::fs::read_to_string(installed.join("files/a.onnx")).unwrap(), "v1");
        // a wrong top-level folder name, and a name nested under another folder
        fixture_zip(&zip, &[("Other/dsconfig.yaml", "x")]);
        assert!(unpack_bank(&zip, &banks, "Chiaki").is_err());
        fixture_zip(&zip, &[("Other/Chiaki/dsconfig.yaml", "x")]);
        assert!(unpack_bank(&zip, &banks, "Chiaki").is_err(), "a nested bank name is not this bank's layout");
        // a failed reinstall keeps the previous bank whole, and no staging or
        // old folders linger; a good reinstall replaces it
        fixture_zip(&zip, &[("Chiaki/dsconfig.yaml", "x"), ("Chiaki/files/broken.onnx", "x"), ("../escape.txt", "no")]);
        assert!(unpack_bank(&zip, &banks, "Chiaki").is_err());
        assert_eq!(std::fs::read_to_string(banks.join("Chiaki/files/a.onnx")).unwrap(), "v1", "the previous bank survived");
        assert!(!banks.join(".Chiaki.staging").exists() && !banks.join(".Chiaki.old").exists(), "no scratch folders linger");
        fixture_zip(&zip, &[("Chiaki/dsconfig.yaml", "acoustic: files/a.onnx"), ("Chiaki/files/a.onnx", "v2")]);
        unpack_bank(&zip, &banks, "Chiaki").unwrap();
        assert_eq!(std::fs::read_to_string(banks.join("Chiaki/files/a.onnx")).unwrap(), "v2", "the reinstall replaced it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bank_paths_reject_absolute_and_windows_specific_escapes() {
        for path in ["/Chiaki/file", "Chiaki/C:/escape", "Chiaki/C:escape", "Chiaki/file:stream", "Chiaki/.. /escape", "Chiaki/../escape"] {
            assert!(relative_inside(path, "Chiaki").is_none(), "{path}");
        }
        assert_eq!(relative_inside("Chiaki/files/model.onnx", "Chiaki"), Some(PathBuf::from("files/model.onnx")));
    }

    #[test]
    fn unpack_g2p_extracts_the_three_files() {
        let d = dir("g2p-unpack");
        let zip = d.join("g2p.zip");
        fixture_zip(&zip, &[("dict.txt", "word phonemes"), ("g2p.onnx", "model"), ("phones.txt", "aa aa0")]);
        let pack = d.join("pack");
        unpack_g2p(&zip, &pack).unwrap();
        assert_eq!(std::fs::read_to_string(pack.join("dict.txt")).unwrap(), "word phonemes");
        assert!(crate::g2p_ready_in(&pack).is_ok(), "the unpacked pack passes the readiness check");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_curated_list_is_complete_and_consistent() {
        for b in BANK_DOWNLOADS {
            assert!(b.bytes > 0 && !b.url.is_empty() && b.sha256.len() == 64);
            assert!(!b.licence_note.is_empty() && !b.attribution.is_empty(), "{} carries its licence", b.name);
        }
        assert!(G2P_PACK.bytes > 0 && G2P_PACK.sha256.len() == 64);
    }
}
