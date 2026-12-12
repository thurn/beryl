//! The rollout policy's timing for saddle and station, and which creatures pay them.

use vellum_engine::card::{Ability, Node, TriggerEvent, Types};
use vellum_engine::filter::Filter;
use vellum_engine::{Layout, Number as _, TurnStep};

use super::Policy;

/// The score of a saddle or station activation the policy takes: an ordinary activation's.
const ACTIVATE: i32 = 15;

impl<L: Layout> Policy<'_, L> {
    /// The score of activating `a`, a saddle or station ability of the permanent in `slot`, or
    /// `None` for any other ability. A Mount saddles only in its controller's first main
    /// phase, when it can attack this turn and has an attack trigger that asks whether it is
    /// saddled. A Spacecraft stations in the second main phase, after its creatures have
    /// attacked, and in the first only with a creature that could not attack anyway. Neither
    /// taps the seat's last untapped creature when the creatures an opponent controls could
    /// then attack for lethal damage. Each reads only what every player sees.
    #[cold]
    #[inline(never)]
    pub(super) fn mount_worth(&self, slot: L::Slot, a: &Ability) -> Option<i32> {
        let saddle = a.saddle_value().is_some();
        if !saddle && !a.is_station() {
            return None;
        }
        let step = self.obs.turn().step();
        let timely = if saddle {
            let o = self.obs.object(slot);
            step == TurnStep::PrecombatMain
                && !o.is_tapped()
                && !o.is_summoning_sick()
                && self.attack_reads_saddled(slot)
        } else {
            step == TurnStep::PostcombatMain
                || (step == TurnStep::PrecombatMain && self.sick_creatures(slot) > 0)
        };
        Some(if timely && !self.leaves_no_blocker(slot) {
            ACTIVATE
        } else {
            0
        })
    }

    /// The score of tapping the creature in `slot` to pay a station cost: the greatest power,
    /// and before it a creature that could not attack this turn.
    pub(crate) fn station_pick(&self, slot: L::Slot) -> i32 {
        let power = self.obs.derived(slot).power.to_i64();
        let power = i32::try_from(power.clamp(0, 1000)).unwrap_or(0);
        let sick = self.obs.object(slot).is_summoning_sick();
        power + if sick { 1000 } else { 0 }
    }

    /// Whether the permanent in `slot` has an attack trigger that asks whether a permanent is
    /// saddled.
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the abilities printed on the face of the permanent up"
    )]
    fn attack_reads_saddled(&self, slot: L::Slot) -> bool {
        let Some(card) = self.obs.card(slot) else {
            return false;
        };
        let face = self.t.def(card).face(self.obs.object(slot).face());
        face.abilities.iter().any(|ability| {
            let attacks = ability
                .trigger()
                .is_some_and(|trigger| matches!(trigger.event, TriggerEvent::Attacks { .. }));
            let mut reads = false;
            ability.walk(&mut |node| reads |= matches!(node, Node::Filter(Filter::Saddled)));
            attacks && reads
        })
    }

    /// The untapped creatures the seat controls, other than the one in `slot`, that it could
    /// not attack with this turn.
    fn sick_creatures(&self, slot: L::Slot) -> usize {
        self.untapped_creatures(slot)
            .filter(|&other| self.obs.object(other).is_summoning_sick())
            .count()
    }

    /// The untapped creatures the seat controls, other than the one in `slot`.
    fn untapped_creatures(&self, slot: L::Slot) -> impl Iterator<Item = L::Slot> + '_ {
        self.obs
            .battlefield()
            .iter()
            .copied()
            .filter(move |&other| {
                other != slot
                    && self.obs.controller(other) == self.me
                    && !self.obs.object(other).is_tapped()
                    && self.obs.derived(other).types.intersects(Types::CREATURE)
            })
    }

    /// Whether paying would leave the seat no untapped creature to block with while the
    /// creatures its opponents control have power enough to deal it lethal damage.
    fn leaves_no_blocker(&self, slot: L::Slot) -> bool {
        if self.untapped_creatures(slot).count() > 1 {
            return false;
        }
        let threat: i64 = (self.obs.battlefield().iter())
            .filter(|&&other| {
                self.obs.controller(other) != self.me
                    && self.obs.derived(other).types.intersects(Types::CREATURE)
            })
            .map(|&other| self.obs.derived(other).power.to_i64().max(0))
            .sum();
        threat >= self.obs.player(self.me).life().to_i64()
    }
}
