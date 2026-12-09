//! Prevention shields in the Effects store (see [CR 615.1]): "Such effects watch for a damage event
//! that would happen and completely or partially prevent the damage that would be dealt. They
//! act like “shields” around whatever they're affecting."
//!
//! Each shield is one entry on a player or permanent, with the payload [`Payload::Prevent`],
//! lasting until end of turn. Its scope says which damage it matches, and its limit says
//! how much it prevents. A shield that can be used up ends once it reaches its limit
//! ([`State::prevent_with`]).
//!
//! [CR 615.1]: https://yawgatog.com/resources/magic-rules/#R6151
//!
//! Implements: CR 400.7c, CR 615.7, CR 615.8

use crate::layout::{Layout, Queue, Small};
use crate::object::ObjectRef;
use crate::reference::Permanent;
use crate::relayout::{Relayout, slot};
use crate::state::State;
use vellum_card::{ColorChanges, FaceAbility, FaceIx, PreventSide};

use super::{ContinuousEffect, Kinds, Payload, Subject};

/// A prevention shield ([`Payload::Prevent`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shield<L: Layout = Small> {
    pub limit: ShieldLimit,
    pub scope: ShieldScope,
    /// The source it prevents damage from, if it was chosen for one; damage from any source
    /// otherwise.
    pub from: Option<ChosenSource<L>>,
}

/// When a prevention shield is used up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShieldLimit {
    /// Prevents all matching damage until its duration expires (see [CR 615.3]).
    ///
    /// [CR 615.3]: https://yawgatog.com/resources/magic-rules/#R6153
    All,
    /// Prevents the next instance of damage ([CR 615.8]), "regardless of how much damage that
    /// is."
    ///
    /// [CR 615.8]: https://yawgatog.com/resources/magic-rules/#R6158
    NextTime,
    /// The remaining amount ([CR 615.7]): "Preventing 1 damage reduces the remaining shield
    /// by 1."
    ///
    /// [CR 615.7]: https://yawgatog.com/resources/magic-rules/#R6157
    Next(u8),
}

/// Which side of a damage event a shield matches and whether it requires combat damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ShieldScope {
    To,
    By,
    ToAndBy,
    CombatTo,
    CombatBy,
    CombatToAndBy,
}

impl ShieldScope {
    pub const fn new(side: PreventSide, combat_only: bool) -> Self {
        match (side, combat_only) {
            (PreventSide::To, false) => Self::To,
            (PreventSide::By, false) => Self::By,
            (PreventSide::ToAndBy, false) => Self::ToAndBy,
            (PreventSide::To, true) => Self::CombatTo,
            (PreventSide::By, true) => Self::CombatBy,
            (PreventSide::ToAndBy, true) => Self::CombatToAndBy,
        }
    }

    fn matches(self, to: bool, by: bool, combat: bool) -> bool {
        match self {
            Self::To => to,
            Self::By => by,
            Self::ToAndBy => to || by,
            Self::CombatTo => combat && to,
            Self::CombatBy => combat && by,
            Self::CombatToAndBy => combat && (to || by),
        }
    }
}

const _: () = assert!(size_of::<Shield<Small>>() <= 14);

/// The source of damage a player chose for a shield (see [CR 609.7a]): "If an effect requires a
/// player to choose a source of damage, they may choose a permanent; a spell on the stack
/// (including a permanent spell); any object referred to by an object on the stack".
///
/// [CR 609.7a]: https://yawgatog.com/resources/magic-rules/#R6097a
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChosenSource<L: Layout = Small> {
    /// The source as it was chosen, or the permanent it became if chosen as a permanent spell
    /// ([`State::carry_spell_shields`]).
    pub object: ObjectRef<L>,
    /// The face of the shield's card, and its ability (none for the face's spell), that made
    /// the shield: the filter it holds is what the source must still pass as it would deal
    /// damage (see [CR 615.9]): "When the source would deal damage, the shield rechecks the
    /// source's properties. If the properties no longer match, the damage isn't prevented or
    /// replaced and the shield isn't used up."
    ///
    /// [CR 615.9]: https://yawgatog.com/resources/magic-rules/#R6159
    pub face: FaceIx,
    pub ability: Option<FaceAbility>,
    /// The color words of the text the filter is read through: those of the ability's source
    /// as the ability went on the stack, which the shield keeps once that object has changed
    /// or gone ([`vellum_card::Words`]). Its subtype words read as printed: the payload has no
    /// room for them, and no card's filter for a chosen source names a subtype.
    pub colors: ColorChanges,
}

impl<L: Layout> Relayout for Payload<L> {
    type In<M: Layout> = Payload<M>;

    fn relayout<M: Layout>(&self) -> Payload<M> {
        match *self {
            Payload::Layer(change) => Payload::Layer(change.relayout()),
            Payload::Move(replacement) => Payload::Move(replacement),
            Payload::Rule(rule) => Payload::Rule(rule),
            Payload::Cast(terms) => Payload::Cast(terms),
            Payload::Cost(change) => Payload::Cost(change),
            Payload::Regeneration => Payload::Regeneration,
            Payload::Copy(values) => Payload::Copy(values.relayout()),
            Payload::Text(change) => Payload::Text(change),
            Payload::Control(controller) => Payload::Control(controller),
            Payload::ExtraTurn(trigger) => Payload::ExtraTurn(trigger.map(|of| of.relayout())),
            Payload::Mana(effect) => Payload::Mana(effect),
            Payload::Prevent(Shield { limit, scope, from }) => Payload::Prevent(Shield {
                limit,
                scope,
                from: from.map(|c| ChosenSource {
                    object: ObjectRef {
                        slot: slot(c.object.slot),
                        incarnation: c.object.incarnation,
                    },
                    face: c.face,
                    ability: c.ability,
                    colors: c.colors,
                }),
            }),
        }
    }
}

/// A shield on a player or a permanent as the rules read it: where it is in the store, the
/// card whose spell or ability made it, and the shield.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldAt<L: Layout = Small> {
    /// Its place among the store's entries, which [`State::prevent_with`] takes back.
    pub at: usize,
    pub source: L::Card,
    /// When it began: what tells it from another shield as entries before it end.
    pub timestamp: u16,
    pub shield: Shield<L>,
}

impl<L: Layout> State<L> {
    /// The objects named by waiting replacement and prevention effects.
    pub fn replacement_references(&self) -> impl Iterator<Item = ObjectRef<L>> + '_ {
        self.effects
            .of(Kinds::MOVE | Kinds::PREVENTION)
            .iter()
            .filter_map(|effect| {
                if let Payload::Move(_) = effect.payload {
                    effect.affected.as_object()
                } else {
                    effect.chosen_shield_source()
                }
            })
    }

    /// Changes the source of each shield that named `spell` to `permanent`, if `permanent`
    /// is what the spell became as it resolved, its slot's next object ([CR 400.7c]):
    /// "Prevention effects that apply to damage from a permanent spell on the stack continue
    /// to apply to damage from the permanent that spell becomes."
    ///
    /// [CR 400.7c]: https://yawgatog.com/resources/magic-rules/#R4007c
    #[cold]
    #[inline(never)]
    pub fn carry_spell_shields(&mut self, spell: ObjectRef<L>, permanent: Permanent<L>) {
        let permanent = ObjectRef::from(permanent);
        if permanent.slot != spell.slot
            || spell.incarnation.checked_add(1) != Some(permanent.incarnation)
        {
            return;
        }
        for effect in self.effects.entries.as_mut_slice() {
            if let Payload::Prevent(Shield {
                from: Some(source), ..
            }) = &mut effect.payload
                && source.object == spell
            {
                source.object = permanent;
            }
        }
    }

    /// Whether a prevention shield is on any player or permanent: one AND, which is all that
    /// damage in a game with no shield pays for them.
    #[inline]
    pub fn has_prevention_shields(&self) -> bool {
        !self.effects.of(Kinds::PREVENTION).is_empty()
    }

    /// The shields that match this damage's recipient, source and combat status, in the
    /// order they began. The rules recheck any chosen source's properties separately.
    pub fn shields_for(
        &self,
        recipient: Subject<L>,
        source: ObjectRef<L>,
        combat: bool,
    ) -> impl Iterator<Item = ShieldAt<L>> + '_ {
        let recipient = recipient.stored();
        let source = Subject::Object(source).stored();
        self.effects
            .of(Kinds::PREVENTION)
            .iter()
            .enumerate()
            .filter_map(move |(at, e)| match e.payload {
                Payload::Prevent(shield)
                    if shield.scope.matches(
                        e.affected == recipient,
                        e.affected == source,
                        combat,
                    ) =>
                {
                    Some(ShieldAt {
                        at,
                        source: e.source,
                        timestamp: e.timestamp,
                        shield,
                    })
                }
                Payload::Layer(_)
                | Payload::Move(_)
                | Payload::Rule(_)
                | Payload::Cast(_)
                | Payload::Cost(_)
                | Payload::Regeneration
                | Payload::Prevent(_)
                | Payload::Copy(_)
                | Payload::Text(_)
                | Payload::Control(_)
                | Payload::ExtraTurn(_)
                | Payload::Mana(_) => None,
            })
    }

    /// Applies a consumable shield at `at` ([`ShieldAt::at`]) to `amount` damage and returns
    /// how much it prevented. A shield of an amount loses what it prevents ([CR 615.7]):
    /// "Preventing 1 damage reduces the remaining shield by 1." It ends once nothing is left
    /// of it, as a shield for the next event does after one ([CR 615.8]).
    ///
    /// [CR 615.7]: https://yawgatog.com/resources/magic-rules/#R6157
    /// [CR 615.8]: https://yawgatog.com/resources/magic-rules/#R6158
    pub fn prevent_with(&mut self, at: usize, amount: L::Count) -> L::Count {
        let e = &mut self.effects.entries.as_mut_slice()[at];
        let Payload::Prevent(shield) = &mut e.payload else {
            panic!("no prevention shield at {at}");
        };
        let (prevented, left) = match shield.limit {
            ShieldLimit::All => return amount,
            ShieldLimit::Next(left) => {
                let prevented = amount.min(L::Count::from(left));
                // The shield bounds the prevented amount by its byte-sized remainder.
                (
                    prevented,
                    left - u8::try_from(crate::Number::to_i64(prevented))
                        .expect("bounded by the shield"),
                )
            }
            ShieldLimit::NextTime => (amount, 0),
        };
        if left > 0 {
            shield.limit = ShieldLimit::Next(left);
            return prevented;
        }
        // `end` visits the entries in order, so counting them finds this one.
        let seen = std::cell::Cell::new(0);
        let done = self.effects.end(|_: &ContinuousEffect<L>| {
            let i = seen.replace(seen.get() + 1);
            i != at
        });
        self.settle_ended(done);
        prevented
    }
}

impl<L: Layout> ContinuousEffect<L> {
    pub(super) fn chosen_shield_source(&self) -> Option<ObjectRef<L>> {
        if let Payload::Prevent(shield) = self.payload {
            shield.from.map(|chosen| chosen.object)
        } else {
            None
        }
    }
}
