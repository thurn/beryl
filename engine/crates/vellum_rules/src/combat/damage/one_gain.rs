//! One life gain event for the lifelink of one source's noncombat damage to several recipients.
//!
//! Implements: none. The damage module declares the lifelink rules.

use vellum_kernel::Number as _;

use super::{Recipient, deal, dealt_gaining};
use crate::fixed::Full;
use crate::game::Game;
use crate::game::life;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::ObjectRef;

/// The lifelink of one source's damage to several recipients at once, gained as one life gain
/// event ([CR 702.15e]): "If multiple sources with lifelink deal damage at the same time, they
/// cause separate life gain events". One source is one event, however many recipients. Only a
/// game with a card that triggers on gaining life counts the events, so only it keeps the
/// gain for [`OneGain::gain`]; any other gains as each recipient is dealt damage, which leaves
/// the same life total.
///
/// [CR 702.15e]: https://yawgatog.com/resources/magic-rules/#R70215e
pub(crate) struct OneGain<L: Layout> {
    keeps: bool,
    gain: Option<(Seat, L::Count)>,
}

impl<L: Layout> OneGain<L> {
    #[inline]
    pub(crate) fn new(t: &crate::table::GameTable) -> Self {
        Self {
            keeps: t
                .listens_anywhere()
                .hears(crate::replacement::event::EventKind::LifeGained),
            gain: None,
        }
    }

    /// [`deal`](super::deal)s noncombat damage, keeping its lifelink for [`OneGain::gain`] in a game that
    /// counts life gain events.
    #[inline]
    pub(crate) fn deal(
        &mut self,
        game: &mut Game<'_, L>,
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
    ) -> Result<L::Count, Full> {
        if !self.keeps {
            return deal(game, source, to, amount, false);
        }
        self.deal_keeping(game, source, to, amount)
    }

    #[cold]
    #[inline(never)]
    fn deal_keeping(
        &mut self,
        game: &mut Game<'_, L>,
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
    ) -> Result<L::Count, Full> {
        let (dealt, _, _, lifelink) =
            dealt_gaining::<L, false>(game, source, to, amount, false, false)?;
        if let Some(controller) = lifelink {
            let (_, total) = self.gain.get_or_insert((controller, L::Count::ZERO));
            *total = total.checked_add(dealt).ok_or_else(Full::here)?;
        }
        Ok(dealt)
    }

    /// Gains the kept lifelink, once, after all the damage is dealt.
    #[inline]
    pub(crate) fn gain(self, game: &mut Game<'_, L>) -> Result<(), Full> {
        match self.gain {
            Some((controller, amount)) => {
                life::gain(game, controller, amount.to_layout().ok_or_else(Full::here)?)
            }
            None => Ok(()),
        }
    }
}
