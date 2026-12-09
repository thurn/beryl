//! Actions from opening hands, taken after the mulligans and before the first turn (see
//! [CR 103.6]).
//!
//! Implements: CR 103.6, CR 103.6a, CR 103.6b
//!
//! [CR 103.6]: https://yawgatog.com/resources/magic-rules/#R1036

use vellum_card::{AbilityIx, Prompt, Purpose};

use crate::bitboard::Bitboard;
use crate::card::Ability;
use crate::decision::{Decision, DecisionKind, Opt};
use crate::fixed::Full;
use crate::game::{Game, start};
use crate::ids::Seat;
use crate::interpret::{self, choices};
use crate::layout::{Layout, Queue};
use crate::replacement::{self, event::Sink};
use crate::state::{
    AbilityRef, PendingTrigger, State, TriggerInfo, TriggeredAbility, Zone, ZoneKey,
};
use crate::table::GameTable;

/// The most actions one player picks from one opening hand before a game in the `Small`
/// layout goes on in `Large` (see `fixed::Full`): far more than an opening hand holds.
const PICKS: usize = 16;

/// Asks each player in turn order from the starting player which actions to take with the
/// cards of their opening hand, and takes them in the order picked ([CR 103.6]): "Some cards
/// allow a player to take actions with them from their opening hand. Once the mulligan process
/// (see rule 103.5) is complete, the starting player may take any such actions in any order.
/// Then each other player in turn order may do the same."
///
/// A player is asked once, about the cards whose ability's condition holds, and picks the
/// cards to act with one at a time, then ends. Each action is the ability's body, carried out
/// with no stack entry ([`interpret::opening_hand_action`]): putting the card onto the
/// battlefield ([CR 103.6a]): "If a card allows a player to begin the game with that card on
/// the battlefield, the player taking this action puts that card onto the battlefield." or
/// revealing it ([CR 103.6b]): "If a card allows a player to reveal it from their opening
/// hand, the player taking this action does so." A card an earlier action moved out of the
/// hand takes no action. No player has priority, so the state-based actions and the triggered
/// abilities the actions cause wait for the first upkeep's first priority, as a restarted
/// game's carried cards do (see CR 728.4).
///
/// It runs as a step's turn-based actions do, on a copy of the state with the record of
/// answers given so far (`turn::paused_step`): a question stops the run, and the run starts
/// again from the end of the mulligans once it is answered. Out of line: only a game with a
/// card that acts from an opening hand comes here, once.
///
/// [CR 103.6]: https://yawgatog.com/resources/magic-rules/#R1036
/// [CR 103.6a]: https://yawgatog.com/resources/magic-rules/#R1036a
/// [CR 103.6b]: https://yawgatog.com/resources/magic-rules/#R1036b
#[cold]
#[inline(never)]
pub(crate) fn take_actions<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    for player in start::turn_order(s) {
        let offered = offered(s, t, player);
        if offered.is_empty() {
            continue;
        }
        let picked = pick(s, t, sink, player, offered)?;
        for &slot in picked.as_slice() {
            act(s, t, sink, player, slot)?;
        }
    }
    Ok(())
}

/// The cards in `player`'s hand with an ability that acts from an opening hand whose condition
/// holds for them.
fn offered<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Bitboard<L::Slot> {
    s.zone(ZoneKey::Of(player, Zone::Hand)).filter(|slot| {
        opening_ability(s, t, slot).is_some_and(|(index, ability)| {
            interpret::condition_holds(s, t, &activation(s, t, player, slot, index), ability)
        })
    })
}

/// Asks `player` for the cards of `offered` to act with, one pick at a time, each a pick of
/// one more card or of the end ([`choices::pick_or_end_options`]). Returns the cards in the
/// order picked.
fn pick<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    offered: Bitboard<L::Slot>,
) -> Result<L::Queue<L::Slot, PICKS>, Full> {
    let most = u16::try_from(offered.count()).unwrap_or(u16::MAX);
    let prompt = Prompt::new(Purpose::OpeningHand).most(most);
    let mut picked = <L::Queue<L::Slot, PICKS>>::default();
    let mut left = offered;
    while !left.is_empty() {
        let options = choices::pick_or_end_options(&Game::new(s, t, sink), left)?;
        let d = Decision::options(player, DecisionKind::ChooseUpTo, options, prompt);
        let answer = replacement::answer(s, sink, &d)?;
        let Some(Opt::Object(slot)) = d.candidates.option(answer) else {
            break;
        };
        picked.push(slot)?;
        left.remove(slot);
    }
    Ok(picked)
}

/// Takes the action of the card in `slot`, if it is still in `player`'s hand.
fn act<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
) -> Result<(), Full> {
    if !s.zone(ZoneKey::Of(player, Zone::Hand)).contains(slot) {
        return Ok(());
    }
    let Some((index, ability)) = opening_ability(s, t, slot) else {
        return Ok(());
    };
    let activation = activation(s, t, player, slot, index);
    interpret::opening_hand_action(s, t, sink, &activation, ability)
}

/// The action of the card in `slot` as an ability of it, with the card as its source and
/// `player` as its controller.
fn activation<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    index: AbilityIx,
) -> PendingTrigger<L> {
    let (card, face) = s.definition(slot).record(t);
    PendingTrigger {
        of: AbilityRef {
            source: Some(s.object_ref(slot)),
            card,
            face,
            ability: TriggeredAbility::own(index),
            controller: player.into(),
        },
        info: TriggerInfo::default(),
        words: None,
        batch: Default::default(),
    }
}

/// The index and the ability of the card in `slot` that acts from an opening hand, if its face
/// has one ([`vellum_card::Ability::opening_hand`]). A card in a hand has its printed
/// characteristics.
#[allow(
    clippy::disallowed_methods,
    reason = "a card in a hand has the abilities of its printed face"
)]
fn opening_ability<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<(AbilityIx, &'static Ability)> {
    let abilities = s.copiable(slot).face(t).abilities;
    let index = abilities
        .iter()
        .position(|ability| ability.opening_hand_action().is_some())?;
    Some((AbilityIx::new(u8::try_from(index).ok()?), &abilities[index]))
}
