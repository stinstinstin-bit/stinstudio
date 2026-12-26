//! Error-string prefixes shared across the IPC seam. Messages the engine and the app throw
//! start with one of these, and consumers parse the prefix to classify the failure: UI
//! views (`FxChains.tsx` offers an overwrite menu on `EXISTS:`), the CLI's `e.code`, the
//! mock backend (`ui/src/api/mock.ts`). The UI mirrors them in `ui/src/api/errors.ts`.
//! `app/src/ui_prefixes_tests.rs` pins both sides to this module, so a rename or a new
//! prefix fails CI until both languages agree.

/// A name is taken (`fxChainSave`, `fxChainRename`, `stinstudio apply --force`…).
pub const ERR_EXISTS: &str = "EXISTS:";
/// The caller's `if_revision` no longer matches (`Engine::apply`, `watch`, session edits).
pub const ERR_REVISION_CONFLICT: &str = "REVISION_CONFLICT:";
/// An automation target names a parameter that does not exist (a dead envelope).
pub const ERR_INVALID_TARGET: &str = "INVALID_TARGET:";
/// A hosted plugin exposes no window of its own (`plugins.rs`).
pub const ERR_NO_EDITOR: &str = "NO_EDITOR:";
/// Stem extraction needs the HTDemucs model, which is not installed (`app/src/stems_actions.rs`):
/// the Extract stems dialog offers the download on it.
pub const ERR_NO_STEM_MODEL: &str = "STEM_MODEL_MISSING:";
/// Song section detection needs the all-in-one model.
pub const ERR_NO_STRUCTURE_MODEL: &str = "STRUCTURE_MODEL_MISSING:";
/// Chord detection needs the ChordMini model, which is not installed (`app/src/chords_actions.rs`):
/// the tempo and key dialog offers the download on it.
pub const ERR_NO_CHORD_MODEL: &str = "CHORD_MODEL_MISSING:";
/// Replace with an AI variation refused because the clip changed since it was rendered: the only
/// failure that drops the rendered takes (a full disk or a busy edit keeps them for another try).
pub const VARY_CLIP_CHANGED: &str = "The clip changed since the variation was made. Generate again.";
/// A long render the caller aborted (`EngineError::Cancelled` renders as exactly this string;
/// `export_in_place`, and the commands that map it to a `{cancelled: true}` reply).
pub const ERR_CANCELLED: &str = "cancelled";
