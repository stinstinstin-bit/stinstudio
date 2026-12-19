//! Coach, Learn and Ask: plain, rule-based help from what the analysis measured. No network
//! and no model: each tip is a rule over the song analysis, the sections, the DJ report and the
//! energy notes, written short and about the number it measured; Ask matches a question
//! against a small built-in guide and answers with the song's own numbers where it can.

use serde::Serialize;

use super::blueprint::EnergyNote;
use super::dj::DjReport;
use super::sections::{Section, SectionKind};
use super::song::SongAnalysis;

/// How much Coach says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Only problems.
    Quiet,
    /// Problems and the facts that matter.
    Normal,
    /// Everything, with why.
    Teach,
}

impl Level {
    pub fn parse(s: &str) -> Level {
        match s {
            "quiet" => Level::Quiet,
            "teach" => Level::Teach,
            _ => Level::Normal,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tip {
    pub id: &'static str,
    /// A problem to fix (else a fact or a lesson).
    pub problem: bool,
    pub bar: Option<u32>,
    pub text: String,
    /// Why it matters (shown at the Teach level).
    pub why: &'static str,
}

/// Club loudness for house: integrated loudness a mastered club track usually sits in.
pub const CLUB_LUFS: (f32, f32) = (-10.0, -6.0);

/// Every tip for the song, filtered to `level`.
pub fn tips(a: &SongAnalysis, sections: &[Section], dj: &DjReport, energy: &[EnergyNote], level: Level) -> Vec<Tip> {
    let mut out = vec![];
    let tip = |id, problem, bar, text: String, why| Tip { id, problem, bar, text, why };
    for n in energy {
        let why = match n.kind {
            "flat" => "Dancers feel change more than level: something should come in or go out every 8 or 16 bars.",
            "dropBelowBuild" => "The drop is the payoff; if the build is bigger, the drop feels like a step down.",
            "breakTooLong" => "A break is a breather; past 32 bars the floor loses the groove.",
            _ => "The blueprint is the shape a club track usually takes; far from it, the arc may not land.",
        };
        out.push(tip("energy", true, Some(n.bar), n.text.clone(), why));
    }
    for c in dj.checks.iter().filter(|c| !c.ok) {
        out.push(tip(
            "dj",
            true,
            c.bar,
            c.text.clone(),
            "DJs mix on 8-bar phrases with drums alone at both ends; a track that breaks this is hard to play.",
        ));
    }
    let l = &a.loudness;
    if l.integrated > -200.0 {
        if l.integrated > CLUB_LUFS.1 + 0.5 {
            out.push(tip(
                "loud",
                true,
                None,
                format!("The mix is very loud ({:.1} LUFS). Above about −6 the kick loses its punch; ease the limiter.", l.integrated),
                "Loudness past the club range is bought with transients: the drop gets louder but hits softer.",
            ));
        } else if l.integrated < CLUB_LUFS.0 - 4.0 {
            out.push(tip(
                "quiet",
                false,
                None,
                format!("The mix sits at {:.1} LUFS: fine while mixing; master to about −8 to −6 for club play.", l.integrated),
                "A quiet track next to a mastered one sounds weaker to a DJ, who then turns it up and adds noise.",
            ));
        }
        if l.true_peak > -0.3 {
            out.push(tip(
                "peak",
                true,
                None,
                format!("True peaks reach {:.1} dBTP: set the limiter's ceiling to −1 so it does not clip after conversion.", l.true_peak),
                "Between samples a waveform can peak above 0 dBFS; players and DJ gear then clip.",
            ));
        }
    }
    let t = &a.tonal;
    if t[2] > t[1] + 3.0 && t[2] > -60.0 {
        out.push(tip(
            "mud",
            true,
            None,
            format!("Low mids (120–250 Hz) sit {:.1} dB above the bass band: likely mud. Cut pads and chords there first.", t[2] - t[1]),
            "Kick body, bass harmonics and pads all meet at 120–250 Hz; too much there blurs the low end.",
        ));
    }
    if t[7] < t[4] - 24.0 && t[4] > -60.0 {
        out.push(tip(
            "dull",
            false,
            None,
            format!("Little above 4 kHz ({:.0} dB under the mids): the top may sound dull. Check hats and air.", t[4] - t[7]),
            "Hats, shakers and air carry the groove's speed; without them a mix feels slow.",
        ));
    }
    let n = a.bars.len();
    let bpm = a.grid.bpm.max(1.0);
    let mins = a.duration / 60.0;
    if !sections.iter().any(|s| s.kind == SectionKind::Break) && n >= 48 {
        out.push(tip(
            "noBreak",
            true,
            None,
            "No break: give the floor 16 bars without the kick before the next drop.".into(),
            "Tension needs release: a break makes the following drop feel bigger.",
        ));
    }
    if !sections.iter().any(|s| s.kind == SectionKind::Drop) && n >= 32 {
        out.push(tip(
            "noDrop",
            false,
            None,
            "No section reads as a drop yet: mark one (or let the Blueprint lay one out) so Build and the DJ checks know where it is."
                .into(),
            "Build aims its risers at the Drop markers; Compass checks the energy against them.",
        ));
    }
    if level >= Level::Normal {
        out.push(tip(
            "length",
            false,
            None,
            format!("{n} bars at {bpm:.0} BPM, {}:{:02}.", mins.floor() as u32, ((mins.fract()) * 60.0).round() as u32 % 60),
            "Club mixes usually run 6 to 7 minutes; radio edits about 3.",
        ));
        if let Some(code) = &dj.key_code {
            out.push(tip(
                "key",
                false,
                None,
                format!("Key code {code}: mixes cleanly into the codes next to it on the wheel."),
                "Neighbouring codes share six of seven notes.",
            ));
        }
    }
    if mins > 0.5 && mins < 4.5 && n >= 32 && level >= Level::Normal {
        out.push(tip(
            "short",
            false,
            None,
            format!("{:.1} minutes: short for a club mix. The House club mix blueprint runs 224 bars (about 7 minutes at 124 BPM).", mins),
            "A DJ needs time to mix in and out; a short track leaves little in the middle.",
        ));
    }
    out.retain(|x| level != Level::Quiet || x.problem);
    out
}

/// A lesson: steps on the real editors, each with what to check.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: &'static str,
    pub name: &'static str,
    /// The existing guided start this lesson runs, if any (`ui/src/state/guide.ts`).
    pub guide: Option<&'static str>,
    pub steps: &'static [&'static str],
}

pub const LESSONS: &[Lesson] = &[
    Lesson {
        id: "first-house-beat",
        name: "Your first house beat",
        guide: None,
        steps: &[
            "Open Pulse on a new drum channel and pick a house kit.",
            "Kick on every beat (four to the floor), clap on 2 and 4.",
            "Closed hat on the off-beats (the 'and' of each beat).",
            "Loop 4 bars and set the tempo to 124.",
        ],
    },
    Lesson {
        id: "offbeat-bass",
        name: "Off-beat bass",
        guide: None,
        steps: &[
            "Add Vertex and pick a bass preset.",
            "Write one short note on each off-beat, the root of the chord.",
            "Sidechain it to the kick with Contour so they never overlap.",
            "Check in Lens that the kick and bass push together.",
        ],
    },
    Lesson {
        id: "arrange-club-mix",
        name: "Arrange a club mix",
        guide: None,
        steps: &[
            "Open Compass, Blueprint, and pick House club mix.",
            "Press Lay out as markers: the sections appear on the Playlist.",
            "Copy your loop across; take the bass out of the intro's first 16 bars and the break.",
            "Analyse song and read the Energy line: the drops should be the peaks.",
            "Run the DJ checks and fix what they flag.",
        ],
    },
    Lesson {
        id: "first-mixdown",
        name: "First mixdown",
        guide: None,
        steps: &[
            "Set the kick's level first, then the bass under it.",
            "Bring the chords and leads up until they sit just under the drums.",
            "Cut the low mids of pads with Carve.",
            "Compare with a reference in Compass Reference.",
        ],
    },
    Lesson { id: "trap", name: "Trap (guided start)", guide: Some("trap"), steps: &["Runs the existing guided start."] },
    Lesson { id: "lofi", name: "Lo-fi (guided start)", guide: Some("lofi"), steps: &["Runs the existing guided start."] },
];

/// One entry of Ask's built-in guide.
struct Entry {
    words: &'static [&'static str],
    answer: &'static str,
    mode: Option<&'static str>,
}

const GUIDE: &[Entry] = &[
    Entry {
        words: &["intro", "dj", "mix in", "beat only", "long intro"],
        answer: "Start with 16 or 32 bars of drums alone (no bass, no chords) so a DJ can mix in over the outgoing track. The DJ mode checks it.",
        mode: Some("dj"),
    },
    Entry {
        words: &["outro", "mix out", "ending", "end"],
        answer: "End with 16 or 32 bars of drums alone, mirroring the intro, so the next track can come in on the phrase.",
        mode: Some("dj"),
    },
    Entry {
        words: &["phrase", "8 bar", "16 bar", "32 bar", "grid", "bars"],
        answer: "Change something every 8 bars and start sections on 8-bar lines (bar 1, 9, 17…). DJs count phrases to line tracks up.",
        mode: Some("dj"),
    },
    Entry {
        words: &["arrange", "arrangement", "structure", "sections", "layout", "loop"],
        answer: "Pick a Blueprint (House club mix is a safe start), lay it out as markers, then copy your loop into each section and take parts out where the energy should drop.",
        mode: Some("blueprint"),
    },
    Entry {
        words: &["build", "riser", "buildup", "snare roll", "tension"],
        answer: "A build is usually 8 bars before the drop. Place Build from Transitions: its length ends exactly on the drop marker.",
        mode: Some("transitions"),
    },
    Entry {
        words: &["drop", "payoff", "hit harder", "weak drop"],
        answer: "The drop should be the highest point of the energy line. If the build is bigger, pull the riser down, add a gap before the one, or bring kick and bass in harder.",
        mode: Some("energy"),
    },
    Entry {
        words: &["break", "breakdown", "breather"],
        answer: "A break of 16 or 32 bars without the kick gives the floor a breather and makes the next drop land. Longer than 32 and the groove is lost.",
        mode: Some("energy"),
    },
    Entry {
        words: &["energy", "flat", "boring", "repetitive"],
        answer: "Energy is loudness, low end, busyness, brightness and layers together. If the line stays flat for 32 bars, add or remove a part, a fill or a filter move.",
        mode: Some("energy"),
    },
    Entry {
        words: &["loud", "loudness", "lufs", "master", "limiter"],
        answer: "Club masters usually sit around −8 to −6 LUFS with peaks at −1 dBTP. Lens measures it; the Coach tells you when you are outside that.",
        mode: Some("coach"),
    },
    Entry {
        words: &["key", "camelot", "harmonic", "mixing in key"],
        answer: "The key code (like 8A) tells DJs which tracks mix in key: the same code, one step round the wheel, or A↔B with the same number.",
        mode: Some("dj"),
    },
    Entry {
        words: &["reference", "compare", "sound like", "recreate"],
        answer: "Load a reference in Reference to see its sections and energy on your bars and how its loudness and tone differ; Recreate lays its layout out for you.",
        mode: Some("reference"),
    },
    Entry {
        words: &["mud", "muddy", "low mids", "boomy"],
        answer: "Mud lives at 120–250 Hz. Cut pads and chords there first, then the bass's upper harmonics; keep the kick's body.",
        mode: Some("coach"),
    },
];

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub text: String,
    /// The Compass mode that shows more.
    pub mode: Option<&'static str>,
    /// Plain-word lines about this song, when the question is about something measured.
    pub about_song: Vec<String>,
}

/// Answers from the built-in guide (best keyword match), with the song's own numbers.
pub fn ask(q: &str, a: Option<&SongAnalysis>, dj: Option<&DjReport>) -> Answer {
    let ql = q.to_lowercase();
    let best = GUIDE
        .iter()
        .map(|e| (e.words.iter().filter(|w| ql.contains(*w)).map(|w| w.len()).sum::<usize>(), e))
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, _)| *s)
        .map(|(_, e)| e);
    let Some(e) = best else {
        return Answer {
            text: "I can answer questions about arranging, energy, builds and drops, DJ intros and outros, phrasing, keys, loudness and references. Try \"how long should my intro be?\"".into(),
            mode: None,
            about_song: vec![],
        };
    };
    let mut about = vec![];
    if let (Some(d), Some(m)) = (dj, e.mode) {
        if m == "dj" {
            about.extend(d.checks.iter().filter(|c| matches!(c.id, "intro" | "outro" | "phrase" | "key")).map(|c| c.text.clone()));
        }
    }
    if let Some(an) = a {
        if ql.contains("lufs") || ql.contains("loud") {
            about.push(format!("Your mix: {:.1} LUFS, true peak {:.1} dBTP.", an.loudness.integrated, an.loudness.true_peak));
        }
    }
    Answer { text: e.answer.into(), mode: e.mode, about_song: about }
}
