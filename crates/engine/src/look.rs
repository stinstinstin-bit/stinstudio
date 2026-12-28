//! The colors of a song: one family for the whole look (`ui/src/lib/color.ts`). A song saved before it is
//! brought into it once, when it is opened; a color someone picks afterwards stays.

pub const DRUMS: &str = "#e0a3da";
pub const BASS: &str = "#c4a9ee";
pub const MELODIC: &str = "#ffc2de";
pub const VOCALS: &str = "#ff8fc4";
pub const FX: &str = "#cfc4cc";
/// The color menu's swatches (`SWATCHES` there).
const SWATCHES: [&str; 14] =
    ["#ff5fa8", VOCALS, "#ffb0d4", MELODIC, "#ffd3e6", "#f3a8d0", "#eba9cf", DRUMS, "#d7b8f0", BASS, "#b9a0ea", FX, "#a79ea6", "#eee8ec"];

/// `hex` as one of the look's families, by its hue: oranges and yellows (drums) to orchid, blues and purples
/// to lilac, greens and teals to blush, reds and pinks to pink, grays to gray.
pub fn color(hex: &str) -> &str {
    let Some(n) = hex.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()) else { return MELODIC };
    if SWATCHES.iter().any(|s| s.eq_ignore_ascii_case(hex)) {
        return hex;
    }
    let (r, g, b) = ((n >> 16) as i32, (n >> 8 & 255) as i32, (n & 255) as i32);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    if d < 32 {
        return FX;
    }
    let q = |a: i32, b: i32| f64::from(a - b) / f64::from(d);
    let h = 60.0
        * if max == r {
            q(g, b).rem_euclid(6.0)
        } else if max == g {
            q(b, r) + 2.0
        } else {
            q(r, g) + 4.0
        };
    match h {
        h if !(15.0..320.0).contains(&h) => VOCALS,
        h if h < 75.0 => DRUMS,
        h if h < 190.0 => MELODIC,
        h if h < 285.0 => BASS,
        _ => DRUMS,
    }
}

impl crate::model::Project {
    /// Every color of an older song into the look, once.
    pub(crate) fn match_look(&mut self) {
        if self.stin.look > 0 {
            return;
        }
        self.stin.look = 1;
        let fix = |c: &mut String| {
            let now = color(c);
            if now != c.as_str() {
                *c = now.to_owned();
            }
        };
        self.tracks.iter_mut().for_each(|x| fix(&mut x.color));
        self.inserts.iter_mut().for_each(|x| fix(&mut x.color));
        self.channels.iter_mut().for_each(|x| fix(&mut x.color));
        self.patterns.iter_mut().for_each(|x| fix(&mut x.color));
        self.sources.iter_mut().for_each(|x| fix(&mut x.color));
        self.automations.iter_mut().for_each(|x| fix(&mut x.color));
        self.stin.session.scenes.iter_mut().for_each(|x| fix(&mut x.color));
        self.markers.iter_mut().filter_map(|x| x.color.as_mut()).for_each(fix);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_song_opens_in_the_look_and_a_later_choice_stays() {
        for (old, now) in
            [("#e0a44a", DRUMS), ("#4f8ef7", BASS), ("#47b8a8", MELODIC), ("#5fbf8a", MELODIC), ("#d9678f", VOCALS), ("#8b93a1", FX)]
        {
            assert_eq!(color(old), now, "{old}");
        }
        let mut p = crate::model::Project::sketch();
        p.stin.look = 0;
        p.tracks[0].color = "#E0A44A".into();
        p.migrate();
        assert_eq!((p.tracks[0].color.as_str(), p.stin.look), (DRUMS, 1));
        p.tracks[0].color = "#00ff00".into();
        p.migrate();
        assert_eq!(p.tracks[0].color, "#00ff00");
    }
}
