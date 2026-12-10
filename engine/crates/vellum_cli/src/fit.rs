//! Fit the rollout policy's existing scores to moves confirmed by paired search rollouts.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vellum_engine::{
    Choice, Decision, GameTable, LargeCardIx, Replay, Scratch, State, apply, observe,
};
use vellum_search::{AnchorCheck, CardValues, Knowledge, PolicyWeights, RolloutPolicy, Rules};

use crate::Catalog;
use crate::anchor_replay::{games, log, logged_decision, start};
use crate::game::saved_table;
use crate::match_log::{
    AnchorRecord, files,
    game::{Line, Start},
};

const USAGE: &str = "usage: vellum_cli fit <match-dir>... [--seed N] [--out FILE]";

pub struct Sample {
    /// The table of the game the position is from: games play different decks.
    pub table: Rc<GameTable>,
    pub state: State,
    pub decision: Decision,
    pub label: Choice,
}

#[derive(Default)]
struct Samples {
    train: Vec<Sample>,
    held: Vec<Sample>,
}

fn held_out(seed: u64, game_seed: u64, position: Option<&str>) -> bool {
    let mut hash = DefaultHasher::new();
    seed.hash(&mut hash);
    // Repeated starts, including swapped seats across runs, stay on the same side.
    match position {
        Some(name) => name.hash(&mut hash),
        None => game_seed.hash(&mut hash),
    }
    hash.finish().is_multiple_of(5)
}

pub fn confirmed(a: AnchorRecord, choice: u16) -> bool {
    let check = AnchorCheck {
        greedy: Choice(a.greedy),
        search: Choice(a.search),
        lead: a.lead,
        error: a.error,
        trees: a.trees,
        pairs: a.pairs,
    };
    a.pairs.is_some() && a.search == choice && check.overrides()
}

fn collect(
    catalog: &'static Catalog,
    dir: &Path,
    seed: u64,
    samples: &mut Samples,
) -> Result<usize, String> {
    let mut labels = 0;
    let games_file = dir.join("games.jsonl");
    for game in games(dir)? {
        let table = Rc::new(saved_table(catalog, &games_file, game.decks.as_ref())?);
        let table = &table;
        let lines = log::<Line>(dir, &game)?;
        let is_label = |line: &Line| {
            line.search
                .as_ref()
                .and_then(|s| s.anchor)
                .is_some_and(|a| confirmed(a, line.choice))
        };
        let Some(last) = lines.iter().rposition(is_label) else {
            continue;
        };
        let target = if held_out(seed, game.seed, game.position.as_deref()) {
            &mut samples.held
        } else {
            &mut samples.train
        };
        // The samples hold `Small` states, so a game played in `Large` cannot be fitted.
        let Start::Small(state) = start(dir, table, &game)? else {
            return Err(format!(
                "{}: {} was played in Large, which the fit does not step",
                dir.display(),
                game.game
            ));
        };
        let mut state = *state;
        let mut scratch = Scratch::new();
        for (index, line) in lines[..=last].iter().enumerate() {
            let decision = logged_decision(
                &mut state,
                table,
                &mut scratch,
                &game,
                line.seat,
                line.choice,
            )
            .map_err(|e| format!("{} at decision {index}: {e}", dir.display()))?;
            if is_label(line) {
                let search = line.search.as_ref().expect("label has search statistics");
                let anchor = search.anchor.expect("label has a paired check");
                if decision.len() != search.visits.len()
                    || usize::from(anchor.greedy) >= decision.len()
                {
                    return Err(format!(
                        "{}: {} decision {index}: candidate count or default no longer fits",
                        dir.display(),
                        game.game,
                    ));
                }
                target.push(Sample {
                    table: Rc::clone(table),
                    state,
                    decision,
                    label: Choice(line.choice),
                });
                labels += 1;
            }
            apply(
                &mut state,
                table,
                &mut scratch,
                &mut Replay,
                Choice(line.choice),
            );
        }
    }
    Ok(labels)
}

/// A card value or policy constant and the range it can move from its tuned value.
#[derive(Clone, Copy)]
pub struct Coordinate {
    pub name: &'static str,
    pub base: i32,
    pub radius: i32,
    pub step: i32,
}

/// The coordinates for the cards of every table in `samples`, the cards the fitting games played.
fn coordinates(samples: &Samples) -> Vec<Coordinate> {
    let tuned = PolicyWeights::TUNED;
    let mut cards: BTreeMap<&str, i16> = BTreeMap::new();
    for table in samples.train.iter().chain(&samples.held).map(|s| &s.table) {
        let values = CardValues::new(table);
        for card in table.indices::<LargeCardIx>() {
            cards
                .entry(table.def(card).name)
                .or_insert_with(|| values.get(card).value);
        }
    }
    let mut coordinates: Vec<_> = [
        ("removal_min", tuned.removal_min, 20, 5),
        ("counter_min", tuned.counter_min, 20, 5),
        ("land_max", tuned.land_max, 10, 2),
        ("power", tuned.power, 3, 1),
        ("loyalty", tuned.loyalty, 4, 1),
    ]
    .into_iter()
    .map(|(name, base, radius, step)| Coordinate {
        name,
        base,
        radius,
        step,
    })
    .collect();
    coordinates.extend(cards.into_iter().map(|(name, value)| Coordinate {
        name,
        base: i32::from(value),
        radius: 20,
        step: 5,
    }));
    coordinates
}

fn weights_and_cards(
    coordinates: &[Coordinate],
    values: &[i32],
) -> (PolicyWeights, Vec<(&'static str, i16)>) {
    let weights = PolicyWeights {
        removal_min: values[0],
        counter_min: values[1],
        land_max: values[2],
        power: values[3],
        loyalty: values[4],
    };
    let cards = coordinates[5..]
        .iter()
        .zip(&values[5..])
        .filter(|(c, value)| c.base != **value)
        .map(|(c, &value)| {
            (
                c.name,
                i16::try_from(value).expect("card value fits in i16"),
            )
        })
        .collect();
    (weights, cards)
}

/// How many of `samples` the policy `policy_for` builds for each sample's table chooses the
/// label of.
pub fn agreement(policy_for: impl Fn(&GameTable) -> RolloutPolicy, samples: &[Sample]) -> usize {
    let mut scratch = Scratch::new();
    let mut policies: Vec<(*const GameTable, RolloutPolicy)> = Vec::new();
    samples
        .iter()
        .filter(|s| {
            let at = Rc::as_ptr(&s.table);
            let i = policies
                .iter()
                .position(|(t, _)| *t == at)
                .unwrap_or_else(|| {
                    policies.push((at, policy_for(&s.table)));
                    policies.len() - 1
                });
            let table: &GameTable = &s.table;
            let obs = observe(&s.state, table, &mut scratch, s.decision.decider);
            policies[i].1.choose(table, obs, &s.decision) == s.label
        })
        .count()
}

/// Search each coordinate on a coarse grid and then in single steps. A move must earn
/// enough additional labels to pay its distance from the hand-set number.
pub fn fit(coordinates: &[Coordinate], mut agrees: impl FnMut(&[i32]) -> usize) -> Vec<i32> {
    let mut values: Vec<_> = coordinates.iter().map(|c| c.base).collect();
    let mut hits = agrees(&values);
    for fine in [false, true, true] {
        let mut changed = false;
        for (i, c) in coordinates.iter().enumerate() {
            let original = values[i];
            let mut best = (original, hits);
            let penalty = |value: i32| value.abs_diff(c.base) * (5 / c.step).max(1) as u32;
            let merit = |value, count| 4 * count as i64 - i64::from(penalty(value));
            let lower = (c.base - c.radius).max(0);
            let upper = c.base + c.radius;
            let (first, last, step) = if fine {
                (
                    (original - c.step).max(lower),
                    (original + c.step).min(upper),
                    1,
                )
            } else {
                (lower, upper, c.step)
            };
            for value in (first..=last).step_by(step as usize) {
                if value == original {
                    continue;
                }
                values[i] = value;
                let count = agrees(&values);
                if (merit(value, count), std::cmp::Reverse(penalty(value)))
                    > (merit(best.0, best.1), std::cmp::Reverse(penalty(best.0)))
                {
                    best = (value, count);
                }
            }
            (values[i], hits) = best;
            changed |= best.0 != original;
        }
        if fine && !changed {
            break;
        }
    }
    values
}

fn output(coordinates: &[Coordinate], values: &[i32]) -> String {
    let (_, cards) = weights_and_cards(coordinates, values);
    let mut text = "//! Card values and score thresholds generated by just fit.\n\nuse crate::PolicyWeights;\n\npub(crate) const WEIGHTS: PolicyWeights = PolicyWeights {\n".to_owned();
    for (c, value) in coordinates[..5].iter().zip(values) {
        writeln!(text, "    {}: {value},", c.name).unwrap();
    }
    text.push_str("};\n\npub(crate) const VALUES: &[(&str, i16)] = &[\n");
    for (name, value) in cards {
        writeln!(text, "    ({name:?}, {value}),").unwrap();
    }
    text.push_str("];\n");
    text
}

fn report(name: &str, before: usize, after: usize, count: usize) {
    let rate = |n| 100.0 * n as f64 / count as f64;
    eprintln!(
        "{name}: {before}/{count} ({:.2}%) -> {after}/{count} ({:.2}%)",
        rate(before),
        rate(after)
    );
}

pub fn main(catalog: &'static Catalog, args: &[String]) -> Result<(), String> {
    let mut dirs = BTreeSet::new();
    let mut seed = 0;
    let mut out = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seed" => seed = args.next().and_then(|n| n.parse().ok()).ok_or(USAGE)?,
            "--out" => out = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            s if s.starts_with('-') => return Err(USAGE.to_owned()),
            s => {
                dirs.insert(
                    Path::new(s)
                        .canonicalize()
                        .map_err(|e| format!("{s}: {e}"))?,
                );
            }
        }
    }
    if dirs.is_empty() {
        return Err(USAGE.to_owned());
    }
    let mut samples = Samples::default();
    for dir in dirs {
        let count = collect(catalog, &dir, seed, &mut samples)?;
        eprintln!("{}: {count} paired overrides", dir.display());
    }
    if samples.train.is_empty() || samples.held.is_empty() {
        return Err("need paired overrides in both the training and held-out sets".to_owned());
    }

    let rules = Rules {
        hold: true,
        waste: true,
        ..Rules::default()
    };
    let coordinates = coordinates(&samples);
    let baseline = |t: &GameTable| RolloutPolicy::with_rules(t, Knowledge::Tuned, rules);
    let fitted = |values: &[i32]| {
        let (weights, cards) = weights_and_cards(&coordinates, values);
        move |t: &GameTable| RolloutPolicy::with_fit(t, rules, weights, &cards)
    };
    let values = fit(&coordinates, |values| {
        agreement(fitted(values), &samples.train)
    });
    report(
        "Training agreement",
        agreement(baseline, &samples.train),
        agreement(fitted(&values), &samples.train),
        samples.train.len(),
    );
    report(
        "Held-out agreement",
        agreement(baseline, &samples.held),
        agreement(fitted(&values), &samples.held),
        samples.held.len(),
    );
    let mut changes: Vec<_> = coordinates
        .iter()
        .zip(&values)
        .filter(|(c, v)| c.base != **v)
        .collect();
    changes.sort_by_key(|(c, v)| std::cmp::Reverse(c.base.abs_diff(**v)));
    for (c, value) in changes.into_iter().take(10) {
        eprintln!("{}: {} -> {value}", c.name, c.base);
    }

    let generated = output(&coordinates, &values);
    if let Some(path) = out {
        files::write_whole(&path, generated.as_bytes())?;
    } else {
        print!("{generated}");
    }
    Ok(())
}
