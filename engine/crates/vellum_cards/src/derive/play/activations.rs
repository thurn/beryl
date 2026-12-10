//! Battlefield openings that activate one of the card's abilities where the first priority of
//! the main phase would not: a mana ability on its own, and a boast ability after its creature
//! attacked.

use vellum_card::{Kinds, Limit, Term};
use vellum_engine::TurnStep;
use vellum_engine::card::{AbilityKind, CardDef, FaceIx};
use vellum_scenario::{Action, P0};

use super::Stimulus;
use crate::derive::position::TURN;

/// Activate each ability of face `f` that produces one kind of mana on its own, including
/// abilities whose amount counts objects on the battlefield. The snapshot shows the mana
/// pool, where the oracles can compare the kind and amount before it is spent.
pub(super) fn mana_taps(def: &'static CardDef, f: FaceIx) -> Vec<(String, Vec<Stimulus>)> {
    def.face(f)
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            a.kind() == AbilityKind::Mana
                && matches!(
                    a.product(),
                    [Term { kinds: Kinds::Fixed(colors), .. }] if colors.is_power_of_two()
                )
        })
        .map(|(i, _)| {
            let index = u8::try_from(i).expect("a face has fewer than 256 abilities");
            let action = Action::activate(P0, def.name, index);
            (
                format!("tap ability {i} for mana"),
                vec![Stimulus::Try(action)],
            )
        })
        .collect()
}

/// Attack with the creature, then activate each boast ability of face `f` once combat damage is
/// dealt: a boast ability can be activated only after its creature attacked
/// (see CR 702.142a), which the first priority of the main phase is before.
pub(super) fn boasts(def: &'static CardDef, f: FaceIx) -> Vec<(String, Vec<Stimulus>)> {
    def.face(f)
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| a.limit() == Limit::Boast)
        .map(|(i, _)| {
            let index = u8::try_from(i).expect("a face has fewer than 256 abilities");
            let action = Action::activate(P0, def.name, index);
            (
                format!("attack, then boast with ability {i}"),
                vec![
                    Stimulus::PassUntil(TURN, TurnStep::EndOfCombat),
                    Stimulus::Try(action),
                ],
            )
        })
        .collect()
}
