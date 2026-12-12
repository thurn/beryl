//! Derived characteristics: continuous effects applied in layers, recomputed from base when
//! dirty (see CR 613).
//!
//! Implements: CR 611.3, CR 613.1, CR 613.2a, CR 613.3, CR 613.6

mod apply;
mod applying;
mod color_definitions;
mod copied;
mod dependency;
mod emblems;
pub mod entering;
mod granted;
mod merged;
mod other_zones;
mod player_rules;
mod stored;
mod text;
mod together;

use applying::Applying;
use text::reader;

pub(crate) use entering::{entered, lost_entering};
pub(crate) use player_rules::listening;
pub(crate) use together::order_may_matter;

use vellum_card::MODIFY_PARTS;
use vellum_kernel::derive::{ManaChanges, Rederive};

use crate::bitboard::Bitboard;
use crate::card::{Ability, AbilityIx, FaceIx, Layer, LayerSpec, Objects, Words};
use crate::decision::{Outcome, StallReason};
use crate::fixed::Full;
use crate::ids::{CardId, Seat};
use crate::layout::{Layout, Queue, index};
use crate::replacement::event::{Listens, Replaces, Sink};
use crate::state::{Flag, GrantSource, LayerChange, LockedIn, Rules, State};
use crate::static_ability::{self, Inputs};
use crate::table::{Capability, FaceFacts, GameTable};
use granted::{
    GRANTED, Granted, GrantedTo, PASSES, granted_layer_effects, slice, static_ability_of,
};

pub(crate) use apply::filter_reads;

/// What one continuous effect changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Target<L: Layout> {
    /// The permanent at this battlefield position. The layout's index names every position
    /// of its battlefield, however many permanents that holds.
    Position(L::Index),
    /// Each permanent the effect locked in as it began that is still the object it was
    /// (see [CR 611.2c]): "the set of objects it affects is determined when that continuous effect
    /// begins. After that point, the set won't change."
    ///
    /// [CR 611.2c]: https://yawgatog.com/resources/magic-rules/#R6112c
    Set(LockedIn<L>),
    /// The permanents a static ability of the permanent at this battlefield position
    /// applies to, the ability at [`Apply::order`] of its face: found as the effect's layer
    /// applies, against the results of the layers before it
    /// ([`apply::static_members`]). A static ability on any set but its own permanent and
    /// the one that permanent is attached to, or with an "as long as" that reads the layer
    /// results, is listed this way.
    Static(L::Index),
    /// The permanents a static ability of the emblem at place `at` among `player`'s emblems
    /// applies to, found as the effect's layer applies ([`emblems::members`]). An emblem's
    /// abilities work from the command zone (see [CR 114.4]): "Abilities of emblems function
    /// in the command zone."
    ///
    /// [CR 114.4]: https://yawgatog.com/resources/magic-rules/#R1144
    Emblem { player: Seat, at: u8 },
}

/// One continuous effect to apply in this recompute, whatever the number of permanents it
/// changes, or one part of one: a static ability whose effect has parts in several layers
/// is listed once for each part ([CR 613.6]).
///
/// [CR 613.6]: https://yawgatog.com/resources/magic-rules/#R6136
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Apply<L: Layout> {
    layer: Layer,
    timestamp: u16,
    /// Static abilities on one object share its timestamp; their order on the card breaks
    /// the tie.
    order: u8,
    /// The part of a static ability's effect this is, in the order the card says them: two
    /// parts in one layer apply in that order.
    part: u8,
    target: Target<L>,
    /// The game index of the effect's source card, which a granted ability is printed on.
    source: L::Card,
    change: LayerChange<L>,
    /// Of a static ability, the battlefield position of the permanent it is on, and whether
    /// this is the part in the ability's first layer, where the effect begins
    /// ([`Begun`]); none for a resolved spell's or ability's effect, which began as it
    /// resolved.
    from: Option<(L::Index, bool)>,
    /// The effect that supplied a granted ability or supplies a resolving grant.
    grant_source: Option<GrantSource<L>>,
    /// How many parts the effect has: a static ability with more than one carries the set
    /// it began on to its later parts.
    parts: u8,
}

impl<L: Layout> Apply<L> {
    /// Where it comes among the effects (see [CR 613.7]): "Within a layer or sublayer, determining
    /// which order effects are applied in is usually done using a timestamp system." Static
    /// abilities of permanents that share a timestamp apply in the order of the permanents they
    /// change. An effect on a set needs no such order: it has a timestamp of its own, and one
    /// change to each member commutes.
    ///
    /// [CR 613.7]: https://yawgatog.com/resources/magic-rules/#R6137
    ///
    /// The key is the layer, the timestamp, the order, the part and the position, packed into
    /// one integer in that order, so that comparing two keys is one comparison.
    fn key(&self) -> u64 {
        let position: u16 = match self.target {
            Target::Position(i) | Target::Static(i) => i.into(),
            Target::Set(_) | Target::Emblem { .. } => 0,
        };
        (u64::from(self.layer as u8) << 48)
            | (u64::from(self.timestamp) << 32)
            | (u64::from(self.order) << 24)
            | (u64::from(self.part) << 16)
            | u64::from(position)
    }
}

/// Filler for the list's unused places: a change that changes nothing.
impl<L: Layout> Default for Apply<L> {
    fn default() -> Self {
        Apply {
            layer: Layer::PtModifying,
            timestamp: 0,
            order: 0,
            part: 0,
            target: Target::Position(L::Index::default()),
            source: L::Card::FIRST,
            change: LayerChange::ModifyPt(
                <L::Pt as vellum_kernel::Number>::ZERO,
                <L::Pt as vellum_kernel::Number>::ZERO,
            ),
            from: None,
            grant_source: None,
            parts: 1,
        }
    }
}

/// What a static ability with parts in several layers did where it began: the permanents
/// it applies to, or none if it did not begin, its permanent having lost the ability by the
/// time its first layer came ([CR 613.6]): "If an effect starts to apply in one layer and/or
/// sublayer, it will continue to be applied to the same set of objects in each other applicable layer
/// and/or sublayer, even if the ability generating the effect is removed during this
/// process." The later parts read it.
///
/// [CR 613.6]: https://yawgatog.com/resources/magic-rules/#R6136
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Begun<L: Layout> {
    /// The battlefield position of the permanent with the ability.
    from: u16,
    /// The ability's index on that permanent's face.
    order: u8,
    grant_source: Option<GrantSource<L>>,
    members: Option<Bitboard<L::Slot>>,
}

/// Recomputes `derived` if anything changed since the last recompute. Every chokepoint that
/// mutates a layer input sets `derived_dirty`, and every path that reads `derived` after one
/// calls this first, so reads never see stale values and never recompute.
///
/// [`Full`] if an effect that applies had no place in the list of them: the results are
/// stored without it, so nothing reads a stale one before the caller stalls the game, as it
/// must.
pub fn refresh<L: Layout>(s: &mut State<L>, t: &GameTable, sink: &mut Sink<L>) -> Result<(), Full> {
    if s.is_derived_stale() {
        return refresh_stale(s, t, sink);
    }
    Ok(())
}

/// Refreshes the layers after the caller has checked that the results are stale.
#[inline]
pub(crate) fn refresh_stale<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    debug_assert!(s.is_derived_stale());
    sink.work.layer_recomputes += 1;
    recompute(s, t, &mut sink.work.dependency_trials)
}

/// [`refresh`], for a tool that changed a state through the board door
/// ([`State::board`]) and reads it next: a tool that takes a card out of a position and
/// wants the cost of the recompute left out of what it counts after.
/// [`Full`] as [`refresh`] gives it.
pub fn rederive<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    refresh(s, t, &mut Sink::default())
}

/// The game's outcome if it is over, and if it is not, [`refresh`] for what the engine's
/// loop reads next. A recompute with no room for an effect ends the game stalled, as any
/// capacity that runs out does, so the game is then over.
pub(crate) fn over_or_refreshed<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Option<Outcome> {
    if s.outcome().is_none() && refresh(s, t, sink).is_err() {
        s.end_game(Outcome::Stalled(StallReason::Capacity));
    }
    s.outcome()
}

/// Recomputes every permanent's characteristics from base ([CR 613.1]): "The values of an object's
/// characteristics are determined by starting with the actual object. For a card, that means the
/// values of the characteristics printed on that card. For a token or a copy of a spell or card,
/// that means the values of the characteristics defined by the effect that created it. Then all
/// applicable continuous effects are applied in a series of layers in the following order".
///
/// Within a layer, effects apply in timestamp order (see [CR 613.7]): "An effect with an earlier
/// timestamp is applied before an effect with a later timestamp." Effects from
/// characteristic-defining abilities come first (CR 613.3), in their own group in
/// layer 5 or in layer 7a. An effect that depends on another in its layer waits for it
/// (see [CR 613.8], [`dependency`]).
///
/// The layers apply one at a time: every effect of a layer is applied to every permanent
/// before any effect of the next. A static ability whose set is chosen by a filter, or whose
/// "as long as" reads characteristics, finds them as its layer comes up, against what the
/// layers before it made of each permanent ([`apply::static_members`]).
///
/// The kernel has ended the effects on objects that left their zone as they left, and stores
/// the results, with what each face-down permanent's controller now sees, as the
/// recompute finishes ([`vellum_kernel::derive::Rederive::finish`]), and with them the rules
/// the permanents' static abilities change for each player ([`player_rules`]).
///
/// In a game where a card grants a static ability with a continuous effect, the layers run
/// again while a run finds such abilities granted that it did not apply, at most three times
/// ([`granted`]).
///
/// [`Full`] if the list of effects had no place for one: the results are stored all the
/// same, lacking that effect, for a caller that ends the game.
///
/// [CR 613.1]: https://yawgatog.com/resources/magic-rules/#R6131
/// [CR 613.7]: https://yawgatog.com/resources/magic-rules/#R6137
/// [CR 613.8]: https://yawgatog.com/resources/magic-rules/#R6138
//
// Never inlined: [`refresh`] is called far more often than the results are stale, and inlined
// there the recompute's saving and restoring of registers runs on every call (1.6% of the
// count gate's instructions when it was).
#[inline(never)]
fn recompute<L: Layout>(s: &mut State<L>, t: &GameTable, trials: &mut u64) -> Result<(), Full> {
    let Some(mut s) = s.rederive() else {
        return Ok(());
    };
    let mut granted: Granted<L> = None;
    let mut passes = 1;
    let (listed, applied) = loop {
        let (listed, applied) = apply_layers(&mut s, t, granted.as_ref(), trials);
        if passes == PASSES || !t.can(Capability::GrantsLayerEffect) {
            break (listed, applied);
        }
        match granted_layer_effects(&s, t) {
            Ok(found) if slice::<L>(found.as_ref()) != slice::<L>(granted.as_ref()) => {
                granted = found;
            }
            Ok(_) => break (listed, applied),
            Err(full) => break (listed.and(Err(full)), applied),
        }
        passes += 1;
    };
    let Applied {
        removed,
        printed_mana_changed,
        protection,
        listening,
        replacing,
        rule_makers,
        rules_for_all,
        face_down,
    } = applied;
    let ((listening, mut replacing), rules) = if removed {
        player_rules::listening_and_rules(&s, t)
    } else {
        ((listening, replacing), {
            let mut rules = player_rules::of_makers(&s, t, rule_makers);
            for p in s.seated().in_seat_order() {
                rules[p.index()] = rules[p.index()].union(rules_for_all);
            }
            rules
        })
    };
    if protection {
        replacing |= Replaces::PROTECTION;
    }
    // What the static abilities read that no layer writes, so that a mutator of one of
    // them marks the results stale: in a game with no card that reads any, nothing. A
    // permanent that lost its abilities keeps its inputs, which costs a recompute too many
    // while it stays so and saves reading the results.
    let inputs = if t.can(Capability::LayerInputs) {
        let counters = if t.can(Capability::KeywordCounters) {
            Inputs::COUNTERS
        } else {
            Inputs::NONE
        };
        s.battlefield().iter().fold(counters, |inputs, &slot| {
            let inputs = inputs.union(s.definition(slot).layer_inputs(t));
            merged::inputs(&s, t, slot, inputs)
        })
    } else {
        Inputs::NONE
    };
    let granted_mana = t.can(Capability::GrantsMana) && s.summarize_granted_mana(t);
    let mana_changed = ManaChanges::new(printed_mana_changed, granted_mana);
    s.finish(
        (listening, replacing),
        rules,
        inputs,
        removed,
        mana_changed,
        face_down,
    );
    listed
}

/// What kinds of effect one run of the layers applied, which the results stored with the
/// layer results are read from.
#[derive(Clone, Copy)]
struct Applied<L: Layout> {
    /// An effect that removes abilities.
    removed: bool,
    /// A change to land types or printed abilities that can change a permanent's mana
    /// ([`State::makes_card_mana`]).
    printed_mana_changed: bool,
    /// An effect that gives protection ([`Replaces::PROTECTION`]).
    protection: bool,
    /// Event masks read from the base faces, usable while no effect removed abilities.
    listening: Listens,
    replacing: Replaces,
    /// The permanents that may make player rules. Their controller and conditions are read
    /// once the layers settle.
    rule_makers: Bitboard<L::Slot>,
    /// Unconditional rules for all players from ordinary faces.
    rules_for_all: Rules,
    face_down: Bitboard<L::Slot>,
}

/// One run of the layers over every permanent, from its copiable values to layer 7d, with
/// the static abilities of `granted` listed with those of the permanents' faces. Returns
/// [`Full`] if the list had no place for an effect, and what kinds of effect applied.
#[allow(
    clippy::disallowed_methods,
    reason = "the layers read a permanent's printed face up, by each ability's place on it"
)]
#[expect(
    clippy::too_many_lines,
    reason = "reads copiable values, event masks, and rule makers in one battlefield pass"
)]
fn apply_layers<L: Layout>(
    s: &mut Rederive<'_, L>,
    t: &GameTable,
    granted: Option<&<L as Layout>::Queue<GrantedTo<L>, 8>>,
    trials: &mut u64,
) -> (Result<(), Full>, Applied<L>) {
    // Made at the first effect that applies: most recomputes have none, and the list is big.
    let mut list: Option<Applying<L>> = None;
    let mut listed = Ok(());
    let mut merged = false;
    let mut omitted = false;
    let mut withheld = false;
    let mut withheld_mana = false;
    let mut listening = Listens::NONE;
    let mut replacing = Replaces::NONE;
    let mut rule_makers = Bitboard::EMPTY;
    let mut rules_for_all = Rules::NONE;
    let mut face_down = Bitboard::EMPTY;
    let mut has_pt_counters = false;
    let can_merge_permanents = t.can(Capability::Merges);
    // The rows of the table of grants are written again as the changes that grant apply.
    s.clear_grants();
    let mut start = 0;
    // Layer 1 starts from the copiable values (CR 613.2a). Copy exceptions and
    // the effects that need listing are handled in battlefield order.
    while let Some(i) = s.initialize_printed_until(t, start, |slot, object, front| {
        listening |= front.listening;
        replacing |= front.replacing;
        rules_for_all = rules_for_all.union(front.rules_for_all);
        if front.deferred_rules {
            rule_makers.insert(slot);
        }
        let counters = object.counters();
        has_pt_counters |= counters.plus_one != counters.minus_one;
    }) {
        start = i + 1;
        let slot = s.battlefield()[i];
        let object = s.object(slot);
        let copy = object.flags().has(Flag::Copy);
        let counters = object.counters();
        has_pt_counters |= counters.plus_one != counters.minus_one;
        if object.face() == FaceIx::DOWN {
            face_down.insert(slot);
        }
        let what = s.definition(slot);
        let masks = (what.may_listen(t), what.may_replace(t));
        let (listens, replaces) = if can_merge_permanents && copy {
            merged::masks(s, t, slot, masks)
        } else {
            masks
        };
        listening |= listens;
        replacing |= replaces;
        let facts = if copy { None } else { what.printed_facts(t) };
        if replaces.changes_player_rules() {
            // Debug builds record each rule ability when it takes effect.
            if !cfg!(debug_assertions) && facts.is_some_and(FaceFacts::unconditional_rules_for_all)
            {
                rules_for_all = rules_for_all.union(what.player_rules(t));
            } else {
                rule_makers.insert(slot);
            }
        }
        if copy {
            let (omits_ability, is_merged, full) = copied::list(s, t, &mut list, i);
            omitted |= omits_ability;
            merged |= is_merged;
            listed = listed.and(full);
            continue;
        }
        if !facts.is_some_and(FaceFacts::has_layer_effect) {
            continue;
        }
        let f = what.face(t);
        let (source, face) = what.record(t);
        for (ability, n) in f.abilities.iter().zip(0..) {
            let Some(spec) = ability.layer() else {
                continue;
            };
            let on = Listed {
                at: i,
                order: n,
                source,
                face,
                grant_source: None,
            };
            listed = listed.and(list_static(s, &mut list, on, ability, spec));
        }
    }
    listed = listed.and(list_off_faces(s, t, &mut list, granted));
    if t.can(Capability::DesignatedAbilities) {
        match crate::objects::designation::withhold(s, t) {
            Ok((missing, mana)) => {
                withheld = missing;
                withheld_mana = mana;
            }
            Err(full) => listed = Err(full),
        }
    }
    // Layer 3 for the type lines, after every permanent's layer 1 values: nothing listed
    // above reads them (`apply::holds_from_base`).
    let text = if s.changes_text() {
        let (text, full) = text::type_lines(s, t);
        listed = listed.and(full);
        text
    } else {
        text::Changed::default()
    };
    listed = listed.and(stored::list(s, t, &mut list));
    let mut applied = Applied {
        removed: text.removed || omitted || withheld,
        printed_mana_changed: text.land_types || text.removed || omitted || merged || withheld_mana,
        protection: false,
        listening,
        replacing,
        rule_makers,
        rules_for_all,
        face_down,
    };
    match &mut list {
        Some(list) => {
            list.as_mut_slice().sort_unstable_by_key(Apply::key);
            // The counters of layer 7c apply after its effects and before those of 7d.
            let split = (list.as_slice()).partition_point(|a| a.layer <= Layer::PtModifying);
            let (to_7c, after) = list.as_slice().split_at(split);
            let mut begun = None;
            let first = apply_in_order(s, t, to_7c, &mut begun, trials);
            let counters_res = apply::counters(s);
            let second = apply_in_order(s, t, after, &mut begun, trials);
            listed = listed.and(first).and(counters_res).and(second);
            for a in list.iter() {
                let removes_abilities = a.change.removes_abilities();
                applied.removed |= removes_abilities;
                applied.printed_mana_changed |=
                    removes_abilities || matches!(a.change, LayerChange::AddSubtype(_));
                applied.protection |= matches!(a.change, LayerChange::AddProtection(_));
            }
        }
        None if has_pt_counters => listed = listed.and(apply::counters(s)),
        None => {}
    }
    let applying = list.as_ref().map_or(&[][..], |l| l.as_slice());
    listed = listed.and(other_zones::reach(s, t, applying));
    (listed, applied)
}

/// Lists the effects that come from no ability printed on a permanent's face: the
/// characteristic-defining colors of copies, the static abilities of the players' emblems,
/// and the static abilities of `granted`. [`Full`] if the list had no place for one.
#[inline]
fn list_off_faces<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    list: &mut Option<Applying<L>>,
    granted: Option<&<L as Layout>::Queue<GrantedTo<L>, 8>>,
) -> Result<(), Full> {
    let mut listed = Ok(());
    if t.can(Capability::DefinesColor) {
        listed = listed.and(color_definitions::list(s, list));
    }
    if t.can(Capability::EmblemStatics) {
        listed = listed.and(emblems::list(s, t, list));
    }
    if let Some(granted) = granted {
        listed = listed.and(granted::list_static_effects(s, list, t, granted));
    }
    listed
}

/// Where a static ability being listed is: the battlefield position of its permanent, its
/// [`Apply::order`], and the card and face it is printed on.
#[derive(Clone, Copy)]
struct Listed<L: Layout> {
    at: usize,
    order: u8,
    source: L::Card,
    face: FaceIx,
    grant_source: Option<GrantSource<L>>,
}

/// Lists the static ability `on` names, of the permanent at its battlefield position, whose
/// continuous effect is `spec`, among the effects to apply, if it applies now: one entry
/// for each part of its effect, each in its own layer ([CR 613.6]): "If an effect should be
/// applied in different layers and/or sublayers, the parts of the effect each apply in their
/// appropriate ones."
///
/// Out of line: few permanents have such an ability, and the scan runs for every one.
///
/// [CR 613.6]: https://yawgatog.com/resources/magic-rules/#R6136
#[inline(never)]
fn list_static<L: Layout>(
    s: &Rederive<'_, L>,
    list: &mut Option<Applying<L>>,
    on: Listed<L>,
    ability: &'static Ability,
    spec: &'static LayerSpec,
) -> Result<(), Full> {
    let i = on.at;
    let slot = s.battlefield()[i];
    let o = s.object(slot);
    // CR 611.3a: "A continuous effect generated by a static ability isn't 'locked
    // in'; it applies at any given moment to whatever its text indicates." Its "as
    // long as" and what it affects are read each time. One on its own permanent or
    // the one that is attached to, whose condition reads only what the layers start
    // from, is settled here; any other as its layer applies.
    let cond = spec.condition.as_ref();
    let target = match spec.affected {
        Objects::This | Objects::AttachedTo if !cond.is_some_and(static_ability::reads_results) => {
            let applies = cond.is_none_or(|c| apply::holds_from_base(s, i, c));
            let target = if spec.affected == Objects::This {
                Some(i)
            } else {
                o.attached_to().and_then(|a| s.battlefield_position(a))
            };
            match (applies, target) {
                (true, Some(target)) => {
                    crate::coverage::hit(ability);
                    Target::Position(index::<L>(target))
                }
                _ => return Ok(()),
            }
        }
        Objects::This
        | Objects::Target(_)
        | Objects::AttachedTo
        | Objects::Those
        | Objects::Each
        | Objects::LastOfThose
        | Objects::TriggeredOn
        | Objects::TriggeredOnIn(_)
        | Objects::ExiledWithThis
        | Objects::Pair
        | Objects::LibraryTop { .. }
        | Objects::Matching(..)
        | Objects::ExceptThose(_)
        | Objects::PutOntoBattlefieldWithThis
        | Objects::Convoked
        | Objects::DrawnThisTurn(_)
        | Objects::Carried
        | Objects::CarriedYouControl
        | Objects::All { .. }
        | Objects::InZoneOf { .. }
        | Objects::CardsIn { .. }
        | Objects::Everywhere(_)
        | Objects::Paid(_)
        | Objects::Other(_) => Target::Static(index::<L>(i)),
    };
    let you = s.base_controller_at(i);
    let words = text::words_for(s, slot, on.grant_source);
    let parts = u8::try_from(spec.modifications.len())
        .expect("a layer spec has at most MODIFY_PARTS parts");
    let resolve = |modification, part| -> Result<LayerChange<L>, Full> {
        // A static ability that changes control names `you` here, its permanent's base
        // controller, and is read again as layer 2 applies (`apply::settle`).
        // "The chosen color" is the one chosen for this permanent. An amount read as its
        // layer applies is named by the ability that says it. The card table refuses a
        // granted ability with one (`Unapplied::GrantedAmount`).
        Ok(
            LayerChange::resolve(modification, you, &words, || s.chosen_color(slot))?
                .unwrap_or_else(|| {
                    debug_assert_eq!(on.order & GRANTED, 0);
                    let ability = AbilityIx::new(on.order & !merged::MERGED);
                    granted::unresolved_static_change(modification, on.face, ability, part)
                }),
        )
    };
    let mut push = |change: LayerChange<L>, part, first| {
        list.get_or_insert_with(Default::default).push(Apply {
            layer: change.layer(),
            timestamp: o.timestamp(),
            order: on.order,
            part,
            target,
            source: on.source,
            change,
            from: Some((index::<L>(i), part == first)),
            grant_source: on.grant_source,
            parts,
        })
    };
    if let [only] = spec.modifications {
        return push(resolve(*only, 0)?, 0, 0);
    }
    let mut changes: [LayerChange<L>; MODIFY_PARTS] = [LayerChange::SwitchPt; MODIFY_PARTS];
    for (&modification, part) in spec.modifications.iter().zip(0..parts) {
        changes[usize::from(part)] = resolve(modification, part)?;
    }
    let changes = &changes[..usize::from(parts)];
    // The part in the earliest layer, where the effect begins: the first said of those.
    let first = (0..parts)
        .min_by_key(|&part| (changes[usize::from(part)].layer(), part))
        .unwrap_or(0);
    let mut listed = Ok(());
    for (&change, part) in changes.iter().zip(0..parts) {
        listed = listed.and(push(change, part, first));
    }
    listed
}

/// Applies `list`, effects sorted by layer and timestamp: all of a layer's before any of the
/// next one's, so each layer applies to what the layers before it made of every permanent,
/// and an effect that finds what it applies to as it applies sees those results.
///
/// Within a layer, effects apply in timestamp order unless one depends on another
/// ([`dependency`]). A static ability begins in its first layer if its permanent still has
/// it as the ability comes up ([`Begun`]). One whose effect has parts in later layers
/// carries the set it found to them in `begun`.
///
/// [`Full`] if an ability's set had no place in `begun`, or a removal of abilities no place
/// in a permanent's mask ([`apply::apply`]): the rest still applies, for a caller that
/// stalls the game.
///
/// Out of line: most recomputes apply nothing, and the rest of the recompute runs for every
/// one.
#[inline(never)]
fn apply_in_order<L: Layout>(
    s: &mut Rederive<'_, L>,
    t: &GameTable,
    list: &[Apply<L>],
    begun: &mut Option<L::Queue<Begun<L>, 32>>,
    trials: &mut u64,
) -> Result<(), Full> {
    let mut applied = Ok(());
    let mut head = 0;
    while head < list.len() {
        let layer = list[head].layer;
        let end = head + list[head..].partition_point(|a| a.layer == layer);
        let segment = &list[head..end];
        if segment.len() > 1 && dependency::may_depend(s, t, segment) {
            applied = applied.and(dependency::apply_ordered(s, t, segment, begun, trials));
        } else {
            for a in segment {
                applied = applied.and(apply_one(s, t, a, begun));
            }
        }
        head = end;
    }
    applied
}

/// Applies one effect of [`apply_in_order`]: finds what it applies to now
/// ([`members`]) and changes each. The first part of a static ability with more parts
/// records the set it began on, or that it did not begin, for the later parts.
fn apply_one<L: Layout>(
    s: &mut Rederive<'_, L>,
    t: &GameTable,
    a: &Apply<L>,
    begun: &mut Option<L::Queue<Begun<L>, 32>>,
) -> Result<(), Full> {
    let members = members(s, t, a, begun.as_ref());
    let mut applied = Ok(());
    if let Some((from, true)) = a.from
        && a.parts > 1
    {
        let carried = Begun {
            from: from.into(),
            order: a.order,
            grant_source: a.grant_source,
            members,
        };
        applied = begun.get_or_insert_with(Default::default).push(carried);
    }
    let Some(members) = members else {
        return applied;
    };
    let by = reader(s, a);
    applied.and(apply::apply_to_members(
        s,
        t,
        members,
        a.source,
        a.change,
        by,
        granted::granter(s, a),
    ))
}

/// The permanents `a` applies to now, or none if it does not apply. A static ability's
/// first part begins only if its permanent still has the ability ([CR 613.6]): "If an effect
/// starts to apply in one layer and/or sublayer, it will continue to be applied to the same
/// set of objects in each other applicable layer and/or sublayer, even if the ability
/// generating the effect is removed during this process." A later part applies to the set
/// the first found, which `begun` holds.
///
/// [CR 613.6]: https://yawgatog.com/resources/magic-rules/#R6136
fn members<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    a: &Apply<L>,
    begun: Option<&L::Queue<Begun<L>, 32>>,
) -> Option<Bitboard<L::Slot>> {
    match (a.from, a.target) {
        (None, Target::Position(i)) => Some(Bitboard::single(s.battlefield()[position::<L>(i)])),
        (None, Target::Set(set)) => Some(s.locked_in(set)),
        (None, Target::Emblem { player, .. }) => Some(emblems::members(s, t, a, player)),
        (Some((from, true)), target) => {
            if !has_so_far(s, from, a) {
                return None;
            }
            Some(match target {
                Target::Position(i) => Bitboard::single(s.battlefield()[position::<L>(i)]),
                Target::Static(i) => {
                    let words = reader(s, a).map_or(Words::NONE, |by| by.words);
                    apply::static_members(s, t, i.into(), static_ability_of(s, t, from, a), words)
                }
                Target::Set(_) => unreachable!("a static ability locks in no set"),
                Target::Emblem { .. } => unreachable!("an emblem's ability is on no permanent"),
            })
        }
        (Some((from, false)), _) => {
            let from: u16 = from.into();
            begun?
                .iter()
                .find(|b| (b.from, b.order, b.grant_source) == (from, a.order, a.grant_source))
                .and_then(|b| b.members)
        }
        (None, Target::Static(_)) => unreachable!("a resolved effect names no ability"),
    }
}

/// Whether the permanent at `from` still has the static ability `a` is a part of as its
/// effect comes up. An ability of its face, if no effect so far removed it. A granted one was
/// found granted by the run of the layers before ([`Granted`]), and in that run's layers 1
/// to 5 it is present, as no layer 6 effect has yet applied to take it away; from layer 6 on,
/// if the permanent has a row of the table of grants that has granted it again in this run.
fn has_so_far<L: Layout>(s: &Rederive<'_, L>, from: L::Index, a: &Apply<L>) -> bool {
    let at = position::<L>(from);
    if a.order & merged::MERGED != 0 {
        return merged::has_so_far(s, at);
    }
    if a.order & GRANTED == 0 {
        return s.has_ability_so_far(at, AbilityIx::new(a.order));
    }
    a.layer < Layer::Ability || granted::granted_so_far(s, at, a)
}

/// A battlefield position the layout's index names, as a `usize`.
#[inline]
fn position<L: Layout>(i: L::Index) -> usize {
    i.into()
}
