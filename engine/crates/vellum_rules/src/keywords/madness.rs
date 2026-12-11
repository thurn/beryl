//! Madness ([CR 702.35]): a discarded card exiled instead, which its owner may then cast for
//! its madness cost.
//!
//! [CR 702.35]: https://yawgatog.com/resources/magic-rules/#R70235
//!
//! A card with madness lists its discard as [`Ability::madness`], a replacement that works in
//! the hand, and its cost as [`CastingOption::Madness`], which supplies the triggered ability
//! [`MADNESS_CAST`]. A discard of the card moves it to exile rather than to the graveyard
//! ([`into_exile`]), and is still a discard, so "whenever a player discards a card" sees it.
//! Once the batch has moved, the trigger waits for the next time a player would receive
//! priority ([`trigger`]). As it resolves its owner is asked whether to cast the card for its
//! madness cost ([`whether`]), and the cast is offered only for that cost
//! (`casting::costs::only_sets`); a card that is not cast is put into its owner's graveyard.
//!
//! The discard reads the face of each card it moves only in a game with an option that
//! supplies a triggered ability ([`Capability::CastResolutionTriggers`]), so a game with no
//! card with madness, dash, warp or casualty pays nothing for it.
//!
//! Implements: CR 702.35
//!
//! [`Ability::madness`]: vellum_card::Ability::madness
//! [`CastingOption::Madness`]: vellum_card::CastingOption::Madness

use vellum_card::{CastingIx, CastingOption, MADNESS_CAST, Prompt, Purpose};
use vellum_kernel::Number as _;

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Reason;
use crate::resolution::Resolution;
use crate::stack::trigger;
use crate::state::{AbilityRef, PendingTrigger, State, TriggerInfo, TriggeredAbility, Zone};
use crate::table::{Capability, GameTable};

/// Whether the card in `slot`, moving from `from` to `to` for `reason`, is a card with
/// madness being discarded, which goes to exile instead ([CR 702.35a]): "If a player would
/// discard this card, that player discards it, but exiles it instead of putting it into their
/// graveyard". It is applied before the other replacements of the move, as its owner may
/// choose (see CR 616.1): once the card is going to exile, an effect that would exile it
/// instead of putting it into a graveyard no longer applies, and it has the same result.
///
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
#[inline]
pub(crate) fn into_exile<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    from: Zone,
    to: Zone,
    reason: Reason,
) -> bool {
    t.can(Capability::CastResolutionTriggers)
        && matches!(reason, Reason::Discard | Reason::RandomDiscard)
        && from == Zone::Hand
        && to == Zone::Graveyard
        && option(s, t, slot).is_some()
}

/// The index of the madness option of the card in `slot`, if its face has madness's discard
/// ([`vellum_card::Ability::madness`]) and a madness cost. A card in a hand has its printed
/// characteristics, and one in exile kept them.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "a card in a hand or in exile has the abilities of its printed face"
)]
fn option<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Option<CastingIx> {
    s.card_def(t, slot)?;
    let face = s.copiable(slot).face(t);
    let ability = face.abilities.iter().find(|a| a.is_madness())?;
    crate::coverage::hit(ability);
    let index = (face.casting.iter()).position(|o| matches!(o, CastingOption::Madness(_)))?;
    Some(CastingIx::new(u8::try_from(index).ok()?))
}

/// Has madness's triggered ability trigger for the card in `slot`, which a discard has just
/// exiled ([`into_exile`]) ([CR 702.35a]): "When this card is exiled this way, its owner may
/// cast it by paying [cost] rather than paying its mana cost." Its owner controls it, and it
/// waits with the other triggered abilities until a player would receive priority (see
/// CR 603.3).
///
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
#[cold]
#[inline(never)]
pub(crate) fn trigger<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Result<(), Full> {
    let (Some(index), Some(owner)) = (option(s, t, slot), s.object(slot).owner()) else {
        return Ok(());
    };
    let (card, face) = s.definition(slot).record(t);
    let object = s.object_ref(slot);
    let pending = PendingTrigger {
        of: AbilityRef {
            source: Some(object),
            card,
            face,
            ability: TriggeredAbility::from_casting(index),
            controller: owner.into(),
        },
        info: TriggerInfo::new(Some(object), owner, L::Count::ZERO),
        words: None,
        batch: Default::default(),
    };
    trigger::enqueue(s, t, pending)
}

/// Asks `player` whether to cast one of `cards` for its madness cost, as madness's triggered
/// ability resolves ([CR 702.35a]): "its owner may cast it by paying [cost] rather than paying
/// its mana cost. If that player doesn't, they put this card into their graveyard." It is a
/// yes or no ([`Purpose::Madness`]), asked only when a cast is payable now; a yes leaves
/// `options` with only the casts, so the offer that follows always casts the card. Returns
/// whether to cast it.
///
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
///
/// # Errors
///
/// Returns [`Stop::Pause`] for an unanswered choice and [`Stop::Full`] at a capacity limit.
#[cold]
#[inline(never)]
pub(crate) fn whether<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    options: &mut L::Queue<Opt<L>, OPTIONS>,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Result<bool, Stop> {
    options.retain(|option| matches!(option, Opt::Cast { .. }));
    if options.is_empty() {
        return Ok(false);
    }
    let mut answers = <L::Queue<Opt<L>, OPTIONS>>::default();
    answers.push(Opt::Yes)?;
    answers.push(Opt::No)?;
    let question = Decision::options(
        player,
        DecisionKind::YesNo,
        answers,
        Prompt::new(Purpose::Madness),
    )
    .about(cards);
    let choice = resolution.answer_cast_step(game, &question)?;
    Ok(question.candidates.option(choice) == Some(Opt::Yes))
}

/// Whether `ability` is madness's triggered ability ([`MADNESS_CAST`]).
#[inline]
pub(crate) fn is_cast(ability: &vellum_card::Ability) -> bool {
    std::ptr::eq(ability, &raw const MADNESS_CAST)
}
