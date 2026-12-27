//! Portable project copies. Only project audio sources are collected; plugin references
//! and state stay in the project document and the binaries stay on disk.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

use crate::{engine::project_document, factory, Project};

pub(crate) fn write(mut project: Project, destination: &Path, origin: Option<&Path>) -> Result<(), String> {
    if !destination.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")) {
        return Err("Choose a .zip file for the project archive".into());
    }
    let output = destination.canonicalize().ok();
    if output.is_some() && output == origin.and_then(|path| path.canonicalize().ok()) {
        return Err("The archive would replace the open project".into());
    }
    let folder = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let project_name = origin.unwrap_or(destination).file_stem().and_then(|s| s.to_str()).unwrap_or("Song");
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(1));
    let output_error = |error: &dyn std::fmt::Display| format!("{}: {error}", destination.display());
    let mut temp = tempfile::NamedTempFile::new_in(folder).map_err(|e| output_error(&e))?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    let mut names = HashMap::<PathBuf, String>::new();

    for source in &mut project.sources {
        let original = &source.path;
        let source_error = |error: &dyn std::fmt::Display| format!("{} ({original}): {error}", source.name);
        let embedded = factory::embedded(original);
        let key = if embedded.is_some() {
            PathBuf::from(original)
        } else {
            let path = if original.starts_with(factory::SCHEME) {
                factory::resolve(original).ok_or_else(|| source_error(&"invalid library path"))?
            } else {
                PathBuf::from(original)
            };
            // The engine resolves project-relative paths on open. Canonicalizing here also
            // collects one copy when sources reach the same file via different paths.
            path.canonicalize().map_err(|e| source_error(&e))?
        };
        if let Some(name) = names.get(&key) {
            source.path.clone_from(name);
            continue;
        }

        let file_name = Path::new(original).file_name().and_then(|s| s.to_str()).unwrap_or("sample");
        let name = format!("Audio/{}-{}", names.len() + 1, portable_filename(file_name));
        if let Some(sample) = embedded {
            zip.start_file(&name, options).map_err(|e| output_error(&e))?;
            zip.write_all(sample.bytes).map_err(|e| source_error(&e))?;
        } else {
            if output.as_ref() == Some(&key) {
                return Err(source_error(&"the archive would replace this source"));
            }
            let metadata = key.metadata().map_err(|e| source_error(&e))?;
            if !metadata.is_file() {
                return Err(source_error(&"expected an audio file"));
            }
            let mut file = File::open(&key).map_err(|e| source_error(&e))?;
            // Let DEFLATE grow slightly on incompressible input near the 4 GiB limit.
            zip.start_file(&name, options.large_file(metadata.len() >= 4_000_000_000)).map_err(|e| output_error(&e))?;
            io::copy(&mut file, &mut zip).map_err(|e| source_error(&e))?;
        }
        source.path.clone_from(&name);
        names.insert(key, name);
    }

    zip.start_file(format!("{}.stinstudio", portable_name(project_name)), options).map_err(|e| output_error(&e))?;
    let document = serde_json::to_vec_pretty(&project_document(&project)).map_err(|e| output_error(&e))?;
    zip.write_all(&document).map_err(|e| output_error(&e))?;
    zip.finish().map_err(|e| output_error(&e))?;
    temp.persist(destination).map_err(|e| output_error(&e.error))?;
    Ok(())
}

/// Most entries / bytes an archive may unpack to: a corrupt or hostile zip must not fill the disk.
const MAX_ENTRIES: usize = 100_000;
const MAX_UNPACKED: u64 = 64 << 30;

/// The file endings a song can have: new songs are saved as the first, the others are what
/// earlier versions wrote. A song keeps the ending it was opened with.
pub const PROJECT_EXTENSIONS: [&str; 3] = ["stinstudio", "synkopa", "wave"];

fn is_project_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| PROJECT_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// What [`extract`] made: the folder it created (the caller's to remove if the project then fails
/// to open) and the project file inside it.
#[derive(Debug)]
pub struct Unpacked {
    pub folder: PathBuf,
    pub project: PathBuf,
}

/// Unpacks a project archive (File ▸ Export project ZIP, or a project folder zipped by hand)
/// into a new folder named after the archive, beside it. An existing name (a folder, a file, even a
/// dangling link) is never touched: the next free `Name 2` is used. A failed unpack removes the folder.
pub fn extract(archive: &Path) -> Result<Unpacked, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", archive.display());
    let mut zip = zip::ZipArchive::new(File::open(archive).map_err(|e| fail(&e))?)
        .map_err(|_| format!("{}: not a ZIP archive", archive.display()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(fail(&"the archive holds too many files"));
    }
    // exactly one project file in the whole archive, at any depth (a zipped folder keeps it one level down)
    let mut found: Vec<PathBuf> = vec![];
    let mut unpacked = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).map_err(|e| fail(&e))?;
        unpacked = unpacked.saturating_add(entry.size());
        let Some(name) = entry.enclosed_name() else { return Err(fail(&format!("unsafe path {:?}", entry.name()))) };
        let hidden = name.components().any(|c| c.as_os_str() == "__MACOSX")
            || name.file_name().is_some_and(|n| n.to_string_lossy().starts_with("._"));
        if entry.is_file() && !hidden && is_project_file(&name) {
            found.push(name);
        }
    }
    if unpacked > MAX_UNPACKED {
        return Err(fail(&"the archive unpacks to more than 64 GiB"));
    }
    let project = match found.len() {
        0 => return Err(fail(&"it holds no StinStudio project (.stinstudio or .synkopa)")),
        1 => found.remove(0),
        _ => return Err(fail(&"it holds several projects; unzip it yourself and open the one you want")),
    };

    let parent = archive.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let stem = portable_name(archive.file_stem().and_then(|s| s.to_str()).unwrap_or("Project"));
    // `create_dir` claims a name atomically and fails on anything already there, links included
    let folder = (1..1000)
        .find_map(|n| {
            let dir = parent.join(if n == 1 { stem.clone() } else { format!("{stem} {n}") });
            match std::fs::create_dir(&dir) {
                Ok(()) => Some(Ok(dir)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists || dir.symlink_metadata().is_ok() => None,
                Err(e) => Some(Err(fail(&e))),
            }
        })
        .unwrap_or_else(|| Err(fail(&"no free folder name beside the archive")))?;
    let mut unpack = || -> Result<(), String> {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| fail(&e))?;
            let Some(name) = entry.enclosed_name() else { continue };
            let out = folder.join(&name);
            if entry.is_dir() {
                std::fs::create_dir_all(&out).map_err(|e| fail(&e))?;
            } else if entry.is_file() {
                if let Some(dir) = out.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
                }
                let mut file = File::create(&out).map_err(|e| fail(&format!("{}: {e}", name.display())))?;
                io::copy(&mut entry, &mut file).map_err(|e| fail(&format!("{}: {e}", name.display())))?;
            }
        }
        Ok(())
    };
    if let Err(e) = unpack() {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e);
    }
    Ok(Unpacked { project: folder.join(project), folder })
}

fn portable_filename(name: &str) -> String {
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sample");
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        format!("{}.{}", portable_name(stem), portable_name(ext))
    } else {
        portable_name(stem)
    }
}

fn portable_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).take(60).collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']);
    let device = cleaned.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered_device = device.strip_prefix("COM").or_else(|| device.strip_prefix("LPT"));
    if cleaned.is_empty()
        || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered_device.is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
    {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::new_fx, Engine, FxKind, NoPlugins, Op, PluginRef};
    use std::fs;
    use std::sync::Arc;

    #[test]
    fn archive_reopens_without_original_media_and_preserves_the_open_project() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original");
        let destination = root.path().join("share.zip");
        let unpacked = root.path().join("unpacked");
        let project_file = original.join("Song.wave");
        let first = original.join("a/same.flac");
        let second = original.join("b/same.flac");
        for path in [&first, &second] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        fs::write(&first, factory::files()[0].bytes).unwrap();
        fs::write(&second, factory::files()[1].bytes).unwrap();
        let plugin = original.join("example.vst3");
        fs::write(&plugin, b"plugin binary").unwrap();

        let mut project = Project::empty();
        let mut fx = new_fx(project.alloc_id(), FxKind::Plugin, project.bpm);
        fx.plugin = Some(PluginRef {
            format: "vst3".into(),
            path: plugin.display().to_string(),
            cid: String::new(),
            name: "Example".into(),
            vendor: String::new(),
            state: Some("c3RhdGU=".into()),
        });
        project.inserts[0].fx.push(fx);
        let engine = Engine::new(project, Arc::new(NoPlugins));
        let (imported, ..) = engine.import_audio(&[first.clone(), second, first], Some((0, 0.0))).unwrap();
        engine.import_audio(&[PathBuf::from(factory::lib_path(factory::files()[2].file))], None).unwrap();
        engine.save(&project_file).unwrap();
        assert!(engine.open(&project_file).unwrap().is_empty());
        engine.apply(&[Op::SetBpm { bpm: 95.0 }], false, None).unwrap();
        let before = engine.state();
        engine.export_project_zip(&destination, Some(before.revision)).unwrap();
        let after = engine.state();
        assert!(after.dirty);
        assert_eq!(after.path, before.path);
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.project, before.project);

        let mut archive = zip::ZipArchive::new(File::open(destination).unwrap()).unwrap();
        assert_eq!(archive.len(), before.project.sources.len(), "the shared sample is copied once and no binary is included");
        archive.extract(&unpacked).unwrap();
        fs::rename(&original, root.path().join("offline")).unwrap();
        let reopened = Engine::new(Project::empty(), Arc::new(NoPlugins));
        assert!(reopened.open(&unpacked.join("Song.stinstudio")).unwrap().is_empty());
        let mut recovered = reopened.project();
        let path_for = |id| &recovered.sources.iter().find(|s| s.id == id).unwrap().path;
        assert_eq!(path_for(imported[0]), path_for(imported[2]));
        assert_ne!(path_for(imported[0]), path_for(imported[1]));
        assert!(recovered.sources.iter().all(|s| Path::new(&s.path).starts_with(unpacked.join("Audio"))));
        for (new, old) in recovered.sources.iter_mut().zip(&before.project.sources) {
            new.path.clone_from(&old.path);
        }
        assert_eq!(recovered, before.project);
    }

    fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = ZipWriter::new(File::create(path).unwrap());
        for (name, bytes) in files {
            z.start_file(*name, SimpleFileOptions::default()).unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn a_shared_archive_unpacks_beside_itself_and_a_second_unpack_never_overwrites() {
        let root = tempfile::tempdir().unwrap();
        let engine = Engine::new(Project::sketch(), Arc::new(NoPlugins));
        let zip = root.path().join("Beat.zip");
        engine.export_project_zip(&zip, None).unwrap();
        let first = extract(&zip).unwrap().project;
        assert_eq!(first.parent().unwrap(), root.path().join("Beat"));
        assert!(Engine::new(Project::empty(), Arc::new(NoPlugins)).open(&first).unwrap().is_empty());
        fs::write(root.path().join("Beat/keep.txt"), b"mine").unwrap();
        let second = extract(&zip).unwrap().project;
        assert_eq!(second.parent().unwrap(), root.path().join("Beat 2"));
        assert_eq!(fs::read(root.path().join("Beat/keep.txt")).unwrap(), b"mine");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3, "no staging folder is left behind");
    }

    #[test]
    fn a_zipped_project_folder_opens_from_one_level_down_and_junk_is_ignored() {
        let root = tempfile::tempdir().unwrap();
        let zip = root.path().join("Folder.zip");
        zip_of(&zip, &[("__MACOSX/Song/._Song.synkopa", b"x"), ("Song/Song.synkopa", b"{}"), ("Song/Audio/a.wav", b"riff")]);
        let project = extract(&zip).unwrap().project;
        assert_eq!(project, root.path().join("Folder/Song/Song.synkopa"));
        assert!(root.path().join("Folder/Song/Audio/a.wav").is_file());
    }

    #[test]
    fn archives_that_are_not_projects_or_not_safe_are_refused_without_leaving_files() {
        let root = tempfile::tempdir().unwrap();
        type Files<'a> = &'a [(&'a str, &'a [u8])];
        let cases: [(&str, Files, &str); 4] = [
            ("pack.zip", &[("kick.wav", b"x")], "no StinStudio project"),
            ("two.zip", &[("a.synkopa", b"{}"), ("b.synkopa", b"{}")], "several projects"),
            ("slip.zip", &[("../evil.synkopa", b"{}")], "unsafe path"),
            ("nested.zip", &[("a.synkopa", b"{}"), ("Other/b.synkopa", b"{}")], "several projects"),
        ];
        for (name, files, want) in cases {
            let zip = root.path().join(name);
            zip_of(&zip, files);
            let error = extract(&zip).unwrap_err();
            assert!(error.contains(want), "{name}: {error}");
        }
        fs::write(root.path().join("junk.zip"), b"not a zip").unwrap();
        assert!(extract(&root.path().join("junk.zip")).unwrap_err().contains("not a ZIP"));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 5, "only the archives remain");
        assert!(!root.path().parent().unwrap().join("evil.synkopa").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_with_the_archive_name_counts_as_taken() {
        let root = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(root.path().join("nowhere"), root.path().join("Beat")).unwrap();
        let zip = root.path().join("Beat.zip");
        zip_of(&zip, &[("Song.synkopa", b"{}")]);
        let unpacked = extract(&zip).unwrap();
        assert_eq!(unpacked.folder, root.path().join("Beat 2"));
        assert!(root.path().join("Beat").symlink_metadata().unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_missing_source_preserves_the_previous_archive_and_leaves_no_partial_file() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("share.zip");
        let source = root.path().join("missing.flac");
        fs::write(&source, factory::files()[0].bytes).unwrap();
        let engine = Engine::new(Project::sketch(), Arc::new(NoPlugins));
        engine.import_audio(std::slice::from_ref(&source), None).unwrap();
        engine.export_project_zip(&destination, None).unwrap();
        let previous = fs::read(&destination).unwrap();
        fs::remove_file(&source).unwrap();

        let error = engine.export_project_zip(&destination, None).unwrap_err();
        assert!(error.to_string().contains("missing.flac"));
        assert_eq!(fs::read(&destination).unwrap(), previous);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        let revision = engine.revision();
        assert!(engine.export_project_zip(&destination, Some(revision + 1)).unwrap_err().to_string().starts_with("REVISION_CONFLICT"));
    }
}
