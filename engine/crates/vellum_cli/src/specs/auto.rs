//! Generated specs: every card's moments, read from its definition and its scenarios rather
//! than written by hand.
//!
//! Two sources give the candidate moments:
//!
//! - **The card's definition.** A permanent with activated abilities other than mana
//!   abilities gets a stop in its controller's second main phase and on the opponent's end
//!   step, a board with every land tapped (which abilities stay offered), each ability
//!   activated, and the permanent bounced in response to one.
//! - **The card's scenarios** ([`super::scenarios`]). Each is cut at each cast or
//!   activation of the card (played out once shown), at each question its resolution or casting
//!   asks (with a yes or no flipped as well), and at its end.
//!
//! Each candidate is played headless from both seats to its first live decision, and what
//! holds there is recorded in the fixture conditions' words ([`snapshot`]). A candidate whose
//! script cannot be played is dropped and reported; a question that is not the card's is
//! dropped; a candidate that records the same as an earlier one of its scenario is dropped.
//!
//! Labels are short and general: what made the moment, not prose.

use vellum_card_names::names::ISLAND;
use vellum_engine::TurnStep;
use vellum_engine::card::CardDef;
use vellum_scenario::{Action, P0, Permanent, Scenario};
use vellum_session::prompt::ShapeBody;
use vellum_session::protocol::{PlayerView, Status};

use super::{Moment, Unreached, View, trace};
use crate::Catalog;
use definition::{activated, from_definition};
use scenarios::from_scenario;

mod definition;
mod review;
mod scenarios;
mod snapshot;

pub use definition::ability_labels;
pub use review::{Checkpoint, ReviewSet, checkpoints};
pub(super) use scenarios::{heading, label_of, playground_action, with_libraries};
pub use snapshot::snapshot;

/// One card's generated moments, and the candidates dropped because their scripts could not
/// be played, each with why; and every candidate as played from each seat.
pub struct Generated {
    pub moments: Vec<Moment>,
    pub dropped: Vec<(String, String)>,
    pub played: Vec<Played>,
}

/// One candidate played from one seat to its first live decision: how long that took, the
/// panic that stopped it, if one did (`script-check` reports each as a check), and a digest of
/// what the play produced.
pub struct Played {
    pub name: String,
    pub view: View,
    pub seconds: f64,
    pub panic: Option<String>,
    /// FNV-1a over every view the seat was shown, as JSON, then why the play stopped short, if
    /// it did. Playing is deterministic, so a script check of this candidate and seat can only
    /// change its verdict when this digest changes: `specs-check --digests` prints it, and
    /// Ignite reruns the check only then (`ignite/checks/script.toml`).
    pub digest: u64,
}

/// [`Played::digest`]: the views shown, then the reason the play did not reach its decision.
fn digest(traced: &Result<(PlayerView, Vec<PlayerView>), Unreached>) -> u64 {
    let mut fnv = Fnv(0xcbf2_9ce4_8422_2325);
    match traced {
        Ok((_, views)) => {
            // A view always serializes: it is the protocol message the client reads.
            let _ = serde_json::to_writer(&mut fnv, views);
        }
        Err(Unreached::Panicked(why)) => fnv.add(format!("panicked: {why}").as_bytes()),
        Err(Unreached::Failed(why)) => fnv.add(format!("failed: {why}").as_bytes()),
    }
    fnv.0
}

/// FNV-1a, 64 bits: stable across runs and platforms, unlike std's hasher.
struct Fnv(u64);

impl Fnv {
    fn add(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

impl std::io::Write for Fnv {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.add(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What made a candidate, which decides whether it is kept once recorded.
#[derive(Clone, PartialEq, Eq)]
enum Kind {
    /// From the definition: always kept.
    Probe,
    /// A scenario's cast or activation of the card, played out once shown: kept unless an
    /// earlier one of the same label stopped at the same question.
    Play,
    /// A question in a scenario: kept if the card's resolution or casting asks it, unless an
    /// earlier moment stopped at the same question.
    Ask,
    /// The other answer to the question at this index: kept if the card asks it, unless an
    /// earlier moment gave the same answer to the same question.
    Flip(usize),
    /// A whole scenario from its start, played out once shown: always kept.
    Whole,
    /// A scenario's activation of the card, the card bounced in response: kept unless an
    /// earlier one of the same label stopped at the same question.
    Bounced,
    /// What follows a scenario's end or flipped answer where the human holds priority on their
    /// turn with the stack empty (they pass, or the game goes on to their next turn): kept
    /// unless an earlier moment ended the same.
    FollowOn,
    /// The board just before a scenario's cast of a card with more than one way to play it
    /// (an alternative or additional cost, cycling), the human live with more than one of them
    /// offered: the first one kept.
    Ways,
}

struct Candidate {
    name: String,
    title: String,
    board: Scenario,
    play: Vec<Action>,
    kind: Kind,
    /// The scenario it is cut from, by its name: the page's heading over its moments. Empty
    /// for the definition's moments.
    group: &'static str,
    /// The card whose cast or activation last came before it, which a question is asked
    /// for: one question asked for two causes is two moments.
    cause: Option<&'static str>,
}

/// What a recorded seat's decision is: its kind, what it asks, what asks it.
fn question_of(recorded: &[String]) -> Vec<&str> {
    // Before the first turn, how many cards an opening hand offers to act with is part of the
    // question: one card and two lay out differently.
    let before_the_game = recorded.iter().any(|c| c == "turn 0");
    let mode_choices = recorded
        .iter()
        .any(|c| c.starts_with("mode choices remaining "));
    recorded
        .iter()
        .map(String::as_str)
        .filter(|c| {
            [
                "decision ",
                "prompt ",
                "resolving ",
                "casting ",
                "asking about ",
                "mana choices remaining ",
                "mode choices remaining ",
            ]
            .iter()
            .any(|p| c.starts_with(p))
                || ((before_the_game || mode_choices) && c.ends_with(" candidates"))
        })
        .collect()
}

/// A record with its turn number left out: two moments that end the same way a turn apart
/// show the same thing. Its step stays: stopping in another step is another moment.
fn timeless(recorded: &[String]) -> Vec<&str> {
    recorded
        .iter()
        .map(String::as_str)
        .filter(|c| !c.starts_with("turn "))
        .collect()
}

pub fn generate(
    catalog: &'static Catalog,
    def: &'static CardDef,
    scenarios: &'static [Scenario],
) -> Generated {
    let mut candidates = from_definition(def);
    for scenario in scenarios {
        from_scenario(catalog, def, scenario, &mut candidates);
    }
    let mut played = Vec::new();
    let mut recorded = record(catalog, def, &candidates, &mut played);
    let mut kept = select(def, &candidates, &recorded, &mut Vec::new());
    // What follows the card's moments, for a card whose abilities decide its stops.
    if !activated(def.front()).is_empty() {
        let follow: Vec<Candidate> = (0..candidates.len())
            .filter(|&i| kept[i])
            .filter_map(|i| Some((&candidates[i], recorded[i].as_ref().ok()?)))
            .flat_map(|(c, r)| follow_ons(c, r))
            .collect();
        recorded.extend(record(catalog, def, &follow, &mut played));
        candidates.extend(follow);
    }
    let mut dropped = Vec::new();
    kept = select(def, &candidates, &recorded, &mut dropped);
    // Each scenario's moments together, the follow-ons after the rest, in the order the
    // scenarios first appear: the definition's first.
    let first = |group: &str| candidates.iter().position(|c| c.group == group);
    let mut order: Vec<usize> = (0..candidates.len()).filter(|&i| kept[i]).collect();
    order.sort_by_key(|&i| first(candidates[i].group));
    let moments = order
        .into_iter()
        .map(|i| (&candidates[i], &recorded[i]))
        .filter_map(|(c, r)| {
            let r = r.as_ref().ok()?;
            let title = match c.kind {
                Kind::Ask => format!("{}{}", c.title, question(&r.conditions[0])),
                _ => c.title.clone(),
            };
            Some(moment(c, title, Some(&r.conditions)))
        })
        .collect();
    Generated {
        moments,
        dropped,
        played,
    }
}

struct Recorded {
    conditions: [Vec<String>; 2],
    /// Two looks can ask the same question and offer the same cards but require different
    /// numbers of them, so keep a live picker for each required count.
    split_pick_count: Option<u16>,
}

impl Recorded {
    fn same_question(&self, other: &Self) -> bool {
        self.split_pick_count == other.split_pick_count
            && question_of(&self.conditions[0]) == question_of(&other.conditions[0])
    }
}

fn split_pick_count(view: &PlayerView) -> Option<u16> {
    let Status::Deciding { decision } = &view.status else {
        return None;
    };
    let ShapeBody::Split { piles } = &decision.prompt.body else {
        return None;
    };
    piles.first().and_then(|pile| pile.exactly)
}

/// Each candidate played from both seats to its first live decision, and what held there; each
/// seat's play goes to `played`.
fn record(
    catalog: &'static Catalog,
    def: &'static CardDef,
    candidates: &[Candidate],
    played: &mut Vec<Played>,
) -> Vec<Result<Recorded, String>> {
    candidates
        .iter()
        .map(|c| {
            let m: &'static Moment = Box::leak(Box::new(moment(c, c.title.clone(), None)));
            let [yours, theirs] = View::ALL.map(|view| {
                let started = std::time::Instant::now();
                let traced = trace(catalog, m, view);
                played.push(Played {
                    name: c.name.clone(),
                    view,
                    seconds: started.elapsed().as_secs_f64(),
                    panic: match &traced {
                        Err(Unreached::Panicked(why)) => Some(why.clone()),
                        _ => None,
                    },
                    digest: digest(&traced),
                });
                traced.map(|(reached, _)| reached).map_err(String::from)
            });
            let yours = yours?;
            Ok(Recorded {
                split_pick_count: split_pick_count(&yours),
                conditions: [snapshot(&yours, def), snapshot(&theirs?, def)],
            })
        })
        .collect()
}

/// Which candidates are kept, by their kinds' rules; those that could not be played go to
/// `dropped`, with why.
fn select(
    def: &'static CardDef,
    candidates: &[Candidate],
    recorded: &[Result<Recorded, String>],
    dropped: &mut Vec<(String, String)>,
) -> Vec<bool> {
    // A question asked before the first turn that is not a mulligan's is an action from an
    // opening hand, or a question that action asks, and in the card's own scenario it is the
    // card's: no stack entry names it as the question's source.
    let before_the_game = |seat: &[String]| {
        seat.iter().any(|c| c == "turn 0")
            && seat.iter().any(|c| c.starts_with("prompt "))
            && !seat
                .iter()
                .any(|c| c.starts_with("prompt mulligan") || c.starts_with("prompt put-on-bottom"))
    };
    let asks = |r: &Recorded| {
        let mine = [
            format!("resolving {}", def.name),
            format!("casting {}", def.name),
            format!("asking about {}", def.name),
        ];
        r.conditions.iter().flatten().any(|c| mine.contains(c))
            || r.conditions.iter().any(|seat| before_the_game(seat))
    };
    let label = |c: &Candidate| c.title.rsplit(" · ").next().map(str::to_owned);
    let mut kept = vec![false; candidates.len()];
    for (i, c) in candidates.iter().enumerate() {
        let r = match &recorded[i] {
            Ok(r) => r,
            Err(e) => {
                dropped.push((c.name.clone(), e.clone()));
                continue;
            }
        };
        let earlier = |same: &dyn Fn(&Candidate, &Recorded) -> bool| {
            (0..i).any(|j| {
                kept[j]
                    && recorded[j]
                        .as_ref()
                        .is_ok_and(|rj| same(&candidates[j], rj))
            })
        };
        let same_question =
            |cj: &Candidate, rj: &Recorded| cj.cause == c.cause && rj.same_question(r);
        let ended_alike = |_: &Candidate, rj: &Recorded| {
            timeless(&rj.conditions[0]) == timeless(&r.conditions[0])
                && timeless(&rj.conditions[1]) == timeless(&r.conditions[1])
                && rj.split_pick_count == r.split_pick_count
        };
        kept[i] = match c.kind {
            Kind::Probe | Kind::Whole => true,
            // An activation that ends its scenario shows what the whole of it shows.
            Kind::Play | Kind::Bounced => !earlier(&|cj, rj| {
                (cj.kind == c.kind || cj.kind == Kind::Probe)
                    && label(cj) == label(c)
                    && rj.same_question(r)
                    || cj.kind == Kind::Whole && cj.group == c.group && ended_alike(cj, rj)
            }),
            Kind::Ask => {
                asks(r)
                    && !earlier(&|cj, rj| {
                        matches!(cj.kind, Kind::Ask | Kind::Play | Kind::Probe)
                            && same_question(cj, rj)
                    })
            }
            // The other answer to a question the card asks, unless an earlier moment gave it
            // to the same question for the same cause.
            Kind::Flip(j) => recorded[j].as_ref().is_ok_and(|rj| {
                asks(rj)
                    && !(0..i).any(|k| {
                        kept[k]
                            && label(&candidates[k]) == label(c)
                            && candidates[k].cause == c.cause
                            && matches!(candidates[k].kind, Kind::Flip(p)
                            if recorded[p].as_ref().is_ok_and(|rp| {
                                rp.same_question(rj)
                            }))
                    })
            }),
            Kind::FollowOn => !earlier(&ended_alike),
            // More than one way offered, or one that is not a cast, such as ninjutsu, which
            // opens the choice with the cast beside it.
            Kind::Ways => {
                let hand_way = definition::hand_activated(def.front())
                    .iter()
                    .any(|k| r.conditions[0].contains(&format!("offers {} ability {k}", def.name)));
                (r.conditions[0].contains(&format!("ways to play {}", def.name)) || hand_way)
                    && !earlier(&|cj, _| cj.kind == Kind::Ways)
            }
        };
    }
    kept
}

/// What follows a scenario's moment where the human holds priority on their turn with the
/// stack empty: they pass (where does the card stop them next?), and the game goes on to their
/// next turn (what does it offer once their permanents untap?).
fn follow_ons(c: &Candidate, r: &Recorded) -> Vec<Candidate> {
    if !matches!(c.kind, Kind::Whole | Kind::Flip(_)) {
        return Vec::new();
    }
    let yours = &r.conditions[0];
    let holds = |c: &str| yours.iter().any(|y| y == c);
    if !holds("decision priority")
        || !holds("your turn")
        || yours.iter().any(|y| y.starts_with("stack "))
    {
        return Vec::new();
    }
    let Some(turn) = yours
        .iter()
        .find_map(|y| y.strip_prefix("turn ")?.parse::<u16>().ok())
    else {
        return Vec::new();
    };
    let setup = leak([c.board.actions, &c.play[..]].concat());
    let base = c.board.actions(setup);
    let next = |name: &str, title: &str, play: Vec<Action>| Candidate {
        name: format!("{}-{name}", c.name),
        title: if c.kind == Kind::Whole {
            title.to_owned()
        } else {
            format!("{}, {}", c.title, title.to_lowercase())
        },
        board: base,
        play,
        kind: Kind::FollowOn,
        group: c.group,
        cause: c.cause,
    };
    vec![
        next("pass", "Then pass", vec![Action::pass(P0)]),
        next(
            "next-turn",
            "Next turn",
            vec![Action::AdvanceTo {
                turn: turn + 2,
                step: TurnStep::PrecombatMain,
            }],
        ),
    ]
}

/// A question's label, from what was recorded at it: "Ask: move", or its kind.
fn question(recorded: &[String]) -> String {
    recorded
        .iter()
        .find_map(|c| c.strip_prefix("prompt "))
        .or_else(|| recorded.iter().find_map(|c| c.strip_prefix("decision ")))
        .map_or_else(|| "Question".to_owned(), |q| format!("Ask: {q}"))
}

fn leak<T>(items: Vec<T>) -> &'static [T] {
    Box::leak(items.into_boxed_slice())
}

fn moment(c: &Candidate, title: String, recorded: Option<&[Vec<String>; 2]>) -> Moment {
    let strs = |v: &Vec<String>| -> &'static [&'static str] {
        leak(
            v.iter()
                .map(|s| &*Box::leak(s.clone().into_boxed_str()))
                .collect(),
        )
    };
    let mut m = Moment::new(
        Box::leak(c.name.clone().into_boxed_str()),
        Box::leak(title.into_boxed_str()),
        c.board,
    )
    .play(leak(c.play.clone()));
    m.group = c.group;
    m.recorded = recorded.map(|[y, t]| [strs(y), strs(t)]);
    m
}

/// Reuse the definition's prepared ability boards, without its stop and failure probes.
pub(super) fn playground_probes(def: &'static CardDef) -> Vec<Moment> {
    from_definition(def)
        .into_iter()
        .filter(|c| c.name.starts_with("ability-"))
        .map(|mut c| {
            c.name = format!("playground-{}", c.name);
            moment(&c, c.title.clone(), None)
        })
        .collect()
}

/// Supply printed casting resources to a play-from-hand fallback. The engine still owns
/// affordability and payment; this only builds a testing position.
pub(super) fn fund_cast(catalog: &'static Catalog, def: &CardDef, mut board: Scenario) -> Scenario {
    let cost = def.front().cost;
    let mut permanents: Vec<Permanent> = board.setup.players[0].all_permanents().collect();
    let basics = ["Plains", "Island", "Swamp", "Mountain", "Forest", "Wastes"];
    for (name, count) in basics.into_iter().zip(cost.symbols) {
        if catalog.cards.cards().iter().any(|d| d.name == name) {
            permanents.extend(std::iter::repeat_n(
                Permanent::new(name),
                usize::from(count),
            ));
        }
    }
    // A hybrid symbol such as {R/W} is paid with either color, and the Islands below can pay
    // neither pair of a card that has no blue in its cost, so fund it with its first color.
    for (pair, colors) in vellum_engine::card::Hybrid::PAIRS.into_iter().enumerate() {
        let basic = basics[colors.trailing_zeros() as usize];
        if catalog.cards.cards().iter().any(|d| d.name == basic) {
            permanents.extend(std::iter::repeat_n(
                Permanent::new(basic),
                usize::from(cost.hybrid.count(pair)),
            ));
        }
    }
    permanents.extend(std::iter::repeat_n(
        Permanent::new(ISLAND),
        usize::from(cost.generic) + 2,
    ));
    board = board.replace_permanents(P0, leak(permanents));
    board
}
