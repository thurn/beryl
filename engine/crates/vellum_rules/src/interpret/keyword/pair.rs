//! Soulbond's pairing ([CR 702.95]).
//!
//! A pair is a [`Memo::PairedWith`](vellum_kernel::memos::Memo::PairedWith) on each of its
//! creatures, naming the other's object, which the kernel reads as paired only while both are
//! creatures one player controls (`State::paired_with`). The state-based checks end a pair that
//! has broken, so it does not form again when the change that broke it ends
//! (`State::end_broken_pairs`).
//!
//! [CR 702.95]: https://yawgatog.com/resources/magic-rules/#R70295

use vellum_card::{Objects, Prompt, Purpose, Types};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::continuous::layers;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;

/// [`KeywordEffect::Pair`](vellum_card::KeywordEffect::Pair): soulbond's "you may pair this
/// creature with [`with`]" ([CR 702.95a]): "Soulbond represents two triggered abilities.
/// “Soulbond” means “When this creature enters, if you control both this creature and another
/// creature and both are unpaired, you may pair this creature with another unpaired creature
/// you control for as long as both remain creatures on the battlefield under your control”
/// and “Whenever another creature you control enters, if you control both it and this creature
/// and both are unpaired, you may pair that creature with this creature for as long as both
/// remain creatures on the battlefield under your control.”"
///
/// The controller chooses up to one of the creatures `with` names that is an unpaired creature
/// they control, as the ability resolves. Nothing is paired if the ability's source, or the
/// creature chosen, has left the battlefield, stopped being a creature, come under another
/// player's control or been paired since ([CR 702.95c]): "A creature becomes “paired” with
/// another creature when the soulbond ability resolves. ... If either creature leaves the
/// battlefield or is no longer controlled by the controller of the soulbond ability, the
/// creatures don't become paired." A creature already paired cannot be paired again
/// ([CR 702.95d]): "A creature can't be paired with more than one other creature." The
/// layers are refreshed, so that a static ability of either applies at once. The outcome is
/// the two creatures, or nothing.
///
/// [CR 702.95a]: https://yawgatog.com/resources/magic-rules/#R70295a
/// [CR 702.95c]: https://yawgatog.com/resources/magic-rules/#R70295c
/// [CR 702.95d]: https://yawgatog.com/resources/magic-rules/#R70295d
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    with: Objects,
) -> Result<Outcome<L>, Stop> {
    let named = run.scene().objects(with);
    let (game, resolution) = run.resolving();
    let player = resolution.entry.controller();
    let Some(this) = (resolution.entry.object()).and_then(|r| game.state.permanent(r)) else {
        return Ok(Outcome::NOTHING);
    };
    let this = this.slot();
    if !unpaired_creature_of(game, player, this) {
        return Ok(Outcome::NOTHING);
    }
    let mut candidates = named.filter(|slot| unpaired_creature_of(game, player, slot));
    candidates.remove(this);
    if candidates.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    // A count of 1 says the question is about the creature that just entered.
    let entering = u16::from(matches!(with, Objects::TriggeredOn));
    let prompt = Prompt::new(Purpose::Pair).most(1).count(entering);
    let Some(other) = choices::pick_or_end(game, resolution, player, candidates, prompt)? else {
        return Ok(Outcome::NOTHING);
    };
    let (one, two) = (game.state.object_ref(this), game.state.object_ref(other));
    game.state.pair(one, two)?;
    layers::refresh(game.state, game.table, game.sink)?;
    let mut paired = Bitboard::single(this);
    paired.insert(other);
    Ok(Outcome::acted_on(game.state, paired))
}

/// Whether the permanent in `slot` is an unpaired creature on the battlefield that `player`
/// controls (see [CR 702.95c]).
///
/// [CR 702.95c]: https://yawgatog.com/resources/magic-rules/#R70295c
fn unpaired_creature_of<L: Layout>(game: &Game<'_, L>, player: Seat, slot: L::Slot) -> bool {
    let (s, t) = (game.state(), game.table());
    s.object(slot).on_battlefield()
        && s.types(t, slot).contains(Types::CREATURE)
        && s.controller(slot) == player
        && s.paired_with(slot).is_none()
}
