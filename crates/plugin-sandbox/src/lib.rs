//! Run one hosted plugin in a separate process, so a plugin that crashes silences its own slot
//! instead of closing StinStudio.
//!
//! # Shape
//!
//! ```text
//! StinStudio (parent)                              plugin host (StinStudio's own exe, WAVE_SCAN_WORKER=plugin-host)
//! ----------------                              -----------
//! Host::open(spec) ── spawn ───────────────────> serve_if_requested(open, idle)
//!   control: JSON lines on stdin/stdout  <────>    main thread: the plugin's UI thread
//!   audio: IsolatedEffect / IsolatedInstrument     audio thread: Processor / Instrument
//!          └── shared block + doorbells  <────>         └── same block
//! ```
//!
//! The audio path is synchronous: the engine's `process` writes the block, rings, and waits for
//! the host to answer the same block, so isolation adds no latency. The wait is bounded by the
//! block's duration and by the live callback's deadline
//! ([`wave_engine::processor::callback_time_left`]): a host that misses it costs that slot one
//! block of silence; one that stays stuck ([`client`]'s `HANG_AFTER`) is stopped. A host that
//! dies (any crash, in any of its threads) leaves its slot silent; [`Host::failure`] says why.
//!
//! The host exits on its own when the parent goes away (its stdin closes), so a crashed
//! StinStudio leaves no plugin processes behind.

pub mod block;
pub mod client;
pub mod doorbell;
pub mod protocol;
pub mod server;
pub mod shm;

pub use client::{
    describe_exit, set_offline_block_timeout, Audio as IsolatedAudio, EventHandler, Host, IsolatedEffect, IsolatedInstrument, Life, Spawn,
};
pub use protocol::OpenSpec;
pub use server::{post_to_main, requested, send_event, serve_if_requested, Audio, Control, Loaded, OpenFn};

/// The worker tag (`WAVE_SCAN_WORKER=plugin-host`) that makes StinStudio's executable a plugin host.
pub const FORMAT: &str = "plugin-host";
