//! Shuffle ([CR 701.24](https://yawgatog.com/resources/magic-rules/#R70124)).
//!
//! Implements: CR 701.24

use vellum_card::{Objects, Players};

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::{Event, Reason};
use crate::state::Zone;
use crate::zones;

/// Shuffles a player's library
/// ([CR 701.24a](https://yawgatog.com/resources/magic-rules/#R70124a)): "To shuffle a
/// library or a face-down pile of cards, randomize the cards within it so that no player
/// knows their order." The order comes from the game's stream for shuffles
/// ([`crate::chance`]).
pub fn shuffle<L: Layout>(game: &mut Game<'_, L>, player: Seat) -> Result<(), Full> {
    game.state.shuffle_library(player)?;
    game.sink.note(Event::LibraryShuffled { player });
    Ok(())
}

/// [`Effect::Shuffle`](vellum_card::Effect::Shuffle): "[Player] shuffles their library"
/// ([`shuffle`]). The outcome counts the libraries shuffled, including an empty library
/// ([CR 701.24e]): "If an effect causes a player to shuffle a library containing zero or
/// one cards, abilities that trigger when a library is shuffled will still trigger."
///
/// [CR 701.24e]: https://yawgatog.com/resources/magic-rules/#R70124e
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
) -> Result<Outcome<L>, Full> {
    let shuffled = shuffle_for_players(run, players)?;
    Outcome::of(Bitboard::EMPTY, shuffled)
}

/// [`Effect::ShuffleInto`](vellum_card::Effect::ShuffleInto): "[Player] shuffles [cards] into
/// their library." The cards go to their owners' libraries together
/// (see [CR 400.3](https://yawgatog.com/resources/magic-rules/#R4003)), and then each of the
/// players shuffles, in turn order
/// (see [CR 101.4](https://yawgatog.com/resources/magic-rules/#R1014)), whether or not any card
/// was theirs
/// ([CR 701.24d](https://yawgatog.com/resources/magic-rules/#R70124d)): "If an effect would
/// cause a player to shuffle a set of objects into a library, that library is shuffled even
/// if there are no objects in that set." The outcome is the cards that are in a library.
///
/// Players who share a library ([`crate::state::State::zone_owners`]) shuffle it once, by the
/// first of them in turn order: shuffling it again would randomize what is already random.
pub(crate) fn into_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    cards: Objects,
) -> Result<Outcome<L>, Full> {
    let cards = run.elsewhere_than(cards, Zone::Library);
    // A card that leaves a shared graveyard is taken by the player who shuffles it in, or by
    // the controller of the spell or ability when several players do.
    let taker = (run.scene().players(players).sole()).unwrap_or_else(|| run.taker());
    zones::move_all_by(run.game(), taker, cards, Zone::Library, Reason::Effect)?;
    shuffle_for_players(run, players)?;
    Ok(run.now_in(cards, Zone::Library))
}

#[inline]
fn shuffle_for_players<L: Layout>(run: &mut Run<'_, '_, L>, players: Players) -> Result<u32, Full> {
    let libraries = run.state().zone_owners(Zone::Library).count();
    let libraries = usize::try_from(libraries).unwrap_or(usize::MAX);
    let mut shuffled = 0;
    for player in run.in_turn_order(players).take(libraries) {
        shuffle(run.game(), player)?;
        shuffled += 1;
    }
    Ok(shuffled)
}
