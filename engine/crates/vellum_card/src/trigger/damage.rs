//! The recipient side of damage: "whenever this creature is dealt damage", "whenever you're
//! dealt damage" and "whenever a creature deals damage to you".

use super::{Subject, Trigger, TriggerEvent};
use crate::effect::Players;

/// Who is dealt the damage, for [`TriggerEvent::IsDealtDamage`].
///
/// Damage that several sources deal at once is dealt by them together, as the rule for excess
/// damage reads it (see [CR 120.10]): "These abilities check after the permanent has been dealt
/// damage by one or more sources." So the first two forms see the total, once, and the third,
/// which names the source, sees each source on its own.
///
/// [CR 120.10]: https://yawgatog.com/resources/magic-rules/#R12010
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DamageTaker {
    /// A permanent the trigger's subject accepts ("whenever this creature is dealt damage",
    /// Boros Reckoner; "whenever enchanted creature is dealt damage"). Once per recipient
    /// for each simultaneous dealing, with the total.
    Permanent,
    /// A player the trigger's `whose` accepts ("whenever you're dealt damage"). Once per
    /// simultaneous dealing, with the total.
    Player,
    /// A player the trigger's `whose` accepts, once for each source the subject accepts
    /// ("whenever a creature deals damage to you", Dread; "whenever a source deals damage
    /// to you", Circle of Affliction).
    PlayerBySource,
}

impl Trigger {
    /// "Whenever this creature is dealt damage" (Boros Reckoner, every enrage card).
    pub const IS_DEALT_DAMAGE: Trigger = Trigger::is_dealt_damage(Subject::This, false);

    /// "Whenever [subject] is dealt damage", or "is dealt combat damage" when `combat`:
    /// [`DamageTaker::Permanent`]. The trigger's object is the permanent dealt the damage, its
    /// player that permanent's controller and its amount the damage dealt to it at once, which
    /// an effect reads as [`crate::Amount::Carried`] ("that much"). Boros Reckoner's
    /// "Whenever this creature is dealt damage, it deals that much damage to any target." is
    /// [`Trigger::IS_DEALT_DAMAGE`], and Wall of Essence's "Whenever this creature is dealt
    /// combat damage, you gain that much life." is `is_dealt_damage(Subject::This, true)`.
    pub const fn is_dealt_damage(subject: Subject, combat: bool) -> Trigger {
        Trigger::of(
            TriggerEvent::IsDealtDamage {
                to: DamageTaker::Permanent,
                combat,
            },
            subject,
        )
    }

    /// "Whenever [whose] are dealt damage", or "dealt combat damage" when `combat`:
    /// [`DamageTaker::Player`]. The trigger's player is the player dealt the damage and its
    /// amount all the damage dealt to them at once. Its object is empty. Angelheart Vial's
    /// "Whenever you're dealt damage, you may put that many charge counters on this artifact."
    /// and Lich's "Whenever you're dealt damage, sacrifice that many nontoken permanents."
    pub const fn player_dealt_damage(whose: Players, combat: bool) -> Trigger {
        Trigger::of(
            TriggerEvent::IsDealtDamage {
                to: DamageTaker::Player,
                combat,
            },
            Subject::A(crate::Filter::Any),
        )
        .whose(whose)
    }

    /// "Whenever [source] deals damage to [whose]", or "deals combat damage" when `combat`:
    /// [`DamageTaker::PlayerBySource`]. It triggers once for each source that `source`
    /// accepts, even when several deal damage at once. The trigger's object is that source,
    /// which an effect names as [`crate::Objects::TriggeredOn`] ("it"), its player the player
    /// dealt the damage, and its amount the damage that source dealt.
    ///
    /// Dread's "Whenever a creature deals damage to you, destroy it.":
    ///
    /// ```
    /// use vellum_card::prelude::*;
    /// use vellum_card::{Regeneration, Subject};
    ///
    /// const DREAD: Ability = Ability::triggered(&Trigger::deals_damage_to(
    ///     Subject::A(Filter::Types(Types::CREATURE)),
    ///     Players::You,
    ///     false,
    /// ))
    /// .effect(&Effect::Destroy {
    ///     objects: Objects::TriggeredOn,
    ///     regeneration: Regeneration::Allowed,
    /// });
    /// ```
    ///
    /// Circle of Affliction's "Whenever a source of the chosen color deals damage to you" has a
    /// source filter, and `Subject::A(Filter::Any)` is "a source".
    pub const fn deals_damage_to(source: Subject, whose: Players, combat: bool) -> Trigger {
        Trigger::of(
            TriggerEvent::IsDealtDamage {
                to: DamageTaker::PlayerBySource,
                combat,
            },
            source,
        )
        .whose(whose)
    }
}
