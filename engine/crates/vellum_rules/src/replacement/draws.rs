//! Replacement effects of permanents' static abilities that replace a draw ([`Replaced::Draw`]):
//! which apply to a draw, and the drawing player's choice among them ([CR 616.1]). Dredge,
//! which works from a graveyard, is [`dredge`].
//!
//! Implements: CR 614.11, CR 702.52a
//!
//! [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161

use vellum_card::prompt::Purpose;
use vellum_card::{Draws, Prompt};

use super::{MOST, answer};
use crate::bitboard::Bitboard;
use crate::card::{
    Ability, AbilityIx, FaceAbility, FaceIx, ObjectAbility, Replaced, Replacement, Rewrite,
};
use crate::continuous::layers;
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::filter;
use crate::fixed::{Fixed, Full};
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
#[cfg(doc)]
use crate::replacement::event::Sink;
use crate::replacement::event::{LossCause, Reason, ReplacementKind};
use crate::state::{Count, ObjectRef, State, TurnStep, Zone, ZoneKey};
use crate::table::GameTable;
use crate::{actions, zones};
use vellum_kernel::reference::Permanent;
use vellum_kernel::replacement;

/// A replacement of draws by a static ability of a permanent ([`Replaced::Draw`]) that applies
/// to a draw: the permanent, the ability's place among the permanent's abilities (one of a card
/// under a merged permanent among them), the ability and the permanent's controller, for whom
/// the players it names are read (see CR 109.5).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawReplacement<L: Layout> {
    pub permanent: Permanent<L>,
    pub index: ObjectAbility,
    pub ability: &'static crate::card::Ability,
    pub controller: Seat,
}

impl<L: Layout> DrawReplacement<L> {
    /// Whether applying `other` instead would do the same: the same ability of the same
    /// card, controlled by the same player. Which of two Chains of the same player's applies
    /// first makes no difference, since the other then applies to the draw that replaced it.
    fn same_as(&self, other: &Self) -> bool {
        std::ptr::eq(self.ability, other.ability) && self.controller == other.controller
    }

    /// What the rules record as having applied ([`Sink::applied`]).
    pub fn applied(&self) -> (ObjectRef<L>, ObjectAbility) {
        (self.permanent.into(), self.index)
    }

    /// The card whose ability it is, that card's face and the ability's index on it: the
    /// permanent's face that is up, or, for an ability of a card under a merged permanent,
    /// that card (see [CR 702.140e]): "A mutated permanent has all abilities of each card and token
    /// that represents it."
    ///
    /// [CR 702.140e]: https://yawgatog.com/resources/magic-rules/#R702140e
    pub fn card(&self, s: &State<L>, t: &GameTable) -> (L::Card, FaceIx, AbilityIx) {
        let slot = self.permanent.slot();
        if let Some((card, face, index, _)) = s.merged_ability(t, slot, self.index) {
            return (card, face, index);
        }
        let ObjectAbility::Own(index) = self.index else {
            unreachable!("the card table refuses a granted replacement of draws");
        };
        let (card, face) = s.definition(slot).record(t);
        (card, face, index)
    }

    /// Who caused what happens instead, should it end the game: the permanent, and the card
    /// whose ability it is ([`DrawReplacement::card`]).
    pub fn cause(&self, s: &State<L>, t: &GameTable) -> LossCause<L> {
        let (card, face, index) = self.card(s, t);
        LossCause::Effect {
            source: Some(self.permanent.into()),
            card,
            face,
            ability: Some(FaceAbility::Own(index)),
        }
    }
}

/// The rewritten count and the effects that have already modified this draw instruction.
pub(crate) struct DrawCount<L: Layout> {
    pub cards: u64,
    applied: L::Queue<(ObjectRef<L>, ObjectAbility), 8>,
}

impl<L: Layout> DrawCount<L> {
    /// Keep the effects in the draw's history while its individual draws and their
    /// replacements run (see CR 614.5), then restore the enclosing draw's history.
    pub(crate) fn with_applied(
        &self,
        game: &mut Game<'_, L>,
        draw: impl FnOnce(&mut Game<'_, L>) -> Result<(), Full>,
    ) -> Result<(), Full> {
        let before = game.sink.applied.len();
        let result = (|| {
            for &effect in self.applied.as_slice() {
                game.sink.applied.push(effect)?;
            }
            draw(game)
        })();
        while game.sink.applied.len() > before {
            game.sink.applied.pop();
        }
        result
    }
}

/// The number of cards to draw before considering replacements of the individual draws
/// (see CR 121.2a). All supported rewrites add to that number, so their order is immaterial.
/// Each applicable ability is visited once and its condition is read before any cards are
/// drawn. Effects already applied to the enclosing draw are excluded (see CR 614.5).
#[cold]
#[inline(never)]
pub(crate) fn draw_count<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    count: L::Count,
) -> Result<DrawCount<L>, Full> {
    use vellum_kernel::{Number as _, UnsignedNumber as _};
    let mut result = DrawCount {
        cards: count.to_u64(),
        applied: Default::default(),
    };
    if count.is_zero()
        || game
            .state
            .replacing()
            .is_some_and(|mask| !mask.replaces(ReplacementKind::DrawCount))
    {
        return Ok(result);
    }
    layers::refresh(game.state, game.table, game.sink)?;
    let s = game.state();
    let pick = |slot, _, r: &Replacement| match *r {
        Replacement {
            replaces: Replaced::DrawOfAny(players),
            rewrite: Rewrite::Plus(n),
        } if filter::is_for(&players, player, s.controller(slot)) => Some(n),
        _ => None,
    };
    for (slot, index, ability, plus) in
        super::replacements(s, game.table, ReplacementKind::DrawCount, pick)
    {
        let effect = (s.object_ref(slot), index);
        if !game.sink.applied.as_slice().contains(&effect) {
            result.applied.push(effect)?;
            result.cards = result
                .cards
                .checked_add(u64::from(plus))
                .ok_or(Full::here())?;
            crate::coverage::hit(ability);
        }
    }
    Ok(result)
}

/// The replacement of `player`'s next draw by a permanent that applies now, if any. It
/// replaces a draw from an empty library too ([CR 614.11]): "Some effects replace card draws.
/// These effects are applied even if no cards could be drawn because there are no cards in the
/// affected player's library."
///
/// A replacement that has applied to this draw, or to a draw it replaced, is not offered again
/// ([`Sink::applied`], CR 614.5). Of those left, where two would do different things, the
/// drawing player chooses which applies first ([CR 616.1]): "the affected object's controller
/// (or its owner if it has no controller) or the affected player chooses one to apply". The
/// others may then apply to whatever replaced the draw (CR 616.1f). With every candidate the
/// same, the first in the order of the battlefield applies.
///
/// [`Full`] if a layer refresh or a scratch list runs out of room, or where the choice stops
/// the run ([`answer`]).
///
/// [CR 614.11]: https://yawgatog.com/resources/magic-rules/#R61411
/// [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
pub(crate) fn draw<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
) -> Result<Option<DrawReplacement<L>>, Full> {
    // The draw may follow an instruction that changed a layer input during resolution.
    layers::refresh(game.state, game.table, game.sink)?;
    let (s, t) = (&*game.state, game.table);
    let mut found: Fixed<Option<DrawReplacement<L>>, MOST> = Fixed::new();
    let draws = |slot, ability: &Ability, r: &Replacement| match *r {
        Replacement {
            replaces: Replaced::Draw(players, draws),
            ..
        } if replacement::replaces_draws(ability)
            && filter::is_for(&players, player, s.controller(slot))
            && replaces_this_draw(s, player, draws) =>
        {
            Some(())
        }
        _ => None,
    };
    for (slot, index, ability, ()) in super::replacements(s, t, ReplacementKind::Draw, draws) {
        let permanent = s.permanent_at(slot).expect("a slot of the battlefield");
        if !game
            .sink
            .applied
            .as_slice()
            .contains(&(permanent.into(), index))
        {
            found.push(Some(DrawReplacement {
                permanent,
                index,
                ability,
                controller: s.controller(slot),
            }))?;
        }
    }
    let Some(&Some(first)) = found.as_slice().first() else {
        return Ok(None);
    };
    let chosen = if found.iter().flatten().all(|r| r.same_as(&first)) {
        first
    } else {
        choose_draw_replacement(game, player, &found)?
    };
    crate::coverage::hit(chosen.ability);
    Ok(Some(chosen))
}

/// The drawing player's choice among the replacements of their draw in `found`, which do not
/// all do the same ([`draw`]): one candidate for each that differs from those before it.
#[cold]
fn choose_draw_replacement<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    found: &Fixed<Option<DrawReplacement<L>>, MOST>,
) -> Result<DrawReplacement<L>, Full> {
    let mut candidates = <L::Queue<Opt<L>, OPTIONS>>::default();
    let mut firsts: Fixed<Option<DrawReplacement<L>>, MOST> = Fixed::new();
    for r in found.iter().flatten() {
        if !firsts.iter().flatten().any(|f| f.same_as(r)) {
            firsts.push(Some(*r))?;
            candidates.push(Opt::Object(r.permanent.slot()))?;
        }
    }
    let d = Decision::options(
        player,
        DecisionKind::ChooseObject,
        candidates,
        Prompt::new(Purpose::Replace),
    );
    let chosen = usize::from(answer(game.state, game.sink, &d)?.index());
    Ok(firsts.as_slice()[chosen].expect("a candidate"))
}

/// Whether a replacement of `player`'s draws that replaces those `draws` replaces the one they
/// would make now. Their `n`th card this turn is the one after the `n - 1` they have drawn.
/// Every draw but the first one they draw in their own draw step
/// (see [CR 504.1]): "First, the active player draws a card." That is the count of cards they
/// have drawn in this draw step, which counts only cards drawn: a draw that was
/// replaced never happened ([CR 614.6]), so the next one is still the first.
///
/// [CR 504.1]: https://yawgatog.com/resources/magic-rules/#R5041
/// [CR 614.6]: https://yawgatog.com/resources/magic-rules/#R6146
fn replaces_this_draw<L: Layout>(s: &State<L>, player: Seat, draws: Draws) -> bool {
    match draws {
        Draws::Each => true,
        Draws::ExceptFirstInDrawStep => {
            let turn = s.turn();
            let first = turn.step() == TurnStep::Draw
                && turn.active() == player
                && vellum_kernel::Number::is_zero(s.counted(Count::DrewInDrawStep, player));
            !first
        }
        Draws::Nth(n) => {
            vellum_kernel::Number::to_i64(s.counted(Count::CardsDrawn, player)) + 1 == i64::from(n)
        }
    }
}

/// N of the card in `slot`'s dredge, with its ability, if it has dredge.
fn dredge_of<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<(&'static crate::card::Ability, u8)> {
    s.abilities(t, slot)
        .find_map(|(_, a)| match a.replacement() {
            Some(&Replacement {
                rewrite: Rewrite::Dredge(n),
                ..
            }) => Some((a, n)),
            _ => None,
        })
}

/// The cards in `player`'s graveyard whose dredge could replace their next draw
/// ([CR 702.52a]): "As long as you have at least N cards in your library, if you would draw a
/// card, you may instead mill N cards and return this card from your graveyard to your hand."
/// Dredge works only there, and only for the card's owner, whose graveyard it is.
///
/// [CR 702.52a]: https://yawgatog.com/resources/magic-rules/#R70252a
pub fn dredges<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Bitboard<L::Slot> {
    let library = s.library_cards_from_top(player).count();
    s.zone(ZoneKey::Of(player, Zone::Graveyard))
        .filter(|slot| dredge_of(s, t, slot).is_some_and(|(_, n)| library >= usize::from(n)))
}

/// Offers `player` the dredge abilities that could replace their next draw, if any
/// ([`dredges`]), and carries out the one they choose: they mill N cards, then return the
/// card from their graveyard to their hand ([CR 702.52a]). Returns whether the draw was
/// replaced. One draw is replaced by at most one dredge (CR 616.1f: once one has applied there
/// is no draw left to replace).
///
/// The choice is among the dredge cards and the draw itself ([`Purpose::Replace`]). A
/// replacement of draws by a permanent is not optional, so declining every dredge leaves it to
/// apply ([`draw`]), which is what applying it first would do.
///
/// [CR 702.52a]: https://yawgatog.com/resources/magic-rules/#R70252a
pub(crate) fn dredge<L: Layout>(game: &mut Game<'_, L>, player: Seat) -> Result<bool, Full> {
    let cards = dredges(game.state, game.table, player);
    if cards.is_empty() {
        return Ok(false);
    }
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    options.push(Opt::Done)?;
    Candidates::<L>::extend_options(&mut options, cards, |out, slot| out.push(Opt::Object(slot)))?;
    let d = Decision::options(
        player,
        DecisionKind::ChooseUpTo,
        options,
        Prompt::new(Purpose::Replace),
    );
    let Some(Opt::Object(card)) = d.candidates.option(answer(game.state, game.sink, &d)?) else {
        return Ok(false);
    };
    let (ability, n) = dredge_of(game.state, game.table, card).expect("a dredge card");
    crate::coverage::hit(ability);
    let s = &*game.state;
    game.sink.enter_source(|| s.object_ref(card));
    let done = actions::mill::mill(game, player, L::Count::from(n)).and_then(|_| {
        let card = Bitboard::single(card);
        zones::move_all_by(game, player, card, Zone::Hand, Reason::Effect)
    });
    game.sink.leave();
    done.map(|()| true)
}
