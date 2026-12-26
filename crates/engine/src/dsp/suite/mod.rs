//! StinStudio's own plugin suite (the design is the project's `stinstudio-suite/plan.md`).
//!
//! Each plugin is a self-contained device in its own folder, with its own parameter table,
//! factory presets and tests, built on the sound code in [`super::shared`] so the suite sounds
//! and behaves alike. Forge, Expanse and Lens are built-in effects and Vertex a built-in
//! instrument; [`studio`] is the bridge between a project and the effects (values by row id,
//! presets, latency, the upgrade of older effects).
//!
//! Common rules, enforced by [`kit`] and the tests in [`testkit`]:
//! - Parameters live in a plugin's own table ([`kit::ParamDef`] rows, any length), not in the
//!   48-slot [`crate::processor::ParamBlock`]: a whole set arrives as a boxed array through
//!   [`crate::processor::Processor::swap_data`] (move only on the audio thread), one value
//!   through `set_plugin_param` (the row index, normalized 0..1).
//! - The audio callback never allocates, locks or panics; state is flushed of denormals; every
//!   continuous parameter is smoothed; results do not depend on the block size; every output
//!   passes the [`kit::Guard`] (non-finite samples mute the block and reset the device, and a
//!   ceiling stops runaway levels).

#![allow(
    clippy::needless_range_loop,
    clippy::should_implement_trait,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::too_many_arguments,
    clippy::manual_is_multiple_of,
    clippy::redundant_closure_call,
    clippy::approx_constant,
    clippy::assertions_on_constants
)] // DSP index loops over parallel arrays read clearer; `next()` is a sample tick, not an iterator

#[cfg(test)]
mod audit_inst;
#[cfg(test)]
mod audit_taught;
#[cfg(test)]
mod audit_tests;
pub mod kit;
#[cfg(test)]
pub mod testkit;

pub mod carve;
pub mod chop;
pub mod compass;
pub mod contour;
pub mod crest;
pub mod cstudio;
pub mod expanse;
pub mod forge;
pub mod grip;
pub mod grove;
pub mod gstudio;
pub mod gyre;
pub mod keystone;
pub mod kstudio;
pub mod lens;
pub mod lyric;
pub mod pstudio;
pub mod pulse;
pub mod studio;
pub mod vertex;
pub mod vertex_view;
pub mod vstudio;
