//! A [`Survey`] as text for a mapmaker to read: a summary of what each base mines, how far
//! apart the start locations are, income and gas by worker count, then each base's patches.

use std::fmt::Write as _;

use crate::field::Race;
use crate::mining::{PatchRate, PatchRates};
use crate::setup::PathSpeed;
use crate::survey::{BaseSurvey, RaceSurvey, Survey};

/// How much slower than the base's median patch a patch's plain trip may be before it is marked.
const SLOW: f64 = 1.10;

/// Columns of text, aligned: the first `left` columns to the left, the rest to the right but
/// for a note.
struct Table {
    /// Titles over runs of columns: the title and how many columns it spans.
    groups: Vec<(String, usize)>,
    header: Vec<String>,
    left: usize,
    /// Whether the last column is a note of free text, aligned to the left.
    note: bool,
    rows: Vec<Vec<String>>,
}

fn width(s: &str) -> usize {
    s.chars().count()
}

impl Table {
    fn new(left: usize, header: &[&str]) -> Self {
        Self {
            groups: Vec::new(),
            header: header.iter().map(|&h| h.to_owned()).collect(),
            left,
            note: false,
            rows: Vec::new(),
        }
    }

    fn lines(&self) -> Vec<String> {
        let columns = self.header.len();
        let mut widths: Vec<usize> = (0..columns)
            .map(|c| {
                self.rows
                    .iter()
                    .filter_map(|r| r.get(c))
                    .chain(self.header.get(c))
                    .map(|s| width(s))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        // A group's title is never wider than the columns it stands over: the last one grows.
        let mut at = 0;
        for (title, span) in &self.groups {
            let have: usize = widths[at..at + span].iter().sum::<usize>() + 2 * (span - 1);
            at += span;
            widths[at - 1] += width(title).saturating_sub(have);
        }
        let line = |cells: &[String]| {
            let mut out = String::new();
            for (c, w) in widths.iter().enumerate() {
                let cell = cells.get(c).map_or("", String::as_str);
                let pad = " ".repeat(w - width(cell));
                if c > 0 {
                    out.push_str("  ");
                }
                if c < self.left || (self.note && c + 1 == widths.len()) {
                    out.push_str(cell);
                    out.push_str(&pad);
                } else {
                    out.push_str(&pad);
                    out.push_str(cell);
                }
            }
            out.trim_end().to_owned()
        };
        let mut lines = Vec::new();
        if !self.groups.is_empty() {
            let mut cells = Vec::new();
            let mut at = 0;
            for (title, span) in &self.groups {
                let have: usize = widths[at..at + span].iter().sum::<usize>() + 2 * (span - 1);
                at += span;
                cells.push(format!("{title:<have$}"));
            }
            lines.push(cells.join("  ").trim_end().to_owned());
        }
        lines.push(line(&self.header));
        lines.extend(self.rows.iter().map(|r| line(r)));
        lines
    }
}

/// The percent by which `to` exceeds `from`.
fn percent(from: f64, to: f64) -> f64 {
    (to / from - 1.0) * 100.0
}

fn gain(from: f64, to: f64) -> String {
    format!("{:+.1}%", percent(from, to))
}

/// A race's minerals a minute at one base with one worker a patch, summed over its patches.
#[derive(Clone, Copy)]
struct Sums {
    plain: f64,
    setup: Option<f64>,
    return_cargo: Option<f64>,
    both: Option<f64>,
}

impl Sums {
    /// The sums over a race's patches; `None` if a patch was not measured.
    fn of(race: &RaceSurvey) -> Option<Self> {
        if race.patches.is_empty() || race.patches.iter().any(Option::is_none) {
            return None;
        }
        let all = |pick: fn(&PatchRates) -> Option<PatchRate>| -> Option<f64> {
            race.patches
                .iter()
                .flatten()
                .map(|p| pick(p).map(|r| r.per_minute))
                .sum()
        };
        Some(Self {
            plain: all(|p| Some(p.plain))?,
            setup: all(|p| p.setup.as_ref().map(|s| s.rate)),
            return_cargo: all(|p| p.return_cargo),
            both: all(|p| p.both),
        })
    }

    /// The most any measurement found.
    fn best(&self) -> f64 {
        [self.setup, self.return_cargo, self.both]
            .into_iter()
            .flatten()
            .fold(self.plain, f64::max)
    }
}

/// The races in the survey, in the order they first appear.
fn races(survey: &Survey) -> Vec<Race> {
    let mut out = Vec::new();
    for r in survey.bases.iter().flat_map(|b| &b.races) {
        if !out.contains(&r.race) {
            out.push(r.race);
        }
    }
    out
}

fn race_of(base: &BaseSurvey, race: Race) -> Option<&RaceSurvey> {
    base.races.iter().find(|r| r.race == race)
}

fn summary(survey: &Survey, races: &[Race], out: &mut Vec<String>) {
    let measured = |pick: fn(&Sums) -> Option<f64>| {
        survey
            .bases
            .iter()
            .flat_map(|b| &b.races)
            .any(|r| Sums::of(r).is_some_and(|s| pick(&s).is_some()))
    };
    let (has_return, has_both) = (measured(|s| s.return_cargo), measured(|s| s.both));
    let has_setup = measured(|s| s.setup);
    let has_gain = has_return || has_setup;
    let mut header = vec!["#", "Base"];
    let mut table = Table::new(2, &[]);
    for race in races {
        let mut span = 1;
        header.push("plain");
        if has_setup {
            header.push("setup");
            span += 1;
        }
        if has_return {
            header.push("return");
            span += 1;
        }
        if has_both {
            header.push("both");
            span += 1;
        }
        if has_gain {
            header.push("gain");
            span += 1;
        }
        table.groups.push((race.name().to_owned(), span));
    }
    table.groups.insert(0, (String::new(), 2));
    table.header = header.iter().map(|&h| h.to_owned()).collect();
    for base in &survey.bases {
        let mut row = vec![base.number.to_string(), base.name.clone()];
        for &race in races {
            let sums = race_of(base, race).and_then(Sums::of);
            let cell = |v: Option<f64>| v.map_or("-".to_owned(), |v| format!("{v:.0}"));
            row.push(cell(sums.map(|s| s.plain)));
            if has_setup {
                row.push(cell(sums.and_then(|s| s.setup)));
            }
            if has_return {
                row.push(cell(sums.and_then(|s| s.return_cargo)));
            }
            if has_both {
                row.push(cell(sums.and_then(|s| s.both)));
            }
            if has_gain {
                row.push(sums.map_or("-".to_owned(), |s| gain(s.plain, s.best())));
            }
        }
        table.rows.push(row);
    }
    out.extend(table.lines());
}

/// How far apart the start locations are, per race.
fn spread(survey: &Survey, races: &[Race], out: &mut Vec<String>) {
    for &race in races {
        let starts: Vec<(&BaseSurvey, Sums)> = survey
            .bases
            .iter()
            .filter(|b| b.base.start.is_some())
            .filter_map(|b| Some((b, Sums::of(race_of(b, race)?)?)))
            .collect();
        if starts.len() < 2 {
            continue;
        }
        let mut levels: Vec<(&str, Vec<(&BaseSurvey, f64)>)> =
            vec![("plain", starts.iter().map(|(b, s)| (*b, s.plain)).collect())];
        for (label, pick) in [
            ("setup", (|s: &Sums| s.setup) as fn(&Sums) -> Option<f64>),
            ("Return Cargo", |s| s.return_cargo),
            ("both legs", |s| s.both),
        ] {
            let values: Option<Vec<_>> = starts.iter().map(|(b, s)| Some((*b, pick(s)?))).collect();
            levels.extend(values.map(|v| (label, v)));
        }
        for (label, values) in levels {
            let by = |a: &&(&BaseSurvey, f64), b: &&(&BaseSurvey, f64)| a.1.total_cmp(&b.1);
            let (low, high) = (
                values.iter().min_by(by).expect("two starts"),
                values.iter().max_by(by).expect("two starts"),
            );
            let short = |b: &BaseSurvey| b.name.split(" (").next().unwrap_or_default().to_owned();
            out.push(format!(
                "{:<8} {:<12} {:.0} ({}) to {:.0} ({}): {:.1}% apart",
                race.name(),
                label,
                low.1,
                short(low.0),
                high.1,
                short(high.0),
                percent(low.1, high.1)
            ));
        }
    }
}

/// A table of curves (income, or the gas of one geyser) by worker count, a row for each entry.
fn curves<'a>(
    title: &str,
    lead: &[&str],
    entries: impl Iterator<Item = (Vec<String>, &'a [crate::mining::Income])>,
    out: &mut Vec<String>,
) {
    let entries: Vec<_> = entries.collect();
    let steps = entries.iter().map(|e| e.1.len()).max().unwrap_or(0);
    let mut header: Vec<&str> = lead.to_vec();
    header.extend(std::iter::repeat_n("", steps));
    let mut table = Table::new(lead.len(), &header);
    if steps > 0 {
        table.groups = vec![(String::new(), lead.len()), (title.to_owned(), steps)];
    }
    for (mut row, curve) in entries {
        row.extend(curve.iter().map(|i| match i.per_minute.is_finite() {
            true => format!("{}w {:.0}", i.workers, i.per_minute),
            false => format!("{}w -", i.workers),
        }));
        table.rows.push(row);
    }
    out.extend(table.lines());
}

/// A patch's path speeds for its note, such as `paths 149.6 (70%), 175.3 (30%)`: each speed's
/// median trip and its share of the points tried; `None` for a patch of one speed.
fn speeds(paths: &[PathSpeed]) -> Option<String> {
    if paths.len() < 2 {
        return None;
    }
    let points: u32 = paths.iter().map(|p| p.points).sum();
    let each: Vec<String> = paths
        .iter()
        .map(|p| match points {
            0 => format!("{:.1}", p.frames_per_trip),
            _ => format!(
                "{:.1} ({:.0}%)",
                p.frames_per_trip,
                f64::from(p.points) * 100.0 / f64::from(points)
            ),
        })
        .collect();
    Some(format!("paths {}", each.join(", ")))
}

fn patches(base: &BaseSurvey, race: &RaceSurvey, out: &mut Vec<String>) {
    let has = |pick: fn(&PatchRates) -> Option<PatchRate>| {
        race.patches.iter().flatten().any(|p| pick(p).is_some())
    };
    let (has_return, has_both) = (has(|p| p.return_cargo), has(|p| p.both));
    let has_setup = has(|p| p.setup.as_ref().map(|s| s.rate));
    let has_gain = has_return || has_setup;
    let mut trips: Vec<f64> = race
        .patches
        .iter()
        .flatten()
        .map(|p| p.plain.frames_per_trip)
        .collect();
    trips.sort_by(f64::total_cmp);
    let median = match trips.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => trips[n / 2],
        n => (trips[n / 2 - 1] + trips[n / 2]) / 2.0,
    };

    let mut header = vec!["patch", "pixel", "tile", "plain"];
    let mut groups = vec![(String::new(), 3), ("frames a trip".to_owned(), 1)];
    let mut per_minute = vec!["plain"];
    if has_setup {
        header.push("setup");
        groups[1].1 += 1;
        per_minute.push("setup");
    }
    if has_return {
        header.push("return");
        groups[1].1 += 1;
        per_minute.push("return");
    }
    if has_both {
        header.push("both");
        groups[1].1 += 1;
        per_minute.push("both");
    }
    groups.push(("minerals a minute".to_owned(), per_minute.len()));
    header.extend(&per_minute);
    if has_gain {
        header.push("gain");
        groups.last_mut().expect("a group").1 += 1;
    }
    if has_setup {
        header.extend(["move to", "late", "ahead from"]);
    }
    header.push("note");
    let mut table = Table::new(1, &header);
    table.groups = groups;
    table.note = true;
    for (i, (patch, &(x, y))) in race.patches.iter().zip(&base.base.minerals).enumerate() {
        let mut row = vec![
            (i + 1).to_string(),
            format!("{x},{y}"),
            format!("{},{}", x / 32, y / 32),
        ];
        let Some(p) = patch else {
            row.push("not measured".to_owned());
            table.rows.push(row);
            continue;
        };
        let setup = p.setup.as_ref().map(|s| s.rate);
        let rates = [Some(p.plain), setup, p.return_cargo, p.both];
        let shown = [true, has_setup, has_return, has_both];
        let cell = |r: Option<PatchRate>, f: fn(PatchRate) -> f64| {
            r.map_or("-".to_owned(), |r| format!("{:.1}", f(r)))
        };
        for (r, _) in rates.iter().zip(shown).filter(|(_, s)| *s) {
            row.push(cell(*r, |r| r.frames_per_trip));
        }
        for (r, _) in rates.iter().zip(shown).filter(|(_, s)| *s) {
            row.push(cell(*r, |r| r.per_minute));
        }
        if has_gain {
            let best = rates.iter().flatten().map(|r| r.per_minute);
            row.push(gain(p.plain.per_minute, best.fold(0.0, f64::max)));
        }
        if has_setup {
            let to = p.setup.as_ref().and_then(|s| s.move_to);
            row.push(to.map_or(String::new(), |(x, y)| format!("{x},{y}")));
            let cost = p.setup.as_ref().and_then(|s| s.cost);
            row.push(cost.map_or(String::new(), |c| format!("{:+}", c.late)));
            row.push(cost.map_or(String::new(), |c| {
                c.ahead_from.map_or("-".to_owned(), |n| n.to_string())
            }));
        }
        let mut note = Vec::new();
        if p.plain.frames_per_trip > median * SLOW {
            note.push("slow".to_owned());
        }
        note.extend(p.setup.as_ref().and_then(|s| speeds(&s.paths)));
        row.push(note.join("; "));
        table.rows.push(row);
    }
    out.extend(table.lines());
}

/// The text report.
pub fn text(survey: &Survey) -> String {
    let races = races(survey);
    let mut out: Vec<String> = vec![
        format!(
            "Mining survey of a map {} by {} tiles.",
            survey.width / 32,
            survey.height / 32
        ),
        "Rates are minerals (or gas) a minute of game time at the Fastest speed. A trip is the"
            .to_owned(),
        "frames from one hand-in to the next. \"return\" is a worker given Return Cargo on the way"
            .to_owned(),
        "back where it helps, \"both\" that and a right click on the patch on the way out."
            .to_owned(),
        "\"setup\" is a worker first moved to a spot beside the patch (\"move to\") and sent from"
            .to_owned(),
        "there, where that puts it on a faster path, with no command after. \"late\" is the"
            .to_owned(),
        "frames its first hand-in comes after the plain run's, and \"ahead from\" the hand-in"
            .to_owned(),
        "from which the setup's come before the plain run's.".to_owned(),
        String::new(),
        "Mining with one worker a patch, summed over each base's patches".to_owned(),
    ];
    summary(survey, &races, &mut out);
    let before = out.len();
    out.push(String::new());
    out.push("Start locations, lowest against highest".to_owned());
    let at = out.len();
    spread(survey, &races, &mut out);
    if out.len() == at {
        out.truncate(before);
    }

    out.push(String::new());
    out.push("Income by worker count".to_owned());
    curves(
        "workers, minerals a minute",
        &["#", "Base", "Race"],
        survey.bases.iter().flat_map(|b| {
            b.races.iter().map(move |r| {
                (
                    vec![
                        b.number.to_string(),
                        b.name.clone(),
                        r.race.name().to_owned(),
                    ],
                    r.income.as_slice(),
                )
            })
        }),
        &mut out,
    );

    let has_gas = survey
        .bases
        .iter()
        .any(|b| b.races.iter().any(|r| r.gas.iter().any(|g| !g.is_empty())));
    if has_gas {
        out.push(String::new());
        out.push("Gas by worker count".to_owned());
        curves(
            "workers, gas a minute",
            &["#", "Base", "Geyser", "Race"],
            survey.bases.iter().flat_map(|b| {
                b.races.iter().flat_map(move |r| {
                    r.gas.iter().enumerate().map(move |(g, curve)| {
                        (
                            vec![
                                b.number.to_string(),
                                b.name.clone(),
                                (g + 1).to_string(),
                                r.race.name().to_owned(),
                            ],
                            curve.as_slice(),
                        )
                    })
                })
            }),
            &mut out,
        );
    }

    out.push(String::new());
    out.push(format!(
        "Patches, one worker alone (a patch marked slow takes over {:.0}% longer a trip than \
         the base's median)",
        (SLOW - 1.0) * 100.0
    ));
    let several_speeds = survey.bases.iter().flat_map(|b| &b.races).any(|r| {
        r.patches
            .iter()
            .flatten()
            .any(|p| p.setup.as_ref().is_some_and(|s| s.paths.len() > 1))
    });
    if several_speeds {
        out.extend(
            [
                "A note's \"paths\" are the speeds a lone worker's trips settle into, by where it",
                "first comes to the patch from: frames a trip, and the share of the spots tried",
                "around the patch that lead to each.",
            ]
            .map(str::to_owned),
        );
    }
    for base in &survey.bases {
        for race in &base.races {
            out.push(String::new());
            out.push(format!(
                "{} {}, {}: town hall at {},{}",
                base.number,
                base.name,
                race.race.name(),
                base.base.depot.0,
                base.base.depot.1
            ));
            patches(base, race, &mut out);
        }
    }

    let problems: Vec<String> = survey
        .bases
        .iter()
        .flat_map(|b| {
            b.races.iter().flat_map(move |r| {
                r.problems
                    .iter()
                    .map(move |p| format!("{} {}, {}: {p}", b.number, b.name, r.race.name()))
            })
        })
        .collect();
    if !problems.is_empty() {
        out.push(String::new());
        out.push("Problems".to_owned());
        out.extend(problems);
    }
    let mut text = String::new();
    for line in out {
        let _ = writeln!(text, "{line}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::tests::tiny;
    use crate::mining::FRAMES_PER_MINUTE;
    use crate::setup::{Cost, Setup};

    fn speed(frames_per_trip: f64, points: u32) -> PathSpeed {
        PathSpeed {
            frames_per_trip,
            points,
        }
    }

    #[test]
    fn tables_align_and_trim() {
        let mut t = Table::new(1, &["name", "n"]);
        t.rows.push(vec!["ab".to_owned(), "5".to_owned()]);
        t.rows.push(vec!["abcdef".to_owned(), "1234".to_owned()]);
        assert_eq!(t.lines(), ["name       n", "ab         5", "abcdef  1234"]);
    }

    /// Ten trips of `frames` frames each, eight minerals a trip.
    fn rate(frames: f64) -> PatchRate {
        PatchRate {
            trips: 10,
            frames_per_trip: frames,
            per_minute: FRAMES_PER_MINUTE / frames * 8.0,
        }
    }

    /// Two start locations of two patches each, one race, Return Cargo measured.
    fn two_starts() -> Survey {
        let patches = |a: (f64, f64), b: (f64, f64)| {
            [a, b]
                .map(|(plain, ret)| {
                    Some(PatchRates {
                        plain: rate(plain),
                        return_cargo: Some(rate(ret)),
                        both: None,
                        setup: None,
                    })
                })
                .to_vec()
        };
        let mut survey = tiny();
        let mut second = survey.bases[0].clone();
        second.number = 2;
        second.name = "Start 2 (6 o'clock)".to_owned();
        second.base.start = Some(1);
        second.races[0].patches = patches((160.0, 150.0), (200.0, 160.0));
        survey.bases[0].races[0].patches = patches((150.0, 140.0), (152.0, 140.0));
        survey.bases[0].races[0].problems.clear();
        survey.bases.push(second);
        survey
    }

    fn lines_from(text: &str, heading: &str, count: usize) -> Vec<String> {
        let lines: Vec<&str> = text.lines().collect();
        let at = lines
            .iter()
            .position(|l| l.starts_with(heading))
            .expect(heading);
        lines[at + 1..at + 1 + count]
            .iter()
            .map(|&l| l.to_owned())
            .collect()
    }

    #[test]
    fn the_summary_and_the_balance_number() {
        let text = text(&two_starts());
        assert_eq!(
            lines_from(&text, "Mining with", 4),
            [
                "                         Terran",
                "#  Base                  plain  return    gain",
                "1  Start 1 (12 o'clock)    151     163   +7.9%",
                "2  Start 2 (6 o'clock)     129     148  +14.8%",
            ]
        );
        assert_eq!(
            lines_from(&text, "Start locations", 2),
            [
                "Terran   plain        129 (Start 2) to 151 (Start 1): 17.7% apart",
                "Terran   Return Cargo 148 (Start 2) to 163 (Start 1): 10.6% apart",
            ]
        );
    }

    #[test]
    fn the_patch_table_and_the_marks() {
        let text = text(&two_starts());
        assert_eq!(
            lines_from(&text, "1 Start 1 (12 o'clock), Terran", 4),
            [
                "                       frames a trip  minerals a minute",
                "patch     pixel  tile  plain  return  plain  return   gain  note",
                "1      2000,200  62,6  150.0   140.0   76.2    81.6  +7.1%",
                "2      2100,200  65,6  152.0   140.0   75.2    81.6  +8.6%",
            ]
        );
        // Patch 2 of the second base takes 25% longer than the median of its two.
        let slow: Vec<&str> = text.lines().filter(|l| l.ends_with("slow")).collect();
        assert_eq!(slow.len(), 1, "{text}");
        assert!(slow[0].starts_with("2  "), "{}", slow[0]);
    }

    #[test]
    fn unmeasured_patches_and_problems_are_said() {
        let text = text(&tiny());
        assert!(
            text.contains(
                "2      2100,200  65,6  not measured
"
            ),
            "{text}"
        );
        assert!(text.contains(
            "Problems
1 Start 1 (12 o'clock), Terran: patch 2: \"none\""
        ));
        assert!(text.contains(
            "3w -
"
        ));
    }

    #[test]
    fn the_setup_columns_and_the_point_to_move_to() {
        let mut survey = two_starts();
        for base in &mut survey.bases {
            for p in base.races[0].patches.iter_mut().flatten() {
                p.setup = Some(Setup {
                    rate: p.plain,
                    move_to: None,
                    cost: None,
                    paths: vec![speed(p.plain.frames_per_trip, 60)],
                });
            }
        }
        survey.bases[1].races[0].patches[1]
            .as_mut()
            .expect("measured")
            .setup = Some(Setup {
            rate: rate(170.0),
            move_to: Some((2116, 232)),
            cost: Some(Cost {
                late: 28,
                ahead_from: Some(3),
            }),
            paths: vec![speed(171.0, 21), speed(199.5, 49)],
        });
        let text = text(&survey);
        assert_eq!(
            lines_from(&text, "Mining with", 4),
            [
                "                         Terran",
                "#  Base                  plain  setup  return    gain",
                "1  Start 1 (12 o'clock)    151    151     163   +7.9%",
                "2  Start 2 (6 o'clock)     129    139     148  +14.8%",
            ]
        );
        assert_eq!(
            lines_from(&text, "Start locations", 3)[1],
            "Terran   setup        139 (Start 2) to 151 (Start 1): 9.2% apart"
        );
        assert_eq!(
            lines_from(&text, "2 Start 2 (6 o'clock), Terran", 4),
            [
                "                       frames a trip         minerals a minute",
                "patch     pixel  tile  plain  setup  return  plain  setup  return    gain   move to  \
                 late  ahead from  note",
                "1      2000,200  62,6  160.0  160.0   150.0   71.4   71.4    76.2   +6.7%",
                "2      2100,200  65,6  200.0  170.0   160.0   57.1   67.2    71.4  +25.0%  2116,232   \
                 +28           3  slow; paths 171.0 (30%), 199.5 (70%)",
            ]
        );
        assert!(text.contains("A note's \"paths\" are the speeds"), "{text}");
    }
}
