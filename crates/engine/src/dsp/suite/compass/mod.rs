//! Compass: the panel over the Playlist that takes a loop to a finished, DJ-ready track (the
//! design is `stinstudio-suite/compass.md`). It makes no sound and has no audio-thread code: it
//! analyses the song on a worker ([`song`]), reads and writes ordinary Playlist markers whose
//! names carry the section ([`sections`]), and proposes edits the app applies as one undo step.
//!
//! - [`song`]: the shared song analysis (key, chords, sections, energy, spectra over time),
//!   cached by content; Keystone, Dig, Lens and Styles read the same results.
//! - [`sections`]: section kinds and how they ride on marker names.
pub mod sections;
pub mod song;

#[cfg(test)]
mod tests;
