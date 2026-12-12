//! The static abilities of the players' emblems, which the layers and the player rules read
//! in a game where a card gives a player an emblem with one
//! ([`Capability::EmblemStatics`](crate::table::Capability::EmblemStatics)).
//!
//! Implements: none. Lists emblems' static abilities for the parent module's layers.

use vellum_card::{Ability, AbilityKind, Words};
use vellum_kernel::derive::Rederive;

use super::{Apply, Applying, Target, apply};
use crate::bitboard::Bitboard;
use crate::filter;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, PerPlayer};
use crate::state::{LayerChange, Rules, State};
use crate::table::GameTable;

/// Lists among the effects to apply each continuous effect of a static ability of each
/// emblem of each player (see [CR 114.4]): "Abilities of emblems function in the command
/// zone."
///
/// An emblem has no timestamp. Its effects take the earliest, 0, so they apply before the
/// permanents' in their layer, and one player's emblems apply in the order they were made.
/// The card table accepts only an emblem whose effects add to power and toughness or add
/// keywords or protection, in one part (`vellum_kernel::static_ability::check_emblem`), and
/// such changes come out the same in any order among themselves.
///
/// Out of line: only a game with such an emblem comes here, and it loops over at most a few
/// emblems for each player.
///
/// [CR 114.4]: https://yawgatog.com/resources/magic-rules/#R1144
#[cold]
#[inline(never)]
pub(super) fn list<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    list: &mut Option<Applying<L>>,
) -> Result<(), Full> {
    let mut listed = Ok(());
    for player in s.players().in_seat_order() {
        for (at, &card) in s.player(player).emblems().iter().enumerate() {
            let at = u8::try_from(at).expect("a player has fewer than 256 emblems");
            for (ability, order) in abilities(t, card).zip(0..) {
                let Some(spec) = ability.layer() else {
                    continue;
                };
                crate::coverage::hit(ability);
                let &[modification] = spec.modifications else {
                    unreachable!("the card table refuses an emblem's effect in several parts");
                };
                // "You" is the emblem's holder: an emblem is owned and controlled by the
                // player who got it (see CR 114.2).
                let change = LayerChange::resolve(modification, player, &Words::NONE, || {
                    crate::card::Colors::NONE
                })?
                .expect("the card table accepts only an emblem's change with a fixed amount");
                listed = listed.and(list.get_or_insert_with(Default::default).push(Apply {
                    layer: change.layer(),
                    timestamp: 0,
                    order,
                    part: 0,
                    target: Target::Emblem { player, at },
                    source: card,
                    change,
                    from: None,
                    grant_source: None,
                    parts: 1,
                }));
            }
        }
    }
    listed
}

/// The abilities of the emblem that is the game's card `card`: those of its one face.
#[allow(
    clippy::disallowed_methods,
    reason = "an emblem has one face, which never changes"
)]
fn abilities(
    t: &GameTable,
    card: impl crate::ids::CardId,
) -> impl Iterator<Item = &'static Ability> {
    t.def(card).faces.iter().flat_map(|face| face.abilities)
}

/// The static ability of an emblem that `a`, an effect [`list`] made, is.
pub(super) fn ability_of<L: Layout>(t: &GameTable, a: &Apply<L>) -> &'static Ability {
    abilities(t, a.source)
        .nth(usize::from(a.order))
        .expect("an emblem's effect names one of its abilities")
}

/// The permanents `a`, an effect of an emblem of `player`, applies to now: those its
/// filter accepts, read against the layer results so far, with "you" its holder.
pub(super) fn members<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    a: &Apply<L>,
    player: Seat,
) -> Bitboard<L::Slot> {
    apply::emblem_members(s, t, player, ability_of(t, a))
}

/// Adds to `rules` the rules the static abilities of each player's emblems change, for the
/// players each names, "you" read as the emblem's holder (see [CR 613.11]): "Some continuous
/// effects affect game rules rather than objects. For example, effects may modify a player's
/// maximum hand size". An emblem never loses an ability, so each applies.
///
/// Out of line, as [`list`] is.
///
/// [CR 613.11]: https://yawgatog.com/resources/magic-rules/#R61311
#[cold]
#[inline(never)]
pub(super) fn player_rules<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    rules: &mut PerPlayer<L, Rules>,
) {
    for holder in s.players().in_seat_order() {
        for &card in s.player(holder).emblems() {
            for ability in abilities(t, card) {
                let (AbilityKind::Static, Some(rule)) = (ability.kind(), ability.rule()) else {
                    continue;
                };
                // The card table has numbered every rule change its cards name, emblems'
                // among them.
                let Some(id) = t.rule_id(rule) else {
                    continue;
                };
                crate::coverage::hit(ability);
                // A rule about creatures, which the combat declarations read from the emblem,
                // is no rule for players.
                if rule.what.about().is_some() {
                    continue;
                }
                for player in s.players().in_seat_order() {
                    if filter::is_for(&rule.players, player, holder) {
                        rules[player.index()] = rules[player.index()].with(id);
                    }
                }
            }
        }
    }
}
