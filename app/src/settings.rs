//! Per-user settings that are not part of a song: audio device and library folders.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use wave_audio_io::AudioConfig;
use wave_engine::synth::MetronomeSound;
use wave_midi_in::{MidiDevice, VelocityCurve};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub audio: AudioConfig,
    /// The MIDI keyboard to reopen at startup (`None` = no device).
    pub midi_device: Option<MidiDevice>,
    /// "No device" was chosen: a keyboard that is plugged in is not played by itself.
    pub midi_none: bool,
    /// The MIDI keyboard plays every key at this velocity (`None` = the keyboard's own).
    pub midi_fixed_velocity: Option<u8>,
    /// How the MIDI keyboard's own velocity is shaped (touch curve and output range).
    pub midi_velocity_curve: VelocityCurve,
    /// The MIDI output ports transport sync goes out on (by exact name; issue #477).
    pub midi_clock_ports: Vec<String>,
    pub midi_transport: wave_midi_in::transport::Config,
    /// The known controllers whose ready-made setup is on.
    #[serde(deserialize_with = "known_models")]
    pub controllers: Vec<wave_midi_in::surface::Model>,
    pub folders: Vec<String>,
    /// Projects opened or saved lately, newest first, at most [`RECENT_MAX`] (File → Open recent).
    pub recent: Vec<String>,
    /// The app version whose release notes were last shown (`None` = fresh install).
    pub seen_version: Option<String>,
    /// True when the user turned the automatic update check off (the default is on).
    pub no_auto_update: bool,
    /// Downloads skip the certificate check (a company proxy whose root is not installed).
    pub ignore_cert_errors: bool,
    /// The toolbar's main volume (FL Studio's): a fader position, `None` = 0 dB. How loud the
    /// app plays, not part of any project.
    pub program_volume: Option<f32>,
    pub metronome_sound: MetronomeSound,
    /// Song info every new project starts with (Project info ▸ "Use for new projects"):
    /// only who made it and the license — the fields that stay the same from song to song.
    pub meta_defaults: wave_engine::ProjectMeta,
}

/// A model this version doesn't know (settings of a newer one) is skipped, not an unreadable file.
fn known_models<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<wave_midi_in::surface::Model>, D::Error> {
    let list = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(list.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// How many projects File → Open recent keeps.
pub const RECENT_MAX: usize = 10;

/// Two paths name the same file: on Windows case and slash direction do not matter.
fn same_path(a: &str, b: &str) -> bool {
    let norm = |p: &str| {
        let p = p.replace('\\', "/");
        if cfg!(windows) {
            p.to_lowercase()
        } else {
            p
        }
    };
    norm(a) == norm(b)
}

fn path() -> PathBuf {
    wave_engine::engine::scratch_dir().parent().unwrap().join("settings.json")
}

impl Settings {
    /// A project was opened or saved at `path`: remember it only in the local recent list.
    pub fn remember(&mut self, path: &str) {
        self.recent.retain(|p| !same_path(p, path));
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT_MAX);
    }
    /// Takes `path` off the recent list, or every entry with `None`.
    pub fn forget(&mut self, path: Option<&str>) {
        match path {
            Some(p) => self.recent.retain(|q| !same_path(q, p)),
            None => self.recent.clear(),
        }
    }
    /// Keeps `meta` as the new-project defaults: sanitized like the op stores it, without a
    /// title (every song has its own).
    pub fn set_meta_defaults(&mut self, meta: wave_engine::ProjectMeta) {
        self.meta_defaults = wave_engine::ProjectMeta { title: None, ..meta }.sanitized();
    }
    /// An empty project that already carries the user's creator and license.
    pub fn new_project(&self) -> wave_engine::Project {
        let mut p = wave_engine::Project::starter();
        p.meta = wave_engine::ProjectMeta { title: None, ..self.meta_defaults.clone() }.sanitized();
        p
    }
    pub fn load() -> Self {
        let Ok(t) = std::fs::read_to_string(path()) else { return Self::default() }; // no settings yet
        serde_json::from_str(&t).unwrap_or_else(|e| {
            log::warn!("settings.json did not parse ({e}); starting with defaults");
            Self::default()
        })
    }
    pub fn save(&self) {
        if let Err(e) = self.try_save() {
            log::warn!("could not save settings: {e}");
        }
    }

    pub fn try_save(&self) -> std::io::Result<()> {
        let p = path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let t = serde_json::to_string_pretty(self)?;
        // Write beside the file and replace it atomically, on the same filesystem.
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, t)?;
        std::fs::rename(tmp, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_are_checked_by_default_and_old_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"folders":["a"],"lastProject":"x.wave"}"#).unwrap();
        assert!(!s.no_auto_update);
        assert_eq!(s.seen_version, None);
        assert!(!s.ignore_cert_errors, "certificates are checked unless the user opts out");
        assert_eq!(s.folders, ["a"]);
    }

    #[test]
    fn transport_settings_round_trip_without_changing_legacy_defaults() {
        use wave_midi_in::transport::{Action, Binding, Button, Config, Kind};
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.midi_transport, Config::default());
        let device = MidiDevice { id: "software".into(), name: "Software Control".into() };
        let midi_transport = Config {
            input: Some(device.clone()),
            bindings: vec![Binding { action: Action::PlayPause, device, button: Button { kind: Kind::Note, channel: 0, number: 44 } }],
        };
        let settings = Settings { midi_transport: midi_transport.clone(), ..Default::default() };
        let content = serde_json::to_string(&settings).unwrap();
        let reread: Settings = serde_json::from_str(&content).unwrap();
        assert_eq!(reread.midi_transport, midi_transport);
    }

    #[test]
    fn controller_setups_round_trip_and_skip_unknown_models() {
        use wave_midi_in::surface::Model;
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.controllers.is_empty());
        let s: Settings = serde_json::from_str(r#"{"controllers":["launchpadX","somethingNew","apc40"]}"#).unwrap();
        assert_eq!(s.controllers, [Model::LaunchpadX, Model::Apc40]);
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(again.controllers, s.controllers);
    }

    #[test]
    fn legacy_last_project_cannot_be_restored_or_persisted() {
        // A legacy prefs file may contain a private absolute path. It must not
        // become project state, but the user's intentional recent-file list remains.
        let legacy = r#"{"lastProject":"/private/example/OldSong.stinstudio","recent":["/private/example/OldSong.stinstudio"]}"#;
        let settings: Settings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.recent, ["/private/example/OldSong.stinstudio"]);
        let serialized = serde_json::to_value(&settings).unwrap();
        assert!(serialized.get("lastProject").is_none());
        let empty = settings.new_project();
        assert!(empty.clips.is_empty());
        assert!(empty.insert(0).unwrap().fx.is_empty(), "new projects must start with a dry master");
        assert!(empty.sources.iter().all(|s| !s.path.contains("OldSong")));
    }

    #[test]
    fn recent_projects_move_to_the_top_without_doubles_and_stay_short() {
        let mut s = Settings::default();
        for i in 0..12 {
            s.remember(&format!("C:/songs/{i}.synkopa"));
        }
        assert_eq!(s.recent.len(), RECENT_MAX);
        assert_eq!(s.recent[0], "C:/songs/11.synkopa");
        // opened again (another spelling of the same file on Windows): one entry, at the top
        let again = if cfg!(windows) { "c:\\SONGS\\5.synkopa" } else { "C:/songs/5.synkopa" };
        s.remember(again);
        assert_eq!(s.recent[0], again);
        assert_eq!(s.recent.iter().filter(|p| p.ends_with("5.synkopa") || p.ends_with("5.SYNKOPA")).count(), 1);
        s.forget(Some("C:/songs/11.synkopa"));
        assert!(!s.recent.iter().any(|p| p.ends_with("11.synkopa")));
        s.forget(None);
        assert!(s.recent.is_empty());
        // files from before the list load with an empty one
        let old: Settings = serde_json::from_str(r#"{"lastProject":"x.wave"}"#).unwrap();
        assert!(old.recent.is_empty());
    }

    #[test]
    fn update_fields_round_trip_in_camel_case() {
        let s = Settings { seen_version: Some("0.9.3".into()), no_auto_update: true, ..Default::default() };
        let t = serde_json::to_string(&s).unwrap();
        assert!(t.contains("\"seenVersion\":\"0.9.3\"") && t.contains("\"noAutoUpdate\":true"), "{t}");
        let back: Settings = serde_json::from_str(&t).unwrap();
        assert_eq!(back.seen_version.as_deref(), Some("0.9.3"));
        assert!(back.no_auto_update);
    }

    #[test]
    fn new_projects_carry_the_default_creator_and_license_but_never_a_title() {
        use wave_engine::ProjectMeta;
        let mut s = Settings::default();
        assert!(s.new_project().meta.is_empty(), "no defaults: an empty project has no info");
        s.set_meta_defaults(ProjectMeta {
            title: Some("Last song".into()),
            creator: Some("  DJ Test  ".into()),
            license: Some("CC BY 4.0".into()),
        });
        assert_eq!(s.meta_defaults.title, None, "a title belongs to one song");
        assert_eq!(s.meta_defaults.creator.as_deref(), Some("DJ Test"), "trimmed like the op stores it");
        let p = s.new_project();
        assert_eq!(p.meta, ProjectMeta { title: None, creator: Some("DJ Test".into()), license: Some("CC BY 4.0".into()) });
        // round-trips through settings.json; an old file without the field loads with none
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.meta_defaults, s.meta_defaults);
        assert!(serde_json::from_str::<Settings>("{}").unwrap().meta_defaults.is_empty());
        // empty fields clear the defaults
        s.set_meta_defaults(ProjectMeta { creator: Some("   ".into()), ..Default::default() });
        assert!(s.meta_defaults.is_empty());
    }
}
