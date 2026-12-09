//! [`StackEffect`]: the instructions about a spell or ability on the stack that read more than
//! an [`crate::Objects`] can say, reached through [`crate::Effect::OnStack`].

/// An instruction about a spell or ability on the stack. Ward is the first; changing the
/// targets of a spell or ability is to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackEffect {
    /// Ward's effect (see CR 702.21a): "counter that spell or ability unless that player pays
    /// [cost]". It reads its ability's cost, as [`crate::Effect::CumulativeUpkeep`] does,
    /// because a `const fn` cannot build a `&'static Effect` from a cost argument. "That spell
    /// or ability" is the one the trigger recorded
    /// ([`crate::TriggerEvent::BecomesTargetOfSpellOrAbility`]), and "that player" its
    /// controller. Only [`crate::Ability::ward`] holds it.
    Ward,
}
