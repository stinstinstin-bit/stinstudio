//! Sound code shared by StinStudio's own devices, so one engine serves every device that needs
//! it and they all sound and behave alike: the state-variable filter, the sweep filter, noise
//! sources, the roll clock and a splice pitch shifter. Build uses all of them today; the suite's
//! plugins reuse them.
//! sources and the roll clock (Build uses all four today), plus the band-limited oscillator
//! primitives, the mip-mapped wavetables and the envelope/LFO bank that Vertex brought in.
//!
//! Everything here is sample-rate independent and safe on the audio thread (the pitch shifter
//! sizes its delay line in `prepare`, nothing allocates while processing).

pub mod bands;
pub mod convolver;
pub mod delayline;
pub mod detector;
pub mod eqband;
pub mod fdn;
pub mod grain;
pub mod meters;
pub mod modbank;
pub mod noise;
pub mod osc;
pub mod oversample;
pub mod pitch;
pub mod pitchshift;
pub mod pumpcurve;
pub mod roll;
pub mod shaper;
pub mod spectrum;
pub mod svf;
pub mod sweep;
pub mod timefx;
pub mod wavetable;
