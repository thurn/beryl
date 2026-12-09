//! Ward ([CR 702.21]): a triggered ability that counters a spell or ability an opponent
//! controls that targets the permanent, unless that player pays a cost.
//!
//! [CR 702.21]: https://yawgatog.com/resources/magic-rules/#R70221
//!
//! The ability is [`Ability::ward`], whose trigger records the spell or ability that targeted
//! (a spell as its object, an activated or triggered ability by its place on the stack) and
//! its controller. Its effect, [`StackEffect::Ward`], reads the ability's cost and asks that
//! player whether to pay it, the question of [`Effect::Unless`] about countering.
//!
//! Implements: CR 702.21
//!
//! [`Ability::ward`]: vellum_card::Ability::ward
//! [`StackEffect::Ward`]: vellum_card::StackEffect::Ward
//! [`Effect::Unless`]: vellum_card::Effect::Unless

use vellum_card::{Effect, Objects, Players};

use crate::card::Flow;
use crate::casting::payment;
use crate::interpret::Run;
use crate::layout::Layout;

/// "Counter that spell or ability."
static COUNTER_THAT: Effect = Effect::Counter(Objects::TriggeredOn);

/// [`StackEffect::Ward`](vellum_card::StackEffect::Ward) ([CR 702.21a]): "Ward [cost] means
/// “Whenever this permanent becomes the target of a spell or ability an opponent controls,
/// counter that spell or ability unless that player pays [cost].”" The cost is the ability's,
/// paid or declined as an unless cost is ([`payment::unless_instruction`]): a player who cannot
/// pay all of it is not asked, and the spell or ability is countered. A spell or ability that
/// has already left the stack is not there to counter, and nothing is asked. The ward
/// permanent leaving the battlefield does not stop the ability, which exists on the stack
/// apart from its source (see CR 113.7a).
///
/// [CR 702.21a]: https://yawgatog.com/resources/magic-rules/#R70221a
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(run: &mut Run<'_, '_, L>) -> Flow {
    let scene = run.scene();
    if scene.objects(Objects::TriggeredOn).is_empty() && scene.abilities(Objects::TriggeredOn) == 0
    {
        return run.carry_out_or_nothing(None);
    }
    let (_, resolution) = run.resolving();
    let cost = *resolution.ability.cost();
    payment::unless_instruction(run, &COUNTER_THAT, Players::ThatPlayer, cost)
}
