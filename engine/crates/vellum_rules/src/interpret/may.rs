//! Optional effects ([`Effect::May`]). The effect determines what the question describes,
//! and the interpreter skips a draw, exile, reveal, or sacrifice question when that instruction
//! would do nothing. [`yes_no`] records the player's answer.
//!
//! Implements: none. The resolution choice rule belongs to the choices module.

use vellum_card::{Amount, Effect, Place, Players, Zone};

use crate::actions::sacrifice;
use crate::bitboard::Bitboard;
use crate::card::{Flow, Prompt, Purpose};
use crate::filter::Filter;
use crate::interpret::{Run, choices::yes_no};
use crate::layout::Layout;

/// The yes or no of an [`Effect::May`], about nothing but the effect.
const MAY: Prompt = Prompt::new(Purpose::May);

/// The yes or no of an [`Effect::May`] whose whole effect is to exile cards: whether to move
/// them there.
const MAY_EXILE: Prompt = Prompt::new(Purpose::Move).places(Place::Exile, Place::None);

/// The yes or no of an [`Effect::May`] whose effect is a search: "you may search your
/// library".
const MAY_SEARCH: Prompt = Prompt::new(Purpose::MaySearch);

/// [`Effect::May`] asks the named player whether to apply the effect (see [CR 608.2d]):
/// "the player announces these while applying the effect." An exile question names the
/// cards to exile ([`Purpose::Move`]), and a search question names what it may find
/// ([`Purpose::MaySearch`]). The result is the chosen effect's outcome, or nothing when
/// no player was named, the question was skipped, or the player declined. An optional choice
/// of a permanent to sacrifice skips its question when no permanent qualifies
/// (see [CR 608.2d]): "The player can’t choose an option that’s illegal or impossible".
///
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
#[allow(clippy::too_many_lines)] // One exhaustive match, a line per instruction.
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    effect: &'static Effect,
) -> Flow {
    let Some(player) = run.one(player) else {
        return run.carry_out_or_nothing(None);
    };
    if let Effect::Draw {
        player: drawers, ..
    } = *effect
        && draws_nothing(run, drawers)
    {
        return run.carry_out_or_nothing(None);
    }
    // A search's question names what it finds ("Search your library for an artifact card
    // with mana value 1 or less?").
    let mut described = Filter::Any;
    let (prompt, about) = match *effect {
        Effect::Exile(cards) | Effect::ExileLinked(cards) => {
            let cards = run.elsewhere_than(cards, Zone::Exile);
            if cards.is_empty() {
                return run.carry_out_or_nothing(None);
            }
            (MAY_EXILE, cards)
        }
        Effect::Search { filter, .. } | Effect::SearchZones { filter, .. } => {
            described = filter;
            (MAY_SEARCH, Bitboard::EMPTY)
        }
        Effect::Draw {
            count: Amount::Fixed(1),
            ..
        } => (Prompt::new(Purpose::MayDraw), Bitboard::EMPTY),
        Effect::Shuffle { .. } => (Prompt::new(Purpose::MayShuffle), Bitboard::EMPTY),
        Effect::Reveal(cards) => {
            let cards = run.scene().objects(cards);
            if cards.is_empty() {
                return run.carry_out_or_nothing(None);
            }
            (MAY, cards)
        }
        Effect::SacrificeChosen {
            player,
            filter,
            other,
            ..
        } => {
            if run
                .in_turn_order(player)
                .all(|who| sacrifice::candidates(run, who, filter, other).is_empty())
            {
                return run.carry_out_or_nothing(None);
            }
            (MAY, Bitboard::EMPTY)
        }
        Effect::Fight(first, second) => {
            // No question when there is no fight to choose: either side names no creature on
            // the battlefield.
            let fighters = run.fighters(first, second);
            if fighters.is_empty() {
                return run.carry_out_or_nothing(None);
            }
            (Prompt::new(Purpose::Fight), fighters)
        }
        Effect::Sequence(_)
        | Effect::RollDie(vellum_card::Roll { .. })
        | Effect::If { .. }
        | Effect::May { .. }
        | Effect::Unless { .. }
        | Effect::ForEachPlayer { .. }
        | Effect::ForEachObject { .. }
        | Effect::Repeat { .. }
        | Effect::Choose { .. }
        | Effect::ChooseCards { .. }
        | Effect::KeepByTypeSacrificeRest { .. }
        | Effect::ChooseAtRandom(_)
        | Effect::LookAt { .. }
        | Effect::ChooseValue { .. }
        | Effect::Counter(_)
        | Effect::CounterInto { .. }
        | Effect::CopySpell { .. }
        | Effect::Destroy { .. }
        | Effect::Regenerate(_)
        | Effect::Tap(_)
        | Effect::Untap(_)
        | Effect::SkipNextUntap(_)
        | Effect::Unattach(_)
        | Effect::PhaseOut(_)
        | Effect::Goad(_)
        | Effect::SetPrepared { .. }
        | Effect::ExileUntilThisLeaves(_)
        | Effect::Sacrifice(_)
        | Effect::ReturnToHand(_)
        | Effect::PutIntoGraveyard(_)
        | Effect::ReturnToBattlefield(_)
        | Effect::PutOntoBattlefield(_)
        | Effect::ReturnTransformed { .. }
        | Effect::Transform(_)
        | Effect::Meld(_)
        | Effect::Flip(_)
        | Effect::PutIntoLibrary { .. }
        | Effect::PutBack { .. }
        | Effect::PutAnyOnBottom { .. }
        | Effect::ShuffleInto { .. }
        | Effect::Dig { .. }
        | Effect::ExileUntil { .. }
        | Effect::RevealUntil { .. }
        | Effect::Fateseal { .. }
        | Effect::Draw { .. }
        | Effect::Discard { .. }
        | Effect::DiscardCards(_)
        | Effect::DiscardUpTo { .. }
        | Effect::DiscardAtRandom { .. }
        | Effect::Mill { .. }
        | Effect::Scry { .. }
        | Effect::Surveil { .. }
        | Effect::Explore(_)
        | Effect::Keyword(_)
        | Effect::ManifestDread(_)
        | Effect::Manifest(_)
        | Effect::Amass { .. }
        | Effect::Subgame
        | Effect::FlipCoin(_)
        | Effect::DealDamage { .. }
        | Effect::PreventDamage { .. }
        | Effect::GainLife { .. }
        | Effect::LoseLife { .. }
        | Effect::CreateTokens { .. }
        | Effect::CreateTappedTokens { .. }
        | Effect::CreateSizedTokens(_)
        | Effect::CreateAttackingTokens { .. }
        | Effect::CreateCopies { .. }
        | Effect::BecomeCopy { .. }
        | Effect::Mutate(_)
        | Effect::AddCounters { .. }
        | Effect::Earthbend { .. }
        | Effect::AddPlayerCounters { .. }
        | Effect::MayPayCounters { .. }
        | Effect::MayPayAnyCounters { .. }
        | Effect::MayPay { .. }
        | Effect::RemoveCounters { .. }
        | Effect::RemoveAllCounters(_)
        | Effect::DoubleCounters { .. }
        | Effect::Monstrosity(_)
        | Effect::Adapt(_)
        | Effect::MarkAbilityUsed
        | Effect::ItBecomes(_)
        | Effect::ChangeSpeed { .. }
        | Effect::Proliferate
        | Effect::AddMana { .. }
        | Effect::AddManaOfKind { .. }
        | Effect::AddManaInAnyCombination { .. }
        | Effect::AddManaOfOneColor { .. }
        | Effect::AddProduct { .. }
        | Effect::Modify { .. }
        | Effect::ChangeText { .. }
        | Effect::ExchangeControl(..)
        | Effect::Attach { .. }
        | Effect::ChangeRule { .. }
        | Effect::ChangeMana { .. }
        | Effect::GainFlashback(_)
        | Effect::PermitCast { .. }
        | Effect::MayCast { .. }
        | Effect::UntapUpTo { .. }
        | Effect::Delay { .. }
        | Effect::GrantTrigger { .. }
        | Effect::Reflexive { .. }
        | Effect::GetEmblem { .. }
        | Effect::WinGame(_)
        | Effect::TakeDesignation { .. }
        | Effect::VentureIntoUndercity { .. }
        | Effect::Venture { .. }
        | Effect::RingTempts(_)
        | Effect::LoseGame(_)
        | Effect::ControlPlayer(_)
        | Effect::RestartGame { .. }
        | Effect::CumulativeUpkeep
        | Effect::OnStack(_)
        | Effect::EndTurn
        | Effect::AdditionalStep(_)
        | Effect::AdditionalPhases { .. }
        | Effect::ExtraTurn(..)
        | Effect::Wish { .. } => (MAY, Bitboard::EMPTY),
    };
    let (game, resolution) = run.resolving();
    let agreed = resolution.described_by(described, |resolution| {
        yes_no(game, resolution, player, prompt, about)
    })?;
    if agreed {
        run.carry_out(effect)?;
        // The player chose to draw (see [CR 608.2d]: "the player announces these while
        // applying the effect"). That choice satisfies "if you do" even when a replacement
        // effect replaces every draw.
        //
        // [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
        if matches!(effect, Effect::Draw { .. }) {
            run.count_as_done();
        }
        Ok(())
    } else {
        run.carry_out_or_nothing(None)
    }
}

/// Whether none of `drawers` may draw a card now, as a player who "can't draw more than one
/// card each turn" and has drawn one may not (`rule_change::draws_allowed`). Then a "you may
/// draw" does nothing whichever way it is answered, so it is not asked.
fn draws_nothing<L: Layout>(run: &mut Run<'_, '_, L>, drawers: Players) -> bool {
    let mut players = run.in_turn_order(drawers);
    let game = run.game();
    players.all(|who| {
        use vellum_kernel::Number as _;
        crate::continuous::rule_change::draws_allowed(game.state, game.table, who, L::Count::ONE)
            .is_zero()
    })
}
