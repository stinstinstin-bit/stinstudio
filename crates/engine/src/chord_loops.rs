//! The chord loops of a song: most songs cycle one progression for a verse, another for the
//! chorus. Finding it saves reading 96 bars of chords to copy out four, and voting over every
//! repetition corrects the bars the chord model got wrong.
//!
//! The detected chords are sampled on a half-beat grid of the song's bars. A period of P bars
//! (1, 2, 3, 4, 6 or 8) holds wherever bar k sounds like bar k + P (one wrong bar is bridged
//! by comparing two periods apart). Each stretch where a period holds for at least two full
//! repetitions is a candidate; its loop is the most common chord on every cell over all the
//! repetitions. The shortest period that explains a stretch wins (four bars of Am F C G also
//! repeat every eight), unless a longer one fits clearly better (an eight-bar progression whose
//! second half differs in one chord). Stretches that play the same loop are one loop with
//! several spans (the verse coming back after the chorus).

use serde::Serialize;

use crate::chords::{chord_name, class, ChordSegment, NO_CHORD, QUALITIES};

/// The periods tried, in bars.
const PERIODS: [usize; 6] = [1, 2, 3, 4, 6, 8];
/// Grid cells per beat.
const CELLS_PER_BEAT: f64 = 2.0;
/// Two bars "sound alike" at this share of their chord cells equal.
const BAR_MATCH: f32 = 0.75;
/// A longer period replaces a shorter one that divides it only when it agrees this much better.
const LONGER_MARGIN: f32 = 0.05;
/// Two stretches play the same loop at this share of its cells equal (one misheard bar in four
/// still matches; a different progression rarely does).
const SAME_LOOP: f32 = 0.75;
/// Loops reported at most.
const MAX_LOOPS: usize = 4;

/// A repeating chord progression of an audio clip.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordLoop {
    /// Project beat where its first full repetition starts (a bar line).
    pub start: f64,
    /// Length in beats (whole bars).
    pub len: f64,
    pub bars: u32,
    /// The loop's chords, in beats from its start (`0..len`): on every cell the chord heard most
    /// often over the repetitions. `confidence` is the share of repetitions that agree.
    pub chords: Vec<ChordSegment>,
    /// Where the loop plays, project beats `[from, to)`, in song order.
    pub spans: Vec<[f64; 2]>,
    /// Full repetitions over all spans.
    pub repeats: u32,
    /// 0..1: share of the heard cells that agree with the loop.
    pub agreement: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Names loops in display order by total coverage across all their occurrences.
pub fn name_loops(loops: &mut [ChordLoop], sections: &[crate::structure::Section]) {
    let mut counts = std::collections::BTreeMap::new();
    for chord_loop in loops {
        let duration: f64 = chord_loop.spans.iter().map(|[a, b]| b - a).sum();
        let mut coverage = std::collections::BTreeMap::<_, f64>::new();
        for section in sections {
            let overlap: f64 = chord_loop.spans.iter().map(|[a, b]| (b.min(section.end) - a.max(section.start)).max(0.0)).sum();
            *coverage.entry(section.label).or_default() += overlap;
        }
        let mut winners = coverage.into_iter().filter(|(_, span)| duration > 0.0 && *span >= 0.6 * duration);
        chord_loop.name = match (winners.next(), winners.next()) {
            (Some((label, _)), None) => {
                let count = counts.entry(label).or_insert(0);
                *count += 1;
                let title = label.title();
                Some(if *count == 1 { title.to_owned() } else { format!("{title} {count}") })
            }
            _ => None,
        };
    }
}

/// One bar of the grid: where it starts and how long it is (beats), and its cells (a chord
/// class or [`NO_CHORD`]).
struct Bar {
    start: f64,
    len: f64,
    cells: Vec<usize>,
    /// The cell before the bar (the previous bar's last) and the one after it (the next bar's
    /// first), for changes heard a little early or late.
    edges: (usize, usize),
}

struct Candidate {
    period: usize,
    /// Bars `[from, to)` of the stretch.
    from: usize,
    to: usize,
    /// The bar the loop starts on (a full repetition starts here).
    phase: usize,
    /// Per bar of the loop, its cells.
    cells: Vec<Vec<usize>>,
    /// Per bar of the loop, per cell, the share of repetitions agreeing.
    support: Vec<Vec<f32>>,
    agreement: f32,
}

impl Candidate {
    fn repeats(&self) -> u32 {
        ((self.to - self.phase) / self.period) as u32
    }
    fn distinct_chords(&self) -> usize {
        let mut seen: Vec<usize> = self.cells.iter().flatten().map(|&c| family(c)).filter(|&c| c != NO_CHORD).collect();
        seen.sort_unstable();
        seen.dedup();
        seen.len()
    }
}

/// The chord loops in `segments` (project beats), on the whole bars `bars` (`(start, len)` in
/// beats, consecutive, in song order; the first is song bar `first_bar`, 0-based). `cut`: the clip starts inside its audio (not where the
/// recording begins), so a loop running from the clip's start is started on the song's bar grid
/// instead. `flats` spells the names. `tonic`: the key's root, which a loop is started on when
/// one of its bars starts with it. Longest-playing first.
pub fn find_loops(
    segments: &[ChordSegment],
    bars: &[(f64, f64)],
    first_bar: usize,
    cut: bool,
    flats: bool,
    tonic: Option<u8>,
) -> Vec<ChordLoop> {
    // bars a little long or short (a drifting tempo, a fitted grid) have the cells of the usual bar
    let usual = {
        let mut lens: Vec<f64> = bars.iter().map(|b| b.1.round()).collect();
        lens.sort_by(f64::total_cmp);
        lens.get(lens.len() / 2).copied().unwrap_or(4.0)
    };
    let beats = |len: f64| if (len - usual).abs() <= 0.6 { usual } else { len.round().max(1.0) };
    let mut grid: Vec<Bar> = bars.iter().map(|&(start, len)| sample_bar(segments, start, len, beats(len))).collect();
    for i in 0..grid.len() {
        let before = if i > 0 { grid[i - 1].cells.last().copied() } else { None };
        let after = grid.get(i + 1).and_then(|b| b.cells.first().copied());
        grid[i].edges = (before.unwrap_or(NO_CHORD), after.unwrap_or(NO_CHORD));
    }
    let n = grid.len();
    let mut cands: Vec<Candidate> = vec![];
    for &p in &PERIODS {
        if 2 * p > n {
            break;
        }
        // bar k repeats one period later, or one of the two is a lone misheard bar: it matches
        // neither neighbour a period away while those agree with each other
        let m = |a: usize, b: usize| a < n && b < n && bar_match(&grid[a], &grid[b]) >= BAR_MATCH;
        let misheard: Vec<bool> = (0..n)
            .map(|j| {
                let fits = (j >= p && m(j - p, j)) || m(j, j + p);
                let around =
                    (j >= p && m(j - p, j + p)) || (j < p && m(j + p, j + 2 * p)) || (j >= 2 * p && j + p >= n && m(j - 2 * p, j - p));
                !fits && around
            })
            .collect();
        let lone = |j: usize| misheard[j] && !(j > 0 && misheard[j - 1]) && !(j + 1 < n && misheard[j + 1]);
        let good: Vec<bool> = (0..n - p).map(|k| m(k, k + p) || lone(k) || lone(k + p)).collect();
        let mut k = 0;
        while k < good.len() {
            if !good[k] {
                k += 1;
                continue;
            }
            let from = k;
            while k < good.len() && good[k] {
                k += 1;
            }
            let to = k + p;
            if to - from < 2 * p {
                continue;
            }
            // the loop starts where the song entered it; a clip cut mid-loop starts on the song's grid
            let phase =
                if from == 0 && cut { (0..p).map(|o| from + o).find(|&b| (first_bar + b).is_multiple_of(p)).unwrap_or(from) } else { from };
            if to - phase < 2 * p {
                continue;
            }
            if let Some(c) = consensus(&grid, p, from, to, phase) {
                if c.distinct_chords() >= 2 {
                    cands.push(c);
                }
            }
        }
    }
    // a longer period that only repeats a shorter one (or fits barely better) gives way to it
    let keep: Vec<bool> = (0..cands.len())
        .map(|i| {
            let x = &cands[i];
            !cands.iter().any(|y| {
                y.period < x.period
                    && x.period.is_multiple_of(y.period)
                    && overlap(x, y) * 2 >= x.to - x.from
                    && (tiles(x, y) || x.agreement < y.agreement + LONGER_MARGIN)
            })
        })
        .collect();
    let mut cands: Vec<Candidate> = cands.into_iter().zip(keep).filter(|(_, k)| *k).map(|(c, _)| c).collect();
    cands.sort_by(|a, b| {
        let score = |c: &Candidate| (c.to - c.from) as f32 * c.agreement;
        score(b).total_cmp(&score(a)).then(a.period.cmp(&b.period)).then(a.from.cmp(&b.from))
    });
    // greedy: a stretch mostly covered by a better loop is that loop
    let mut chosen: Vec<Candidate> = vec![];
    for c in cands {
        if chosen.iter().all(|y| overlap(&c, y) * 2 < c.to - c.from) {
            chosen.push(c);
        }
    }
    // the same loop in several stretches is one loop, voted over all of them, starting where it first plays
    // the clearest stretches first, so a noisy one is compared with the best heard ones
    chosen.sort_by(|a, b| b.agreement.total_cmp(&a.agreement).then(a.from.cmp(&b.from)));
    let mut groups: Vec<Vec<(Candidate, usize)>> = vec![];
    for c in chosen {
        // a stretch plays a group's loop when it matches any stretch of it (each heard with its own
        // errors); its rotation is then taken through that stretch's
        let found = groups.iter().enumerate().find_map(|(i, g)| {
            g.iter()
                .filter(|(m, _)| m.period == c.period)
                .find_map(|(m, rm)| same_loop(&m.cells, &c.cells).map(|r| (i, (rm + r) % c.period)))
        });
        match found {
            Some((i, r)) => groups[i].push((c, r)),
            None => groups.push(vec![(c, 0)]),
        }
    }
    // each loop starts where the song first plays it: its earliest stretch, the others turned to it
    for g in &mut groups {
        g.sort_by_key(|(c, _)| c.from);
        let (p, r0) = (g[0].0.period, g[0].1);
        for m in g.iter_mut() {
            m.1 = (m.1 + p - r0) % p;
        }
    }
    let mut out: Vec<ChordLoop> = groups
        .into_iter()
        .filter_map(|g| {
            let p = g[0].0.period;
            let members: Vec<(usize, usize, usize, usize)> = g.iter().map(|(c, r)| (c.from, c.to, c.phase, *r)).collect();
            let mut joint = vote(&grid, p, &members)?;
            // anticipations first: a chord played early can hide the bar that opens on the tonic
            settle_bar_lines(&mut joint.cells);
            let turn = start_on_tonic(&mut joint, tonic);
            let spans: Vec<(usize, usize)> = g.iter().map(|(c, _)| (c.from, c.to)).collect();
            // full repetitions from where the (turned) loop starts in each stretch
            let repeats = g
                .iter()
                .map(|(c, r)| if turn == 0 { c.repeats() } else { ((c.to - c.phase).saturating_sub((turn + r) % p) / p) as u32 })
                .sum();
            Some(to_loop(&grid, &joint, &spans, repeats, flats))
        })
        .collect();
    out.sort_by(|a, b| {
        let cover = |l: &ChordLoop| l.spans.iter().map(|s| s[1] - s[0]).sum::<f64>();
        cover(b).total_cmp(&cover(a)).then(a.start.total_cmp(&b.start))
    });
    out.truncate(MAX_LOOPS);
    out
}

/// Bar `start..start + len` sampled on the cells of a bar of `beats` beats.
/// The bars of `bars` (equal, consecutive) moved onto the song's chord changes. A song not
/// recorded to the project's grid has its bar lines anywhere in the project's bars, and a
/// played tempo drifts off any fixed grid; chords mostly change on a bar line, so the bar lines
/// are put where the chords change, one bar apart give or take half a beat (a dynamic programme
/// over half-beat positions). Bars of unequal length (a signature change) are returned as given.
pub fn fit_bars(segments: &[ChordSegment], bars: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let (Some(&(from, len)), Some(&(last, last_len))) = (bars.first(), bars.last()) else {
        return bars.to_vec();
    };
    if bars.iter().any(|b| (b.1 - len).abs() > 1e-6) {
        return bars.to_vec();
    }
    let step = 1.0 / CELLS_PER_BEAT;
    let nominal = (len * CELLS_PER_BEAT).round() as usize;
    let count = ((last + last_len - from) / step).floor() as usize + 1;
    if nominal < 2 || count < 2 * nominal {
        return bars.to_vec();
    }
    // where the chord changes, and how close each half-beat position is to a change
    let changes: Vec<f64> = segments
        .windows(2)
        .filter(|w| class(w[0].root, w[0].quality) != class(w[1].root, w[1].quality) || w[1].start - w[0].end > step)
        .map(|w| w[1].start)
        .chain(segments.first().map(|s| s.start))
        // the last chord ends on a bar line too: the song's end is not lost to a bar left open
        .chain(segments.last().map(|s| s.end))
        .collect();
    let pull: Vec<f32> = (0..count)
        .map(|k| {
            let x = from + k as f64 * step;
            changes.iter().map(|&c| (1.0 - (c - x).abs() / step).max(0.0) as f32).fold(0.0, f32::max)
        })
        .collect();
    const OFF_BAR: f32 = 0.75;
    let mut best = vec![f32::NEG_INFINITY; count];
    let mut prev = vec![usize::MAX; count];
    for k in 0..count {
        if k < nominal {
            best[k] = pull[k];
        }
        for l in [nominal - 1, nominal, nominal + 1] {
            if k >= l && best[k - l].is_finite() {
                let v = best[k - l] + pull[k] - if l == nominal { 0.0 } else { OFF_BAR };
                if v > best[k] {
                    best[k] = v;
                    prev[k] = k - l;
                }
            }
        }
    }
    let Some(mut k) =
        (count.saturating_sub(nominal + 1)..count).filter(|&k| best[k].is_finite()).max_by(|&a, &b| best[a].total_cmp(&best[b]))
    else {
        return bars.to_vec();
    };
    let mut lines = vec![k];
    while prev[k] != usize::MAX {
        k = prev[k];
        lines.push(k);
    }
    lines.reverse();
    lines.windows(2).map(|w| (from + w[0] as f64 * step, (w[1] - w[0]) as f64 * step)).collect()
}

fn sample_bar(segments: &[ChordSegment], start: f64, len: f64, beats: f64) -> Bar {
    let count = ((beats * CELLS_PER_BEAT) as usize).max(1);
    let w = len / count as f64;
    let cells = (0..count)
        .map(|i| {
            let mid = start + (i as f64 + 0.5) * w;
            segments.iter().find(|s| s.start <= mid && mid < s.end).map_or(NO_CHORD, |s| class(s.root, s.quality))
        })
        .collect();
    Bar { start, len, cells, edges: (NO_CHORD, NO_CHORD) }
}

/// Whether cell `i` of `a` and `b` is the same chord, allowing a change one cell early or late:
/// strummed changes are anticipated, and chord and downbeat models place a change within half a
/// beat of each other. `a(j)` / `b(j)` give the cell at `j` (`-1` and `len` are the neighbours).
fn cell_same(a: impl Fn(isize) -> usize, b: impl Fn(isize) -> usize, i: isize) -> bool {
    let (a, b) = (|j| family(a(j)), |j| family(b(j)));
    let near = |x: &dyn Fn(isize) -> usize, y: &dyn Fn(isize) -> usize| x(i) == y(i) || x(i) == y(i - 1) || x(i) == y(i + 1);
    a(i) == b(i) || (near(&a, &b) && near(&b, &a) && a(i) != NO_CHORD && b(i) != NO_CHORD)
}

/// A chord class as major or minor (C7 and Cmaj7 are C, Am7 is Am): the seventh a chord model
/// hears comes and goes over the repetitions of one progression.
fn family(cls: usize) -> usize {
    if cls == NO_CHORD {
        cls
    } else {
        class((cls / QUALITIES.len()) as u8, QUALITIES[cls % QUALITIES.len()].simple())
    }
}

/// Cell `j` of a bar, its neighbours just outside it.
fn bar_cell(bar: &Bar) -> impl Fn(isize) -> usize + '_ {
    move |j| match j {
        j if j < 0 => bar.edges.0,
        j if j as usize >= bar.cells.len() => bar.edges.1,
        j => bar.cells[j as usize],
    }
}

/// Share of two bars' heard cells that are the same chord (0 for bars of another length or with
/// no chord at all).
fn bar_match(a: &Bar, b: &Bar) -> f32 {
    if a.cells.len() != b.cells.len() {
        return 0.0;
    }
    let (mut heard, mut same) = (0, 0);
    for (i, (x, y)) in a.cells.iter().zip(&b.cells).enumerate() {
        if *x == NO_CHORD && *y == NO_CHORD {
            continue;
        }
        heard += 1;
        if cell_same(bar_cell(a), bar_cell(b), i as isize) {
            same += 1;
        }
    }
    if heard == 0 {
        0.0
    } else {
        same as f32 / heard as f32
    }
}

/// The loop of period `p` over bars `from..to`, starting on bar `phase` (see [`vote`]).
fn consensus(grid: &[Bar], p: usize, from: usize, to: usize, phase: usize) -> Option<Candidate> {
    vote(grid, p, &[(from, to, phase, 0)])
}

/// The loop of period `p` heard over stretches `(from, to, phase, rot)`: bar `b` of a stretch is
/// place `(b - phase - rot) mod p` of the loop (a stretch that plays it from another bar has its
/// `rot`); per cell, the chord most of those bars play (a tie goes to a chord over silence, then
/// to the first heard). The loop starts on the first stretch's `phase`. None when the bars at
/// one place differ in length (a signature change).
fn vote(grid: &[Bar], p: usize, stretches: &[(usize, usize, usize, usize)]) -> Option<Candidate> {
    let (from, to, phase, _) = *stretches.first()?;
    let mut cells = Vec::with_capacity(p);
    let mut support = Vec::with_capacity(p);
    let (mut agree, mut heard) = (0usize, 0usize);
    for o in 0..p {
        let all: Vec<&Bar> = stretches
            .iter()
            .flat_map(|&(f, t, ph, rot)| (f..t).filter(move |b| (b + 2 * p - ph % p - rot) % p == o))
            .map(|b| &grid[b])
            .collect();
        // a bar read on a missed or extra downbeat has another length: it sits out the vote
        // instead of sinking the loop, unless most of the bars at this place are like it
        let count = grid[phase + o].cells.len();
        let at: Vec<&Bar> = all.iter().copied().filter(|b| b.cells.len() == count).collect();
        if 2 * at.len() <= all.len() {
            return None;
        }
        let mut row = Vec::with_capacity(count);
        let mut sup = Vec::with_capacity(count);
        for i in 0..count {
            // the bars vote for a major or minor chord, then for its most heard spelling (Gm or Gm7)
            let tally = |key: &dyn Fn(usize) -> usize, only: Option<usize>| {
                let mut votes: Vec<(usize, usize)> = vec![];
                for b in &at {
                    let c = b.cells[i];
                    if only.is_some_and(|f| family(c) != f) {
                        continue;
                    }
                    match votes.iter_mut().find(|v| v.0 == key(c)) {
                        Some(v) => v.1 += 1,
                        None => votes.push((key(c), 1)),
                    }
                }
                votes
            };
            let votes = tally(&family, None);
            let best = votes.iter().fold((NO_CHORD, 0usize), |m, v| if v.1 > m.1 || (v.1 == m.1 && m.0 == NO_CHORD) { *v } else { m });
            let spelled = tally(&|c| c, Some(best.0)).into_iter().fold((best.0, 0usize), |m, v| if v.1 > m.1 { v } else { m }).0;
            row.push(spelled);
            sup.push(best.1 as f32 / at.len().max(1) as f32);
            let silent = votes.iter().find(|v| v.0 == NO_CHORD).map_or(0, |v| v.1);
            if best.0 != NO_CHORD {
                agree += best.1;
            }
            heard += at.len() - silent;
        }
        cells.push(row);
        support.push(sup);
    }
    let agreement = if heard == 0 { 0.0 } else { agree as f32 / heard as f32 };
    Some(Candidate { period: p, from, to, phase, cells, support, agreement })
}

/// A loop read from where the song entered it can start on any of its bars (a misheard first bar,
/// a song that comes in on the turnaround); a progression is read from its tonic, so the loop is
/// turned to start on the first bar that starts with the key's root, when it does not already.
/// Returns the bars it was turned by.
fn start_on_tonic(c: &mut Candidate, tonic: Option<u8>) -> usize {
    let Some(tonic) = tonic else { return 0 };
    let opens = |row: &Vec<usize>| row.first().is_some_and(|&cls| cls != NO_CHORD && (cls / QUALITIES.len()) as u8 == tonic);
    if c.cells.first().is_some_and(opens) || c.repeats() < 2 {
        return 0;
    }
    if let Some(k) = c.cells.iter().position(opens) {
        // a full repetition of the turned loop still fits in the first stretch
        if c.phase + k + c.period <= c.to {
            c.cells.rotate_left(k);
            c.support.rotate_left(k);
            c.phase += k;
            return k;
        }
    }
    0
}

/// A chord heard for one cell just before a bar line, where the next bar's chord starts, is that
/// chord played early (a strummed anticipation, or the bar line placed a little late): it is
/// given back to the chord it cut short. The same for one cell just after a bar line.
fn settle_bar_lines(cells: &mut [Vec<usize>]) {
    let p = cells.len();
    for o in 0..p {
        let next_first = cells[(o + 1) % p].first().copied();
        let prev_last = cells[(o + p - 1) % p].last().copied();
        let row = &mut cells[o];
        let n = row.len();
        if n >= 3 && Some(row[n - 1]) == next_first && row[n - 2] != row[n - 1] && row[n - 2] != NO_CHORD {
            row[n - 1] = row[n - 2];
        }
        if n >= 3 && Some(row[0]) == prev_last && row[1] != row[0] && row[1] != NO_CHORD {
            row[0] = row[1];
        }
    }
}

/// Bars both stretches cover.
fn overlap(a: &Candidate, b: &Candidate) -> usize {
    a.to.min(b.to).saturating_sub(a.from.max(b.from))
}

/// Whether the longer loop `x` is the shorter `y` played over and over (90 % of cells).
fn tiles(x: &Candidate, y: &Candidate) -> bool {
    let shift = (x.phase + y.period - y.phase % y.period) % y.period;
    let (mut same, mut all) = (0, 0);
    for (o, row) in x.cells.iter().enumerate() {
        let yrow = &y.cells[(o + shift) % y.period];
        if yrow.len() != row.len() {
            return false;
        }
        for (a, b) in row.iter().zip(yrow) {
            all += 1;
            if a == b {
                same += 1;
            }
        }
    }
    all > 0 && same * 10 >= all * 9
}

/// The bar rotation `r` that makes loop `b` loop `a` (`a[o]` ≈ `b[(o + r) % p]`), if they are
/// the same progression: [`SAME_LOOP`] of the cells agree, a change half a beat off allowed. Two
/// stretches of one progression often differ in a misheard chord, or start on another bar.
fn same_loop(a: &[Vec<usize>], b: &[Vec<usize>]) -> Option<usize> {
    let p = a.len();
    // cell `j` of bar `o` of a loop, the neighbours across its bar lines wrapping around
    let at = |l: &[Vec<usize>], o: usize, j: isize| -> usize {
        let row = &l[o % p];
        if j < 0 {
            *l[(o + p - 1) % p].last().unwrap_or(&NO_CHORD)
        } else if j as usize >= row.len() {
            *l[(o + 1) % p].first().unwrap_or(&NO_CHORD)
        } else {
            row[j as usize]
        }
    };
    let score = |r: usize| -> Option<f32> {
        let (mut same, mut all) = (0, 0);
        for o in 0..p {
            let (x, y) = (&a[o], &b[(o + r) % p]);
            if x.len() != y.len() {
                return None;
            }
            for i in 0..x.len() {
                all += 1;
                if cell_same(|j| at(a, o, j), |j| at(b, o + r, j), i as isize) {
                    same += 1;
                }
            }
        }
        (all > 0).then_some(same as f32 / all.max(1) as f32)
    };
    (0..p).filter_map(|r| Some((r, score(r)?))).filter(|&(_, s)| s >= SAME_LOOP).max_by(|x, y| x.1.total_cmp(&y.1)).map(|(r, _)| r)
}

fn to_loop(grid: &[Bar], c: &Candidate, spans: &[(usize, usize)], repeats: u32, flats: bool) -> ChordLoop {
    let mut chords: Vec<ChordSegment> = vec![];
    let mut at = 0.0;
    for (o, row) in c.cells.iter().enumerate() {
        let len = grid[c.phase + o].len;
        let w = len / row.len() as f64;
        for (i, &cls) in row.iter().enumerate() {
            let (a, b, s) = (at + i as f64 * w, at + (i + 1) as f64 * w, c.support[o][i]);
            match chords.last_mut() {
                Some(last) if cls != NO_CHORD && class(last.root, last.quality) == cls && (last.end - a).abs() < 1e-9 => {
                    let (la, lb) = ((last.end - last.start) as f32, (b - a) as f32);
                    last.confidence = (last.confidence * la + s * lb) / (la + lb);
                    last.end = b;
                }
                _ if cls == NO_CHORD => {}
                _ => {
                    let (root, quality) = ((cls / QUALITIES.len()) as u8, QUALITIES[cls % QUALITIES.len()]);
                    chords.push(ChordSegment { start: a, end: b, root, quality, name: chord_name(root, quality, flats), confidence: s });
                }
            }
        }
        at += len;
    }
    let beat_end = |b: usize| grid[b - 1].start + grid[b - 1].len;
    ChordLoop {
        name: None,
        start: grid[c.phase].start,
        len: at,
        bars: c.period as u32,
        chords,
        spans: spans.iter().map(|&(f, t)| [grid[f].start, beat_end(t)]).collect(),
        repeats,
        agreement: c.agreement,
    }
}

#[cfg(test)]
#[path = "chord_loops_tests.rs"]
mod tests;

#[cfg(test)]
mod structure_name_tests {
    use super::*;
    use crate::structure::{Section, SectionLabel};

    fn loop_at(spans: Vec<[f64; 2]>) -> ChordLoop {
        ChordLoop { start: 0.0, len: 4.0, bars: 1, chords: vec![], spans, repeats: 2, agreement: 1.0, name: None }
    }

    fn section(start: f64, end: f64, label: SectionLabel) -> Section {
        Section { start, end, label, confidence: 1.0 }
    }

    #[test]
    fn sums_disjoint_occurrences_and_numbers_shared_labels() {
        let mut loops = [loop_at(vec![[0.0, 5.0], [20.0, 25.0]]), loop_at(vec![[30.0, 40.0]])];
        let sections =
            [section(0.0, 3.0, SectionLabel::Verse), section(22.0, 25.0, SectionLabel::Verse), section(30.0, 40.0, SectionLabel::Verse)];
        name_loops(&mut loops, &sections);
        assert_eq!(loops.map(|l| l.name), [Some("Verse".into()), Some("Verse 2".into())]);
    }

    #[test]
    fn tied_or_missing_coverage_has_no_name() {
        let mut loops = [loop_at(vec![[0.0, 10.0]])];
        name_loops(&mut loops, &[section(0.0, 5.0, SectionLabel::Verse), section(5.0, 10.0, SectionLabel::Chorus)]);
        assert_eq!(loops[0].name, None);
        name_loops(&mut loops, &[section(0.0, 8.0, SectionLabel::Verse), section(0.0, 8.0, SectionLabel::Chorus)]);
        assert_eq!(loops[0].name, None);
        name_loops(&mut loops, &[section(0.0, 10.0, SectionLabel::Chorus)]);
        assert_eq!(loops[0].name.as_deref(), Some("Chorus"));
        name_loops(&mut loops, &[]);
        assert_eq!(loops[0].name, None);
    }
}
