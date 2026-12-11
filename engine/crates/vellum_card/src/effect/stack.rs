//! [`StackEffect`]: the instructions about a spell or ability on the stack that read more than
//! an [`crate::Objects`] can say, reached through [`crate::Effect::OnStack`].

use crate::effect::Objects;

/// An instruction about a spell or ability on the stack: ward, and changing the targets of a
/// spell or ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackEffect {
    /// Ward's effect (see CR 702.21a): "counter that spell or ability unless that player pays
    /// [cost]". It reads its ability's cost, as [`crate::Effect::CumulativeUpkeep`] does,
    /// because a `const fn` cannot build a `&'static Effect` from a cost argument. "That spell
    /// or ability" is the one the trigger recorded
    /// ([`crate::TriggerEvent::BecomesTargetOfSpellOrAbility`]), and "that player" its
    /// controller. Only [`crate::Ability::ward`] holds it.
    Ward,
    /// Changes the targets of the spell or ability `of` names, as `how` says (see CR 115.7):
    /// Misdirection's "change the target of target spell with a single target", Swerve's
    /// "you may choose new targets for target spell", Spellskite's "change the target of
    /// target spell or ability to this creature". The ability's controller makes the choices,
    /// and each new target becomes a target, so its "becomes the target" abilities, ward
    /// among them, trigger (see CR 603.2e). A spell or ability that has left the stack is
    /// not changed.
    ChangeTargets { of: Objects, how: TargetChange },
}

/// How [`StackEffect::ChangeTargets`] changes the targets of a spell or ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetChange {
    /// "Change the target of [spell]" (see CR 115.7a), as Misdirection, Bolt Bend and Shunt
    /// say of a spell or ability with a single target: every target must be changed to
    /// another legal target, and if any can't be, none is.
    ChangeTheTarget,
    /// "You may choose new targets for [spell]" (see CR 115.7d), as Swerve, Imp's Mischief and
    /// Deflecting Swat say: each target may be left as it is, even an illegal one, or changed
    /// to a legal one.
    ChooseNew,
    /// "Change a target of [spell] to [object]" (see CR 115.7b), as Spellskite and Mizzium
    /// Meddler say of themselves: one target that can legally become the object does; if
    /// none can, nothing changes.
    ChangeOneTo(Objects),
}
