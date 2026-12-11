//! The object a trigger's event is about.

use crate::filter::Filter;

/// The object a trigger's event is about.
#[derive(Clone, Copy, Debug)]
pub enum Subject {
    /// The object the ability is on: "this creature"
    /// ([CR 201.5](https://yawgatog.com/resources/magic-rules/#R2015)): "Text that refers to
    /// the object it's on by name means just that particular object".
    This,
    /// An object the filter accepts, read for the ability's controller: "a creature you
    /// control", "a noncreature spell". [`Filter::Any`] is any object, and what a trigger
    /// says of an event that is about none.
    A(Filter),
    /// An object the filter accepts, excluding the object the ability is on: "another creature".
    Another(Filter),
    /// The permanent the source is attached to: "equipped creature" or "enchanted permanent".
    /// A trigger that looks back sees the attachment just before the event (see CR 603.10a).
    AttachedTo,
    /// A creature that attacks the ability's controller or a planeswalker they control:
    /// "whenever a creature attacks you or a planeswalker you control". Each such attacker
    /// is its own event, so the ability triggers once for each. Revenge of Ravens has it as
    /// an enchantment's triggered ability, and a delayed trigger can have it for a time
    /// ([`super::Trigger::until`]).
    AttackingYouOrYourPlaneswalkers,
    /// The specific object stored by a synthetic delayed ability. The filter supplies
    /// its name in the trigger text, such as "that land".
    Carried(Filter),
    /// The object the ability is on, or another object the filter accepts: "this creature or
    /// another artifact you control", "this creature or another Ally you control". The object
    /// the ability is on matches whatever it is, so Kappa Cannoneer's ability triggers on its
    /// own entering even if it is no longer an artifact. Kappa Cannoneer, Hero of Goma Fada,
    /// Angelic Accord's rally creatures (Tajuru Warcaller).
    ThisOr(Filter),
}
