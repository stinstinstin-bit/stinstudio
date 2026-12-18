use super::super::kit::SuitePreset;
use super::pattern::PatternBank;
pub const PRESETS: &[SuitePreset] = &[];
pub fn find(name: &str) -> Option<&'static SuitePreset> { PRESETS.iter().find(|p| p.name == name) }
pub fn pattern_for(_name: &str) -> PatternBank { PatternBank::default() }
