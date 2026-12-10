//! Fabricate ([CR 702.123]).
//!
//! [CR 702.123]: https://yawgatog.com/resources/magic-rules/#R702123

use vellum_card::{CardDef, Players, Prompt, Purpose};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::state::CounterKind;
use crate::zones::{counters, tokens};

/// [`KeywordEffect::Fabricate`](vellum_card::KeywordEffect::Fabricate) ([CR 702.123a]):
/// "“Fabricate N” means “When this permanent enters, you may put N +1/+1 counters on it. If you
/// don't, create N 1/1 colorless Servo artifact creature tokens.”" The ability's controller
/// chooses as it resolves (see [CR 608.2d]): "If an effect of a spell or ability offers any
/// choices other than choices already made as part of casting the spell, activating the
/// ability, or otherwise putting the spell or ability on the stack, the player announces these
/// while applying the effect." A permanent no longer on the battlefield can't have counters put
/// on it, so its controller creates the tokens without being asked. Each instance triggers
/// on its own ([CR 702.123b]): "If a permanent has multiple instances of fabricate, each
/// triggers separately." The outcome is the permanent or the tokens.
///
/// [CR 702.123a]: https://yawgatog.com/resources/magic-rules/#R702123a
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
/// [CR 702.123b]: https://yawgatog.com/resources/magic-rules/#R702123b
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    count: u8,
    servo: &'static CardDef,
) -> Result<Outcome<L>, Stop> {
    if count == 0 {
        return Ok(Outcome::NOTHING);
    }
    let (game, resolution) = run.resolving();
    let player = resolution.entry.controller();
    let source = resolution
        .entry
        .object()
        .and_then(|r| game.state.permanent(r));
    if let Some(permanent) = source {
        let slot = permanent.slot();
        let prompt = Prompt::new(Purpose::Fabricate).most(u16::from(count));
        if choices::yes_no(game, resolution, player, prompt, Bitboard::single(slot))? {
            // Fabricate is the ability's instruction, so an effect puts the counters.
            counters::add(game, permanent, CounterKind::PlusOne, count.into(), true)?;
            return Ok(Outcome::acted_on(run.state(), Bitboard::single(slot)));
        }
    }
    let count = vellum_card::Amount::Fixed(count);
    Ok(tokens::create_instruction(run, Players::You, servo, count)?)
}
