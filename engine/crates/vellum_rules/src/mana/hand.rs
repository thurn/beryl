//! Mana abilities of cards in a hand, as "Exile this card from your hand: Add {R}." says
//! ([`is_hand_mana`]). Such a card in the payer's hand is a source a payment consumes, as a
//! Treasure is, ordered after every source that costs nothing to use. Nothing here is read in a
//! game whose cards have no such ability ([`Capability::HandMana`]).
//!
//! The card's owner may activate the ability whenever they could activate any other mana
//! ability (see [CR 605.3a]): "A player may activate an activated mana ability whenever they
//! have priority, whenever they are casting a spell or activating an ability that requires a
//! mana payment, or whenever a rule or effect asks for a mana payment". The card being cast is
//! never its own source: it is on the stack before its cost is paid (see [CR 601.2a]).
//!
//! Implements: none. Finds and activates the sources `mana::pay` pays with.
//!
//! [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a
//! [CR 601.2a]: https://yawgatog.com/resources/magic-rules/#R6012a

use crate::bitboard::Bitboard;
use crate::card::{Ability, ManaColor, ManaSet, ObjectAbility};
use crate::decision::{Candidates, OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Reason, Sink};
use crate::state::{AbilityRef, PendingTrigger, State, TriggeredAbility, Zone, ZoneKey};
#[cfg(doc)]
use crate::table::Capability;
use crate::table::{GameTable, is_hand_mana};

use super::KINDS;
use super::sources::{CLASS_CONSUMED, CLASS_HAND, CONSUMED_RANK, Class, NO_TWIN, Sources};

/// The mana ability of the card in `slot` that works in its owner's hand, if it has one.
pub(super) fn ability_of<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<(ObjectAbility, &'static Ability)> {
    s.abilities(t, slot).find(|&(_, a)| is_hand_mana(a))
}

/// The mana the card in `slot` makes in its owner's hand, if it is a card in `player`'s hand
/// with such an ability.
pub(super) fn makes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<ManaSet> {
    let o = s.object(slot);
    if o.zone() != Zone::Hand || o.owner() != Some(player) {
        return None;
    }
    ability_of(s, t, slot).map(|(_, a)| a.produces())
}

/// Calls `found` with each card in `player`'s hand, but those in `exclude`, that makes mana
/// there, and the mana it makes: in the order of their cards, not of their slots, which the
/// game's randomness chose.
pub(super) fn each_source<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    exclude: Bitboard<L::Slot>,
    mut found: impl FnMut(L::Slot, ManaSet) -> Result<(), Full>,
) -> Result<(), Full> {
    let hand = s.hand_by_definition(player);
    for &slot in hand.as_slice() {
        if exclude.contains(slot) {
            continue;
        }
        if let Some((_, a)) = ability_of(s, t, slot) {
            found(slot, a.produces())?;
        }
    }
    Ok(())
}

/// Adds to `out` an option to activate the mana ability of each card in `player`'s hand that
/// makes mana there, one for each kind of mana it makes, of each set of interchangeable cards
/// (§7.2): what priority offers beside the permanents' mana abilities
/// (`mana::standalone_options`). A list these would fill takes as many as fit, as tapping
/// ahead is never needed.
#[cold]
#[inline(never)]
pub(super) fn options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) {
    let cards = s
        .zone(ZoneKey::Of(player, Zone::Hand))
        .filter(|slot| ability_of(s, t, slot).is_some());
    let cards = crate::engine::collapse(s, cards);
    let _full = Candidates::<L>::extend_options(out, cards, |out, slot| {
        let kinds = ability_of(s, t, slot).map_or(0, |(_, a)| a.produces().colors);
        for kind in (0..KINDS).filter(|&k| kinds & (1 << k) != 0) {
            out.push(Opt::Mana {
                slot,
                color: ManaColor::ALL[kind],
            })?;
        }
        Ok(())
    });
}

/// The first `n` of `members`, cards in a hand of one card: any of them pays the same.
pub(super) fn members<L: Layout>(
    members: Bitboard<L::Slot>,
    n: u8,
) -> Result<L::Queue<L::Slot, 64>, Full> {
    let mut out: L::Queue<L::Slot, 64> = Default::default();
    let mut rest = members;
    for _ in 0..n {
        let Some(slot) = rest.min(|slot| slot) else {
            break;
        };
        out.push(slot)?;
        rest.remove(slot);
    }
    Ok(out)
}

/// Activates the mana ability of the card in `player`'s hand in `slot` for mana of the kind
/// `color`. Its cost is paid first, exiling the card (see [CR 602.2b]): "The remainder of the
/// process for activating an ability is identical to the process for casting a spell listed
/// in rules 601.2b–i." The ability then adds its mana, as a mana ability resolves at once.
///
/// [CR 602.2b]: https://yawgatog.com/resources/magic-rules/#R6022b
#[cold]
#[inline(never)]
pub(crate) fn activate<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    color: ManaColor,
) -> Result<(), Full> {
    let (ability, a) = ability_of(s, t, slot).expect("a card that makes mana in a hand");
    let ObjectAbility::Own(index) = ability else {
        unreachable!("a card in a hand has only its own abilities")
    };
    let (card, face) = s.definition(slot).record(t);
    let source = s.object_ref(slot);
    event::move_one_by(s, t, sink, player, slot, Zone::Exile, Reason::Exile)?;
    let activation = || PendingTrigger {
        of: AbilityRef {
            source: Some(source),
            controller: player.into(),
            ability: TriggeredAbility::own(index),
            card,
            face,
        },
        ..PendingTrigger::default()
    };
    crate::interpret::mana_ability(s, t, sink, activation, a, color, None)
}

/// [`activate`], then spends `n` of the mana it made on the payment that activated it.
#[allow(clippy::too_many_arguments)]
pub(super) fn spend<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    color: ManaColor,
    n: L::Mana,
) -> Result<(), Full> {
    activate(s, t, sink, player, slot, color)?;
    s.spend_mana(player, color, n);
    Ok(())
}

/// Adds to `out` a consumed class for each card in `player`'s hand, but those in `exclude`,
/// whose mana ability exiles it from the hand (`mana::hand`): one class for the copies of one
/// card, which are interchangeable. Its rank is that of every consumed class, after every source
/// that costs nothing to use, so a plan that keeps the card is found and offered first.
#[cold]
#[inline(never)]
pub(super) fn classes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    exclude: Bitboard<L::Slot>,
    out: &mut Sources<L>,
) -> Result<(), Full> {
    each_source(s, t, player, exclude, |slot, made| {
        out.has_consumed = true;
        out.has_several |= made.amount > 1;
        let card = s.definition(slot).key();
        let same = |c: &Class<L>| c.is_hand() && c.least == card && c.has_room(1);
        if let Some(i) = out.classes.iter().position(same) {
            let c = &mut out.classes.as_mut_slice()[i];
            c.members.insert(slot);
            c.count += 1;
            return Ok(());
        }
        out.classes.push(Class {
            kinds: made.colors,
            amount: made.amount,
            rank: CONSUMED_RANK,
            count: 1,
            members: Bitboard::single(slot),
            least: card,
            flags: CLASS_CONSUMED | CLASS_HAND,
            twin: NO_TWIN,
        })
    })
}
