//! Typed view of an [`Event`] paired with its [`EventKind`].
//!
//! [`Event::matched`] classifies an [`Event`] once and exposes only the fields valid for that
//! [`EventKind`]. A `ZoneChange` becomes [`MatchedEvent::Enters`], [`MatchedEvent::Discard`],
//! [`MatchedEvent::PutIntoGraveyard`] or [`MatchedEvent::LeavesGraveyard`] only when its
//! destination, origin or reason establishes that kind, so the trigger matcher cannot match an
//! enters or discard trigger against the wrong kind of zone change.
//!
//! Implements: none. Classifies events for trigger matching.

use vellum_card::{Castings, CounterKind, PlayerDesignation, TurnStep, Zone};

use super::{Event, EventKind, Reason, Recipient};
use crate::bitboard::Bitboard;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::object::ObjectRef;

// An event is as large as its largest variant. Every event raised is copied through the
// queues of triggers, so a new variant fits within today's largest instead of growing them.
// The pin sits here because `event.rs` is at the line limit.
const _: () = assert!(size_of::<Event<crate::layout::Small>>() == 56);

/// An [`Event`] classified by the [`EventKind`] it is matched as, carrying the fields that kind's
/// trigger matcher reads.
#[derive(Clone, Copy, Debug)]
pub enum MatchedEvent<L: Layout> {
    Enters {
        object: ObjectRef<L>,
        reason: Reason,
        multiplicity: L::Multiplicity,
    },
    Attack {
        player: Seat,
        attackers: Bitboard<L::Slot>,
    },
    Block {
        blocker: ObjectRef<L>,
    },
    Damage {
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
        combat: bool,
    },
    Step {
        step: TurnStep,
        active: Seat,
    },
    Tokens {
        controller: Seat,
        tokens: Bitboard<L::Slot>,
    },
    Cast {
        spell: ObjectRef<L>,
        controller: Seat,
        costs: Castings,
        from: Zone,
        replicates: L::Count,
    },
    Discard {
        object: ObjectRef<L>,
        multiplicity: L::Multiplicity,
    },
    PutIntoGraveyard {
        object: ObjectRef<L>,
        from: Zone,
        multiplicity: L::Multiplicity,
    },
    LeavesGraveyard {
        object: ObjectRef<L>,
        multiplicity: L::Multiplicity,
    },
    Draw {
        player: Seat,
        cards: L::Count,
    },
    Targeted {
        object: ObjectRef<L>,
        controller: Seat,
        spell: Option<ObjectRef<L>>,
        place: L::Index,
    },
    Mutated {
        object: ObjectRef<L>,
        controller: Seat,
    },
    TurnedFaceUp {
        object: ObjectRef<L>,
    },
    /// `object` transformed ([`Event::Transformed`]). Matched as its own kind, and against
    /// the "enters or transforms into" abilities indexed under entries.
    Transformed {
        object: ObjectRef<L>,
    },
    ClassLevel {
        object: ObjectRef<L>,
        level: u8,
    },
    BecomesMonstrous {
        object: ObjectRef<L>,
        count: L::Count,
    },
    DesignationTaken {
        player: Seat,
        designation: PlayerDesignation,
    },
    CombatDamageBatch {
        controller: Seat,
        player: Seat,
        sources: Bitboard<L::Slot>,
    },
    Blocked {
        attacker: ObjectRef<L>,
        blocker: ObjectRef<L>,
        first_for_attacker: bool,
        first_for_blocker: bool,
    },
    /// `amount` counters of `kind` were removed from `object`. How many are left is read from
    /// the state, which the removal has already changed as the event is matched.
    CountersRemoved {
        object: ObjectRef<L>,
        kind: CounterKind,
        amount: L::Count,
    },
    /// Damage seen from its recipient: `source` dealt `amount` to `to`. For a noncombat
    /// event it is one source's damage to one recipient, the payload of
    /// [`MatchedEvent::Damage`]. For the combat damage of a step it is either that, for a
    /// trigger that counts each source, or the total `to` was dealt in the step, with the
    /// first source that dealt it, for a trigger that counts each recipient. It is never
    /// what [`Event::matched`] returns: the rules build it from a damage event, only in a game
    /// where something listens for it.
    DealtDamage {
        source: ObjectRef<L>,
        to: Recipient<L>,
        amount: L::Count,
        combat: bool,
    },
    /// `object` became tapped ([`Event::Tap`]): from [`Event::matched_secondary`] only.
    Tapped {
        object: ObjectRef<L>,
    },
    /// `object` became untapped ([`Event::Untap`]): from [`Event::matched_secondary`] only.
    Untapped {
        object: ObjectRef<L>,
    },
    /// `player` gained `amount` life ([`Event::LifeGain`]): from [`Event::matched_secondary`]
    /// only.
    LifeGained {
        player: Seat,
        amount: L::Life,
    },
    /// `player` lost `amount` life: from [`Event::matched_secondary`] for an
    /// [`Event::LifeLoss`], and from the rules for life lost to damage.
    LifeLost {
        player: Seat,
        amount: L::Life,
    },
    /// `count` counters of `kind` were put on `object` ([`Event::CountersAdded`]): from
    /// [`Event::matched_secondary`] only.
    CountersPut {
        object: ObjectRef<L>,
        kind: CounterKind,
        count: L::Count,
    },
    /// `player` cycled `card`, paying `x` for X ([`Event::Cycled`]).
    Cycled {
        player: Seat,
        card: ObjectRef<L>,
        x: L::Count,
    },
    /// `player` committed a crime ([`Event::Crime`]).
    Crime {
        player: Seat,
    },
    /// The Ring tempted `player` ([`Event::RingTempted`]).
    RingTempted {
        player: Seat,
    },
    /// `spell`, which `controller` controls, was cast (`cast`, from
    /// [`Event::as_cast_or_copy`]) or is a copy of a spell put on the stack
    /// ([`Event::SpellCopied`]), for a trigger on either ("whenever you cast or copy").
    Copied {
        spell: ObjectRef<L>,
        controller: Seat,
        cast: bool,
    },
}

impl<L: Layout> MatchedEvent<L> {
    /// The [`EventKind`] this event is matched as.
    #[inline]
    pub const fn kind(&self) -> EventKind {
        match self {
            Self::Enters { .. } => EventKind::Enters,
            Self::Attack { .. } => EventKind::Attack,
            Self::Block { .. } => EventKind::Block,
            Self::Damage { .. } => EventKind::Damage,
            Self::Step { .. } => EventKind::Step,
            Self::Tokens { .. } => EventKind::Tokens,
            Self::Cast { .. } => EventKind::Cast,
            Self::Discard { .. } => EventKind::Discard,
            Self::PutIntoGraveyard { .. } => EventKind::PutIntoGraveyard,
            Self::LeavesGraveyard { .. } => EventKind::LeavesGraveyard,
            Self::Draw { .. } => EventKind::Draw,
            Self::Targeted { .. } => EventKind::Targeted,
            Self::Mutated { .. } => EventKind::Mutated,
            Self::TurnedFaceUp { .. } => EventKind::TurnedFaceUp,
            Self::Transformed { .. } => EventKind::Transformed,
            Self::ClassLevel { .. } => EventKind::ClassLevel,
            Self::BecomesMonstrous { .. } => EventKind::BecomesMonstrous,
            Self::DesignationTaken { .. } => EventKind::DesignationTaken,
            Self::CombatDamageBatch { .. } => EventKind::CombatDamageBatch,
            Self::Blocked { .. } => EventKind::Blocked,
            Self::CountersRemoved { .. } => EventKind::CountersRemoved,
            Self::DealtDamage { .. } => EventKind::DealtDamage,
            Self::Tapped { .. } => EventKind::Tapped,
            Self::Untapped { .. } => EventKind::Untapped,
            Self::LifeGained { .. } => EventKind::LifeGained,
            Self::LifeLost { .. } => EventKind::LifeLost,
            Self::CountersPut { .. } => EventKind::CountersPut,
            Self::Cycled { .. } => EventKind::Cycled,
            Self::Crime { .. } => EventKind::Crime,
            Self::RingTempted { .. } => EventKind::RingTempted,
            Self::Copied { .. } => EventKind::SpellCopied,
        }
    }
}

impl<L: Layout> Event<L> {
    /// Classifies this event for trigger matching, returning `None` if no trigger listens to it.
    ///
    /// A card discarded into a graveyard is classified as [`MatchedEvent::Discard`] here and is
    /// also matched as [`MatchedEvent::PutIntoGraveyard`] via [`Self::as_put_into_graveyard`]. A
    /// card leaving a graveyard is matched before it moves, not through this method.
    #[inline]
    #[allow(clippy::too_many_lines)]
    pub fn matched(&self) -> Option<MatchedEvent<L>> {
        Some(match self {
            &Event::ZoneChange {
                object,
                to: Zone::Battlefield,
                reason,
                multiplicity,
                ..
            } => MatchedEvent::Enters {
                object,
                reason,
                multiplicity,
            },
            &Event::ZoneChange {
                object,
                reason: Reason::Discard | Reason::RandomDiscard,
                multiplicity,
                ..
            } => MatchedEvent::Discard {
                object,
                multiplicity,
            },
            &Event::ZoneChange {
                object,
                from,
                to: Zone::Graveyard,
                multiplicity,
                ..
            } => MatchedEvent::PutIntoGraveyard {
                object,
                from,
                multiplicity,
            },
            &Event::Attack { player, attackers } => MatchedEvent::Attack { player, attackers },
            &Event::Block { blocker, .. } => MatchedEvent::Block { blocker },
            &Event::Damage {
                source,
                to,
                amount,
                combat,
            } => MatchedEvent::Damage {
                source,
                to,
                amount,
                combat,
            },
            &Event::StepBegins { step, active, .. } => MatchedEvent::Step { step, active },
            &Event::TokensCreated { controller, tokens } => {
                MatchedEvent::Tokens { controller, tokens }
            }
            &Event::Cast {
                spell,
                controller,
                costs,
                from,
                replicates,
                ..
            } => MatchedEvent::Cast {
                spell,
                controller,
                costs,
                from,
                replicates,
            },
            &Event::Draw { player, cards } => MatchedEvent::Draw { player, cards },
            &Event::Targeted {
                object,
                controller,
                spell,
                place,
            } => MatchedEvent::Targeted {
                object,
                controller,
                spell,
                place,
            },
            &Event::Mutated { object, controller } => MatchedEvent::Mutated { object, controller },
            &Event::TurnedFaceUp { object } => MatchedEvent::TurnedFaceUp { object },
            &Event::Transformed { object } => MatchedEvent::Transformed { object },
            &Event::ClassLevel { object, level } => MatchedEvent::ClassLevel { object, level },
            &Event::BecomesMonstrous { object, count } => {
                MatchedEvent::BecomesMonstrous { object, count }
            }
            &Event::DesignationTaken {
                player,
                designation,
            } => MatchedEvent::DesignationTaken {
                player,
                designation,
            },
            &Event::CombatDamageBatch {
                controller,
                player,
                sources,
            } => MatchedEvent::CombatDamageBatch {
                controller,
                player,
                sources,
            },
            &Event::Blocked {
                attacker,
                blocker,
                first_for_attacker,
                first_for_blocker,
            } => MatchedEvent::Blocked {
                attacker,
                blocker,
                first_for_attacker,
                first_for_blocker,
            },
            &Event::CountersRemoved {
                object,
                kind,
                amount,
            } => MatchedEvent::CountersRemoved {
                object,
                kind,
                amount,
            },
            &Event::Cycled { player, card, x } => MatchedEvent::Cycled { player, card, x },
            &Event::Crime { player } => MatchedEvent::Crime { player },
            &Event::RingTempted { player } => MatchedEvent::RingTempted { player },
            &Event::SpellCopied { copy, controller } => MatchedEvent::Copied {
                spell: copy,
                controller,
                cast: false,
            },
            Event::ZoneChange { .. }
            | Event::DrawCard { .. }
            | Event::Scry { .. }
            | Event::Surveil { .. }
            | Event::TopOrBottom { .. }
            | Event::ValueChosen { .. }
            | Event::PermanentAffected { .. }
            | Event::Attached { .. }
            | Event::LibraryShuffled { .. }
            | Event::LibraryCardPlacedOnTop { .. }
            | Event::Reveal { .. }
            | Event::LookedAt(_)
            | Event::LifeGain { .. }
            | Event::LifeLoss { .. }
            | Event::CountersAdded { .. }
            | Event::PlayerCounters { .. }
            | Event::Tap { .. }
            | Event::Untap { .. }
            | Event::Mana { .. }
            | Event::ManaTapPayment { .. }
            | Event::ResolutionPayment { .. }
            | Event::AbilityFinished
            | Event::GameRestarted
            | Event::StackArrival { .. }
            | Event::StackDeparture { .. }
            | Event::Ability { .. }
            | Event::TurnPlanChanged(_)
            | Event::GainControl { .. }
            | Event::CoinFlip { .. }
            | Event::DieRolled { .. }
            | Event::Lose { .. }
            | Event::LeftGame { .. }
            | Event::Win { .. } => return None,
        })
    }

    /// Classifies the events [`Self::matched`] returns `None` for that a trigger may still
    /// listen to ([`super::Listens::SECONDARY`]): a permanent tapping or untapping, a player gaining
    /// life and counters put on an object. Out of line, as the trigger matcher asks it only in
    /// a game whose cards listen to one of those kinds.
    #[cold]
    pub fn matched_secondary(&self) -> Option<MatchedEvent<L>> {
        Some(match *self {
            Event::Tap { object } => MatchedEvent::Tapped { object },
            Event::Untap { object } => MatchedEvent::Untapped { object },
            Event::LifeGain { player, amount } => MatchedEvent::LifeGained { player, amount },
            Event::LifeLoss { player, amount } => MatchedEvent::LifeLost { player, amount },
            Event::CountersAdded {
                object,
                kind,
                amount,
                ..
            } => MatchedEvent::CountersPut {
                object,
                kind,
                count: amount,
            },
            Event::ZoneChange { .. }
            | Event::Damage { .. }
            | Event::Draw { .. }
            | Event::DrawCard { .. }
            | Event::Scry { .. }
            | Event::Surveil { .. }
            | Event::TopOrBottom { .. }
            | Event::ValueChosen { .. }
            | Event::PermanentAffected { .. }
            | Event::Attached { .. }
            | Event::LibraryShuffled { .. }
            | Event::Reveal { .. }
            | Event::LookedAt(_)
            | Event::PlayerCounters { .. }
            | Event::CountersRemoved { .. }
            | Event::Mana { .. }
            | Event::ManaTapPayment { .. }
            | Event::ResolutionPayment { .. }
            | Event::AbilityFinished
            | Event::StackArrival { .. }
            | Event::StackDeparture { .. }
            | Event::TokensCreated { .. }
            | Event::Cast { .. }
            | Event::Ability { .. }
            | Event::Attack { .. }
            | Event::Block { .. }
            | Event::StepBegins { .. }
            | Event::TurnPlanChanged(_)
            | Event::GainControl { .. }
            | Event::CoinFlip { .. }
            | Event::DieRolled { .. }
            | Event::Lose { .. }
            | Event::LeftGame { .. }
            | Event::Targeted { .. }
            | Event::Win { .. }
            | Event::Mutated { .. }
            | Event::TurnedFaceUp { .. }
            | Event::Transformed { .. }
            | Event::ClassLevel { .. }
            | Event::BecomesMonstrous { .. }
            | Event::DesignationTaken { .. }
            | Event::CombatDamageBatch { .. }
            | Event::GameRestarted
            | Event::LibraryCardPlacedOnTop { .. }
            | Event::Blocked { .. }
            | Event::Cycled { .. }
            | Event::Crime { .. }
            | Event::RingTempted { .. }
            | Event::SpellCopied { .. } => return None,
        })
    }

    /// A spell cast ([`Event::Cast`]) as [`MatchedEvent::Copied`] with `cast` set, for a
    /// trigger on a spell cast or copied, which [`Self::matched`] classified as
    /// [`MatchedEvent::Cast`] first.
    #[inline]
    pub const fn as_cast_or_copy(&self) -> Option<MatchedEvent<L>> {
        if let Event::Cast {
            spell, controller, ..
        } = *self
        {
            Some(MatchedEvent::Copied {
                spell,
                controller,
                cast: true,
            })
        } else {
            None
        }
    }

    /// A damage event as its recipient sees it, [`MatchedEvent::DealtDamage`], for the
    /// triggers [`Self::matched`] does not classify it for.
    #[inline]
    pub const fn as_dealt_damage(&self) -> Option<MatchedEvent<L>> {
        if let Event::Damage {
            source,
            to,
            amount,
            combat,
        } = *self
        {
            Some(MatchedEvent::DealtDamage {
                source,
                to,
                amount,
                combat,
            })
        } else {
            None
        }
    }

    /// Classifies a zone change into a graveyard as [`MatchedEvent::PutIntoGraveyard`], even when
    /// [`Self::matched`] classified it as [`MatchedEvent::Discard`] first.
    #[inline]
    pub const fn as_put_into_graveyard(&self) -> Option<MatchedEvent<L>> {
        if let Event::ZoneChange {
            object,
            from,
            to: Zone::Graveyard,
            multiplicity,
            ..
        } = *self
        {
            Some(MatchedEvent::PutIntoGraveyard {
                object,
                from,
                multiplicity,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use vellum_card::{Castings, CounterKind, Zone};

    use super::*;
    use crate::ids::{Seat, Slot};
    use crate::layout::Small;
    use crate::object::ObjectRef;

    fn zone_change(from: Zone, to: Zone, reason: Reason) -> Event<Small> {
        Event::ZoneChange {
            object: ObjectRef {
                slot: Slot::new(0),
                incarnation: 1,
            },
            from,
            to,
            reason,
            library_top: None,
            multiplicity: (),
        }
    }

    #[test]
    fn zone_change_classification_separates_enters_discard_and_graveyard() {
        let enters = zone_change(Zone::Stack, Zone::Battlefield, Reason::Effect);
        assert_eq!(enters.kind(), Some(EventKind::Enters));
        assert!(matches!(
            enters.matched(),
            Some(MatchedEvent::Enters { .. })
        ));
        assert!(enters.as_put_into_graveyard().is_none());

        let discard_to_gy = zone_change(Zone::Hand, Zone::Graveyard, Reason::Discard);
        assert_eq!(discard_to_gy.kind(), Some(EventKind::Discard));
        assert!(matches!(
            discard_to_gy.matched(),
            Some(MatchedEvent::Discard { .. })
        ));
        assert!(matches!(
            discard_to_gy.as_put_into_graveyard(),
            Some(MatchedEvent::PutIntoGraveyard {
                from: Zone::Hand,
                ..
            })
        ));

        let discard_to_exile = zone_change(Zone::Hand, Zone::Exile, Reason::Discard);
        assert_eq!(discard_to_exile.kind(), Some(EventKind::Discard));
        assert!(discard_to_exile.as_put_into_graveyard().is_none());

        let milled = zone_change(Zone::Library, Zone::Graveyard, Reason::Mill);
        assert_eq!(milled.kind(), Some(EventKind::PutIntoGraveyard));
        assert!(matches!(
            milled.matched(),
            Some(MatchedEvent::PutIntoGraveyard {
                from: Zone::Library,
                ..
            })
        ));

        let exiled = zone_change(Zone::Hand, Zone::Exile, Reason::Effect);
        assert_eq!(exiled.kind(), None);
        assert!(exiled.matched().is_none());
        assert!(exiled.as_put_into_graveyard().is_none());
    }

    #[test]
    fn new_trigger_events_classify_to_their_kinds() {
        let object = ObjectRef {
            slot: Slot::new(0),
            incarnation: 1,
        };
        let cycled = Event::<Small>::Cycled {
            player: Seat::P0,
            card: object,
            x: 2,
        };
        assert_eq!(cycled.kind(), Some(EventKind::Cycled));
        assert!(matches!(
            cycled.matched(),
            Some(MatchedEvent::Cycled { x: 2, .. })
        ));
        let crime = Event::<Small>::Crime { player: Seat::P1 };
        assert_eq!(crime.kind(), Some(EventKind::Crime));
        let copied = Event::<Small>::SpellCopied {
            copy: object,
            controller: Seat::P1,
        };
        assert_eq!(copied.kind(), Some(EventKind::SpellCopied));
        assert!(matches!(
            copied.matched(),
            Some(MatchedEvent::Copied { cast: false, .. })
        ));
        for event in [cycled, crime, copied] {
            assert!(event.matched_secondary().is_none());
            assert!(event.as_cast_or_copy().is_none());
        }
    }

    #[test]
    fn secondary_events_classify_only_through_matched_secondary() {
        let object = ObjectRef {
            slot: Slot::new(0),
            incarnation: 1,
        };
        let events: [(Event<Small>, EventKind); 5] = [
            (Event::Tap { object }, EventKind::Tapped),
            (Event::Untap { object }, EventKind::Untapped),
            (
                Event::LifeGain {
                    player: Seat::P0,
                    amount: 3,
                },
                EventKind::LifeGained,
            ),
            (
                Event::LifeLoss {
                    player: Seat::P1,
                    amount: 2,
                },
                EventKind::LifeLost,
            ),
            (
                Event::CountersAdded {
                    object,
                    kind: CounterKind::PlusOne,
                    amount: 2,
                    amass: false,
                },
                EventKind::CountersPut,
            ),
        ];
        for (event, kind) in events {
            assert!(event.matched().is_none(), "{event:?}");
            assert_eq!(event.kind(), None, "{event:?}");
            let secondary = event.matched_secondary().expect("classified");
            assert_eq!(secondary.kind(), kind, "{event:?}");
            assert!(super::super::Listens::SECONDARY.hears(kind), "{kind:?}");
        }
        assert!(matches!(
            events[4].0.matched_secondary(),
            Some(MatchedEvent::CountersPut { count: 2, .. })
        ));
    }

    #[test]
    fn a_cast_is_also_a_cast_or_copy() {
        let spell = ObjectRef {
            slot: Slot::new(3),
            incarnation: 1,
        };
        let cast = Event::<Small>::Cast {
            spell,
            controller: Seat::P1,
            from: Zone::Hand,
            targets: crate::fixed::Fixed::default(),
            x: 0,
            costs: Castings::default(),
            flashback: false,
            replicates: 0,
        };
        assert_eq!(cast.kind(), Some(EventKind::Cast));
        assert!(matches!(
            cast.as_cast_or_copy(),
            Some(MatchedEvent::Copied {
                controller: Seat::P1,
                cast: true,
                ..
            })
        ));
    }
}
