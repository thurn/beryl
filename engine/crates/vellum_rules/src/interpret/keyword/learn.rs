//! Learn ([CR 701.48]).
//!
//! [CR 701.48]: https://yawgatog.com/resources/magic-rules/#R70148

use vellum_card::{Filter, Players, Prompt, Purpose, Subtype};

use crate::actions::discard;
use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::state::{Zone, ZoneKey};
use crate::zones::{drawing, outside};

/// What learn may bring in from outside the game: a Lesson card.
const LESSON: Filter = Filter::Subtype(Subtype::Lesson);

/// [`KeywordEffect::Learn`](vellum_card::KeywordEffect::Learn) ([CR 701.48a]): "“Learn” means
/// “You may discard a card. If you do, draw a card. If you didn't discard a card, you may
/// reveal a Lesson card you own from outside the game and put it into your hand.”"
///
/// Each player learns in turn order, with one [`Purpose::Learn`] choice among the actions they
/// can take: the Lesson only while they own a Lesson card outside the game, which in a match
/// is their sideboard (see [CR 400.11b]: "Some effects bring cards into a game from outside the
/// game."), the discard only
/// while they have a card in hand, and doing nothing always. A player who can take neither
/// action is not asked. The Lesson is then chosen as a wish chooses its card, and may still be
/// declined. The outcome is the cards drawn or brought into the hand.
///
/// [CR 701.48a]: https://yawgatog.com/resources/magic-rules/#R70148a
/// [CR 400.11b]: https://yawgatog.com/resources/magic-rules/#R40011b
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
) -> Result<Outcome<L>, Stop> {
    let mut gained = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let lesson = outside::owns_outside(run, player, LESSON);
        let hand = run.state().zone(ZoneKey::Of(player, Zone::Hand));
        if !lesson && hand.is_empty() {
            continue;
        }
        let options = [
            lesson.then_some(Purpose::LEARN_LESSON),
            (!hand.is_empty()).then_some(Purpose::LEARN_REDRAW),
            Some(Purpose::LEARN_NOTHING),
        ];
        let (game, resolution) = run.resolving();
        let prompt = Prompt::new(Purpose::Learn);
        let chosen = choices::number_among(
            game,
            resolution,
            player,
            options.into_iter().flatten(),
            prompt,
        )?;
        match chosen {
            Purpose::LEARN_LESSON => gained |= outside::wish_for(run, player, LESSON)?.objects,
            Purpose::LEARN_REDRAW => {
                let (game, resolution) = run.resolving();
                if !discard::discard_cards(game, resolution, player, 1)?.is_empty() {
                    let before = game.state.zone(ZoneKey::Of(player, Zone::Hand));
                    drawing::draw(game, player, 1.into())?;
                    gained |= game.state.zone(ZoneKey::Of(player, Zone::Hand)) & !before;
                }
            }
            _ => {}
        }
    }
    Ok(Outcome::acted_on(run.state(), gained))
}
