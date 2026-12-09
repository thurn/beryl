//! Miracle ([CR 702.94]): a card cast as it is drawn.
//!
//! [CR 702.94]: https://yawgatog.com/resources/magic-rules/#R70294
//!
//! A card with miracle lists its cost as [`CastingOption::Miracle`] and its linked triggered
//! ability as [`Ability::miracle`]. As its owner draws it, if it is the first card they drew
//! this turn, they are asked whether to reveal it ([`as_drawn`]); a yes reveals it and makes
//! the ability trigger. The ability's cast is offered for the miracle cost alone
//! (`casting::costs::miracle_sets`), and only while the card is still the object that was
//! revealed.
//!
//! Implements: CR 702.94
//!
//! [`CastingOption::Miracle`]: vellum_card::CastingOption::Miracle
//! [`Ability::miracle`]: vellum_card::Ability::miracle

use vellum_card::{AbilityIx, Prompt, Purpose, TriggerEvent};
use vellum_kernel::Number as _;

use crate::bitboard::Bitboard;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement;
use crate::state::{AbilityRef, Count, PendingTrigger, State, TriggerInfo, TriggeredAbility};
use crate::table::GameTable;

/// Offers `player`, who has just drawn the card in `slot`, to reveal it for its miracle cost
/// ([CR 702.94a]): "'Miracle [cost]' means 'You may reveal this card from your hand as you
/// draw it if it's the first card you've drawn this turn. When you reveal this card this way,
/// you may cast it by paying [cost] rather than its mana cost.'"
///
/// The question comes as the card is drawn, before the next card of the same instruction is,
/// since an instruction to draw several cards draws them one at a time (see CR 121.2). A card
/// drawn before the first turn, in an opening hand, is drawn in no turn. A card put into the
/// hand other than by a draw never comes here.
///
/// A yes reveals the card to every player and makes the linked ability trigger. It waits with
/// the other triggered abilities, so it goes on the stack the next time a player would receive
/// priority, after the instruction that drew the card has finished (see CR 603.3). The player
/// then plays with the card revealed ([CR 702.94b]): "they play with that card revealed until
/// that card leaves their hand, that ability resolves, or that ability otherwise leaves the
/// stack." Every player knows a revealed card until it is hidden anew, so the reveal itself is
/// all that rule needs here.
///
/// The question is answered as a replacement effect's choice is ([`replacement::answer`]): a
/// game with miracle runs its draws where they may pause ([`replacement::may_ask`]). Out of
/// line: only a game with a card with miracle comes here.
///
/// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
/// [CR 702.94b]: https://yawgatog.com/resources/magic-rules/#R70294b
#[cold]
#[inline(never)]
pub(crate) fn as_drawn<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    slot: L::Slot,
) -> Result<(), Full> {
    let s = &*game.state;
    if s.turn().number() == 0 || s.counted(Count::CardsDrawn, player) != L::Count::ONE {
        return Ok(());
    }
    let Some(ability) = miracle_ability(s, game.table, slot) else {
        return Ok(());
    };
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    options.push(Opt::Yes)?;
    options.push(Opt::No)?;
    let d = Decision::options(
        player,
        DecisionKind::YesNo,
        options,
        Prompt::new(Purpose::Miracle),
    )
    .about(Bitboard::single(slot));
    let answer = replacement::answer(game.state, game.sink, &d)?;
    if d.candidates.option(answer) != Some(Opt::Yes) {
        return Ok(());
    }
    game.state.reveal(game.sink, player, slot);
    let s = &mut *game.state;
    let (card, face) = s.definition(slot).record(game.table);
    let trigger = PendingTrigger {
        of: AbilityRef {
            source: Some(s.object_ref(slot)),
            card,
            face,
            ability: TriggeredAbility::own(ability),
            controller: player.into(),
        },
        info: TriggerInfo::default(),
        words: None,
        batch: Default::default(),
    };
    s.queue_trigger(trigger)
}

/// Whether `player`'s next draw may ask whether to reveal a card with miracle ([`as_drawn`]):
/// they have drawn no card this turn and the top card of their library, the card a draw takes
/// (see CR 121.1: "A player draws a card by putting the top card of their library into their
/// hand."), has miracle.
///
/// This reads which card is on top, which no player knows. The answer only chooses whether a
/// run is made on a copy of the state, and a run that meets no question does the same on
/// either, so nothing a player could not know changes what happens. It holds only while that
/// card stays the one drawn: the caller makes sure nothing replaces the draw and no replay of
/// a save binds another card to the slot as it is drawn ([`crate::chance::replaying`]).
pub(crate) fn may_ask_on_next_draw<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    s.counted(Count::CardsDrawn, player).to_i64() == 0
        && s.library_cards_from_top(player)
            .next()
            .is_some_and(|slot| miracle_ability(s, t, slot).is_some())
}

/// The index of the miracle triggered ability of the card in `slot`, if its face has one
/// ([`vellum_card::Ability::miracle`]). A card in a hand has its printed characteristics.
#[allow(
    clippy::disallowed_methods,
    reason = "a card in a hand has the abilities of its printed face"
)]
fn miracle_ability<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Option<AbilityIx> {
    let abilities = s.copiable(slot).face(t).abilities;
    let index = abilities.iter().position(|ability| {
        ability
            .trigger()
            .is_some_and(|trigger| trigger.event == TriggerEvent::Miracle)
    })?;
    Some(AbilityIx::new(u8::try_from(index).ok()?))
}
