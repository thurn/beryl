//! The replacement a disturbed spell's back face prints, which works while it is a spell.
//!
//! Implements: none. It starts a replacement the card prints, under rules other modules own.
//!
//! A spell cast with disturb (see CR 702.146a) has the move replacement its back face prints,
//! which works from anywhere (see CR 113.6b).
//!
//! Every disturb card's back face says "If [this] would be put into a graveyard from
//! anywhere, exile it instead." The replacements of permanents are read from the battlefield
//! ([`crate::replacement`]), so the permanent the spell becomes is exiled by its own ability.
//! On the stack, the spell's ability is kept as an Effects-store entry on the spell, as a
//! paid flashback cost keeps its own ([`crate::keywords::flashback::begin_printed`]), so a
//! countered disturbed spell is exiled too.

use vellum_kernel::reference::Spell;

use crate::card::{AbilityKind, Face, Replaced, Replacement, Rewrite};
use crate::filter::Evaluate as _;
use crate::fixed::Full;
use crate::layout::Layout;
use crate::state::{Continuous, Duration, MoveReplacement, State, Zone};
use crate::table::GameTable;

/// Starts on `spell`, just cast with its back face `face` up, each replacement that face
/// prints of the spell itself being put into a graveyard with its exile instead (see
/// [CR 113.6b]): "An ability that states which zones it functions in functions only from
/// those zones." "From anywhere" names every zone, the stack too. `card` is the spell's card,
/// the source of the entry, which ends with the spell. Out of line: only a disturbed spell
/// comes here.
///
/// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
#[cold]
#[inline(never)]
pub(super) fn begin<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    spell: Spell<L>,
    card: L::Card,
    face: &Face,
) -> Result<(), Full> {
    let slot = spell.slot();
    let controller = s.controller(slot);
    let words = s.words_of(slot);
    let exiles_itself = face.abilities.iter().any(|ability| {
        ability.kind() == AbilityKind::Replacement
            && matches!(
                ability.replacement(),
                Some(&Replacement {
                    replaces: Replaced::PutInto(objects, Zone::Graveyard),
                    rewrite: Rewrite::ToZone(Zone::Exile),
                }) if objects.matches(s, t, slot, controller, &words)
            )
    });
    if !exiles_itself {
        return Ok(());
    }
    let goes = Continuous::Move(spell.into(), MoveReplacement::ExileInsteadOfGraveyard);
    s.start_effect(card, goes, Duration::Indefinite)
}
