//! Continuous effects that last while a player controls what they affect, and layer changes on
//! spells.
//!
//! Suspend gives a creature spell haste "until you lose control of the spell or the permanent it
//! becomes" (see [CR 702.62a]). That effect begins on a spell, which no layer applies to: the
//! layers apply only to permanents on the battlefield. A permanent spell's layer changes go on
//! with the permanent it becomes (see [CR 400.7a]): "Effects from spells, activated abilities,
//! and triggered abilities that change the characteristics or controller of a permanent spell on
//! the stack continue to apply to the permanent that spell becomes." So a layer change starts on
//! the spell ([`State::start_layer_on_spell`]), and the zone move carries it onto the permanent
//! (`State::carried_effects`). An effect of [`Duration::WhileControlled`] ends once its object's
//! controller is no longer its base controller, the player who cast the spell or put the
//! permanent onto the battlefield ([`State::end_lost_control`]).
//!
//! Reconfigure's rule makes an Equipment stop being a creature "until it becomes unattached
//! from that creature" (see CR 702.151b): an effect of [`Duration::WhileAttached`], which the
//! rules end each time they unattach the permanent or attach it to something else
//! ([`State::end_while_attached`]).
//!
//! [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
//! [CR 400.7a]: https://yawgatog.com/resources/magic-rules/#R4007a
//!
//! Implements: none. Stores the effects for the rules that say when they end.

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::object::ObjectRef;
use crate::reference::{Permanent, Spell};
use crate::state::State;
use crate::store::Duration;

use super::{Affects, ContinuousEffect, LayerChange, Payload};

impl<L: Layout> State<L> {
    /// Starts a layer change of the card `source` on `spell`, with the next timestamp. It
    /// changes nothing while the object is a spell, and it applies to the permanent the spell
    /// becomes (see CR 400.7a in the module's comment). It ends with the spell if the spell
    /// goes anywhere but the battlefield.
    ///
    /// # Errors
    ///
    /// When the store is full.
    #[cold]
    #[inline(never)]
    pub fn start_layer_on_spell(
        &mut self,
        source: L::Card,
        spell: Spell<L>,
        change: LayerChange<L>,
        duration: Duration,
    ) -> Result<(), Full> {
        let timestamp = self.take_timestamp();
        let object = spell.into();
        let payload = Payload::Layer(change);
        self.effects.entries.push(ContinuousEffect {
            source,
            timestamp,
            duration,
            affected: Affects::object(object),
            payload,
        })?;
        self.effects.kinds.0 |= payload.kind();
        self.keyed.insert(spell.slot());
        Ok(())
    }

    /// Ends each effect of [`Duration::WhileControlled`] whose object a control-changing
    /// effect now gives a controller other than its base controller, and says whether any
    /// ended. The rules call it with the layer results fresh, in a game with a card that starts
    /// such an effect, before any player would receive priority. That way the effect has ended
    /// before the permanent's new controller could attack with it or activate its abilities.
    pub fn end_lost_control(&mut self) -> bool {
        let mut lost = Bitboard::<L::Slot>::EMPTY;
        for e in self.effects.entries.iter() {
            if let (Duration::WhileControlled, Some(object)) = (e.duration, e.affected.as_object())
                && self.controller(object.slot) != self.object(object.slot).base_controller
            {
                lost.insert(object.slot);
            }
        }
        if lost.is_empty() {
            return false;
        }
        let done = self.effects.end(|e| {
            !(e.duration == Duration::WhileControlled
                && e.affected
                    .as_object()
                    .is_some_and(|o| lost.contains(o.slot)))
        });
        self.settle_ended(done);
        done.any
    }

    /// Ends each effect of [`Duration::WhileAttached`] on `permanent`, which is becoming
    /// unattached or attached to something else. Out of line: only the rare paths that move
    /// an attachment call it.
    #[cold]
    #[inline(never)]
    pub fn end_while_attached(&mut self, permanent: Permanent<L>) {
        let affected = Affects::object(ObjectRef::from(permanent));
        let ends = |e: &ContinuousEffect<L>| {
            e.duration == Duration::WhileAttached && e.affected == affected
        };
        if !self.effects.entries.iter().any(ends) {
            return;
        }
        let done = self.effects.end(|e| !ends(e));
        self.settle_ended(done);
    }

    /// Ends each effect of [`Duration::WhileAttached`] on a permanent attached to nothing, as
    /// one whose host just left the battlefield is. Out of line: only a move of a permanent
    /// with something attached to it calls it.
    #[cold]
    #[inline(never)]
    pub(crate) fn end_while_unattached(&mut self) {
        let mut loose = Bitboard::<L::Slot>::EMPTY;
        for e in self.effects.entries.iter() {
            if e.duration == Duration::WhileAttached
                && let Some(o) = e.affected.as_object()
                && self.object(o.slot).attachment().is_none()
            {
                loose.insert(o.slot);
            }
        }
        if loose.is_empty() {
            return;
        }
        let done = self.effects.end(|e| {
            !(e.duration == Duration::WhileAttached
                && e.affected
                    .as_object()
                    .is_some_and(|o| loose.contains(o.slot)))
        });
        self.settle_ended(done);
    }
}
