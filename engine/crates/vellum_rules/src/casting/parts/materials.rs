//! Craft's materials ([`CostPart::Materials`]): objects chosen from among the permanents the
//! player controls and the cards in their graveyard together, exiled at once, and linked to the
//! craft card.
//!
//! Implements: CR 702.167a, CR 702.167b, CR 702.167c
//!
//! [CR 702.167a](https://yawgatog.com/resources/magic-rules/#R702167a): "It means “[Cost],
//! Exile this permanent, Exile [materials] from among permanents you control and/or cards in
//! your graveyard: Return this card to the battlefield transformed under its owner’s control.
//! Activate only as a sorcery.”"
//! [CR 702.167b](https://yawgatog.com/resources/magic-rules/#R702167b): "If an object in the
//! [materials] of a craft ability is described using only a card type or subtype without the
//! word “card,” it refers to either a permanent on the battlefield that is that type or subtype
//! or a card in a graveyard that is that type or subtype."
//! [CR 702.167c](https://yawgatog.com/resources/magic-rules/#R702167c): "This refers to cards
//! in exile that were exiled to pay the activation cost of the craft ability that put this
//! permanent onto the battlefield."

use crate::bitboard::Bitboard;
use crate::card::{Chosen, CostAction, CostPart, Measure, Words};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Reason, Sink};
use crate::state::{ObjectRef, State, Zone};
use crate::table::GameTable;
use vellum_kernel::memos::{LinkKind, Memo};

use super::eligibility::candidates_through;

/// Whether `part` is craft's materials.
pub(super) fn is_materials(part: Option<&CostPart>) -> bool {
    matches!(part, Some(CostPart::Materials(_)))
}

/// The objects `player` may exile as materials: the cards in their graveyard and the
/// permanents they control that `chosen`'s filter accepts, never `itself`, the craft
/// permanent.
pub(super) fn candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    chosen: &Chosen,
    words: Words,
) -> Bitboard<L::Slot> {
    let in_graveyard = Chosen {
        zone: Zone::Graveyard,
        ..*chosen
    };
    let on_battlefield = Chosen {
        zone: Zone::Battlefield,
        ..*chosen
    };
    let exile = CostAction::Exile;
    candidates_through(s, t, player, itself, exile, &in_graveyard, words)
        | candidates_through(s, t, player, itself, exile, &on_battlefield, words)
}

/// Whether `player` has the materials a craft ability of the object in `itself` needs
/// (see [CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183)): "A player can't pay a
/// cost without having the necessary resources to pay it fully."
pub(crate) fn materials_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    itself: L::Slot,
    chosen: &Chosen,
    words: Words,
) -> bool {
    let Measure::Count(n) = chosen.measure else {
        unreachable!("the card table refuses materials of another measure");
    };
    s.count_objects(candidates(s, t, player, itself, chosen, words)) >= u64::from(n)
}

/// Exiles the materials chosen, all at once, and links each card that is then in exile to
/// `source`, the craft permanent as it was when its ability was activated. A token chosen
/// ceases to exist in exile (see CR 111.7), so nothing refers to it.
pub(super) fn pay<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    source: ObjectRef<L>,
    objects: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let mut game = Game::new(s, t, sink);
    crate::zones::move_all_by(&mut game, player, objects, Zone::Exile, Reason::Exile)?;
    link(s, t, source, objects & s.in_zone(Zone::Exile))
}

/// Links each of `cards`, now in exile, to `source` (see CR 702.167c): the materials, and the
/// craft card itself, exiled by its own cost. The link names the permanent as it was, which
/// is no longer current, so the ability's effect finds the card in exile (see
/// [CR 400.7j](https://yawgatog.com/resources/magic-rules/#R4007j)): "If the cost of a spell or
/// ability causes an object to move to a public zone, that spell or ability’s effects can find
/// that object."
pub(super) fn link<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    source: ObjectRef<L>,
    cards: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let memo = Memo::linked(LinkKind::ExiledWith, source);
    for &slot in s.in_game_order(t, cards)?.iter() {
        s.remember(slot, memo)?;
    }
    Ok(())
}
