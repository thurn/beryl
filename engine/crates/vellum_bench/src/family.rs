//! The present-cost benchmark: what a family of cards costs a rollout while one of them is in
//! play (`docs/benchmarking.md`, "The present-cost gate").
//!
//! A family is a few cards swapped into [`WU_CONTROL`] ([`Family`], [`FAMILIES`]). Its
//! positions are cut from seeded games between greedy agents playing that deck, each with a
//! card of the family on the battlefield, on the stack or the source of an effect in force.
//! Convoke positions instead hold a convoke spell in hand and several creatures of two colors
//! ([`FamilyWorkload::new`]). Each position is rolled out under the rollout policy, and every
//! step of every rollout is paired: from the state S the rollout is at, [`control`] builds S',
//! the same state with the family taken out, and the rollout's choice is applied to both and
//! the game advanced to the next decision, each in a function of its own
//! (`present_step`, `control_step`), which is what Callgrind counts. The rollout goes on
//! from S; S' is dropped. Rollouts with and without the family would play different games, and
//! a game with more combat or more passes moves the instructions per decision by more than a
//! mechanism does; a step from one state isolates the mechanism.
//! A preflight plays each start in `Small` with collection off. A rollout that stalls for
//! capacity is then paired from its original start widened into `Large`.
//!
//! The control replaces each permanent and spell of the family with its stand-in
//! ([`stand_in`]), the same card with no static or triggered ability and no keyword, and ends
//! every effect a card of the family created. A card of the family in a hand, a library or a
//! graveyard stays, except that convoke and improvise spells in hand are replaced too: their
//! keywords change what can be paid before they are cast.
//!
//! The control runs on a table of its own ([`control_table`]): the same cards under the same
//! indices, with the capabilities ([`vellum_engine::table::Capability`]) the game would have if
//! no card of the family, no stand-in and no token only they make were in it. Stand-ins and
//! tokens can retain capabilities for choices they still offer. The engine
//! switches a path on for every game whose cards can use it (banding's combat, a turn plan, a
//! split card's characteristics), so a control on the present table would pay for every path
//! the family switches on, and the ratio would see only what its permanents' abilities do.

mod hand;
mod list;

use std::hint::black_box;

use vellum_cards::CARDS;
use vellum_cards::decks::WU_CONTROL;
use vellum_engine::Number as _;
use vellum_engine::card::{
    Ability, AbilityIx, AbilityKind, Behavior, CardDef, CastingOption, Effect, Face, Keywords,
    ObjectAbility,
};
use vellum_engine::state::{Affects, CastStep, Payload, Pending};
use vellum_engine::{
    CardId, CardIx, Choice, Decision, DecisionKind, Format, GameTable, Layout, Observation,
    Outcome, Profile, Replay, Scratch, StallReason, State, Step, Stops, Zone, apply, apply_decided,
    next, observe, rederive,
};
use vellum_search::{Agent, AgentDecision, GreedyAgent, Inline, RolloutPolicy, rollout};
use vellum_session::save::Chosen;

use crate::rollout::SEED;

/// A family: cards swapped into [`WU_CONTROL`], each `(count, card, replaced)`: `count` copies of
/// `card` in place of as many of `replaced`, so the deck keeps its size.
#[derive(Clone, Copy, Debug)]
pub struct Family {
    /// The name `just count-gate --family` takes: its file's name.
    pub name: &'static str,
    pub swaps: &'static [(u8, &'static str, &'static str)],
    /// Each group must have a permanent controlled by the same player in a position.
    pub board_groups: &'static [&'static [&'static str]],
}

/// Every family with a corpus: each family file in `vellum_card_names/families` with a
/// `[present-cost]` table, which holds the family's swaps and its bar. Adding a family is
/// adding its file (`docs/benchmarking.md`).
pub use list::FAMILIES;

/// The family called `name`.
pub fn family(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.name == name)
}

/// Positions a family's corpus keeps, at most.
pub const POSITIONS: usize = 12;

/// Games a family's corpus is cut from, at most, if fewer positions turn up.
pub const MAX_GAMES: u64 = 48;

/// Positions one game gives, at most: the first decision with a card of the family in play,
/// often the turn it arrives, then the first decision of every [`EVERY`]th turn after while
/// one is.
pub const PER_GAME: usize = 3;

/// Turns between the positions one game gives.
pub const EVERY: u16 = 3;

/// Rollouts per position, each from a copy reseeded so they diverge.
pub const ROLLOUTS: u64 = 2;

impl Family {
    /// [`WU_CONTROL`] with the family's cards swapped in.
    pub fn deck(&self) -> Vec<(u8, &'static str)> {
        let mut deck: Vec<(u8, &'static str)> = WU_CONTROL.to_vec();
        for &(count, card, replaced) in self.swaps {
            let out = deck
                .iter_mut()
                .find(|(_, name)| *name == replaced)
                .unwrap_or_else(|| panic!("{replaced} is not in the WU deck"));
            out.0 = out
                .0
                .checked_sub(count)
                .unwrap_or_else(|| panic!("the WU deck has too few {replaced}"));
            match deck.iter_mut().find(|(_, name)| *name == card) {
                Some(entry) => entry.0 += count,
                None => deck.push((count, card)),
            }
        }
        deck.retain(|&(count, _)| count > 0);
        deck
    }

    /// The family's distinct cards.
    pub fn cards(&self) -> Vec<&'static CardDef> {
        let mut defs: Vec<&'static CardDef> = Vec::new();
        for &(_, card, _) in self.swaps {
            let def = CARDS.get(card).unwrap_or_else(|| panic!("no card {card}"));
            if !defs.iter().any(|d| std::ptr::eq(*d, def)) {
                defs.push(def);
            }
        }
        defs
    }
}

/// `def` with every static and triggered ability and every keyword taken off each face: a card
/// of the same name, cost, types and size that does nothing while it is a permanent. Its spell,
/// activated and mana abilities stay, so a spell of it resolves as one of `def` would, and an
/// activation of it is the same choice in a save's terms (an activated ability is named by its
/// place among those, `vellum_session::save`). Flashback and other casting options stay unless
/// they implement a keyword being removed. Leaked: a game table holds `'static` cards.
pub fn stand_in(def: &'static CardDef) -> &'static CardDef {
    let faces: Vec<Face> = def
        .faces
        .iter()
        .map(|face| {
            let kept = |a: &&Ability| {
                a.trigger().is_some_and(|t| t.delayed)
                    || !matches!(
                        a.kind(),
                        AbilityKind::Static
                            | AbilityKind::Replacement
                            | AbilityKind::Triggered
                            | AbilityKind::ManaChange
                    )
            };
            // An effect names a delayed or reflexive ability of its face by index (Grist's
            // minus-two ability names its reflexive trigger), and a casting option (overload,
            // mutate) names the face's ability it adds the same way. So an ability before the
            // last delayed one that is dropped leaves an inert spell ability in its place, which
            // keeps every index; the abilities after the last delayed one are dropped outright.
            let keep_through = face
                .abilities
                .iter()
                .rposition(|a| a.trigger().is_some_and(|t| t.delayed))
                .map_or(0, |last| last + 1);
            let abilities: Vec<Ability> = face
                .abilities
                .iter()
                .enumerate()
                .filter(|(i, a)| *i < keep_through || kept(a))
                .map(|(_, a)| if kept(&a) { *a } else { Ability::spell() })
                .collect();
            let moved = |ability: AbilityIx| {
                let before = face.abilities[..ability.index()]
                    .iter()
                    .enumerate()
                    .filter(|(i, a)| *i < keep_through || kept(a))
                    .count();
                AbilityIx::new(u8::try_from(before).expect("a face has few abilities"))
            };
            let casting: Vec<CastingOption> = face
                .casting
                .iter()
                // Replicate adds both a cast-time choice and a trigger. The control keeps
                // the underlying spell and removes both parts of that keyword.
                .filter(|option| !matches!(option, CastingOption::Replicate(_)))
                .map(|&option| match option {
                    CastingOption::Overload { cost, ability } => CastingOption::Overload {
                        cost,
                        ability: moved(ability),
                    },
                    CastingOption::Mutate { cost, ability } => CastingOption::Mutate {
                        cost,
                        ability: moved(ability),
                    },
                    other => other,
                })
                .collect();
            Face {
                keywords: Keywords::NONE,
                abilities: abilities.leak(),
                casting: casting.leak(),
                ..*face
            }
        })
        .collect();
    Box::leak(Box::new(CardDef {
        name: def.name,
        shape: def.shape,
        faces: faces.leak(),
        tokens: def.tokens,
    }))
}

/// A family in one game table: each of its cards' game index beside its stand-in's.
#[derive(Clone, Debug)]
pub struct InTable {
    pub pairs: Vec<(CardIx, CardIx)>,
    /// Whether merged and phased-out permanents make a position (the identity family).
    pub identity: bool,
    hand: bool,
    /// Keep lending positions only when an activated ability is actually lent.
    pub lent_abilities: bool,
    board_groups: &'static [&'static [&'static str]],
    /// Minimum grant rows required in a sampled position.
    pub min_grants: usize,
    /// The landfall card whose controller must have six lands in a sampled position.
    pub swarm: Option<CardIx>,
}

impl InTable {
    /// The family's deck, both seats, in a table that also holds the stand-ins.
    pub fn table(family: &Family) -> (GameTable, InTable) {
        let deck = family.deck();
        let cards = family.cards();
        let stand_ins: Vec<&'static CardDef> = cards.iter().map(|&def| stand_in(def)).collect();
        let t = GameTable::with_extra(Format::CONSTRUCTED, &CARDS, [&deck, &deck], &stand_ins)
            .expect("the family's deck makes a table");
        let pairs: Vec<_> = cards
            .iter()
            .zip(&stand_ins)
            .map(|(&card, &stand_in)| {
                (
                    t.index_of(card).expect("the card is in its deck"),
                    t.index_of(stand_in).expect("the stand-in is an extra"),
                )
            })
            .collect();
        let swarm = (family.name == "swarm").then(|| pairs[0].0);
        (
            t,
            InTable {
                pairs,
                identity: family.name == "identity",
                hand: family.name == "convoke",
                lent_abilities: family.name == "lent-abilities",
                board_groups: family.board_groups,
                min_grants: if family.name == "grants" { 4 } else { 0 },
                swarm,
            },
        )
    }

    fn stand_in_of<C: CardId>(&self, card: C) -> Option<C> {
        self.pairs
            .iter()
            .find(|&&(of, _)| of.index() == card.index())
            .map(|&(_, stand_in)| C::from_index(stand_in.index()))
    }

    /// The permanents and spells in `s` that are cards of the family, each with its stand-in.
    fn objects<L: Layout>(&self, s: &State<L>) -> Vec<(L::Slot, L::Card)> {
        let mut found = Vec::new();
        let mut look = |slot| {
            // A permanent or a spell always has an owner.
            let Some(owner) = s.object(slot).owner() else {
                return;
            };
            if let Some(stand_in) = Observation::new(s, owner)
                .card(slot)
                .and_then(|card| self.stand_in_of(card))
            {
                found.push((slot, stand_in));
            }
        };
        for (slot, _) in s.permanents_with_derived() {
            look(slot);
        }
        for entry in s.stack() {
            if let Some(spell) = entry.spell()
                && s.object(spell.slot).zone() == Zone::Stack
            {
                look(spell.slot);
            }
        }
        found
    }

    /// Whether a card of the family is in play in `s`: a permanent, a spell, or the source of
    /// an effect in force. For the identity family a merged permanent (one with cards under it)
    /// or a phased-out permanent counts too: they are what its cards make.
    pub fn in_play(&self, s: &State) -> bool {
        !self.objects(s).is_empty()
            || (self.identity
                && (!s.phased_out().is_empty()
                    || s.permanents_with_derived()
                        .any(|(slot, _)| s.pile(slot).next().is_some())))
            || s.effects()
                .iter()
                .any(|e| self.stand_in_of(e.source).is_some())
    }
}

/// The control's table: `t` with the capabilities it would have if the cards of `family`,
/// their stand-ins and every token or emblem that only they make were in no deck. A stand-in
/// normally counts as out because it keeps its card's spell and activated abilities (Time
/// Stop's stand-in still ends the turn).
///
/// A stand-in or token with a mana ability, a modal ability, an effect that uses player
/// counters or a graveyard casting option stays in the capability scan.
/// The control can still use those abilities and options and needs the capabilities that
/// select their paths. A token stays because the control state turns only cards into stand-ins,
/// so a token the family made before the position is still on the battlefield. Without the
/// capability the engine's checks disagree with each other: an Eldrazi Spawn that Malevolent
/// Rumble made sacrifices itself for mana without {T}, which the mana solver plans only under
/// `Capability::SacrificeAlternative`, and Eldrazi Temple's stand-in makes mana that can be
/// spent only on colorless Eldrazi spells, so casting a spell with it offers the spell and then
/// finds no X it can pay. A plain mana ability selects no path, so keeping its card costs the
/// control nothing.
pub fn control_table(t: &GameTable, family: &InTable) -> GameTable {
    let needs_capability = |card: CardIx| {
        t.def(card).faces.iter().any(|face| {
            face.casting.iter().any(|option| {
                matches!(
                    option,
                    CastingOption::Flashback { .. } | CastingOption::Escape { .. }
                )
            }) || face.abilities.iter().any(|ability| {
                ability.kind() == AbilityKind::Mana
                    || ability.modes().is_some()
                    || matches!(ability.body(), Behavior::Data(effect) if effect.any(&|node| {
                        matches!(
                            node,
                            Effect::AddPlayerCounters { .. }
                                | Effect::MayPayCounters { .. }
                                | Effect::MayPayAnyCounters { .. }
                        )
                    }))
            })
        })
    };
    let mut without: Vec<CardIx> = family
        .pairs
        .iter()
        .flat_map(|&(card, stand_in)| {
            [
                Some(card),
                (!needs_capability(stand_in)).then_some(stand_in),
            ]
            .into_iter()
            .flatten()
        })
        .collect();
    let made_by = |cards: &mut dyn Iterator<Item = CardIx>| {
        let mut made = Vec::new();
        for card in cards {
            t.def(card)
                .creates(&mut |def| made.extend(t.index_of::<CardIx>(def)));
        }
        made
    };
    let only_theirs = made_by(&mut without.iter().copied());
    let others = made_by(&mut t.indices::<CardIx>().filter(|c| !without.contains(c)));
    without.extend(
        only_theirs
            .into_iter()
            .filter(|&c| !others.contains(&c) && !needs_capability(c)),
    );
    t.without_capabilities_of(&without)
}

/// The control state: `s` with the family taken out, its layer results current under the
/// control's table `tc` ([`control_table`]). Each permanent and spell of the family becomes its
/// stand-in, every effect a card of the family created ends, and every tracker and count that
/// no card of `tc` reads is forgotten. Nothing else changes. `None` if the recompute had no
/// room.
///
/// The swaps are recomputed under the present table `t` first: a list the layers keep only in
/// a game with the capability, such as the effects that reach other zones, is rebuilt there
/// without the family's, and a recompute under `tc` would leave it as it was.
pub fn control<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    tc: &GameTable,
    family: &InTable,
) -> Option<State<L>> {
    // A question about which of several legendary permanents to keep is asked of a state with
    // such a group, which the control has no longer if a copy by the family was in it.
    if matches!(
        s.pending(),
        vellum_engine::state::Pending::LegendRule { .. }
    ) && s
        .effects()
        .iter()
        .any(|e| family.stand_in_of(e.source).is_some())
    {
        return None;
    }
    // A spell whose replicate choice or payment is already in progress has a casting
    // step its stand-in cannot reach. Its control cannot continue from that state.
    if let Pending::Casting(casting) = s.pending()
        && (matches!(casting.step, CastStep::Replicate { .. }) || !casting.replicates.is_zero())
        && !tc.can(vellum_engine::table::Capability::Replicate)
    {
        return None;
    }
    // A merged permanent (CR 731.2) is held together by a copy effect whose source is the card
    // that merged with it, such as Gemrazer cast for mutate. Its other cards wait in the merged
    // zone, each with a `Memo::PartOf` naming it. Ending that effect, as `end_effects_from`
    // below does, clears the permanent's `Flag::Copy` but leaves those memos, and the kernel
    // moves a leaving permanent's other cards with it only while that flag is set. Once the
    // permanent left the battlefield, its cards would stay in the merged zone as part of a
    // permanent that has gone. The control cannot undo a merge, so such a state has none.
    if s.effects().iter().any(|e| {
        family.stand_in_of(e.source).is_some()
            && matches!(e.payload, Payload::Copy(_))
            && matches!(e.affected, Affects::Object { slot, .. } if s.pile(slot).next().is_some() || s.object(slot).is_token())
    }) {
        return None;
    }
    // A triggered or activated ability on the stack from a family card can add player counters
    // when it resolves, which `tc` lacks `Capability::PlayerCounters` for.
    if t.can(vellum_engine::table::Capability::PlayerCounters)
        && !tc.can(vellum_engine::table::Capability::PlayerCounters)
        && (s
            .stack()
            .last()
            .is_some_and(|e| e.source().is_some() && family.stand_in_of(e.card()).is_some())
            || s.triggers()
                .iter()
                .any(|pt| family.stand_in_of(pt.of.card).is_some()))
    {
        return None;
    }
    let mut c = s.clone();
    let mut board = c.board();
    for &(card, _) in &family.pairs {
        board.end_effects_from(L::Card::from_index(card.index()));
    }
    // After the effects end: a permanent that was a copy by a card of the family is that card
    // again, and is swapped like any other.
    rederive(&mut c, t).ok()?;
    let mut objects = family.objects(&c);
    if family.hand {
        objects.extend(hand::objects(&c, t, family));
    }
    let mut board = c.board();
    for (slot, stand_in) in objects {
        board.set_card(slot, stand_in);
    }
    rederive(&mut c, t).ok()?;
    c.board().forget_unread_trackers(tc);
    rederive(&mut c, tc).ok()?;
    // A permanent (such as a crewed Vehicle) that was attacking or blocking in `s` and is no
    // longer a creature in `c` will be removed from combat on the control's next step.
    if s.permanents_with_derived().any(|(slot, _)| {
        (s.object(slot).is_attacking() || s.object(slot).is_blocking())
            && !c
                .types(tc, slot)
                .intersects(vellum_engine::card::Types::CREATURE)
    }) {
        return None;
    }
    Some(c)
}

mod sampling;

/// A family's table, positions and rollout starts, built before measuring.
pub struct FamilyWorkload {
    pub family: &'static Family,
    pub table: GameTable,
    /// The table the control states run on ([`control_table`]).
    pub control_table: GameTable,
    pub in_table: InTable,
    pub policy: RolloutPolicy,
    pub positions: Vec<State>,
    pub starts: Vec<State>,
}

impl FamilyWorkload {
    /// Plays the family's seeded games, cuts its positions and reseeds its starts.
    /// Deterministic: `family_corpora_are_deterministic_and_full` checks it.
    pub fn new(name: &str) -> FamilyWorkload {
        let family = family(name).unwrap_or_else(|| panic!("no family {name}"));
        let (table, in_table) = InTable::table(family);
        let mut positions = Vec::new();
        for game in 0..MAX_GAMES {
            if positions.len() >= POSITIONS && !in_table.lent_abilities && in_table.swarm.is_none()
            {
                break;
            }
            sampling::cut(&table, &in_table, SEED ^ (game << 1), &mut positions);
        }
        sampling::select(&mut positions, &table, &in_table);
        let mut starts = Vec::new();
        for (i, position) in positions.iter().enumerate() {
            for r in 0..ROLLOUTS {
                let mut s = *position;
                s.reseed(SEED ^ ((i as u64) << 8 | r));
                s.set_profile(Profile {
                    stops: Stops::Smart,
                    breakpoint: None,
                    full_control: None,
                    asks_targets: None,
                    taps_mana: None,
                    ..s.profile()
                });
                starts.push(s);
            }
        }
        let policy = RolloutPolicy::new(&table);
        let control_table = control_table(&table, &in_table);
        FamilyWorkload {
            family,
            table,
            control_table,
            in_table,
            policy,
            positions,
            starts,
        }
    }
}

/// What the paired rollouts did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pairing {
    /// Steps counted on both sides.
    pub paired: u64,
    /// Of the paired steps, how many ran in `Large` on both sides.
    pub large_paired: u64,
    /// Starts replayed and measured in `Large` after the `Small` preflight stalled.
    pub large_rollouts: u64,
    /// Steps left out of both: the control offered no candidate that does what the
    /// rollout's choice did, or its recompute had no room.
    pub skipped: u64,
    /// Measured rollouts that still ended in `Stalled(Capacity)` after widening.
    pub capacity_stalls: u64,
    /// `layer_recomputes` the present side's steps made, from the rollout's own counts.
    pub layer_recomputes: u64,
    /// `state_copies` the present side's steps made: the engine's whole-state copies for
    /// transactional replay, so the advances that ran as transactions.
    pub transactions: u64,
    /// `layer_recomputes` the control side's paired steps made, so a gap between the sides
    /// can be put down to the layers or to something else.
    pub control_layer_recomputes: u64,
    /// `state_copies` the control side made, building its states and stepping them.
    pub control_transactions: u64,
}

/// One transition of the rollout, the one the present side counts: `c` applied to `s`, then
/// the game advanced to its next decision. The final instruction prevents a tail call and keeps
/// the two transition symbols distinct so their costs can be identified in a Callgrind profile.
#[inline(never)]
fn present_step<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut Inline<'_>,
    d: &Decision<L>,
    c: Choice,
    mut measure: impl FnMut(bool),
) -> Step<L> {
    measure(true);
    apply_decided(s, t, x, a, d, c);
    let after = next(s, t, x, a);
    measure(false);
    black_box(0x5052_4553);
    after
}

/// [`present_step`] on the control state: the transition the control side counts.
#[inline(never)]
fn control_step<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut Inline<'_>,
    d: &Decision<L>,
    c: Choice,
    mut measure: impl FnMut(bool),
) -> Step<L> {
    measure(true);
    apply_decided(s, t, x, a, d, c);
    let after = next(s, t, x, a);
    measure(false);
    black_box(0x434F_4E54);
    after
}

/// The permanent and ability of the outlet a payment is in the middle of, if one is: asked
/// for by hand or as a step of casting a spell or activating an ability.
fn outlet_in_progress<L: Layout>(s: &State<L>) -> Option<(L::Slot, ObjectAbility)> {
    match s.pending() {
        Pending::Outlet { slot, ability, .. } => Some((*slot, *ability)),
        Pending::Casting(c) => match c.step {
            CastStep::Outlet { slot, ability, .. } => Some((slot, ability)),
            _ => None,
        },
        _ => None,
    }
}

/// Advances the control to its decision and matches the rollout's choice there.
/// Returns `None` when the control cannot make an equivalent choice.
fn match_control_choice<L: Layout>(
    w: &FamilyWorkload,
    s: &State<L>,
    d: &Decision<L>,
    c: Choice,
    sc: &mut State<L>,
    xc: &mut Scratch<L>,
    a: &mut Inline<'_>,
) -> Option<(Decision<L>, Choice)> {
    if w.in_table.hand && hand::casting(s, &w.table, &w.in_table, d, c) {
        return None;
    }
    // A spell already being cast may have been offered using a mana change that the
    // control removed. Its later target or mode decision cannot safely finish that cast.
    if s.has_mana_changes() && matches!(s.pending(), vellum_engine::state::Pending::Casting(_)) {
        return None;
    }
    // A payment in progress through an outlet (a mana ability that taps other permanents): the
    // control's stand-ins change which permanents the outlet could take, so the control may
    // have no outlet to finish the payment with.
    if outlet_in_progress(s).is_some() {
        return None;
    }
    // An in-progress cast or activation targeting a permanent whose types changed in the
    // control (such as a crewed Vehicle) may have no legal targets left in the control.
    if matches!(s.pending(), vellum_engine::state::Pending::Casting(_))
        && d.kind == DecisionKind::Target
        && s.permanents_with_derived()
            .any(|(slot, _)| (s.types(&w.table, slot).0 & !sc.types(&w.control_table, slot).0) != 0)
    {
        return None;
    }
    let tc = &w.control_table;
    // A cast paying with objects (convoke tapping creatures, delve exiling cards) offers the
    // control its own objects. A stand-in that changes what the control has to pay with can
    // leave it none, which is no decision for `next` to stop at (it asserts a decision is
    // never empty).
    if matches!(
        sc.pending(),
        Pending::Casting(c) if matches!(c.step, CastStep::Objects(_))
    ) && vellum_engine::engine::decision(sc, tc, &mut xc.events).is_ok_and(|dc| dc.is_empty())
    {
        return None;
    }
    // A grant can make priority a decision on the present side even when the control
    // would pass silently. Expose that pass while matching; restore the profile before
    // measuring the transition so both sides advance under the same stops.
    let profile = sc.profile();
    if d.kind == DecisionKind::Priority {
        sc.set_profile(Profile {
            full_control: Some(d.decider),
            ..profile
        });
    }
    let step = next(sc, tc, xc, a);
    sc.set_profile(profile);
    let Step::Decide(dc) = step else {
        return None;
    };
    let cc = Chosen::new(&w.table, s, d, c).find(tc, sc, &dc)?;
    Some((dc, cc))
}

/// Rolls each start out under the rollout policy, pairing every step with the control's.
pub fn roll_paired(w: &FamilyWorkload) -> Pairing {
    roll_paired_with_measurement(w, |_, _| {})
}

/// Which state a measured transition advances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionSide {
    Present,
    Control,
}

/// Rolls out the same pairs as [`roll_paired`], calling `measure(side, true)` immediately
/// before each paired transition and `measure(side, false)` immediately after it.
/// Each start is played in `Small` with collection off first. If that game stalls for capacity,
/// both sides are measured from the widened start.
pub fn roll_paired_with_measurement(
    w: &FamilyWorkload,
    mut measure: impl FnMut(TransitionSide, bool),
) -> Pairing {
    let mut preflight = Scratch::unchecked();
    // Check the control in debug builds because its table has fewer capabilities than the
    // table the game was dealt on.
    let (mut x, mut xc) = (Scratch::unchecked(), Scratch::new());
    let mut wide = None;
    let mut pairing = Pairing::default();
    for start in &w.starts {
        let mut s = *start;
        let outcome = rollout(&mut s, &w.table, &mut preflight, &w.policy);
        if outcome == Outcome::Stalled(StallReason::Capacity) {
            let (x, xc) = wide.get_or_insert_with(|| (Scratch::unchecked(), Scratch::new()));
            let before = pairing.paired;
            roll_start(w, start.widen(), x, xc, &mut pairing, &mut measure);
            pairing.large_paired += pairing.paired - before;
            pairing.large_rollouts += 1;
        } else {
            roll_start(w, *start, &mut x, &mut xc, &mut pairing, &mut measure);
        }
    }
    pairing
}

fn roll_start<L: Layout>(
    w: &FamilyWorkload,
    mut s: State<L>,
    x: &mut Scratch<L>,
    xc: &mut Scratch<L>,
    pairing: &mut Pairing,
    measure: &mut impl FnMut(TransitionSide, bool),
) {
    let t = &w.table;
    let mut a = Inline {
        policy: &w.policy,
        t,
    };
    let mut ac = Inline {
        policy: &w.policy,
        t: &w.control_table,
    };
    let control_before = xc.counts;
    let mut step = next(&mut s, t, x, &mut a);
    let before = x.counts;
    while let Step::Decide(d) = step {
        let c = w.policy.choose(t, Observation::new(&s, d.decider), &d);
        let paired = control(&s, t, &w.control_table, &w.in_table).is_some_and(|mut sc| {
            let Some((dc, cc)) = match_control_choice(w, &s, &d, c, &mut sc, xc, &mut ac) else {
                return false;
            };
            black_box(control_step(
                &mut sc,
                &w.control_table,
                xc,
                &mut ac,
                &dc,
                cc,
                |collecting| measure(TransitionSide::Control, collecting),
            ));
            true
        });
        if paired {
            pairing.paired += 1;
            step = present_step(&mut s, t, x, &mut a, &d, c, |collecting| {
                measure(TransitionSide::Present, collecting);
            });
        } else {
            pairing.skipped += 1;
            step = next_unpaired(&mut s, t, x, &mut a, &d, c);
        }
    }
    pairing.layer_recomputes += x.counts.layer_recomputes - before.layer_recomputes;
    pairing.transactions += x.counts.state_copies - before.state_copies;
    pairing.control_layer_recomputes +=
        xc.counts.layer_recomputes - control_before.layer_recomputes;
    pairing.control_transactions += xc.counts.state_copies - control_before.state_copies;
    if matches!(step, Step::Over(Outcome::Stalled(StallReason::Capacity))) {
        pairing.capacity_stalls += 1;
    }
}

/// The rollout's transition when the control has no matching choice.
fn next_unpaired<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut Inline<'_>,
    d: &Decision<L>,
    c: Choice,
) -> Step<L> {
    apply_decided(s, t, x, a, d, c);
    next(s, t, x, a)
}

#[cfg(test)]
mod tests;
