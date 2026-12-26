//! A parser for the part of the SFZ format that StinStudio Instruments plays.
//!
//! SFZ is the open, text-based description of a sampled instrument: which recording plays
//! for which keys and velocities, how it is tuned, levelled and enveloped. This module turns
//! an `.sfz` file (with its `#define`s and `#include`s) into flat [`Region`]s with every
//! inherited opcode resolved; [`crate::keys`] loads their samples and plays them.
//!
//! Supported: the `<control>`, `<global>`, `<master>`, `<group>`, `<region>` and `<curve>`
//! headers; key and velocity ranges, `key`, `pitch_keycenter`, `pitch_keytrack`, `tune`,
//! `transpose`, `volume`, `amplitude`, `pan`, `amp_veltrack`, `amp_velcurve_N`, velocity and
//! key crossfades (`xfin_*`/`xfout_*`), `trigger` (attack, release, first, legato),
//! round robins (`seq_length`/`seq_position`, `lorand`/`hirand`), the amplitude envelope
//! (`ampeg_*`), `rt_decay`, `offset`, `end`, loops (`loop_mode`, `loop_start`, `loop_end`),
//! `group`/`off_by`, keyswitches (`sw_lokey`/`sw_hikey`/`sw_last`/`sw_default`), the filter
//! (`fil_type` lpf/hpf/bpf one- and two-pole and brf_2p, `cutoff`, `resonance`, `fil_keytrack`,
//! `fil_keycenter`, `fil_veltrack`) with its envelope (`fileg_*`, `fileg_depth`,
//! `fileg_vel2depth`), the pitch envelope (`pitcheg_*`), and `*_onccN` modulation of those
//! opcodes (with `*_curveccN` and `*_smoothccN`).
//!
//! A CC modulation is applied at load from the CC's default value (`set_cc`/`set_hdcc`, or
//! SFZ's defaults): that is how an instrument sounds before anyone moves a knob, which is what
//! its author tuned. Each one is also kept in [`Region::cc_mods`], so a CC that arrives while
//! the instrument plays moves it: level (`volume`, `amplitude`), `pan`, pitch (`tune`/`pitch`),
//! `cutoff` and `resonance` move sounding notes (smoothed), the rest (envelope times, `offset`,
//! `amp_veltrack`) apply to the notes that start after it. The extended CCs 131 (velocity) and
//! 133 (key) vary per note and are evaluated when the note starts. Regions that only a CC
//! triggers (`on_loccN`, pedal noises) are left out. Anything else unknown is ignored and
//! counted in [`Instrument::ignored`] (so is a filter type the voice does not have, which then
//! plays as `lpf_2p`, SFZ's default).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// When a region sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// When the key goes down.
    Attack,
    /// When the key goes up (or the sustain pedal lets the note go): key-off noises.
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopMode {
    /// Plays to the end of the sample, or until its envelope has released.
    NoLoop,
    /// Plays to the end of the sample whatever the note's length (drums, noises).
    OneShot,
    /// Loops between `loop_start` and `loop_end` for as long as it sounds.
    Continuous,
    /// Loops while the key is held, then plays on past the loop's end.
    Sustain,
    /// Chop's release loop (`loop_mode=loop_release`): plays through while the key is held and
    /// loops once the note is released (the tail rings in it while the release fades).
    Release,
}

/// Which way a loop plays (`loop_type`, Chop maps).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LoopType {
    #[default]
    Forward,
    /// Back and forth (ping-pong).
    Alternate,
    Backward,
}

impl LoopType {
    pub fn parse(v: &str) -> Option<LoopType> {
        Some(match v {
            "forward" => LoopType::Forward,
            "alternate" | "pingpong" | "ping_pong" => LoopType::Alternate,
            "backward" => LoopType::Backward,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            LoopType::Forward => "forward",
            LoopType::Alternate => "alternate",
            LoopType::Backward => "backward",
        }
    }
}

/// One of a zone's loops after the first (`loopN_*`, N 2..4, Chop maps): frames, `end`
/// inclusive; `count` 0 = endless; `crossfade` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopSpec {
    pub mode: LoopMode,
    pub start: u64,
    pub end: u64,
    pub kind: LoopType,
    pub count: u32,
    pub crossfade: f32,
}

/// Most loops a zone plays (the first through the standard opcodes, then `loop2_*`..`loop4_*`).
pub const MAX_LOOPS: usize = 4;

/// A live note condition on a CC (`loccN`/`hiccN`, `lohdccN`/`hihdccN`, Chop maps): the zone
/// plays a note only while CC `cc` reads within `lo..=hi` (0..1) when the note starts; `def` is
/// the CC's value before it arrives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CcCond {
    pub cc: u8,
    pub lo: f32,
    pub hi: f32,
    pub def: f32,
}

/// One point of a drawn (flex) envelope (`egN_timeX`, `egN_levelX`, `egN_shapeX`): seconds
/// from the point before (the first: from the note's start), level (0..1 for an amplitude
/// envelope, −1..1 otherwise) and the segment's bend (−1..1, 0 straight).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FlexPt {
    pub time: f32,
    pub level: f32,
    pub shape: f32,
}

/// Most points a drawn envelope holds, and most drawn envelopes per zone.
pub const MAX_FLEX_POINTS: usize = 32;
pub const MAX_FLEX: usize = 4;

/// A drawn (flex) envelope of a zone (ARIA's `egN_*`, Chop maps): its points, the point it
/// holds at while the key is down (`egN_sustain`), and what it moves: the level (`egN_ampeg=1`:
/// it is the zone's amplitude envelope, in place of `ampeg_*`), pan (`egN_pan`, %), pitch
/// (`egN_pitch`, cents) and the filter's cutoff (`egN_cutoff`, cents).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FlexEg {
    /// N of `egN_*` (1..=MAX_FLEX).
    pub n: u8,
    pub points: Vec<FlexPt>,
    pub sustain: u8,
    pub amp: bool,
    pub pan: f32,
    pub pitch: f32,
    pub cutoff: f32,
}

impl FlexEg {
    /// It moves anything.
    pub fn on(&self) -> bool {
        !self.points.is_empty() && (self.amp || self.pan != 0.0 || self.pitch != 0.0 || self.cutoff != 0.0)
    }
}

/// The map's Layer-select axis (Chop maps, `<control> chop_layer_cc=N chop_layer_src=knob|cc`):
/// zones' `loccN`/`hiccN` ranges on that CC are their layer ranges; `knob`: Chop's Layer knob
/// drives the CC (incoming CC N is then ignored), else the CC itself (CC 1: the mod wheel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerAxis {
    pub cc: u8,
    pub knob: bool,
}

/// What a CC modulation changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Volume,
    Amplitude,
    Pan,
    Tune,
    AmpVeltrack,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
    Offset,
    /// Cents on the filter's cutoff.
    Cutoff,
    /// dB on the filter's resonance.
    Resonance,
}

impl Target {
    /// Targets that move a sounding note (the rest apply when a note starts).
    pub fn live(self) -> bool {
        matches!(self, Target::Volume | Target::Amplitude | Target::Pan | Target::Tune | Target::Cutoff | Target::Resonance)
    }
}

/// A CC modulation kept for the CC's live value: the region was resolved with the CC at its
/// default (`def` is the curve's value there), and a CC that arrives adds
/// `amount × (curve(cc) − def)` (amplitude: multiplies by `amount × curve(cc) / 100` in place of
/// the default's factor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CcMod {
    pub target: Target,
    pub cc: u8,
    pub amount: f32,
    pub curve: u16,
    /// Seconds a live change takes (`*_smoothccN`; 0 = the voice's own minimum).
    pub smooth: f32,
    pub def: f32,
}

/// The filter types the voice plays (`fil_type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilType {
    Lpf1p,
    Hpf1p,
    Bpf1p,
    Lpf2p,
    Hpf2p,
    Bpf2p,
    Brf2p,
}

impl FilType {
    pub fn parse(v: &str) -> Option<FilType> {
        Some(match v {
            "lpf_1p" => FilType::Lpf1p,
            "hpf_1p" => FilType::Hpf1p,
            "bpf_1p" => FilType::Bpf1p,
            "lpf_2p" => FilType::Lpf2p,
            "hpf_2p" => FilType::Hpf2p,
            "bpf_2p" => FilType::Bpf2p,
            "brf_2p" => FilType::Brf2p,
            _ => return None,
        })
    }

    /// One-pole types ignore `resonance`.
    pub fn one_pole(self) -> bool {
        matches!(self, FilType::Lpf1p | FilType::Hpf1p | FilType::Bpf1p)
    }
}

/// A region's filter (on when the region sets `cutoff`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    pub kind: FilType,
    /// Hz (CC modulations at their defaults applied).
    pub cutoff: f32,
    /// dB of peak at the cutoff (two-pole types), 0..40.
    pub resonance: f32,
    /// Cents per key away from `keycenter`.
    pub keytrack: f32,
    pub keycenter: f32,
    /// Cents at full velocity.
    pub veltrack: f32,
}

/// A modulation envelope (`fileg_*` on the cutoff, `pitcheg_*` on the pitch): times in seconds,
/// `start` and `sustain` 0..1, `depth` cents (plus `vel2depth` cents at full velocity).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ModEg {
    pub delay: f32,
    pub start: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub depth: f32,
    pub vel2depth: f32,
}

impl ModEg {
    /// Moves anything.
    pub fn on(&self) -> bool {
        self.depth != 0.0 || self.vel2depth != 0.0
    }

    /// The depth for a note of velocity `vel` (0..127), cents.
    pub fn depth_at(&self, vel: u8) -> f32 {
        self.depth + self.vel2depth * vel as f32 / 127.0
    }
}

/// A modulation that depends on the note (extended CC 131 velocity or 133 key).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteMod {
    pub target: Target,
    /// 131 = the note's velocity, 133 = its key.
    pub cc: u16,
    pub amount: f32,
    pub curve: u16,
}

/// The amplitude envelope, in seconds (sustain 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eg {
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

impl Default for Eg {
    fn default() -> Self {
        Self { delay: 0.0, attack: 0.0, hold: 0.0, decay: 0.0, sustain: 1.0, release: 0.0 }
    }
}

/// One region with everything it inherited resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// The sample, relative to the instrument's folder (`default_path` applied, `/` separators).
    pub sample: String,
    pub lokey: u8,
    pub hikey: u8,
    pub lovel: u8,
    pub hivel: u8,
    /// Key at which the sample sounds at its recorded pitch.
    pub keycenter: f32,
    /// Cents per key away from `keycenter` (100 = chromatic, 0 = every key plays the same pitch).
    pub keytrack: f32,
    /// Cents, `transpose` included.
    pub tune: f32,
    /// Level in dB (`volume`) and as a factor (`amplitude`, CC amplitude modulation).
    pub volume: f32,
    pub amplitude: f32,
    /// -1..1.
    pub pan: f32,
    /// -1..1: how much the velocity scales the level (SFZ's default is 1).
    pub amp_veltrack: f32,
    /// `amp_velcurve_N` points as (velocity, gain); empty = SFZ's default curve.
    pub velcurve: Vec<(u8, f32)>,
    pub xfin_vel: (u8, u8),
    pub xfout_vel: (u8, u8),
    pub xfin_key: (u8, u8),
    pub xfout_key: (u8, u8),
    /// Crossfades are equal power (`xf_velcurve=power`, the default) or linear (`gain`).
    pub xf_power: bool,
    pub trigger: Trigger,
    /// Round robin: the region plays on every `seq_length`-th note of its key, the
    /// `seq_position`-th one.
    pub seq_length: u8,
    pub seq_position: u8,
    pub lorand: f32,
    pub hirand: f32,
    pub eg: Eg,
    /// Release regions: dB lost per second the note was held.
    pub rt_decay: f32,
    /// First frame played, and the last (`None` = the sample's end).
    pub offset: u64,
    pub end: Option<u64>,
    pub loop_mode: LoopMode,
    pub loop_start: u64,
    pub loop_end: Option<u64>,
    pub group: i64,
    pub off_by: i64,
    /// Keyswitch this region answers to (`sw_last`), if any, and the articulation's name.
    pub sw_last: Option<u8>,
    pub sw_label: Option<String>,
    pub note_mods: Vec<NoteMod>,
    /// `amplitude` before its CC modulations (their defaults' factors are in `amplitude`).
    pub amplitude_free: f32,
    pub filter: Option<Filter>,
    pub fileg: ModEg,
    pub pitcheg: ModEg,
    /// CC modulations (CCs 0..127) for the CCs' live values.
    pub cc_mods: Vec<CcMod>,
    /// Chop maps: live CC conditions (the Layer-select axis and CC-range groups), the MIDI
    /// channels the zone answers (1..16), the keyswitch that must be held down (`sw_down`),
    /// loop 1's direction, repeat count (0 endless) and crossfade (seconds), loops 2..4, and the
    /// drawn envelopes. Other parsers leave them at their defaults.
    pub cc_conds: Vec<CcCond>,
    pub lochan: u8,
    pub hichan: u8,
    pub sw_down: Option<u8>,
    pub loop_type: LoopType,
    pub loop_count: u32,
    pub loop_crossfade: f32,
    pub loops: Vec<LoopSpec>,
    pub flex: Vec<FlexEg>,
}

impl Default for Region {
    fn default() -> Self {
        Self {
            sample: String::new(),
            lokey: 0,
            hikey: 127,
            lovel: 1,
            hivel: 127,
            keycenter: 60.0,
            keytrack: 100.0,
            tune: 0.0,
            volume: 0.0,
            amplitude: 1.0,
            pan: 0.0,
            amp_veltrack: 1.0,
            velcurve: vec![],
            xfin_vel: (0, 0),
            xfout_vel: (127, 127),
            xfin_key: (0, 0),
            xfout_key: (127, 127),
            xf_power: true,
            trigger: Trigger::Attack,
            seq_length: 1,
            seq_position: 1,
            lorand: 0.0,
            hirand: 1.0,
            eg: Eg::default(),
            rt_decay: 0.0,
            offset: 0,
            end: None,
            loop_mode: LoopMode::NoLoop,
            loop_start: 0,
            loop_end: None,
            group: 0,
            off_by: 0,
            sw_last: None,
            sw_label: None,
            note_mods: vec![],
            amplitude_free: 1.0,
            filter: None,
            fileg: ModEg::default(),
            pitcheg: ModEg::default(),
            cc_mods: vec![],
            cc_conds: vec![],
            lochan: 1,
            hichan: 16,
            sw_down: None,
            loop_type: LoopType::Forward,
            loop_count: 0,
            loop_crossfade: 0.0,
            loops: vec![],
            flex: vec![],
        }
    }
}

/// A parsed instrument.
#[derive(Debug, Default)]
pub struct Instrument {
    pub regions: Vec<Region>,
    /// Keyswitch range and the switch that is on when the instrument loads.
    pub sw_range: Option<(u8, u8)>,
    pub sw_default: Option<u8>,
    /// Opcodes this player does not know, with how often each appeared.
    pub ignored: Vec<(String, usize)>,
    /// The `<curve>`s the CC modulations name, for their live values.
    pub curves: Curves,
    /// Chop maps: the Layer-select axis, if the map declares one.
    pub layer: Option<LayerAxis>,
}

impl Instrument {
    /// The articulations a keyswitch picks, as (key, name), in key order; empty when the
    /// instrument has none.
    pub fn articulations(&self) -> Vec<(u8, String)> {
        let mut v: Vec<(u8, String)> = vec![];
        for r in &self.regions {
            let Some(k) = r.sw_last else { continue };
            if !v.iter().any(|a| a.0 == k) {
                v.push((k, r.sw_label.clone().unwrap_or_else(|| format!("Key {k}"))));
            }
        }
        v.sort_by_key(|a| a.0);
        v
    }
}

/// `c4` → 60, `C#4` → 61, `db4` → 61, `c-1` → 0, `60` → 60. SFZ's middle C is `c4`.
pub fn parse_key(s: &str) -> Option<u8> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i32>() {
        return u8::try_from(n).ok().filter(|k| *k <= 127);
    }
    let mut it = s.chars();
    let base = match it.next()?.to_ascii_lowercase() {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let rest = it.as_str();
    let (acc, oct) = if let Some(r) = rest.strip_prefix('#') {
        (1, r)
    } else if let Some(r) = rest.strip_prefix('b').filter(|r| !r.is_empty() && r.parse::<i32>().is_ok()) {
        (-1, r)
    } else {
        (0, rest)
    };
    let oct: i32 = oct.parse().ok()?;
    u8::try_from((oct + 1) * 12 + base + acc).ok().filter(|k| *k <= 127)
}

/// ARIA's built-in CC curves 0..6, plus `<curve>` definitions (`curve_index` ≥ 7).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curves {
    custom: HashMap<u16, [f32; 128]>,
}

impl Curves {
    /// The `<curve>` definitions (index ≥ 7), in index order: 128 values each.
    pub fn custom(&self) -> Vec<(u16, [f32; 128])> {
        let mut v: Vec<(u16, [f32; 128])> = self.custom.iter().map(|(k, t)| (*k, *t)).collect();
        v.sort_by_key(|c| c.0);
        v
    }

    /// The SFZ default value (0..1) of CC `n` when the instrument sets none (`set_ccN`): volume
    /// 100, pan centre, expression full, the rest 0.
    pub fn default_cc(n: u16) -> f32 {
        match n {
            7 => 100.0 / 127.0,
            10 => 0.5,
            11 => 1.0,
            _ => 0.0,
        }
    }

    /// The CC value (0..1) at which `curve` gives `y`: exact for the built-in curves, the
    /// nearest point for a `<curve>` (where no value gives `y`, the closest).
    pub fn invert(&self, curve: u16, y: f32) -> f32 {
        let x = match curve {
            0 => y,
            1 => (y + 1.0) / 2.0,
            2 => 1.0 - y,
            3 => (1.0 - y) / 2.0,
            4 => y.max(0.0).sqrt(),
            5 => y * y,
            6 => 1.0 - y * y,
            _ => {
                let n = 16_256;
                (0..=n)
                    .map(|i| i as f32 / n as f32)
                    .min_by(|a, b| (self.eval(curve, *a) - y).abs().total_cmp(&(self.eval(curve, *b) - y).abs()))
                    .unwrap_or(0.0)
            }
        };
        x.clamp(0.0, 1.0)
    }

    /// The curve's value for a CC at `x` (0..1). RT-safe (no allocation).
    pub fn eval(&self, curve: u16, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match curve {
            0 => x,
            1 => x * 2.0 - 1.0,
            2 => 1.0 - x,
            3 => 1.0 - x * 2.0,
            4 => x * x,
            5 => x.sqrt(),
            6 => (1.0 - x).sqrt(),
            n => match self.custom.get(&n) {
                Some(t) => {
                    let p = x * 127.0;
                    let i = (p as usize).min(126);
                    let f = p - i as f32;
                    t[i] + (t[i + 1] - t[i]) * f
                }
                None => x,
            },
        }
    }
}

/// Opcodes of one header level, in the order they were written.
type Ops = Vec<(String, String)>;

/// Reads `path` and parses it. Includes resolve against the `.sfz` file's folder, like
/// every SFZ player does.
pub fn load(path: &Path) -> Result<Instrument, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    parse(&text, &base)
}

/// Parses SFZ text whose `#include`s resolve against `base`.
pub fn parse(text: &str, base: &Path) -> Result<Instrument, String> {
    parse_with(text, base, false)
}

/// [`load`] with Chop's extensions ([`parse_chop`]).
pub fn load_chop(path: &Path) -> Result<Instrument, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    parse_chop(&text, &base)
}

/// Parses a Chop Multi map: SFZ with the opcodes Chop's voice plays beyond a Keys channel's:
/// live `loccN`/`hiccN` (and `lohdccN`/`hihdccN`) note conditions in place of the load-time
/// check (the Layer-select axis, `<control> chop_layer_cc` / `chop_layer_src`, and CC-range
/// groups), `lochan`/`hichan`, `sw_down`, `loop_type` (forward, alternate = ping-pong,
/// backward), `loop_count`, `loop_crossfade`, `loop_mode=loop_release`, loops 2..4
/// (`loopN_mode`, `loopN_start`, `loopN_end`, `loopN_type`, `loopN_count`, `loopN_crossfade`)
/// and ARIA's drawn envelopes (`egN_timeX`, `egN_levelX`, `egN_shapeX`, `egN_sustain`,
/// `egN_ampeg`, `egN_pan`, `egN_pitch`, `egN_cutoff`, N 1..4).
pub fn parse_chop(text: &str, base: &Path) -> Result<Instrument, String> {
    parse_with(text, base, true)
}

fn parse_with(text: &str, base: &Path, chop: bool) -> Result<Instrument, String> {
    let mut defines: Vec<(String, String)> = vec![];
    let mut flat = String::new();
    preprocess(text, base, &mut defines, &mut flat, 0)?;
    build(&flat, chop)
}

/// Strips comments, expands `#define`d names and inlines `#include`d files.
fn preprocess(text: &str, base: &Path, defines: &mut Vec<(String, String)>, out: &mut String, depth: u32) -> Result<(), String> {
    if depth > 16 {
        return Err("#include nests too deep".into());
    }
    let text = strip_block_comments(text);
    for raw in text.lines() {
        let line = match raw.find("//") {
            Some(i) => &raw[..i],
            None => raw,
        };
        let line = expand(line, defines);
        let mut rest = line.trim_start();
        // a line can mix directives and opcodes (`<group> #include "x.txt" lovel=1`); a `#`
        // that starts no directive is a sharp in a sample name (`F#3v1.flac`)
        loop {
            let at =
                rest.match_indices('#').map(|(i, _)| i).find(|&i| rest[i..].starts_with("#define") || rest[i..].starts_with("#include"));
            let Some(i) = at else {
                out.push_str(rest);
                out.push('\n');
                break;
            };
            out.push_str(&rest[..i]);
            out.push('\n');
            let d = &rest[i..];
            if let Some(r) = d.strip_prefix("#define") {
                let mut it = r.split_whitespace();
                if let (Some(name), Some(value)) = (it.next(), it.next()) {
                    if name.starts_with('$') {
                        defines.retain(|(n, _)| n != name);
                        defines.push((name.to_string(), value.to_string()));
                        // longest first, so `$OFF1` never eats the start of `$OFF10`
                        defines.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
                    }
                }
                break;
            }
            let r = d["#include".len()..].trim_start();
            let Some(q) = r.strip_prefix('"') else { break };
            let Some(end) = q.find('"') else { break };
            let file = base.join(q[..end].replace('\\', "/"));
            let inc = std::fs::read_to_string(&file).map_err(|e| format!("#include {}: {e}", file.display()))?;
            preprocess(&inc, base, defines, out, depth + 1)?;
            rest = q[end + 1..].trim_start();
        }
    }
    Ok(())
}

/// Removes `// line` and `/* block */` comments in one pass, so a line comment of stars
/// (`//*****`) does not open a block comment.
fn strip_block_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let line = rest.find("//");
        let block = rest.find("/*");
        match (line, block) {
            (Some(l), b) if b.is_none_or(|b| l <= b) => {
                out.push_str(&rest[..l]);
                match rest[l..].find('\n') {
                    Some(e) => rest = &rest[l + e..],
                    None => return out,
                }
            }
            (_, Some(b)) => {
                out.push_str(&rest[..b]);
                match rest[b + 2..].find("*/") {
                    Some(j) => rest = &rest[b + 2 + j + 2..],
                    None => return out,
                }
            }
            _ => {
                out.push_str(rest);
                return out;
            }
        }
    }
}

fn expand(line: &str, defines: &[(String, String)]) -> String {
    if !line.contains('$') || line.trim_start().starts_with("#define") {
        return line.to_string();
    }
    let mut s = line.to_string();
    for (n, v) in defines {
        if s.contains(n.as_str()) {
            s = s.replace(n.as_str(), v);
        }
    }
    s
}

/// One `<header>` or `opcode=value` token, in file order.
enum Tok {
    Header(String),
    Op(String, String),
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut toks = vec![];
    for line in text.lines() {
        let mut rest = line;
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            if let Some(r) = rest.strip_prefix('<') {
                if let Some(end) = r.find('>') {
                    toks.push(Tok::Header(r[..end].trim().to_ascii_lowercase()));
                    rest = &r[end + 1..];
                    continue;
                }
                break;
            }
            let Some(eq) = rest.find('=') else { break };
            let name = rest[..eq].trim();
            if name.is_empty() || name.contains(char::is_whitespace) {
                // garbage before the next opcode: skip one word
                match rest.find(char::is_whitespace) {
                    Some(i) => {
                        rest = &rest[i..];
                        continue;
                    }
                    None => break,
                }
            }
            let after = &rest[eq + 1..];
            // the value runs to the next `name=` or header; only a sample path keeps spaces
            let stop = next_token_start(after);
            let raw = after[..stop].trim();
            let value =
                if name.eq_ignore_ascii_case("sample") { raw.to_string() } else { raw.split_whitespace().next().unwrap_or("").to_string() };
            toks.push(Tok::Op(name.to_ascii_lowercase(), value));
            rest = &after[stop..];
        }
    }
    toks
}

/// Where the next `<header>` or `opcode=` starts in `s` (or its length).
fn next_token_start(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            return i;
        }
        if b[i].is_ascii_whitespace() {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let mut k = j;
            while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_') {
                k += 1;
            }
            if k > j && k < b.len() && b[k] == b'=' {
                return i;
            }
            if j < b.len() && b[j] == b'<' {
                return j;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    b.len()
}

struct Ctx {
    default_path: String,
    note_offset: i32,
    octave_offset: i32,
    /// CC values 0..1 before anything moves (`set_cc`, `set_hdcc`).
    cc: HashMap<u16, f32>,
    curves: Curves,
    ignored: HashMap<String, usize>,
    /// Chop's extensions are read ([`parse_chop`]).
    chop: bool,
    layer: Option<LayerAxis>,
}

impl Ctx {
    fn cc(&self, n: u16) -> f32 {
        if let Some(v) = self.cc.get(&n) {
            return *v;
        }
        // SFZ's defaults: volume 100, pan centre, expression full
        Curves::default_cc(n)
    }

    fn key(&self, v: &str) -> Option<u8> {
        let k = parse_key(v)? as i32 + self.note_offset + 12 * self.octave_offset;
        u8::try_from(k).ok().filter(|k| *k <= 127)
    }
}

fn build(text: &str, chop: bool) -> Result<Instrument, String> {
    let mut ctx = Ctx {
        default_path: String::new(),
        note_offset: 0,
        octave_offset: 0,
        cc: HashMap::new(),
        curves: Curves::default(),
        ignored: HashMap::new(),
        chop,
        layer: None,
    };
    let mut inst = Instrument::default();
    let (mut global, mut master, mut group): (Ops, Ops, Ops) = (vec![], vec![], vec![]);
    let mut region: Option<Ops> = None;
    let mut curve: Option<Ops> = None;
    let mut level = "";
    let mut sw: Option<(u8, u8)> = None;

    let flush_region = |r: Option<Ops>, global: &Ops, master: &Ops, group: &Ops, ctx: &mut Ctx, inst: &mut Instrument| {
        if let Some(r) = r {
            let all = global.iter().chain(master).chain(group).chain(&r);
            if let Some(reg) = resolve(all, ctx, &mut inst.sw_default) {
                inst.regions.push(reg);
            }
        }
    };
    let flush_curve = |c: Option<Ops>, ctx: &mut Ctx| {
        let Some(c) = c else { return };
        let Some(idx) = c.iter().find(|(n, _)| n == "curve_index").and_then(|(_, v)| v.parse::<u16>().ok()) else { return };
        let mut pts: Vec<(usize, f32)> =
            c.iter().filter_map(|(n, v)| Some((n.strip_prefix('v')?.parse::<usize>().ok()?.min(127), v.parse::<f32>().ok()?))).collect();
        pts.sort_by_key(|p| p.0);
        if pts.is_empty() {
            return;
        }
        let mut t = [0f32; 128];
        for (i, slot) in t.iter_mut().enumerate() {
            *slot = interp(&pts, i);
        }
        ctx.curves.custom.insert(idx, t);
    };

    for tok in tokenize(text) {
        match tok {
            Tok::Header(h) => {
                flush_region(region.take(), &global, &master, &group, &mut ctx, &mut inst);
                flush_curve(curve.take(), &mut ctx);
                match h.as_str() {
                    "control" => level = "control",
                    "global" => {
                        level = "global";
                        global.clear();
                        master.clear();
                        group.clear();
                    }
                    "master" => {
                        level = "master";
                        master.clear();
                        group.clear();
                    }
                    "group" => {
                        level = "group";
                        group.clear();
                    }
                    "region" => {
                        level = "region";
                        region = Some(vec![]);
                    }
                    "curve" => {
                        level = "curve";
                        curve = Some(vec![]);
                    }
                    other => {
                        level = "skip";
                        *ctx.ignored.entry(format!("<{other}>")).or_default() += 1;
                    }
                }
            }
            Tok::Op(name, value) => {
                // the keyswitch range is declared once but applies to the whole instrument
                match name.as_str() {
                    "sw_lokey" => {
                        if let Some(k) = ctx.key(&value) {
                            sw = Some((k, sw.map_or(k, |s| s.1)));
                        }
                    }
                    "sw_hikey" => {
                        if let Some(k) = ctx.key(&value) {
                            sw = Some((sw.map_or(k, |s| s.0), k));
                        }
                    }
                    _ => {}
                }
                match level {
                    "control" => control(&name, &value, &mut ctx),
                    "global" => global.push((name, value)),
                    "master" => master.push((name, value)),
                    "group" => group.push((name, value)),
                    "region" => region.get_or_insert_with(Vec::new).push((name, value)),
                    "curve" => curve.get_or_insert_with(Vec::new).push((name, value)),
                    // opcodes before any header behave as global ones
                    "" => global.push((name, value)),
                    _ => {}
                }
            }
        }
    }
    flush_region(region.take(), &global, &master, &group, &mut ctx, &mut inst);
    inst.sw_range = sw;
    if inst.regions.is_empty() {
        return Err("the instrument has no playable regions".into());
    }
    let mut ignored: Vec<(String, usize)> = ctx.ignored.into_iter().collect();
    ignored.sort();
    inst.ignored = ignored;
    inst.curves = ctx.curves;
    inst.layer = ctx.layer;
    Ok(inst)
}

fn interp(pts: &[(usize, f32)], i: usize) -> f32 {
    match pts.iter().position(|p| p.0 >= i) {
        Some(0) => pts[0].1,
        None => pts[pts.len() - 1].1,
        Some(j) => {
            let (a, b) = (pts[j - 1], pts[j]);
            if b.0 == a.0 {
                b.1
            } else {
                a.1 + (b.1 - a.1) * (i - a.0) as f32 / (b.0 - a.0) as f32
            }
        }
    }
}

fn control(name: &str, value: &str, ctx: &mut Ctx) {
    if name == "default_path" {
        ctx.default_path = value.replace('\\', "/");
    } else if name == "note_offset" {
        ctx.note_offset = value.parse().unwrap_or(0);
    } else if name == "octave_offset" {
        ctx.octave_offset = value.parse().unwrap_or(0);
    } else if let Some(n) = name.strip_prefix("set_hdcc").and_then(|n| n.parse::<u16>().ok()) {
        ctx.cc.insert(n, value.parse::<f32>().unwrap_or(0.0).clamp(0.0, 1.0));
    } else if let Some(n) = name.strip_prefix("set_cc").and_then(|n| n.parse::<u16>().ok()) {
        ctx.cc.insert(n, (value.parse::<f32>().unwrap_or(0.0) / 127.0).clamp(0.0, 1.0));
    } else if ctx.chop && name == "chop_layer_cc" {
        if let Ok(n) = value.parse::<u8>() {
            if n < 128 {
                ctx.layer = Some(LayerAxis { cc: n, knob: ctx.layer.is_some_and(|l| l.knob) });
            }
        }
    } else if ctx.chop && name == "chop_layer_src" {
        let knob = value == "knob";
        ctx.layer = Some(LayerAxis { cc: ctx.layer.map_or(1, |l| l.cc), knob });
    } else if name.starts_with("label_cc") || name == "label_key" || name.starts_with("label_") {
        // names for a player's knobs: nothing to play
    } else {
        *ctx.ignored.entry(name.to_string()).or_default() += 1;
    }
}

/// Splits `ampeg_release_oncc72` / `ampeg_holdcc133` into (`ampeg_release`, 72).
fn cc_suffix(name: &str) -> Option<(&str, u16)> {
    let digits = name.len() - name.bytes().rev().take_while(u8::is_ascii_digit).count();
    let n: u16 = name[digits..].parse().ok()?;
    let head = name[..digits].strip_suffix("cc")?;
    let head = head.strip_suffix("_on").or_else(|| head.strip_suffix("_")).unwrap_or(head);
    Some((head, n))
}

fn target(name: &str) -> Option<Target> {
    Some(match name {
        "volume" | "gain" => Target::Volume,
        "amplitude" => Target::Amplitude,
        "pan" => Target::Pan,
        "tune" | "pitch" => Target::Tune,
        "amp_veltrack" => Target::AmpVeltrack,
        "ampeg_delay" => Target::Delay,
        "ampeg_attack" => Target::Attack,
        "ampeg_hold" => Target::Hold,
        "ampeg_decay" => Target::Decay,
        "ampeg_sustain" => Target::Sustain,
        "ampeg_release" => Target::Release,
        "offset" => Target::Offset,
        "cutoff" => Target::Cutoff,
        "resonance" => Target::Resonance,
        _ => return None,
    })
}

/// Applies a modulation amount to the region's base value.
pub fn apply(r: &mut Region, t: Target, x: f32) {
    match t {
        Target::Volume => r.volume += x,
        Target::Amplitude => r.amplitude *= x / 100.0,
        Target::Pan => r.pan = (r.pan + x / 100.0).clamp(-1.0, 1.0),
        Target::Tune => r.tune += x,
        Target::AmpVeltrack => r.amp_veltrack = (r.amp_veltrack + x / 100.0).clamp(-1.0, 1.0),
        Target::Delay => r.eg.delay = (r.eg.delay + x).max(0.0),
        Target::Attack => r.eg.attack = (r.eg.attack + x).max(0.0),
        Target::Hold => r.eg.hold = (r.eg.hold + x).max(0.0),
        Target::Decay => r.eg.decay = (r.eg.decay + x).max(0.0),
        Target::Sustain => r.eg.sustain = (r.eg.sustain + x / 100.0).clamp(0.0, 1.0),
        Target::Release => r.eg.release = (r.eg.release + x).max(0.0),
        Target::Offset => r.offset = (r.offset as f32 + x).max(0.0) as u64,
        Target::Cutoff => {
            if let Some(f) = r.filter.as_mut() {
                f.cutoff *= (x / 1200.0).exp2();
            }
        }
        Target::Resonance => {
            if let Some(f) = r.filter.as_mut() {
                f.resonance = (f.resonance + x).clamp(0.0, 40.0);
            }
        }
    }
}

/// Reads one `fileg_*` / `pitcheg_*` opcode (`name` without its prefix) into `eg`; false when
/// the voice does not play it.
fn mod_eg(eg: &mut ModEg, name: &str, x: f32) -> bool {
    match name {
        "delay" => eg.delay = x.max(0.0),
        "start" => eg.start = (x / 100.0).clamp(0.0, 1.0),
        "attack" => eg.attack = x.max(0.0),
        "hold" => eg.hold = x.max(0.0),
        "decay" => eg.decay = x.max(0.0),
        "sustain" => eg.sustain = (x / 100.0).clamp(0.0, 1.0),
        "release" => eg.release = x.max(0.0),
        "depth" => eg.depth = x.clamp(-12_000.0, 12_000.0),
        "vel2depth" => eg.vel2depth = x.clamp(-12_000.0, 12_000.0),
        _ => return false,
    }
    true
}

/// `loop3_start` → (3, "start") for Chop's loops 2..4.
fn loop_n(name: &str) -> Option<(usize, &str)> {
    let rest = name.strip_prefix("loop")?;
    let (n, field) = rest.split_once('_')?;
    let n: usize = n.parse().ok()?;
    (2..=MAX_LOOPS).contains(&n).then_some((n, field))
}

/// Reads one `egN_*` opcode of a drawn envelope into `flex`; false when it is not one the voice
/// plays.
fn flex_op(flex: &mut Vec<FlexEg>, name: &str, v: &str) -> bool {
    let Some(rest) = name.strip_prefix("eg") else { return false };
    let Some((n, field)) = rest.split_once('_') else { return false };
    let Ok(n) = n.parse::<u8>() else { return false };
    if n == 0 || n as usize > MAX_FLEX {
        return false;
    }
    let Ok(x) = v.parse::<f32>() else { return false };
    if !x.is_finite() {
        return false;
    }
    let e = match flex.iter().position(|e| e.n == n) {
        Some(i) => &mut flex[i],
        None => {
            flex.push(FlexEg { n, ..FlexEg::default() });
            flex.last_mut().expect("pushed")
        }
    };
    let point = |e: &mut FlexEg, i: &str| -> Option<usize> {
        let i: usize = i.parse().ok()?;
        if i >= MAX_FLEX_POINTS {
            return None;
        }
        if e.points.len() <= i {
            e.points.resize(i + 1, FlexPt::default());
        }
        Some(i)
    };
    if let Some(i) = field.strip_prefix("time") {
        let Some(i) = point(e, i) else { return false };
        e.points[i].time = x.clamp(0.0, 100.0);
    } else if let Some(i) = field.strip_prefix("level") {
        let Some(i) = point(e, i) else { return false };
        e.points[i].level = x.clamp(-1.0, 1.0);
    } else if let Some(i) = field.strip_prefix("shape") {
        let Some(i) = point(e, i) else { return false };
        e.points[i].shape = x.clamp(-1.0, 1.0);
    } else {
        match field {
            "sustain" => e.sustain = x.clamp(0.0, (MAX_FLEX_POINTS - 1) as f32) as u8,
            "ampeg" => e.amp = x != 0.0,
            "pan" => e.pan = x.clamp(-100.0, 100.0),
            "pitch" => e.pitch = x.clamp(-12_000.0, 12_000.0),
            "cutoff" => e.cutoff = x.clamp(-12_000.0, 12_000.0),
            _ => return false,
        }
    }
    true
}

/// The value a note-dependent modulation adds for `key` and `vel` (0..127).
pub fn note_mod_value(m: &NoteMod, key: u8, vel: u8) -> f32 {
    let x = if m.cc == 131 { vel as f32 / 127.0 } else { key as f32 / 127.0 };
    // only the built-in curves: custom curves are a load-time affair
    let c = Curves::default().eval(m.curve, x);
    m.amount * c
}

/// Builds a region from its inherited opcodes (global → master → group → region), or `None`
/// when it can never sound from a key (CC-triggered, or its CC conditions are not met).
fn resolve<'a>(ops: impl Iterator<Item = &'a (String, String)>, ctx: &mut Ctx, sw_default: &mut Option<u8>) -> Option<Region> {
    let mut r = Region::default();
    let mut key_center_set = false;
    // CC modulations: target → (cc → (amount, curve)); later levels override earlier ones
    let mut mods: Vec<(Target, u16, f32, u16)> = vec![];
    let mut curves: Vec<(Target, u16, u16)> = vec![];
    let mut smooths: Vec<(Target, u16, f32)> = vec![];
    // the filter: on when `cutoff` is set
    let mut fil_type = FilType::Lpf2p;
    let mut cutoff: Option<f32> = None;
    let (mut resonance, mut fil_keytrack, mut fil_keycenter, mut fil_veltrack) = (0.0f32, 0.0f32, 60.0f32, 0.0f32);
    let mut conds: Vec<(u16, Option<f32>, Option<f32>)> = vec![];
    let mut transpose = 0.0;
    // `global_volume`, `master_volume`, `group_volume`: add to the region's `volume`
    let mut level_volume = 0.0;
    let mut sample_set = false;
    // Chop's loops 2..4 as read: (mode, start, end, type, count, crossfade)
    let mut more_loops = [(LoopMode::NoLoop, 0u64, None::<u64>, LoopType::Forward, 0u32, 0f32); MAX_LOOPS - 1];
    for (name, v) in ops {
        let f = || v.parse::<f32>().ok();
        let key = || ctx.key(v);
        let vel = || v.parse::<i32>().ok().map(|x| x.clamp(0, 127) as u8);
        match name.as_str() {
            "sample" => {
                r.sample = format!("{}{}", ctx.default_path, v.replace('\\', "/"));
                sample_set = true;
            }
            "lokey" => r.lokey = key()?,
            "hikey" => r.hikey = key().unwrap_or(0),
            "key" => {
                let k = key()?;
                r.lokey = k;
                r.hikey = k;
                if !key_center_set {
                    r.keycenter = k as f32;
                }
            }
            "pitch_keycenter" => {
                if let Some(k) = key() {
                    r.keycenter = k as f32;
                    key_center_set = true;
                }
            }
            "lovel" => r.lovel = vel()?,
            "hivel" => r.hivel = vel()?,
            "pitch_keytrack" => r.keytrack = f().unwrap_or(100.0),
            "tune" | "pitch" => r.tune = f().unwrap_or(0.0),
            "transpose" => transpose = f().unwrap_or(0.0),
            "volume" | "gain" => r.volume = f().unwrap_or(0.0),
            "global_volume" | "master_volume" | "group_volume" => level_volume += f().unwrap_or(0.0),
            "amplitude" => r.amplitude = f().unwrap_or(100.0) / 100.0,
            "pan" => r.pan = (f().unwrap_or(0.0) / 100.0).clamp(-1.0, 1.0),
            "amp_veltrack" => r.amp_veltrack = (f().unwrap_or(100.0) / 100.0).clamp(-1.0, 1.0),
            "xfin_lovel" => r.xfin_vel.0 = vel()?,
            "xfin_hivel" => r.xfin_vel.1 = vel()?,
            "xfout_lovel" => r.xfout_vel.0 = vel()?,
            "xfout_hivel" => r.xfout_vel.1 = vel()?,
            "xfin_lokey" => r.xfin_key.0 = key()?,
            "xfin_hikey" => r.xfin_key.1 = key()?,
            "xfout_lokey" => r.xfout_key.0 = key()?,
            "xfout_hikey" => r.xfout_key.1 = key()?,
            "xf_velcurve" | "xf_keycurve" => r.xf_power = v != "gain",
            "trigger" => match v.as_str() {
                "release" | "release_key" => r.trigger = Trigger::Release,
                "attack" | "first" | "legato" => r.trigger = Trigger::Attack,
                _ => *ctx.ignored.entry(format!("trigger={v}")).or_default() += 1,
            },
            "seq_length" => r.seq_length = v.parse::<u8>().unwrap_or(1).max(1),
            "seq_position" => r.seq_position = v.parse::<u8>().unwrap_or(1).max(1),
            "lorand" => r.lorand = f().unwrap_or(0.0),
            "hirand" => r.hirand = f().unwrap_or(1.0),
            "ampeg_delay" => r.eg.delay = f().unwrap_or(0.0).max(0.0),
            "ampeg_attack" => r.eg.attack = f().unwrap_or(0.0).max(0.0),
            "ampeg_hold" => r.eg.hold = f().unwrap_or(0.0).max(0.0),
            "ampeg_decay" => r.eg.decay = f().unwrap_or(0.0).max(0.0),
            "ampeg_sustain" => r.eg.sustain = (f().unwrap_or(100.0) / 100.0).clamp(0.0, 1.0),
            "ampeg_release" => r.eg.release = f().unwrap_or(0.0).max(0.0),
            "rt_decay" => r.rt_decay = f().unwrap_or(0.0).max(0.0),
            "offset" => r.offset = v.parse().unwrap_or(0),
            "end" => r.end = v.parse().ok(),
            "loop_mode" | "loopmode" => {
                r.loop_mode = match v.as_str() {
                    "one_shot" => LoopMode::OneShot,
                    "loop_continuous" => LoopMode::Continuous,
                    "loop_sustain" => LoopMode::Sustain,
                    "loop_release" if ctx.chop => LoopMode::Release,
                    _ => LoopMode::NoLoop,
                }
            }
            "loop_type" | "looptype" if ctx.chop => match LoopType::parse(v) {
                Some(t) => r.loop_type = t,
                None => *ctx.ignored.entry(format!("loop_type={v}")).or_default() += 1,
            },
            "loop_count" if ctx.chop => r.loop_count = v.parse().unwrap_or(0),
            "loop_crossfade" if ctx.chop => r.loop_crossfade = f().unwrap_or(0.0).clamp(0.0, 10.0),
            "lochan" if ctx.chop => r.lochan = v.parse::<u8>().unwrap_or(1).clamp(1, 16),
            "hichan" if ctx.chop => r.hichan = v.parse::<u8>().unwrap_or(16).clamp(1, 16),
            "sw_down" if ctx.chop => r.sw_down = key(),
            n if ctx.chop && loop_n(n).is_some() => {
                let (i, field) = loop_n(n).unwrap_or((2, ""));
                let e = &mut more_loops[i - 2];
                match field {
                    "mode" => {
                        e.0 = match v.as_str() {
                            "loop_continuous" => LoopMode::Continuous,
                            "loop_sustain" => LoopMode::Sustain,
                            "loop_release" => LoopMode::Release,
                            _ => LoopMode::NoLoop,
                        }
                    }
                    "start" => e.1 = v.parse().unwrap_or(0),
                    "end" => e.2 = v.parse().ok(),
                    "type" => e.3 = LoopType::parse(v).unwrap_or_default(),
                    "count" => e.4 = v.parse().unwrap_or(0),
                    "crossfade" => e.5 = f().unwrap_or(0.0).clamp(0.0, 10.0),
                    _ => *ctx.ignored.entry(n.to_string()).or_default() += 1,
                }
            }
            n if ctx.chop && n.starts_with("eg") && flex_op(&mut r.flex, n, v) => {}
            "loop_start" | "loopstart" => r.loop_start = v.parse().unwrap_or(0),
            "loop_end" | "loopend" => r.loop_end = v.parse().ok(),
            "group" => r.group = v.parse().unwrap_or(0),
            "off_by" => r.off_by = v.parse().unwrap_or(0),
            "sw_last" => r.sw_last = key(),
            "sw_label" => r.sw_label = Some(v.replace('_', " ")),
            "sw_default" => {
                if let Some(k) = key() {
                    *sw_default = Some(k);
                }
            }
            n if n.starts_with("amp_velcurve_") => {
                if let (Ok(i), Some(g)) = (n["amp_velcurve_".len()..].parse::<u8>(), f()) {
                    r.velcurve.retain(|p| p.0 != i);
                    r.velcurve.push((i.min(127), g));
                }
            }
            "fil_type" | "filtype" => match FilType::parse(v) {
                Some(t) => fil_type = t,
                None => {
                    fil_type = FilType::Lpf2p;
                    *ctx.ignored.entry(format!("fil_type={v}")).or_default() += 1;
                }
            },
            "cutoff" => cutoff = f().filter(|c| *c > 0.0),
            "resonance" => resonance = f().unwrap_or(0.0).clamp(0.0, 40.0),
            "fil_keytrack" => fil_keytrack = f().unwrap_or(0.0).clamp(-1200.0, 1200.0),
            "fil_keycenter" => fil_keycenter = key().map_or(60.0, |k| k as f32),
            "fil_veltrack" => fil_veltrack = f().unwrap_or(0.0).clamp(-9600.0, 9600.0),
            n if n.starts_with("fileg_") && f().is_some_and(|x| mod_eg(&mut r.fileg, &n["fileg_".len()..], x)) => {}
            n if n.starts_with("pitcheg_") && f().is_some_and(|x| mod_eg(&mut r.pitcheg, &n["pitcheg_".len()..], x)) => {}
            n if n.starts_with("on_locc") || n.starts_with("on_hicc") => return None,
            n if n.starts_with("locc") || n.starts_with("hicc") || (ctx.chop && (n.starts_with("lohdcc") || n.starts_with("hihdcc"))) => {
                let lo = n.starts_with("lo");
                let hd = n[2..].starts_with("hd");
                if let Ok(c) = n[if hd { 6 } else { 4 }..].parse::<u16>() {
                    let x = if hd { f().unwrap_or(0.0) } else { f().unwrap_or(0.0) / 127.0 };
                    match conds.iter_mut().find(|c0| c0.0 == c) {
                        Some(e) => {
                            if lo {
                                e.1 = Some(x)
                            } else {
                                e.2 = Some(x)
                            }
                        }
                        None => conds.push(if lo { (c, Some(x), None) } else { (c, None, Some(x)) }),
                    }
                }
            }
            // names, polyphony and off modes: the pool plays one note per key and damps it; the
            // keyswitch range only declares which keys switch (`sw_last` does the switching).
            // Range and directional switches (`sw_lolast`, `sw_up`, ...) are not played, so
            // they are counted as ignored rather than sounding every articulation at once.
            "region_label" | "group_label" | "master_label" | "global_label" | "note_polyphony" | "polyphony" | "off_time" | "off_mode"
            | "sw_lokey" | "sw_hikey" | "sw_vel" => {}
            n => {
                if let Some((head, cc)) = cc_suffix(n) {
                    if let Some(h) = head.strip_suffix("_curve") {
                        if let Some(t) = target(h) {
                            curves.retain(|c| !(c.0 == t && c.1 == cc));
                            curves.push((t, cc, v.parse().unwrap_or(0)));
                            continue;
                        }
                    } else if let Some(t) = target(head) {
                        mods.retain(|m| !(m.0 == t && m.1 == cc));
                        mods.push((t, cc, f().unwrap_or(0.0), 0));
                        continue;
                    }
                    if let Some(t) = head.strip_suffix("_smooth").and_then(target) {
                        smooths.retain(|c| !(c.0 == t && c.1 == cc));
                        smooths.push((t, cc, f().unwrap_or(0.0).max(0.0) / 1000.0));
                        continue;
                    }
                    if head.ends_with("_smooth") || head.ends_with("_step") {
                        continue;
                    }
                }
                *ctx.ignored.entry(n.to_string()).or_default() += 1;
            }
        }
    }
    if !sample_set || r.sample.starts_with('*') {
        // `*sine` and friends are generators, not recordings
        if sample_set {
            *ctx.ignored.entry(format!("sample={}", r.sample)).or_default() += 1;
        }
        return None;
    }
    for (cc, lo, hi) in conds {
        let x = ctx.cc(cc);
        if ctx.chop && cc < 128 {
            // Chop plays the condition live: the note checks the CC when it starts
            r.cc_conds.push(CcCond { cc: cc as u8, lo: lo.unwrap_or(0.0), hi: hi.unwrap_or(1.0), def: x });
            continue;
        }
        if lo.is_some_and(|lo| x < lo - 1e-6) || hi.is_some_and(|hi| x > hi + 1e-6) {
            return None;
        }
    }
    r.cc_conds.sort_by_key(|c| c.cc);
    if r.lochan > r.hichan {
        return None;
    }
    for (mode, start, end, kind, count, crossfade) in more_loops {
        if let Some(end) = end {
            if mode != LoopMode::NoLoop && end > start {
                r.loops.push(LoopSpec { mode, start, end, kind, count, crossfade });
            }
        }
    }
    r.flex.retain(|e| !e.points.is_empty());
    r.flex.sort_by_key(|e| e.n);
    for e in &mut r.flex {
        e.sustain = e.sustain.min(e.points.len() as u8 - 1);
    }
    r.tune += transpose * 100.0;
    r.volume += level_volume;
    r.amplitude_free = r.amplitude;
    r.filter = cutoff.map(|c| Filter {
        kind: fil_type,
        cutoff: c.clamp(1.0, 100_000.0),
        resonance,
        keytrack: fil_keytrack,
        keycenter: fil_keycenter,
        veltrack: fil_veltrack,
    });
    for (t, cc, amount, _) in mods {
        let curve = curves.iter().find(|c| c.0 == t && c.1 == cc).map_or(0, |c| c.2);
        if cc == 131 || cc == 133 {
            if matches!(t, Target::Cutoff | Target::Resonance) {
                // per-note filter modulation: not played
                *ctx.ignored.entry(format!("{}_cc{cc}", if t == Target::Cutoff { "cutoff" } else { "resonance" })).or_default() += 1;
                continue;
            }
            r.note_mods.push(NoteMod { target: t, cc, amount, curve });
            continue;
        }
        let x = ctx.curves.eval(curve, ctx.cc(cc));
        apply(&mut r, t, amount * x);
        if cc < 128 && (r.filter.is_some() || !matches!(t, Target::Cutoff | Target::Resonance)) {
            let smooth = smooths.iter().find(|s| s.0 == t && s.1 == cc).map_or(0.0, |s| s.2);
            r.cc_mods.push(CcMod { target: t, cc: cc as u8, amount, curve, smooth, def: x });
        }
    }
    if r.lokey > r.hikey || r.lovel > r.hivel {
        return None;
    }
    r.velcurve.sort_by_key(|p| p.0);
    Some(r)
}

/// The folder an instrument's sample paths are relative to.
pub fn sample_root(sfz: &Path) -> PathBuf {
    sfz.parent().map(Path::to_path_buf).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Instrument {
        parse(s, Path::new(".")).unwrap()
    }

    #[test]
    fn key_names() {
        assert_eq!(parse_key("c4"), Some(60));
        assert_eq!(parse_key("C#4"), Some(61));
        assert_eq!(parse_key("db4"), Some(61));
        assert_eq!(parse_key("c-1"), Some(0));
        assert_eq!(parse_key("a0"), Some(21));
        assert_eq!(parse_key("b3"), Some(59));
        assert_eq!(parse_key("bb3"), Some(58));
        assert_eq!(parse_key("72"), Some(72));
        assert_eq!(parse_key("h2"), None);
        assert_eq!(parse_key("200"), None);
    }

    #[test]
    fn regions_inherit_global_master_group() {
        let i = p("<global> volume=-6 ampeg_release=1
             <master> tune=10
             <group> lovel=1 hivel=64 <region> sample=a.wav key=60
             <group> lovel=65 <region> sample=b.wav lokey=c4 hikey=d4 pitch_keycenter=c#4 volume=-3");
        assert_eq!(i.regions.len(), 2);
        let (a, b) = (&i.regions[0], &i.regions[1]);
        assert_eq!((a.sample.as_str(), a.lokey, a.hikey, a.keycenter), ("a.wav", 60, 60, 60.0));
        assert_eq!((a.lovel, a.hivel, a.volume, a.tune, a.eg.release), (1, 64, -6.0, 10.0, 1.0));
        assert_eq!((b.lokey, b.hikey, b.keycenter, b.lovel, b.hivel, b.volume), (60, 62, 61.0, 65, 127, -3.0));
    }

    #[test]
    fn new_headers_reset_lower_levels() {
        let i = p("<global> volume=-6 <group> tune=50 <region> sample=a.wav
             <global> <region> sample=b.wav");
        assert_eq!((i.regions[0].volume, i.regions[0].tune), (-6.0, 50.0));
        assert_eq!((i.regions[1].volume, i.regions[1].tune), (0.0, 0.0));
    }

    #[test]
    fn sample_paths_keep_spaces_and_default_path() {
        let i = p("<control> default_path=Samples\\Piano/\n<region> sample=My Piano C4 v1.wav lokey=60 hikey=61");
        assert_eq!(i.regions[0].sample, "Samples/Piano/My Piano C4 v1.wav");
        assert_eq!((i.regions[0].lokey, i.regions[0].hikey), (60, 61));
    }

    #[test]
    fn a_line_comment_of_stars_is_not_a_block_comment() {
        let i = p("//*******
<global> group_volume=-2 <region> sample=a.wav volume=-1 /* x */ key=60");
        assert_eq!(i.regions.len(), 1);
        assert_eq!((i.regions[0].volume, i.regions[0].lokey), (-3.0, 60));
    }

    #[test]
    fn comments_defines_and_sharps() {
        let i = p("// header\n/* block\n comment */\n#define $EXT flac\n#define $V v1\n#define $V10 v10\n\
             <region> sample=F#3$V10.$EXT key=54 // trailing\n<region> sample=F#3$V.$EXT key=54");
        assert_eq!(i.regions[0].sample, "F#3v10.flac");
        assert_eq!(i.regions[1].sample, "F#3v1.flac");
    }

    #[test]
    fn includes_resolve_against_the_base_folder() {
        let dir = std::env::temp_dir().join(format!("sfz-inc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Data")).unwrap();
        std::fs::write(dir.join("Data/r.txt"), "<region> sample=$NOTE.wav key=60").unwrap();
        std::fs::write(dir.join("x.sfz"), "#define $NOTE c4\n<group> #include \"Data/r.txt\" volume=-2").unwrap();
        let i = load(&dir.join("x.sfz")).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(i.regions.len(), 1);
        assert_eq!(i.regions[0].sample, "c4.wav");
    }

    #[test]
    fn cc_modulations_use_the_default_cc_values() {
        let i = p("<control> set_hdcc72=0.5 set_cc20=127
             <global> ampeg_release_oncc72=2 amplitude_oncc20=200 amplitude_oncc7=100 amplitude_curvecc7=4
             <region> sample=a.wav");
        let r = &i.regions[0];
        assert!((r.eg.release - 1.0).abs() < 1e-6, "{}", r.eg.release);
        // 200 % × 1.0 × 100 % × (100/127)²
        let want = 2.0 * (100.0f32 / 127.0).powi(2);
        assert!((r.amplitude - want).abs() < 1e-4, "{} vs {want}", r.amplitude);
    }

    #[test]
    fn cc_conditions_and_cc_triggers_drop_regions() {
        let i = p("<control> set_cc64=0
             <region> sample=up.wav on_locc64=0 on_hicc64=0
             <region> sample=needs_pedal.wav locc64=64
             <region> sample=ok.wav hicc64=63");
        assert_eq!(i.regions.iter().map(|r| r.sample.as_str()).collect::<Vec<_>>(), ["ok.wav"]);
    }

    #[test]
    fn note_modulations_are_kept_for_the_note() {
        let i = p("<global> ampeg_hold=5 ampeg_holdcc133=-5 <region> sample=a.wav");
        let r = &i.regions[0];
        assert_eq!(r.eg.hold, 5.0);
        assert_eq!(r.note_mods, vec![NoteMod { target: Target::Hold, cc: 133, amount: -5.0, curve: 0 }]);
        assert!((note_mod_value(&r.note_mods[0], 127, 64) + 5.0).abs() < 1e-6);
    }

    #[test]
    fn release_round_robin_loops_and_keyswitches() {
        let i = p("<global> sw_lokey=c0 sw_hikey=c#0 sw_default=c0
             <master> sw_last=c0 <region> sample=a.wav trigger=release rt_decay=2 seq_length=2 seq_position=2
             <region> sample=b.wav loop_mode=loop_continuous loop_start=10 loop_end=99 lorand=0.5");
        assert_eq!(i.sw_range, Some((12, 13)));
        assert_eq!(i.articulations(), [(12, "Key 12".to_string())]);
        assert_eq!(i.sw_default, Some(12));
        let (a, b) = (&i.regions[0], &i.regions[1]);
        assert_eq!((a.trigger, a.rt_decay, a.seq_length, a.seq_position, a.sw_last), (Trigger::Release, 2.0, 2, 2, Some(12)));
        assert_eq!((b.loop_mode, b.loop_start, b.loop_end, b.lorand), (LoopMode::Continuous, 10, Some(99), 0.5));
    }

    #[test]
    fn custom_curves_and_velcurves() {
        let i = p("<curve> curve_index=7 v000=0 v001=1 v127=1
             <region> sample=a.wav offset_oncc98=1000 offset_curvecc98=7 amp_velcurve_1=0.2 amp_velcurve_127=1
             <control> set_cc98=0");
        let r = &i.regions[0];
        // cc98 is 0 at the region's flush (the later <control> comes after it)
        assert_eq!(r.offset, 0);
        assert_eq!(r.velcurve, vec![(1, 0.2), (127, 1.0)]);
    }

    #[test]
    fn unknown_opcodes_are_counted_not_fatal() {
        let i = p("<region> sample=a.wav fil2_type=lpf_2p cutoff2=500 fil_type=lpf_6p cutoff=900 eq1_freq=300 <effect> type=reverb");
        assert_eq!(i.regions.len(), 1);
        let names: Vec<&str> = i.ignored.iter().map(|(n, _)| n.as_str()).collect();
        for n in ["fil2_type", "cutoff2", "fil_type=lpf_6p", "eq1_freq", "<effect>"] {
            assert!(names.contains(&n), "{n} counted: {names:?}");
        }
        assert!(!names.contains(&"cutoff"), "{names:?}");
        // a filter type the voice lacks plays as SFZ's default
        assert_eq!(i.regions[0].filter.map(|f| f.kind), Some(FilType::Lpf2p));
    }

    #[test]
    fn the_filter_and_its_envelope() {
        let i = p("<control> set_cc74=64
             <global> fil_type=hpf_1p
             <group> fil_veltrack=1200 fil_keytrack=50 fil_keycenter=c3 resonance=6 fileg_attack=0.1 fileg_decay=0.5 fileg_sustain=25
                     fileg_depth=2400 fileg_vel2depth=-600 fileg_start=10 fileg_release=0.3 fileg_delay=0.02 fileg_hold=0.05
             <region> sample=a.wav cutoff=1000 cutoff_oncc74=1200 resonance_oncc74=6 cutoff_smoothcc74=20
             <region> sample=b.wav fil_type=bpf_2p
             <region> sample=c.wav cutoff=300 fil_type=brf_2p");
        let (a, b, c) = (&i.regions[0], &i.regions[1], &i.regions[2]);
        let f = a.filter.unwrap();
        assert_eq!(f.kind, FilType::Hpf1p);
        // cutoff_oncc74 at the default 64/127 of 1200 cents
        let want = 1000.0 * (1200.0 * 64.0 / 127.0 / 1200.0f32).exp2();
        assert!((f.cutoff - want).abs() < 0.01, "{} vs {want}", f.cutoff);
        assert!((f.resonance - (6.0 + 6.0 * 64.0 / 127.0)).abs() < 1e-4);
        assert_eq!((f.keytrack, f.keycenter, f.veltrack), (50.0, 48.0, 1200.0));
        let e = a.fileg;
        assert_eq!((e.delay, e.attack, e.hold, e.decay, e.release, e.depth, e.vel2depth), (0.02, 0.1, 0.05, 0.5, 0.3, 2400.0, -600.0));
        assert!((e.sustain - 0.25).abs() < 1e-6 && (e.start - 0.1).abs() < 1e-6);
        assert!((e.depth_at(127) - 1800.0).abs() < 1e-3);
        // no `cutoff`, no filter
        assert!(b.filter.is_none());
        assert_eq!(c.filter.map(|f| f.kind), Some(FilType::Brf2p));
        // both CC modulations are kept for the live CC, with their smoothing
        let m: Vec<(Target, u8, f32)> = a.cc_mods.iter().map(|m| (m.target, m.cc, m.smooth)).collect();
        assert_eq!(m, [(Target::Cutoff, 74, 0.02), (Target::Resonance, 74, 0.0)]);
        assert!((a.cc_mods[0].def - 64.0 / 127.0).abs() < 1e-6);
        assert!(i.ignored.is_empty(), "{:?}", i.ignored);
    }

    #[test]
    fn the_pitch_envelope_and_live_cc_modulations() {
        let i = p("<region> sample=a.wav pitcheg_attack=0.01 pitcheg_decay=0.2 pitcheg_depth=-1200 pitcheg_sustain=0
             volume_oncc7=-12 amplitude_oncc1=100 amplitude_curvecc1=4 pan_oncc10=100 pitch_oncc2=200 tune_oncc3=-50
             ampeg_release_oncc72=2 cutoff_cc131=1200");
        let r = &i.regions[0];
        assert_eq!((r.pitcheg.attack, r.pitcheg.decay, r.pitcheg.depth, r.pitcheg.sustain), (0.01, 0.2, -1200.0, 0.0));
        assert!(r.filter.is_none());
        let t: Vec<(Target, u8)> = r.cc_mods.iter().map(|m| (m.target, m.cc)).collect();
        assert_eq!(
            t,
            [(Target::Volume, 7), (Target::Amplitude, 1), (Target::Pan, 10), (Target::Tune, 2), (Target::Tune, 3), (Target::Release, 72)]
        );
        assert!(t.iter().filter(|x| x.0.live()).count() == 5 && !Target::Release.live());
        // amplitude_oncc1 at CC 1's default 0: the region is silent until the wheel moves
        assert_eq!((r.amplitude, r.amplitude_free), (0.0, 1.0));
        // a per-note filter modulation is not played
        assert_eq!(i.ignored, vec![("cutoff_cc131".to_string(), 1)]);
    }

    #[test]
    fn an_instrument_without_regions_is_an_error() {
        assert!(parse("<group> volume=1", Path::new(".")).is_err());
        assert!(parse("<region> sample=*sine", Path::new(".")).is_err());
    }
}
