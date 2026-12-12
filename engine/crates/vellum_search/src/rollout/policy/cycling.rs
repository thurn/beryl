//! The rollout policy for a cycling ability with {X} in its cost whose card says "when you
//! cycle this card" with an effect as large as X, as Shark Typhoon's "Cycling {X}{1}{U}" and
//! "When you cycle this card, create an X/X blue Shark creature token with flying" do.
//!
//! A rollout answers X with the most it can pay (`DecisionKind::X` in `rollout.rs`), so the
//! Shark is as large as the mana allows. What this adds is when to cycle: only with mana to
//! spare for an X of 1 or more, since an X of 0 makes a 0/0 Shark that dies at once.

use vellum_engine::Layout;
use vellum_engine::card::{Ability, Face, Subject, TriggerEvent};

use super::Policy;

impl<L: Layout> Policy<'_, L> {
    /// The score of activating `a`, a cycling ability of `face`, when its cost has {X} and the
    /// face has a "when you cycle this card" ability, which reads the X paid: 0 while the
    /// activating player's untapped mana sources pay no more than the cost with X = 0, so a
    /// rollout never cycles for a 0/0 Shark. `None` otherwise, where the activation is scored
    /// as any cycling is. It reads only the player's own battlefield, which every player sees.
    #[cold]
    #[inline(never)]
    pub(super) fn x_cycling_worth(&self, face: &Face, a: &Ability) -> Option<i32> {
        let mana = a.cost().mana;
        let sized = face.abilities.iter().any(|ability| {
            ability.trigger().is_some_and(|trigger| {
                trigger.event == TriggerEvent::Cycles && matches!(trigger.subject, Subject::This)
            })
        });
        if mana.x == 0 || !sized {
            return None;
        }
        // The cost priced at X = 0, as `can_spare_cycling_cost` prices its life and
        // sacrifices: what is left over is the largest X the player can pay.
        let spare = self
            .untapped_mana_sources(self.me)
            .saturating_sub(usize::from(mana.mana_value()));
        (spare == 0).then_some(0)
    }
}
