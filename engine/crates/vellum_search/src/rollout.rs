//! The rollout policy (architecture §19.1, decision D21): one cheap, greedy answer to every
//! decision, from per-card values and simple combat rules. It makes no copies and looks
//! nothing ahead, and reads only an [`Observation`]. Wrapped as an agent it
//! is `greedy`; inside search it plays rollouts, answering mid-resolution questions inline
//! (§7.3).
//!
//! The rules, in brief:
//!
//! - Play a land first (the least valuable one), then cast or activate the most valuable
//!   option, or pass when nothing is worth anything.
//! - Stop drawing by choice once the library runs low ([`LIBRARY_LOW`]), unless an empty
//!   library wins instead.
//! - Aim harmful effects at the opponent's most valuable permanent or spell, and helpful ones
//!   at your own. A removal spell waits for a target worth [`REMOVAL_MIN`], a counterspell for
//!   a spell worth [`COUNTER_MIN`]; an overloaded one, for the opponent's permanents it hits
//!   to outweigh yours by as much.
//! - Attack with a creature when no untapped creature that could block it would kill it,
//!   at the opponent's most valuable planeswalker that the attackers declared so far leave
//!   alive, or at the player once they are at 6 life or less. With several defending
//!   players, at the one whose life the attackers could deal, else the one who threatens
//!   most ([`crate::threat::leader`]).
//! - Block when the blocker kills the attacker and survives, trades up, or survives; chump
//!   only when the unblocked damage would be lethal.
//! - Say yes to every "may" and every "unless pays"; keep the cards worth most, take the best
//!   a search finds, and scry to the bottom only the cards not worth drawing.
//! - Change a word in the text of your own object to the one whose permanents both players
//!   control most, and in the opponent's to the one with the fewest. Name the card known to be
//!   on top of the library, else the one its deck list has most copies of left.

mod catalog;
mod costs;
mod counters;
mod dungeon;
mod learn;
pub(crate) mod play;
mod policy;
mod proliferate;
mod reads;
mod ring;
mod scores;
mod targets;

use std::cell::Cell;

use vellum_engine::card::{Place, Purpose};
use vellum_engine::layout::Queue;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Candidates, Choice, Decision, DecisionKind, GameTable, Layout, Observation, Opt, Seat, Small,
    UnsignedNumber as _, Zone,
};

use crate::values::{CardValues, Knowledge};
use catalog::Catalog;
use reads::{converge_x, miracle_castable};
use scores::ScoreList;

pub use play::{Inline, rollout, rollout_to, soft_rollout, soft_rollout_after, soft_rollout_to};
pub(crate) use play::{RolloutEnd, soft_rollout_after_within, soft_rollout_within};
pub(crate) use policy::Policy;

/// The least value of a permanent worth a removal spell or ability.
pub const REMOVAL_MIN: i32 = 25;

/// The least value of a spell worth countering.
pub const COUNTER_MIN: i32 = 40;

/// The least a card on top of the library must be worth in hand to stay there.
const DRAW_MIN: i32 = 30;

/// The most cards a library may hold for its owner to stop drawing by choice.
const LIBRARY_LOW: usize = 10;

/// The most a land on the battlefield is worth.
const LAND_MAX: i32 = 15;

/// The value and targeting constants the fitter can vary.
#[derive(Clone, Copy, Debug)]
pub struct PolicyWeights {
    pub removal_min: i32,
    pub counter_min: i32,
    pub land_max: i32,
    pub power: i32,
    pub loyalty: i32,
}

impl PolicyWeights {
    pub const TUNED: Self = Self {
        removal_min: REMOVAL_MIN,
        counter_min: COUNTER_MIN,
        land_max: LAND_MAX,
        power: 3,
        loyalty: 4,
    };
}

/// Optional rules for the rollout policy, each off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rules {
    pub hold: bool,
    pub waste: bool,
    /// Appraise alternate-win threats in the combat planner.
    pub walker: bool,
}

/// The rollout policy for one game: its per-card values and rules. Stateless between
/// decisions, so one policy serves both seats, every determinization and every thread.
#[derive(Clone, Debug)]
pub struct RolloutPolicy {
    values: CardValues,
    rules: Rules,
    weights: PolicyWeights,
}

/// One candidate of a decision, objects and options alike.
#[derive(Clone, Copy)]
pub(crate) enum Candidate<L: Layout = Small> {
    Object(L::Slot),
    Option(Opt<L>),
}

impl<L: Layout> Candidate<L> {
    pub(crate) fn option(self) -> Option<Opt<L>> {
        match self {
            Candidate::Option(o) => Some(o),
            Candidate::Object(_) => None,
        }
    }

    pub(crate) fn object(self) -> Option<L::Slot> {
        match self {
            Candidate::Object(slot) | Candidate::Option(Opt::Object(slot)) => Some(slot),
            Candidate::Option(_) => None,
        }
    }
}

impl RolloutPolicy {
    pub fn new(t: &GameTable) -> RolloutPolicy {
        Self::with(t, Knowledge::Tuned)
    }

    /// The policy with the card values of tier `knowledge`.
    pub fn with(t: &GameTable, knowledge: Knowledge) -> RolloutPolicy {
        Self::with_rules(t, knowledge, Rules::default())
    }

    /// The policy with the card values of tier `knowledge` and the given optional rules.
    pub fn with_rules(t: &GameTable, knowledge: Knowledge, rules: Rules) -> RolloutPolicy {
        RolloutPolicy {
            values: CardValues::with(t, knowledge),
            rules,
            weights: if knowledge == Knowledge::Fitted {
                crate::overlay::fitted::WEIGHTS
            } else {
                PolicyWeights::TUNED
            },
        }
    }

    /// Scores decisions using the tuned overlay's flags and candidate fit values.
    pub fn with_fit(
        t: &GameTable,
        rules: Rules,
        weights: PolicyWeights,
        overrides: &[(&str, i16)],
    ) -> Self {
        Self {
            values: CardValues::with_overrides(t, Knowledge::Tuned, overrides),
            rules,
            weights,
        }
    }

    pub(super) fn appraises_walkers(&self) -> bool {
        self.rules.walker
    }

    /// Its card values.
    pub fn values(&self) -> &CardValues {
        &self.values
    }

    /// The rules' view of one decision of `me`'s, for agents that build on them: with
    /// `expert`, valuing permanents as the expert does.
    pub(crate) fn view<'a, L: Layout>(
        &'a self,
        t: &'a GameTable,
        obs: Observation<'a, L>,
        me: Seat,
        expert: bool,
    ) -> Policy<'a, L> {
        Policy {
            values: &self.values,
            t,
            obs,
            me,
            expert,
            rules: self.rules,
            weights: self.weights,
            may_draw: Cell::new(None),
        }
    }

    /// The policy's answer to `d`, seen by `d.decider` in `obs`. A decider who is not the
    /// player the decision belongs to, controlling them this turn, gets the answer the policy
    /// ranks lowest for that player ([`RolloutPolicy::worst`]).
    pub fn choose<L: Layout>(
        &self,
        t: &GameTable,
        obs: Observation<'_, L>,
        d: &Decision<L>,
    ) -> Choice {
        self.decide(t, obs, d, false)
    }

    /// Each candidate's greedy score in decision order. `None` ranks below any score.
    /// When the policy picks an answer directly, only the chosen candidate scores 1.
    pub fn scores<L: Layout>(
        &self,
        t: &GameTable,
        obs: Observation<'_, L>,
        d: &Decision<L>,
    ) -> Vec<Option<i32>> {
        let mut scores = ScoreList::new();
        self.decide_by(t, obs, d, false, &mut Pick::Scores(&mut scores));
        scores.as_slice().to_vec()
    }

    /// The candidate of `d` the policy ranks lowest for `d.player`, the first of equals,
    /// which a player controlling them answers with ([CR 724.5]: the controller "makes all
    /// choices and decisions the controlled player is allowed to make"): legal, and with no
    /// claim to strength. A candidate the policy scores `None` is chosen only if all are.
    /// Out of line, so a game no player controls pays for the test alone.
    ///
    /// [CR 724.5]: https://yawgatog.com/resources/magic-rules/#R7245
    #[cold]
    #[inline(never)]
    fn worst<L: Layout>(
        &self,
        t: &GameTable,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        expert: bool,
    ) -> Choice {
        let mut scores = ScoreList::new();
        self.decide_by(t, obs, d, expert, &mut Pick::Scores(&mut scores));
        let mut bottom = (0, i32::MAX);
        for (i, &s) in scores.as_slice().iter().enumerate() {
            if let Some(s) = s
                && s < bottom.1
            {
                bottom = (i, s);
            }
        }
        Choice(bottom.0 as u16)
    }

    /// The policy's answer to `d`, with `expert`, valuing permanents as the expert does.
    pub(crate) fn decide<L: Layout>(
        &self,
        t: &GameTable,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        expert: bool,
    ) -> Choice {
        self.decide_by(t, obs, d, expert, &mut Pick::Best)
    }

    /// The policy's answer to `d` as a search's rollout plays it: each candidate drawn with
    /// a weight of exp(score / temperature) ([`Softmax`]) wherever the rules score candidates
    /// by value, so that two rollouts from one position need not play the same game.
    pub fn choose_soft<L: Layout>(
        &self,
        t: &GameTable,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        soft: &mut Softmax<'_>,
    ) -> Choice {
        self.decide_by(t, obs, d, false, &mut Pick::Soft(soft))
    }

    /// The rules' answer to `d`, its scores made a choice by `pick`. The policy picks
    /// one answer directly for yes/no decisions and numbers, even in a softmax rollout.
    #[allow(clippy::too_many_lines)] // One exhaustive match, an arm per decision kind.
    fn decide_by<L: Layout>(
        &self,
        t: &GameTable,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        expert: bool,
        pick: &mut Pick<'_, '_>,
    ) -> Choice {
        if d.decider != d.player && !matches!(pick, Pick::Scores(_)) {
            return self.worst(t, obs, d, expert);
        }
        let p = self.view(t, obs, d.player, expert);
        if t.can_any([
            vellum_engine::table::Capability::AlternativeCostRule,
            vellum_engine::table::Capability::Phyrexian,
            vellum_engine::table::Capability::AbilityUsedThisTurn,
        ]) && let Some(choice) = policy::special_choice(&p, d, pick)
        {
            return choice;
        }
        match d.kind {
            DecisionKind::Priority => pick.choose(d, |c| c.option().map(|o| p.action(o))),
            // A cast offered during a resolution cannot be held for a later step.
            DecisionKind::CastOffer => pick.choose(d, |c| match c.option() {
                Some(Opt::Cast { slot, face, costs }) => Some(p.cast(slot, face, costs)),
                Some(Opt::Pass) => Some(0),
                _ => None,
            }),
            DecisionKind::PlayOrDraw => {
                pick.choose_fixed(d, |c| Some(i32::from(c.option() == Some(Opt::Play))))
            }
            DecisionKind::KeepOrMulligan => {
                let keep = p.keep();
                pick.choose_fixed(d, |c| Some(mulligan_score(keep, c.option())))
            }
            // A "may" is taken; life for an untapped land is paid only from above 10, and a
            // process that may be repeated (Ad Nauseam's, which costs life) goes on only from
            // above 10 as well; life for an "unless" (cumulative upkeep's) is paid only while
            // more than 5 would be left, and a card is revealed for miracle only when its
            // miracle cost could be paid; mana an effect offers (`Purpose::MayPay`) is paid; a
            // commander goes to the command zone (`Purpose::CommandZone`), where it can be cast
            // again; a fight is chosen unless only our creature would die (`Purpose::Fight`).
            DecisionKind::YesNo => {
                let yes = match d.prompt.purpose {
                    Purpose::PayLife | Purpose::Repeat => {
                        obs.player(p.me).life() > L::Life::from(10u8)
                    }
                    Purpose::UnlessPaysLife => {
                        use vellum_engine::Number as _;
                        let life = obs.player(p.me).life().to_i64();
                        life - i64::from(d.prompt.count) > 5
                    }
                    Purpose::Miracle => miracle_castable(t, obs, d),
                    // Fabricate's counters go on a creature with toughness 2 or more, which
                    // they make harder to kill; a smaller one makes Servos.
                    Purpose::Fabricate => d.about.sole().is_some_and(|slot| {
                        use vellum_engine::Number as _;
                        obs.derived(slot).toughness.to_i64() >= 2
                    }),
                    Purpose::Fight => p.fight_worth(d),
                    Purpose::Discard
                        if d.prompt.part == vellum_engine::card::Part::Instead
                            && t.can(vellum_engine::table::Capability::Dungeons)
                            && t.can(vellum_engine::table::Capability::AlternativeCostRule) =>
                    {
                        !dungeon::keep_venturer(t, obs, d)
                    }
                    _ => true,
                };
                pick.choose_fixed(d, |c| {
                    Some(i32::from((c.option() == Some(Opt::Yes)) == yes))
                })
            }
            // A card leaving the player's own hand (a mulligan's, a discard's) is the one least
            // worth holding; anything else is taken by its value, as the legend to keep. Two
            // costs are paid with the least: a crew's creatures, an exile cost's cards.
            DecisionKind::ChooseObject if d.prompt.purpose == Purpose::RingBearer => {
                p.ring_bearer(d, pick)
            }
            DecisionKind::ChooseObject if let Some(catalog) = Catalog::of(&p, d) => {
                pick.choose_fixed(d, |c| catalog.score(c))
            }
            // A permanent to sacrifice by an effect's count, as annihilator's "defending player
            // sacrifices six permanents": a nonland one, the first offered, and a land only
            // when nothing else is left, so that a pick of six costs six passes and the seat
            // keeps its mana. Its scores are fixed, even in a softmax rollout.
            DecisionKind::ChooseObject if d.prompt.purpose == Purpose::Blight => p.blight(d, pick),
            DecisionKind::ChooseObject if d.prompt.purpose == Purpose::Sacrifice => pick
                .choose_fixed(d, |c| {
                    let slot = c.object()?;
                    Some(i32::from(
                        !obs.derived(slot)
                            .types
                            .intersects(vellum_engine::card::Types::LAND),
                    ))
                }),
            // A search of more than a library, as Doomsday's of "your library and graveyard":
            // the first library card the decision lists, with nothing scored, so that a pick among sixty
            // or more cards costs one pass over them.
            DecisionKind::ChooseObject
                if d.prompt.purpose == Purpose::Search
                    && let Some(first) = beyond_library(obs, d) =>
            {
                pick.fixed(d, first)
            }
            DecisionKind::ChooseObject => pick.choose(d, |c| match c {
                Candidate::Option(Opt::Cast { slot, face, costs }) => {
                    Some(search_cast(&p, slot, face, costs))
                }
                _ => c.object().map(|slot| {
                    let o = obs.object(slot);
                    match d.prompt.purpose {
                        // A crew's creatures, and the unblocked attacker a ninjutsu cost
                        // returns to its owner's hand: the least valuable.
                        Purpose::Crew | Purpose::Saddle => -p.value(slot),
                        Purpose::Station => p.station_pick(slot),
                        Purpose::ReturnToHandCost => p.return_cost(slot),
                        // Craft's materials: a permanent only after every graveyard card.
                        Purpose::ExileCost if o.zone() == Zone::Battlefield => {
                            p.material_permanent(slot)
                        }
                        Purpose::ExileCost | Purpose::ExileOtherCost => -p.in_hand(slot),
                        _ if o.zone() == Zone::Hand && o.owner() == Some(p.me) => -p.in_hand(slot),
                        // KeepByType offers permanents to keep, so use their full board value.
                        _ => p.value(slot),
                    }
                }),
            }),
            // A sacrifice the seat may end at once, as devour's and exploit's: only the seat's
            // creature tokens with power 1 or less, which are worth least, then the end. Its
            // scores are fixed, so a devour over many creatures is one pass a pick.
            DecisionKind::ChooseUpTo if d.prompt.purpose == Purpose::Sacrifice => pick
                .choose_fixed(d, |c| match c.object() {
                    Some(slot) => small_token(obs, p.me, slot).then_some(1),
                    None => Some(0),
                }),
            // A proliferate's end comes first, so the default would never proliferate.
            DecisionKind::ChooseUpTo if d.prompt.purpose == Purpose::Proliferate => {
                p.proliferate(d, pick)
            }
            // A splice's end comes first: rollouts splice nothing.
            DecisionKind::ChooseUpTo if d.prompt.purpose == Purpose::Splice => {
                pick.choose_fixed(d, |c| Some(i32::from(c.option() == Some(Opt::Done))))
            }
            DecisionKind::ChooseUpTo => pick.choose(d, |c| match c {
                Candidate::Option(Opt::Cast { slot, face, costs }) => {
                    Some(search_cast(&p, slot, face, costs))
                }
                _ => match c.object() {
                    Some(slot) => up_to(&p, obs, d, slot),
                    None => Some(0),
                },
            }),
            DecisionKind::Attacker => pick.choose(d, |c| match c.option() {
                Some(Opt::Attack { slot, .. }) => p.attack_score(slot),
                // Its members score alike, so where the policy would attack with one it
                // attacks with all of them in one pick.
                Some(Opt::AttackAll(slot)) => p.attack_score(slot).map(|score| score + 1),
                Some(Opt::Done) => Some(0),
                _ => None,
            }),
            DecisionKind::AttackTarget => pick.choose(d, |c| match c.option() {
                // The one defending player of a game of two.
                Some(Opt::Defender(None)) => {
                    Some(if obs.player(p.leader()).life() <= L::Life::from(6u8) {
                        1000
                    } else {
                        0
                    })
                }
                Some(Opt::AttackPlayer(seat)) => Some(p.player_target(seat, d.about.sole())),
                Some(Opt::Defender(Some(walker))) => Some(p.walker_target(walker, d.about.sole())),
                _ => None,
            }),
            DecisionKind::Blocker => pick.choose(d, |c| match c.option() {
                Some(Opt::Block(blocker)) => p.best_block(blocker),
                _ => Some(0),
            }),
            DecisionKind::BlockTarget => {
                let blocker = d.about.sole();
                pick.choose(d, |c| {
                    let attacker = c.object()?;
                    Some(blocker.and_then(|b| p.block(b, attacker)).unwrap_or(0))
                })
            }
            // Either player may divide combat damage: lethal picks name opposing creatures,
            // while exact shares (with banding) assign a number to the creature named in `about`,
            // which may be our own or the opponent's.
            DecisionKind::DamageDivision => pick.choose(d, |c| match c.option() {
                Some(Opt::Lethal(recipient)) => Some(1 + p.value(recipient)),
                Some(Opt::Number(a)) => Some(p.damage_share(d.about.sole(), a.to_u8_saturating())),
                _ => Some(0),
            }),
            DecisionKind::Target => {
                let friendly = p.targeting_friendly(d);
                pick.choose(d, |c| Some(p.target(c, friendly)))
            }
            DecisionKind::TargetCount => {
                let sign = p
                    .targeting()
                    .and_then(|(s, f)| p.best_target(s, f))
                    .map_or(-1, |_| 1);
                pick.choose_fixed(d, |c| match c.option() {
                    Some(Opt::Number(n)) => Some(sign * n.to_i32_saturating()),
                    _ => None,
                })
            }
            DecisionKind::Mode if d.prompt.purpose == Purpose::PhyrexianCost => {
                p.phyrexian_mode(d, pick)
            }
            DecisionKind::Mode if d.prompt.purpose == Purpose::CostChoice => p.cost_choice(d, pick),
            DecisionKind::Mode if d.prompt.purpose == Purpose::Replicate => {
                p.replicate_mode(d, pick)
            }
            DecisionKind::Mode if d.prompt.purpose == Purpose::PayAnyCounters => {
                p.pay_any_counters(d, obs.resolving_ability(t), pick)
            }
            DecisionKind::Mode
                if matches!(d.prompt.purpose, Purpose::Dungeon | Purpose::Room)
                    && t.can(vellum_engine::table::Capability::Dungeons) =>
            {
                dungeon::choose(t, obs, d, pick)
            }
            // The first option would discard a card whenever no Lesson card is outside the game.
            DecisionKind::Mode if d.prompt.purpose == Purpose::Learn => p.learn(d, pick),
            DecisionKind::Mode => pick.choose(d, |_| Some(0)),
            // The most X, or as many as more colors could count for a spell reading colors spent.
            DecisionKind::X => {
                let target = converge_x(t, obs, d).map(i32::from);
                pick.choose_fixed(d, |c| match c.option() {
                    Some(Opt::Number(n)) => {
                        let v = n.to_i32_saturating();
                        Some(target.map_or(v, |x| -(v - x).abs()))
                    }
                    _ => None,
                })
            }
            // The first: a cost that offers permanents in place of mana lists mana first.
            DecisionKind::TriggerOrder | DecisionKind::PaymentPlan | DecisionKind::ManaPayment => {
                pick.fixed(d, Choice(0))
            }
        }
    }
}

/// The candidate with the highest score, the first of equals. A candidate scored `None` is
/// never chosen over one with a score; when none has one, the first is.
pub(crate) fn best<L: Layout>(
    d: &Decision<L>,
    mut score: impl FnMut(Candidate<L>) -> Option<i32>,
) -> Choice {
    let mut top = (0, i32::MIN);
    let mut consider = |i: usize, c: Candidate<L>| {
        if let Some(s) = score(c)
            && s > top.1
        {
            top = (i, s);
        }
    };
    for_each(d, &mut consider);
    Choice(top.0 as u16)
}

/// How a decision's scores become a choice.
enum Pick<'s, 'r> {
    /// The highest score, the first of equals ([`best`]).
    Best,
    /// A draw by the scores ([`Softmax`]).
    Soft(&'s mut Softmax<'r>),
    /// Collects the greedy scores in candidate order.
    Scores(&'s mut ScoreList),
}

/// Score for a keep-or-mulligan option: keep when the policy keeps, otherwise prefer a free
/// mulligan over a regular one whenever it is offered.
fn mulligan_score<L: Layout>(keep: bool, option: Option<Opt<L>>) -> i32 {
    match option {
        Some(Opt::Keep) if keep => 2,
        Some(Opt::FreeMulligan) if !keep => 2,
        Some(Opt::Mulligan) if !keep => 1,
        _ => 0,
    }
}

/// Finding the first card ends the casting window during a search, so cast a worthwhile spell
/// from the library before taking a found card.
fn search_cast<L: Layout>(
    p: &Policy<'_, L>,
    slot: L::Slot,
    face: vellum_engine::card::FaceIx,
    costs: vellum_engine::card::Castings,
) -> i32 {
    let v = p.cast(slot, face, costs);
    if v > 0 { 1000 + v } else { 0 }
}

/// Of a search whose candidates are not all in a library, the first candidate in a library in
/// the decision's order, or the first candidate when none is in one. `None` for a search of a
/// library alone, which the policy scores as any other. It reads only which zone each candidate
/// is in, which the deciding player sees. A candidate's depth in its library would tell the
/// library's hidden order, which matters when this policy plays the true game (`GreedyAgent`).
fn beyond_library<L: Layout>(obs: Observation<'_, L>, d: &Decision<L>) -> Option<Choice> {
    let mut beyond = false;
    let mut first: Option<usize> = None;
    for_each(d, |i, c| {
        let Some(slot) = c.object() else {
            return;
        };
        if obs.object(slot).zone() != Zone::Library {
            beyond = true;
        } else if first.is_none() {
            first = Some(i);
        }
    });
    beyond.then(|| Choice(first.unwrap_or(0) as u16))
}

/// Whether `slot` is a creature token `me` controls with power 1 or less, the only permanent
/// a rollout gives up to an optional sacrifice.
fn small_token<L: Layout>(obs: Observation<'_, L>, me: Seat, slot: L::Slot) -> bool {
    use vellum_engine::Number as _;
    let derived = obs.derived(slot);
    obs.object(slot).is_token()
        && obs.controller(slot) == me
        && derived.types.contains(vellum_engine::card::Types::CREATURE)
        && { derived.power }.to_i64() <= 1
}

/// A [`DecisionKind::ChooseUpTo`] candidate's score, or none when it is not worth taking.
/// Take the best cards a search finds or a library choice offers for the hand. A scry
/// sends cards to the bottom when they are not worth drawing. Every action from an opening
/// hand is taken (see CR 103.6). Other choices, such as lands to untap, rank candidates by
/// their value. With waste, decline to help an opponent's permanent.
fn up_to<L: Layout>(
    p: &Policy<'_, L>,
    obs: Observation<'_, L>,
    d: &Decision<L>,
    slot: L::Slot,
) -> Option<i32> {
    let zone = obs.object(slot).zone();
    // Every action from an opening hand is taken: each card scores above the end.
    if d.prompt.purpose == Purpose::OpeningHand {
        return Some(1);
    }
    if d.prompt.purpose == Purpose::Search {
        Some(1 + p.in_hand(slot).max(0))
    } else if zone == Zone::Library {
        let value = p.in_hand(slot);
        Some(match d.prompt.places[0] {
            Place::Hand => 1 + value.max(0),
            _ => DRAW_MIN - value,
        })
    } else if p.rules.waste && zone == Zone::Battlefield && obs.controller(slot) != p.me {
        None
    } else if matches!(
        d.prompt.purpose,
        Purpose::ExileCost | Purpose::ExileOtherCost
    ) {
        // Cards exiled for "any number of cards with N card types among them": until there are
        // enough, the least valuable card that adds a type; then the end, which scores 0, so
        // nothing more is exiled than the cost needs.
        Some(-1 - p.in_hand(slot).max(0))
    } else if d.prompt.purpose == Purpose::Replace && zone == Zone::Battlefield {
        // A permanent offered to replace the start of a turn, as Time Vault's untap, costs the
        // whole turn it skips, and its untap waits for the next turn that begins: take the
        // turn. Two players who each skip a turn this way would otherwise skip every turn
        // after it, the untaps waiting for a turn that never begins.
        None
    } else {
        Some(p.value(slot))
    }
}

impl Pick<'_, '_> {
    fn choose<L: Layout>(
        &mut self,
        d: &Decision<L>,
        mut score: impl FnMut(Candidate<L>) -> Option<i32>,
    ) -> Choice {
        match self {
            Pick::Best => best(d, score),
            Pick::Soft(soft) => soft.choose(d, score),
            Pick::Scores(scores) => best(d, |candidate| {
                let value = score(candidate);
                scores.push(value);
                value
            }),
        }
    }

    fn fixed<L: Layout>(&mut self, d: &Decision<L>, choice: Choice) -> Choice {
        if let Pick::Scores(scores) = self {
            for i in 0..d.len() {
                scores.push(Some(i32::from(i == usize::from(choice.index()))));
            }
        }
        choice
    }

    pub(super) fn choose_fixed<L: Layout>(
        &mut self,
        d: &Decision<L>,
        score: impl FnMut(Candidate<L>) -> Option<i32>,
    ) -> Choice {
        self.fixed(d, best(d, score))
    }
}

/// Softmax rollouts for search: a candidate is drawn with a weight of exp((score − best
/// score) / temperature), so the greedy answer stays the likeliest and one a few points behind
/// it is played now and then. A greedy rollout is a fixed function of the position, so in a
/// world the search fully knows every rollout from a node replays one game and the tree
/// learns to exploit that one line; a drawn rollout is a distribution over games, as a world
/// it does not know is. A candidate scored `None` is never drawn while one has a score, nor
/// is one that ties an earlier candidate.
#[derive(Debug)]
pub struct Softmax<'r> {
    pub rng: &'r mut SplitMix64,
    /// In score points: a candidate this far behind the best is drawn 1/e as often.
    pub temperature: f64,
}

impl Softmax<'_> {
    fn choose<L: Layout>(
        &mut self,
        d: &Decision<L>,
        mut score: impl FnMut(Candidate<L>) -> Option<i32>,
    ) -> Choice {
        let mut scores = ScoreList::new();
        let mut top = i32::MIN;
        let mut consider = |_: usize, c: Candidate<L>| {
            let s = score(c);
            if let Some(s) = s {
                top = top.max(s);
            }
            scores.push(s);
        };
        for_each(d, &mut consider);
        if top == i32::MIN {
            return Choice(0);
        }
        // Equals are drawn as one, as the first of them: greedy plays the first of equals, and
        // the options it scores 0 (passing, a mana ability, a card it never casts) are not
        // alternatives to passing.
        let scores = scores.as_slice();
        let n = scores.len();
        let weight = |i: usize| match scores[i] {
            Some(s) if !scores[..i].contains(&Some(s)) => {
                (f64::from(s - top) / self.temperature).exp()
            }
            _ => 0.0,
        };
        let total: f64 = (0..n).map(weight).sum();
        // A uniform draw in [0, total), from the top 53 bits.
        let mut u = (self.rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * total;
        let mut last = 0;
        for i in 0..n {
            let w = weight(i);
            if w > 0.0 {
                last = i;
                if u < w {
                    return Choice(i as u16);
                }
                u -= w;
            }
        }
        // Rounding left the draw past the last weight.
        Choice(last as u16)
    }
}

/// Calls `f` with each candidate of `d` and its index.
fn for_each<L: Layout>(d: &Decision<L>, mut f: impl FnMut(usize, Candidate<L>)) {
    match &d.candidates {
        Candidates::Objects(_) => (d.object_candidates())
            .enumerate()
            .for_each(|(i, slot)| f(i, Candidate::Object(slot))),
        Candidates::Options(o) => o
            .iter()
            .enumerate()
            .for_each(|(i, &opt)| f(i, Candidate::Option(opt))),
        Candidates::NumberRange(_) => d
            .candidates
            .options()
            .enumerate()
            .for_each(|(i, opt)| f(i, Candidate::Option(opt))),
        Candidates::Catalog(p) => p
            .numbers()
            .enumerate()
            .for_each(|(i, n)| f(i, Candidate::Option(Opt::Number(n.into())))),
    }
}
