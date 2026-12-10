//! Choosing targets (CR 601.2c), what the target being announced is chosen for, and whether
//! targets are still legal (CR 115.3, see CR 608.2b).
//!
//! Implements: CR 115.3, CR 115.5, CR 702.11b, CR 702.11d, CR 702.18

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::card::{Abilities, Ability, Colors, FaceIx, Takes, TargetKind, TargetSpec, Words};
use crate::decision::{Candidates, OPTIONS, Opt};
use crate::engine::collapse;
use crate::filter::{self, Evaluate, Filter};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small, index};
use crate::replacement::event::Sink;
use crate::state::{
    AbilityTarget, CastKind, CastStep, Casting, ObjectRef, Pending, StackEntry, StackItem, State,
    Target, Zone,
};
use crate::table::{Capability, GameTable};

mod change;
mod protected;

pub(crate) use change::{changed_targets, new_targets};

use protected::{player_targetable, targetable_objects, targetable_players};

use super::steps::{ability_event, advance, target_spec, top};

/// The objects, players and abilities on the stack a target spec can choose. A spec of most
/// kinds chooses only one of them, and the others are empty; "any target" chooses from
/// objects and players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TargetSet<L: Layout = Small> {
    pub objects: Bitboard<L::Slot>,
    pub players: PlayerSet,
    /// The abilities, a bit for each place on the stack, counted from the bottom. A stack
    /// deeper than 64 entries needs the large layout, whose abilities above the 64th place
    /// are never candidates.
    pub abilities: u64,
}

/// The spell or ability whose targets are chosen or checked, which is an illegal target for
/// itself ([CR 115.5]): "A spell or ability on the stack is an illegal target for itself."
/// `spell` is the spell, if it is one; `on_stack` says whether its entry is the top of the
/// stack, as it is while its targets are chosen, where an ability target can name only the
/// entries below it. Before it is cast it is not yet on the stack, but it will have left the
/// zone it is in when its targets are chosen. During resolution its entry is held separately.
///
/// [CR 115.5]: https://yawgatog.com/resources/magic-rules/#R1155
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Itself<L: Layout = Small> {
    pub spell: Option<L::Slot>,
    on_stack: bool,
    preview: Option<SpellPreview>,
    /// The place on the stack of an entry whose targets an effect changes (see CR 115.7),
    /// which, as an ability, can't be its own new target. A place past `u8::MAX` saturates,
    /// which is past every place an ability target can name.
    changing: Option<u8>,
    /// The player a triggered ability carries, whose permanents alone a spec for "that player
    /// controls" may choose ([`TargetSpec::that_player_controls`]).
    carried: Option<Seat>,
}

/// The face elected before the card moves to the stack, or the colors of a copy before
/// it has an object of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpellPreview {
    Cast(FaceIx),
    Copy(Colors),
}

/// Nothing on the stack yet: an ability being activated, or a copy being made.
impl<L: Layout> Default for Itself<L> {
    fn default() -> Self {
        Itself {
            spell: None,
            on_stack: false,
            preview: None,
            changing: None,
            carried: None,
        }
    }
}

impl<L: Layout> Itself<L> {
    pub(super) fn casting(slot: L::Slot, face: FaceIx) -> Self {
        Self {
            spell: Some(slot),
            on_stack: false,
            preview: Some(SpellPreview::Cast(face)),
            changing: None,
            carried: None,
        }
    }

    /// What `entry`, the top of the stack, chooses targets for.
    pub(super) fn top(entry: &StackEntry<L>) -> Itself<L> {
        Self::of_entry(entry, true)
    }

    /// What the resolving `entry` checks its targets for.
    fn resolving(entry: &StackEntry<L>) -> Itself<L> {
        Self::of_entry(entry, false)
    }

    /// What `entry` chooses or checks targets for: the spell, if it is one, and the player a
    /// triggered ability carries, read in one test of what the entry is.
    #[inline]
    fn of_entry(entry: &StackEntry<L>, on_stack: bool) -> Itself<L> {
        let (spell, carried) = match &entry.item {
            StackItem::Spell { object, .. } => (Some(object.slot), None),
            StackItem::Triggered { info, .. } => (None, Some(info.player())),
            StackItem::Activated { .. } => (None, None),
        };
        Itself {
            spell,
            on_stack,
            preview: None,
            changing: None,
            carried,
        }
    }

    /// A copy of a spell with `colors`, if its colors are read, before it is on the stack:
    /// no candidate itself, and every entry on the stack is below it.
    pub(crate) fn copy(colors: Option<Colors>) -> Itself<L> {
        Itself {
            preview: colors.map(SpellPreview::Copy),
            ..Itself::default()
        }
    }

    /// `entry`, at `place` on the stack, whose targets a resolving effect changes: never its
    /// own target, while every other entry on the stack, the resolving spell included, may
    /// be one.
    pub(crate) fn changing(entry: &StackEntry<L>, place: usize) -> Itself<L> {
        Itself {
            changing: Some(u8::try_from(place).unwrap_or(u8::MAX)),
            ..Itself::resolving(entry)
        }
    }
}

/// Whether a target spec can choose `player`: a spec for "target player" or "target opponent"
/// asks its filter, and one for "any target" may choose every player, since its filter is
/// for the permanents.
pub(crate) fn player_matches(spec: &TargetSpec, player: Seat, you: Seat) -> bool {
    match spec.kind {
        TargetKind::Player => match spec.filter {
            Filter::Any => true,
            Filter::Whose(players) => filter::is_for(players, player, you),
            Filter::Types(_)
            | Filter::Supertypes(_)
            | Filter::SubtypeWord(_)
            | Filter::ColorWords(_)
            | Filter::Colorless
            | Filter::Colored
            | Filter::Owned(_)
            | Filter::Attacking
            | Filter::Unblocked
            | Filter::EnteredThisTurn
            | Filter::AttackedThisTurn
            | Filter::WithCounter(_)
            | Filter::Tapped
            | Filter::Token
            | Filter::Commander
            | Filter::Named(_)
            | Filter::ManaValueAtMost(_)
            | Filter::ManaCostIs(_)
            | Filter::PowerAtMost(_)
            | Filter::PowerAtLeast(_)
            | Filter::ToughnessAtMost(_)
            | Filter::ManaValueAtMostX
            | Filter::Keywords(_)
            | Filter::ManaValueAtMostPower
            | Filter::PowerLessThanThis
            | Filter::Renowned
            | Filter::ManaValueIs(_)
            | Filter::ManaValueGreaterThan(_)
            | Filter::ManaValueAtMostOf(_)
            | Filter::SameNameAs(_)
            | Filter::HasChosenName
            | Filter::Not(_)
            | Filter::All(_)
            | Filter::AnyOf(_)
            | Filter::InZone(_) => unreachable!("a player filter is Any or Whose"),
        },
        TargetKind::PermanentOrPlayer => true,
        TargetKind::Permanent
        | TargetKind::Spell
        | TargetKind::SpellOrPermanent
        | TargetKind::GraveyardCard
        | TargetKind::Ability
        | TargetKind::ActivatedAbility
        | TargetKind::TriggeredAbility
        | TargetKind::SpellOrTriggeredAbility
        | TargetKind::SpellOrAbility => false,
    }
}

/// What a spec that targets abilities of `kinds` chooses from, for `itself`: out of line, so
/// that a game without such a spec runs the object and player paths as before.
#[cold]
#[inline(never)]
fn ability_domain<L: Layout>(s: &State<L>, kind: TargetKind, itself: Itself<L>) -> TargetSet<L> {
    let kinds = kind.abilities().expect("an ability");
    let below = s.stack().len() - usize::from(itself.on_stack);
    TargetSet {
        objects: Bitboard::EMPTY,
        players: PlayerSet::NOBODY,
        abilities: abilities(s, kinds, below),
    }
}

/// The members of `within` that `carried`, the player a triggered ability carries, controls:
/// none for a spell or ability that carries no player.
#[cold]
#[inline(never)]
fn controlled_by_carried<L: Layout>(
    s: &State<L>,
    within: Bitboard<L::Slot>,
    carried: Option<Seat>,
) -> Bitboard<L::Slot> {
    match carried {
        Some(player) => within.filter(|slot| s.controller(slot) == player),
        None => Bitboard::EMPTY,
    }
}

/// The activated and triggered abilities of `kinds` on the stack below `below`, by place
/// ([`TargetSet::abilities`]). Mana abilities never go on the stack (see CR 605.3b).
fn abilities<L: Layout>(s: &State<L>, kinds: Abilities, below: usize) -> u64 {
    let mut places = 0;
    for (place, entry) in s.stack().iter().enumerate().take(below.min(64)) {
        let triggered = match entry.item {
            StackItem::Spell { .. } => continue,
            StackItem::Activated { .. } => false,
            StackItem::Triggered { .. } => true,
        };
        if kinds.include(triggered) {
            places |= 1 << place;
        }
    }
    places
}

/// The spells that have entries in the stack list, as objects.
pub(crate) fn spells<L: Layout>(s: &State<L>) -> Bitboard<L::Slot> {
    s.stack()
        .iter()
        .filter_map(StackEntry::spell)
        .map(|r| r.slot)
        .collect()
}

/// The targets a spec can choose with the supplied word map. An ability's source, which
/// "another target" excludes, is the permanent with the ability.
#[allow(clippy::too_many_arguments)]
fn candidates_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    you: Seat,
    itself: Itself<L>,
    x: u8,
    source: Option<ObjectRef<L>>,
    words: Words,
) -> TargetSet<L> {
    let TargetSet {
        objects,
        players,
        abilities,
    } = domain(s, t, spec, you, itself, source);
    TargetSet {
        objects: match compared_with(s, t, spec, x, source) {
            Some(x) if !objects.is_empty() => spec.filter.select_x(s, t, objects, you, &words, x),
            Some(_) | None => Bitboard::EMPTY,
        },
        players,
        abilities,
    }
}

/// The number a target filter compares mana values with: X, or for a filter that compares
/// with its source's power ([`Filter::ManaValueAtMostPower`]), that power, read as the
/// filter is. None where no object can pass, as below a negative power.
#[inline]
fn compared_with<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    x: u8,
    source: Option<ObjectRef<L>>,
) -> Option<u32> {
    if t.can(Capability::ReadsSourcePower) && spec.filter.reads_source_power() {
        source_power(s, t, source.map(|r| r.slot))
    } else {
        Some(u32::from(x))
    }
}

/// The power of an ability's source, its last known power once it has left the battlefield
/// (see [CR 608.2h](https://yawgatog.com/resources/magic-rules/#R6082h)): "if it's no longer in
/// that zone ... the effect uses the object's last known information." None for a negative
/// power or no source.
#[cold]
#[inline(never)]
fn source_power<L: Layout>(s: &State<L>, t: &GameTable, source: Option<L::Slot>) -> Option<u32> {
    let slot = source?;
    let power = if s.object(slot).on_battlefield() {
        s.power(t, slot)
    } else {
        (s.last_known_rows().iter().rev())
            .find(|row| row.object.slot == slot)
            .map(|row| row.derived.power)?
    };
    u32::try_from(vellum_kernel::Number::to_i64(power)).ok()
}

/// What [`candidates`] chooses from: the players and abilities a spec can choose, and the
/// objects its filter is still to pass on. This excludes permanents with shroud or protection
/// from the spell or the ability's source ([`targetable_objects`]).
///
/// A resolving spell's object stays in the stack zone while its entry is held separately
/// (see [CR 608.2n]): "As the final part of an instant or sorcery spell's resolution, the
/// spell is put into its owner's graveyard." Use zone membership so a copy can choose a
/// resolving spell as a new target.
///
/// [CR 608.2n]: https://yawgatog.com/resources/magic-rules/#R6082n
fn domain<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    you: Seat,
    itself: Itself<L>,
    source: Option<ObjectRef<L>>,
) -> TargetSet<L> {
    let set = domain_of_kind(s, t, spec, you, itself, source);
    if spec.single_target {
        return change::with_a_single_target(s, set);
    }
    set
}

/// [`domain`] by the spec's kind, before "with a single target" is asked.
#[allow(clippy::inline_always)]
#[inline(always)]
fn domain_of_kind<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    you: Seat,
    itself: Itself<L>,
    source: Option<ObjectRef<L>>,
) -> TargetSet<L> {
    let players = match spec.kind {
        TargetKind::Player | TargetKind::PermanentOrPlayer => {
            targetable_players(s, t, spec, you, itself, source)
        }
        TargetKind::Permanent
        | TargetKind::Spell
        | TargetKind::SpellOrPermanent
        | TargetKind::GraveyardCard
        | TargetKind::Ability
        | TargetKind::ActivatedAbility
        | TargetKind::TriggeredAbility
        | TargetKind::SpellOrTriggeredAbility
        | TargetKind::SpellOrAbility => PlayerSet::NOBODY,
    };
    let mut within = match spec.kind {
        TargetKind::Player => Bitboard::EMPTY,
        TargetKind::Permanent | TargetKind::PermanentOrPlayer => s.in_zone(Zone::Battlefield),
        TargetKind::Spell => s.in_zone(Zone::Stack),
        TargetKind::SpellOrPermanent => s.in_zone(Zone::Stack) | s.in_zone(Zone::Battlefield),
        TargetKind::GraveyardCard => s.in_zone(Zone::Graveyard),
        TargetKind::Ability | TargetKind::ActivatedAbility | TargetKind::TriggeredAbility => {
            return ability_domain(s, spec.kind, itself);
        }
        TargetKind::SpellOrTriggeredAbility | TargetKind::SpellOrAbility => {
            let mut within = s.in_zone(Zone::Stack);
            if let Some(itself) = itself.spell {
                within.remove(itself);
            }
            if let Some(source) = source.filter(|_| spec.other) {
                within.remove(source.slot);
            }
            let below = s.stack().len() - usize::from(itself.on_stack);
            return TargetSet {
                objects: within,
                players: PlayerSet::NOBODY,
                abilities: abilities(s, spec.kind.abilities().expect("an ability"), below),
            };
        }
    };
    if let Some(itself) = itself.spell {
        within.remove(itself);
    }
    if let Some(source) = source.filter(|_| spec.other) {
        within.remove(source.slot);
    }
    if s.may_protect() || t.can_either(Capability::Shroud, Capability::Hexproof) {
        within = targetable_objects(s, t, within, source, itself, you);
    }
    if spec.whose_carried {
        within = controlled_by_carried(s, within, itself.carried);
    }
    TargetSet {
        objects: within,
        players,
        abilities: 0,
    }
}

/// Whether [`candidates_through`] holds at least `spec.count` targets, found without testing the
/// filter on more objects than that takes.
#[allow(clippy::too_many_arguments)]
pub(super) fn enough_candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    spec: &TargetSpec,
    you: Seat,
    itself: Itself<L>,
    x: u8,
    source: Option<ObjectRef<L>>,
    words: impl FnOnce() -> Words,
) -> bool {
    let TargetSet {
        objects,
        players,
        abilities,
    } = domain(s, t, spec, you, itself, source);
    let found = players.count() + abilities.count_ones();
    let Some(need) = usize::from(spec.required())
        .checked_sub(usize::try_from(found).expect("at most the players and stack abilities"))
    else {
        return true;
    };
    if need == 0 {
        return true;
    }
    let words = words();
    let Some(x) = compared_with(s, t, spec, x, source) else {
        return false;
    };
    if !s.has_stacks() {
        return objects.at_least(need, |slot| {
            spec.filter.matches_x(s, t, slot, you, &words, x)
        });
    }
    let mut total = 0u64;
    let mut rest = objects;
    while let Some(slot) = rest.min(|slot| slot) {
        rest.remove(slot);
        if spec.filter.matches_x(s, t, slot, you, &words, x) {
            total = total.saturating_add(s.multiplicity(slot));
            if total >= u64::try_from(need).unwrap_or(u64::MAX) {
                return true;
            }
        }
    }
    false
}

/// The text changes of the object the target spec is printed on: the ability's source, or
/// the spell being cast ([`State::words_of`]).
pub(super) fn printed_on<L: Layout>(
    s: &State<L>,
    itself: Itself<L>,
    source: Option<ObjectRef<L>>,
) -> Words {
    source
        .map(|r| r.slot)
        .or(itself.spell)
        .map_or(Words::NONE, |slot| s.words_of(slot))
}

impl<L: Layout> TargetSet<L> {
    pub(super) fn count(self, s: &State<L>) -> u64 {
        s.count_objects(self.objects)
            + u64::from(self.players.count() + self.abilities.count_ones())
    }

    /// Takes out `target`, already chosen for the same instance of the word "target", which
    /// can't be chosen again ([CR 115.3]).
    ///
    /// [CR 115.3]: https://yawgatog.com/resources/magic-rules/#R1153
    fn remove(&mut self, target: Target<L>) {
        if let Some(r) = target.as_object() {
            self.objects.remove(r.slot);
        }
        if let Some(player) = target.as_player() {
            self.players.remove(player);
        }
        if let Some(AbilityTarget::At(place)) = target.as_ability() {
            self.abilities &= !(1 << place);
        }
    }
}

/// Whether every required target can be chosen
/// ([CR 115.3](https://yawgatog.com/resources/magic-rules/#R1153)): "The same target can't be
/// chosen multiple times for any one instance of the word "target" on a spell or ability."
pub(super) fn targetable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    ability: Option<&Ability>,
    you: Seat,
    itself: Itself<L>,
    x: u8,
    source: Option<ObjectRef<L>>,
) -> bool {
    ability.is_none_or(|ability| match ability.targets_or_modes() {
        Ok(specs) => specs.iter().all(|spec| {
            (spec.optional && spec.minimum == 0)
                || enough_candidates(s, t, spec, you, itself, x, source, || {
                    printed_on(s, itself, source)
                })
        }),
        Err(modal) => {
            debug_assert!(t.can(Capability::ModalSpells));
            super::modal::can_choose(s, t, modal, you, itself, x)
        }
    })
}

/// Checks required targets with the word map of the spell or ability being offered.
#[allow(clippy::too_many_arguments)]
pub(super) fn targetable_through<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    ability: Option<&Ability>,
    you: Seat,
    itself: Itself<L>,
    x: u8,
    source: Option<ObjectRef<L>>,
    words: impl Fn() -> Words,
) -> bool {
    ability.is_none_or(|a| {
        a.targets().iter().all(|spec| {
            (spec.optional && spec.minimum == 0)
                || enough_candidates(s, t, spec, you, itself, x, source, &words)
        })
    })
}

/// The slot of an entry's ability source; a spell has none.
pub(super) fn source_of<L: Layout>(entry: &StackEntry<L>) -> Option<L::Slot> {
    entry.source().map(|r| r.slot)
}

/// Whether a chosen target is still legal as its spell or ability resolves
/// (see [CR 608.2b](https://yawgatog.com/resources/magic-rules/#R6082b)): "A target that's no
/// longer in the zone it was in when it was targeted is illegal. Other changes to the game
/// state may cause a target to no longer be legal". A zone change gives the object a new
/// incarnation, so a stale reference is illegal, and an ability that has left the stack is
/// gone ([`AbilityTarget::Gone`]). A player who gains protection from everything "can't be
/// targeted by spells or abilities" (see [CR 702.16j]).
///
/// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
pub(crate) fn still_legal<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    ability: &Ability,
    target: Target<L>,
) -> bool {
    match ability.targets().get(target.spec().index()) {
        Some(spec) => still_legal_for_spec(s, t, entry, spec, target),
        // A target of a card spliced onto the spell (see CR 702.47d).
        None => super::splice::still_legal(s, t, entry, target),
    }
}

pub(crate) fn still_legal_for_spec<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    spec: &TargetSpec,
    target: Target<L>,
) -> bool {
    let you = entry.controller();
    let itself = Itself::resolving(entry);
    let Some(r) = target.as_object() else {
        if let Some(player) = target.as_player() {
            return player_targetable(s, t, spec, player, you, itself, entry.source());
        }
        return ability_still_legal(s, t, entry, spec, target);
    };
    if !s.is_current(r) {
        return false;
    }
    entry_candidates(s, t, entry, spec, itself)
        .objects
        .contains(r.slot)
}

/// [`still_legal`] for an ability target: out of line, as [`ability_domain`] is.
#[cold]
#[inline(never)]
fn ability_still_legal<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    spec: &TargetSpec,
    target: Target<L>,
) -> bool {
    let Some(AbilityTarget::At(place)) = target.as_ability() else {
        return false;
    };
    let itself = Itself::resolving(entry);
    let set = entry_candidates(s, t, entry, spec, itself);
    place < 64 && set.abilities & (1 << place) != 0
}

/// Chooses the targets of the triggered ability just put on the stack, if it has any.
///
/// See [CR 603.3d](https://yawgatog.com/resources/magic-rules/#R6033d): "The remainder of the
/// process for putting a triggered ability on the stack is identical to the process for
/// casting a spell listed in rules 601.2c-d. If a choice is required when the triggered
/// ability goes on the stack but no legal choices can be made for it, ... the ability is
/// simply removed from the stack."
pub(crate) fn target_trigger<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let entry = top(s);
    let Some(ability) = entry.ability_in(t) else {
        return Ok(());
    };
    if ability.targets().is_empty() {
        // The trigger is already on the stack, with no choices to announce first
        // (see [CR 603.3](https://yawgatog.com/resources/magic-rules/#R6033)):
        // "its controller puts it on the stack as an object that's not a card".
        sink.note(ability_event(entry));
        return Ok(());
    }
    if !targetable_through(
        s,
        t,
        Some(ability),
        entry.controller(),
        Itself::top(entry),
        vellum_kernel::UnsignedNumber::to_u8_saturating(entry.x),
        entry.source(),
        || s.entry_words(entry),
    ) {
        s.take_top_of_stack();
        s.settle_captured_words();
        sink.departed(|| s.stack().len());
        return Ok(());
    }
    let c = Casting::new(entry.controller(), CastKind::Trigger, CastStep::TargetCount);
    advance(s, t, sink, c)
}

/// The targets a stack entry can choose through its captured wording.
fn entry_candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    spec: &TargetSpec,
    itself: Itself<L>,
) -> TargetSet<L> {
    candidates_through(
        s,
        t,
        spec,
        entry.controller(),
        itself,
        vellum_kernel::UnsignedNumber::to_u8_saturating(entry.x),
        entry.source(),
        s.entry_words(entry),
    )
}

/// The objects or players the current target spec can still choose: not one already chosen
/// for it.
pub(super) fn target_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> TargetSet<L> {
    let entry = top(s);
    let spec = target_spec(s, t, entry, c.spec).expect("the pending target spec");
    let itself = Itself::top(entry);
    let mut set = entry_candidates(s, t, entry, spec, itself);
    for &target in entry.targets.iter().filter(|x| x.spec() == c.spec) {
        set.remove(target);
    }
    set
}

/// Whether the effect whose target is being announced
/// ([CR 601.2c](https://yawgatog.com/resources/magic-rules/#R6012c): "The player announces
/// their choice of an appropriate object or player for each target the spell requires") would
/// take the object in `slot` from its controller, were it chosen
/// ([`Ability::takes_target`](crate::card::Ability::takes_target)): a permanent removed from
/// the battlefield, or a spell countered
/// (see [CR 701.6a](https://yawgatog.com/resources/magic-rules/#R7016a): "To counter a spell or
/// ability means to cancel it, removing it from the stack. It doesn't resolve and none of
/// its effects occur. A countered spell is put into its owner's graveyard."). This describes
/// the choice: it neither runs the effect nor says whether the object is a legal target.
pub fn target_takes<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    let Pending::Casting(c) = *s.pending() else {
        return false;
    };
    let announcing = matches!(c.step, CastStep::TargetCount | CastStep::Target { .. });
    let ability = s.stack().last().and_then(|entry| entry.ability_in(t));
    let how = match s.object(slot).zone() {
        Zone::Battlefield => Takes::Removal,
        Zone::Stack => Takes::Counter,
        Zone::Library
        | Zone::Hand
        | Zone::Graveyard
        | Zone::Exile
        | Zone::Nowhere
        | Zone::Merged
        | Zone::Command => return false,
    };
    announcing
        && ability.is_some_and(|ability| {
            if let Some(modal) = ability.modes() {
                let entry = top(s);
                let picks = s.spell_modes(entry.spell().expect("a modal spell").slot);
                modal
                    .target(picks, c.spec)
                    .is_some_and(|(mode, spec)| mode.ability().takes_target(spec, how))
            } else {
                ability.takes_target(c.spec, how)
            }
        })
}

pub(super) fn target_candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<Candidates<L>, Full> {
    let TargetSet {
        objects,
        players,
        abilities,
    } = target_options(s, t, c);
    let down = face_down_targets(s, t, objects);
    if players.is_empty() && abilities == 0 && down.is_empty() {
        return Ok(Candidates::Objects(collapse(s, objects)));
    }
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for player in players.in_seat_order() {
        list.push(Opt::Player(player))?;
    }
    // Abilities on the stack, the top first, as the stack is read.
    let mut unlisted = abilities;
    while unlisted != 0 {
        let place = usize::try_from(unlisted.ilog2()).expect("a bit in a u64");
        unlisted &= !(1 << place);
        list.push(Opt::Ability(index::<L>(place)))?;
    }
    Candidates::<L>::extend_options(&mut list, collapse(s, objects & !down), |out, slot| {
        out.push(Opt::Object(slot))
    })?;
    if !down.is_empty() {
        ordered_face_down_targets(s, down, &mut list)?;
    }
    Ok(Candidates::Options(list))
}

/// See [CR 708.6]: players distinguish face-down objects by "the order spells were cast"
/// and "the order that face-down permanents entered the battlefield". Keep those orders
/// in the targets so a slot's position never depends on the name on its hidden face.
///
/// [CR 708.6]: https://yawgatog.com/resources/magic-rules/#R7086
fn face_down_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
) -> Bitboard<L::Slot> {
    if t.can(Capability::Morph) {
        objects.filter(|slot| s.object(slot).face() == FaceIx::DOWN)
    } else {
        Bitboard::EMPTY
    }
}

#[cold]
fn ordered_face_down_targets<L: Layout>(
    s: &State<L>,
    down: Bitboard<L::Slot>,
    list: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    for &slot in s.battlefield().iter().filter(|&&slot| down.contains(slot)) {
        list.push(Opt::Object(slot))?;
    }
    for spell in s.stack().iter().filter_map(StackEntry::spell) {
        if down.contains(spell.slot) {
            list.push(Opt::Object(spell.slot))?;
        }
    }
    Ok(())
}
