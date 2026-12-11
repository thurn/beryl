//! A source's second way to make mana, by sacrificing itself, and the abilities the solver
//! reads to find one.
//!
//! Implements: none. Finds the mana abilities `mana::sources` forms twin classes of.

use crate::card::{AbilityKind, CostAction, ObjectAbility};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::State;
use crate::table::{Capability, FaceFacts, GameTable, is_sacrificed};
use vellum_kernel::abilities::Abilities;

use super::{allowed, can_tap, source};

/// The second way a source `player` controls makes mana, the permanent in `slot`,
/// which [`source`] found makes mana for {T} alone: its mana ability that sacrifices it
/// ([`is_sacrificed`]), as "{T}, Sacrifice this land: Add {U}{U}." beside
/// "{T}: Add {U}.". The kinds of mana it makes and how much. Each is a mana ability of its own,
/// and its controller chooses which to activate (see
/// [CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a)): "A player may activate an
/// activated mana ability whenever they have priority". `alternatives` is whether the game's cards have such a face
/// ([`Capability::SacrificeAlternative`]): in a game with none, nothing more is read.
#[inline]
pub(in crate::mana) fn sacrifice_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    alternatives: bool,
) -> Option<(u8, u8)> {
    if !alternatives {
        return None;
    }
    read_alternative(s, t, player, slot)
}

/// [`sacrifice_alternative`] in a game whose cards have such a face. Out of line.
#[cold]
#[inline(never)]
fn read_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<(u8, u8)> {
    find_alternative(s, t, player, slot).map(|(_, made)| (made.colors, made.amount))
}

/// The ability of the permanent in `slot` that [`sacrifice_alternative`] activates.
pub(in crate::mana) fn alternative_ability<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<ObjectAbility> {
    find_alternative(s, t, s.controller(slot), slot).map(|(ability, _)| ability)
}

/// The first mana ability that sacrifices the permanent in `slot` and that `player` may
/// activate now, and the mana it makes.
fn find_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<(ObjectAbility, crate::card::ManaSet)> {
    may_sacrifice_for_mana(s, t, slot)
        .find(|&(ability, a)| {
            is_sacrificed(a)
                && (!a.cost().does(CostAction::Tap) || can_tap(s, player, slot, s.derived(slot)))
                && allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
        })
        .map(|(ability, a)| (ability, a.produces()))
}

/// The abilities of the permanent in `slot` ([`State::abilities`]) that may include a mana
/// ability that sacrifices it ([`is_sacrificed`]), in their order ([`abilities_if`]).
#[inline]
pub(super) fn may_sacrifice_for_mana<'s, L: Layout>(
    s: &'s State<L>,
    t: &'s GameTable,
    slot: L::Slot,
) -> Abilities<'s, L> {
    abilities_if(s, t, slot, FaceFacts::has_mana_beyond_tap)
}

/// The abilities of the permanent in `slot` ([`State::abilities`]) that may include one its
/// face has only where `face` says so of the face's facts, in their order: all of them where
/// it does or where its abilities may come from another face, and otherwise only those
/// granted or lent to it. The solver asks of every source it reads whether it has a mana
/// ability of a rare kind, such as one that sacrifices it, and in a game where one card has
/// one, most of the others' faces have none.
#[inline]
pub(in crate::mana) fn abilities_if<'s, L: Layout>(
    s: &'s State<L>,
    t: &'s GameTable,
    slot: L::Slot,
    face: impl FnOnce(FaceFacts) -> bool,
) -> Abilities<'s, L> {
    if face(s.definition(slot).facts(t)) || t.can(Capability::OtherFaceAbilities) {
        s.abilities(t, slot)
    } else {
        s.granted_abilities(t, slot)
    }
}

/// Whether `ability` of the permanent in `slot` is the mana ability [`sacrifice_alternative`]
/// finds: one that sacrifices its source, which also makes mana for {T}
/// alone, which priority offers as an option of its own.
pub(crate) fn is_alternative<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    t.can(Capability::SacrificeAlternative)
        && s.abilities(t, slot).any(|(a, printed)| {
            a == ability && printed.kind() == AbilityKind::Mana && is_sacrificed(printed)
        })
        && source(s, t, s.controller(slot), slot, s.derived(slot))
            .is_some_and(|(.., consumed)| !consumed)
}
