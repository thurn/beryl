//! Designation changes before a resolving spell or ability follows its instructions.
//!
//! Implements: none. Applies the designation rules of the player and object modules.

use vellum_card::{Designation, Keywords};

use crate::card::{Ability, Face};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::{StackEntry, State};
use crate::table::{Capability, GameTable};

#[cold]
#[inline(never)]
pub(super) fn before_instructions<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
    face: &Face,
    ability: Option<&Ability>,
) -> Result<(), Full> {
    if let Some(spell) = entry.spell()
        && face.is_instant_or_sorcery()
        && t.can(Capability::Ascend)
        && s.keywords(t, spell.slot).contains(Keywords::ASCEND)
    {
        crate::game::designations::check_spell_ascend(s, t, sink, entry.controller())?;
    }
    if let Some(ability) = ability {
        let designation = ability.designation();
        if matches!(designation, Designation::LevelUp(_) | Designation::ToSolve) {
            crate::objects::designation::resolve(s, t, sink, entry.source(), designation)?;
        }
    }
    Ok(())
}
