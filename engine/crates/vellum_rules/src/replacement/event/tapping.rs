//! Tapping and untapping a permanent, which every mana payment and every untap goes through.
//!
//! Implements: none. Runs tapping and untapping through the pipeline's settle step.

use super::{Sink, settle};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::state::State;
use crate::table::{Capability, GameTable};
use vellum_kernel::reference::Permanent;

/// Taps or untaps a permanent.
///
/// see [CR 701.26a](https://yawgatog.com/resources/magic-rules/#R70126a): "To tap a permanent,
/// turn it sideways from an upright position. Only untapped permanents can be tapped."
///
/// see [CR 701.26b](https://yawgatog.com/resources/magic-rules/#R70126b): "To untap a permanent,
/// rotate it back to the upright position from a sideways position. Only tapped permanents
/// can be untapped."
// Inline: every mana payment taps through here, and out of line it cost the rollout
// benchmark about a million instructions more than inlined into its callers.
#[inline]
pub(crate) fn set_tapped<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    tapped: bool,
) -> Result<(), Full> {
    if s.object(permanent.slot()).is_tapped() == tapped {
        return Ok(());
    }
    if tapped {
        crate::objects::face_down::before_use(s, t, sink, permanent.slot())?;
    }
    let e = s.set_tapped(permanent, tapped);
    settle(s, t, sink, e)
}

/// Untaps a permanent, unless a stun counter comes off it instead (see CR 122.1d). Every
/// untap goes through here: the untap step's, and an effect's. Paying a cost taps through
/// [`set_tapped`] alone, so a game with no stun counters pays one capability test per untap.
#[inline]
pub(crate) fn untap<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    if t.can(Capability::Stun)
        && s.object(permanent.slot()).is_tapped()
        && crate::zones::counters::stun_instead_of_untap(s, t, sink, permanent)?
    {
        return Ok(());
    }
    set_tapped(s, t, sink, permanent, false)
}
