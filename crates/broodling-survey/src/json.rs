//! A [`Survey`] as JSON, written by hand: one line a base, every number a base ten literal,
//! floats with three decimals, and `null` for a number that is not finite or not measured.

use std::fmt::Write as _;

use crate::best::BestRate;
use crate::gas_spots::GasSpot;
use crate::mining::{Income, PatchRate, PatchRates};
use crate::setup::{PathSpeed, Setup};
use crate::survey::{BaseSurvey, RaceSurvey, Survey};
use crate::timed_return::TimedReturn;

/// `s` as a JSON string literal, quotes included.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A float with three decimals; `null` if it is not finite.
pub fn float(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.3}")
    } else {
        "null".to_owned()
    }
}

/// A JSON array of already written values.
pub fn list<I: IntoIterator<Item = String>>(items: I) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

fn point((x, y): (u16, u16)) -> String {
    format!("{{\"x\":{x},\"y\":{y}}}")
}

fn rate(r: &PatchRate) -> String {
    format!(
        "{{\"trips\":{},\"frames_per_trip\":{},\"per_minute\":{}}}",
        r.trips,
        float(r.frames_per_trip),
        float(r.per_minute)
    )
}

fn optional_rate(r: &Option<PatchRate>) -> String {
    r.as_ref().map_or("null".to_owned(), rate)
}

fn path_speed(p: &PathSpeed) -> String {
    format!(
        "{{\"frames_per_trip\":{},\"points\":{}}}",
        float(p.frames_per_trip),
        p.points
    )
}

/// A setup: its rate's members, then `"move_to"` as `[x,y]` or `null`, `"cost"` as
/// `{"late":frames,"ahead_from":hand-in or null}` or `null`, and `"paths"`, the speeds of the
/// patch's paths, fastest first.
fn setup(s: &Setup) -> String {
    let cost = s.cost.map_or("null".to_owned(), |c| {
        format!(
            "{{\"late\":{},\"ahead_from\":{}}}",
            c.late,
            c.ahead_from.map_or("null".to_owned(), |n| n.to_string())
        )
    });
    format!(
        "{{\"trips\":{},\"frames_per_trip\":{},\"per_minute\":{},\"move_to\":{},\
         \"cost\":{cost},\"paths\":{}}}",
        s.rate.trips,
        float(s.rate.frames_per_trip),
        float(s.rate.per_minute),
        s.move_to
            .map_or("null".to_owned(), |(x, y)| format!("[{x},{y}]")),
        list(s.paths.iter().map(path_speed))
    )
}

/// One patch's rates, or `null` when it was not measured.
pub fn patch_rates(p: &Option<PatchRates>) -> String {
    match p {
        None => "null".to_owned(),
        Some(p) => format!(
            "{{\"plain\":{},\"return_cargo\":{},\"both\":{},\"setup\":{}}}",
            rate(&p.plain),
            optional_rate(&p.return_cargo),
            optional_rate(&p.both),
            p.setup.as_ref().map_or("null".to_owned(), setup)
        ),
    }
}

/// One patch's best rate as `{"straight":…,"best":…,"spots":[[x,y],…]}`, or `null` when it could
/// not be measured.
pub fn best_rate(b: &Option<BestRate>) -> String {
    b.as_ref().map_or("null".to_owned(), |b| {
        format!(
            "{{\"straight\":{},\"best\":{},\"spots\":{}}}",
            float(b.straight),
            float(b.best),
            pairs(&b.spots)
        )
    })
}

/// A point as `[x,y]`.
fn pair((x, y): (u16, u16)) -> String {
    format!("[{x},{y}]")
}

fn pairs(points: &[(u16, u16)]) -> String {
    list(points.iter().map(|&x| pair(x)))
}

/// What pressing Return Cargo on every trip gives on one patch, as
/// `{"per_minute":…,"from":[x,y],"acts":…,"window":[first,last],"walk":[[x,y],…],"walk_alone":[[x,y],…]}`,
/// where `from` is `null` for a worker sent straight; or `null` where it gains too little.
pub fn timed_return(r: &Option<TimedReturn>) -> String {
    r.as_ref().map_or("null".to_owned(), |r| {
        format!(
            "{{\"per_minute\":{},\"from\":{},\"acts\":{},\"window\":[{},{}],\"walk\":{},\"walk_alone\":{}}}",
            float(r.per_minute),
            r.from.map_or("null".to_owned(), pair),
            r.acts,
            r.window.0,
            r.window.1,
            pairs(&r.walk),
            pairs(&r.walk_alone),
        )
    })
}

/// Where a building of type `building` has a geyser give more, best first.
pub fn gas_spots(building: u16, spots: &[GasSpot]) -> String {
    let spot = |x: &GasSpot| {
        format!(
            "{{\"pos\":[{},{}],\"per_minute\":{}}}",
            x.pos.0,
            x.pos.1,
            float(x.per_minute)
        )
    };
    format!(
        "{{\"building\":{building},\"spots\":{}}}",
        list(spots.iter().map(spot))
    )
}

/// One point of an income curve.
pub fn income(i: &Income) -> String {
    format!(
        "{{\"workers\":{},\"per_minute\":{}}}",
        i.workers,
        float(i.per_minute)
    )
}

/// One race's measurements at a base.
pub fn race(r: &RaceSurvey) -> String {
    format!(
        "{{\"race\":{},\"patches\":{},\"income\":{},\"gas\":{},\"problems\":{}}}",
        string(r.race.name()),
        list(r.patches.iter().map(patch_rates)),
        list(r.income.iter().map(income)),
        list(r.gas.iter().map(|g| list(g.iter().map(income)))),
        list(r.problems.iter().map(|p| string(p)))
    )
}

/// The members of a base object up to its resources, without braces or a trailing comma:
/// `"number"`, `"name"`, `"start"`, `"depot"`, `"minerals"` and `"geysers"`.
pub fn base_members(b: &BaseSurvey) -> String {
    format!(
        "\"number\":{},\"name\":{},\"start\":{},\"depot\":{},\"minerals\":{},\"geysers\":{}",
        b.number,
        string(&b.name),
        b.base
            .start
            .map_or("null".to_owned(), |s| (u32::from(s) + 1).to_string()),
        point(b.base.depot),
        list(b.base.minerals.iter().map(|&m| point(m))),
        list(b.base.geysers.iter().map(|&g| point(g))),
    )
}

/// One base with its races, as a line of the survey.
pub fn base(b: &BaseSurvey) -> String {
    format!(
        "{{{},\"races\":{}}}",
        base_members(b),
        list(b.races.iter().map(race))
    )
}

/// The whole survey as JSON text, ending in a newline.
pub fn survey(s: &Survey) -> String {
    let mut out = format!(
        "{{\"width\":{},\"height\":{},\"bases\":[",
        s.width, s.height
    );
    for (i, b) in s.bases.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        out.push_str(&base(b));
    }
    out.push_str("\n]}\n");
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::field::Race;
    use crate::map::Base;
    use crate::setup::Cost;

    /// A small survey: one start location, one race, two patches (one unmeasured).
    pub(crate) fn tiny() -> Survey {
        let rates = |frames: f64, per_minute: f64| PatchRate {
            trips: 10,
            frames_per_trip: frames,
            per_minute,
        };
        Survey {
            width: 4096,
            height: 4096,
            bases: vec![BaseSurvey {
                number: 1,
                name: "Start 1 (12 o'clock)".to_owned(),
                base: Base {
                    depot: (2048, 300),
                    start: Some(0),
                    minerals: vec![(2000, 200), (2100, 200)],
                    geysers: vec![(2300, 300)],
                },
                races: vec![RaceSurvey {
                    race: Race::Terran,
                    patches: vec![
                        Some(PatchRates {
                            plain: rates(150.0, 55.0),
                            return_cargo: Some(rates(140.0, 59.0)),
                            both: None,
                            setup: Some(Setup {
                                rate: rates(145.0, 57.0),
                                move_to: Some((2016, 232)),
                                cost: Some(Cost {
                                    late: 28,
                                    ahead_from: Some(3),
                                }),
                                paths: vec![
                                    PathSpeed {
                                        frames_per_trip: 145.0,
                                        points: 30,
                                    },
                                    PathSpeed {
                                        frames_per_trip: 151.5,
                                        points: 12,
                                    },
                                ],
                            }),
                        }),
                        None,
                    ],
                    income: vec![Income {
                        workers: 2,
                        per_minute: 110.5,
                    }],
                    gas: vec![vec![Income {
                        workers: 3,
                        per_minute: f64::NAN,
                    }]],
                    problems: vec!["patch 2: \"none\"\n".to_owned()],
                }],
            }],
        }
    }

    #[test]
    fn strings_are_escaped() {
        assert_eq!(
            string("a\"b\\c\nd\te\u{1}é"),
            "\"a\\\"b\\\\c\\nd\\te\\u0001é\""
        );
    }

    #[test]
    fn floats_have_three_decimals_and_nan_is_null() {
        assert_eq!(float(1.0), "1.000");
        assert_eq!(float(2.0005), "2.001");
        assert_eq!(float(f64::INFINITY), "null");
    }

    #[test]
    fn a_tiny_survey_renders_exactly() {
        let want = "{\"width\":4096,\"height\":4096,\"bases\":[\n\
            {\"number\":1,\"name\":\"Start 1 (12 o'clock)\",\"start\":1,\
            \"depot\":{\"x\":2048,\"y\":300},\
            \"minerals\":[{\"x\":2000,\"y\":200},{\"x\":2100,\"y\":200}],\
            \"geysers\":[{\"x\":2300,\"y\":300}],\
            \"races\":[{\"race\":\"Terran\",\"patches\":[\
            {\"plain\":{\"trips\":10,\"frames_per_trip\":150.000,\"per_minute\":55.000},\
            \"return_cargo\":{\"trips\":10,\"frames_per_trip\":140.000,\"per_minute\":59.000},\
            \"both\":null,\
            \"setup\":{\"trips\":10,\"frames_per_trip\":145.000,\"per_minute\":57.000,\
            \"move_to\":[2016,232],\"cost\":{\"late\":28,\"ahead_from\":3},\
            \"paths\":[{\"frames_per_trip\":145.000,\"points\":30},\
            {\"frames_per_trip\":151.500,\"points\":12}]}},null],\
            \"income\":[{\"workers\":2,\"per_minute\":110.500}],\
            \"gas\":[[{\"workers\":3,\"per_minute\":null}]],\
            \"problems\":[\"patch 2: \\\"none\\\"\\n\"]}]}\n]}\n";
        assert_eq!(survey(&tiny()), want);
    }
}
