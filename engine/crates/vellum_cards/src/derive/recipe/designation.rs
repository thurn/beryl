//! Reaching designations before generating the actions they enable.

use vellum_card::definition::Shape;
use vellum_card::{Ability, Amount, CardDef, Comparison, Condition, Designation, FaceIx, Rewrite};
use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{Action, P0};

use super::opening::{Opening, open_recipe, source_name};
use super::{Recipe, trigger};
use crate::derive::play::Stimulus;
use crate::derive::position::{Place, TURN, preamble, with_filter_partners};

/// The activations that take a Class from its initial level to `level`. The runner
/// resolves each activation and any triggers it creates before taking the next one.
fn level_bars(def: &'static CardDef, place: Place, level: u8) -> Option<Vec<Stimulus>> {
    let Place::Battlefield(face) = place else {
        return None;
    };
    let abilities = def.face(face).abilities;
    let source = source_name(def, place);
    (2..=level)
        .map(|level| {
            let index = abilities
                .iter()
                .position(|a| a.designation() == Designation::LevelUp(level))?;
            Some(Stimulus::Try(Action::activate(
                P0,
                source,
                u8::try_from(index).ok()?,
            )))
        })
        .collect()
}

/// Gain a level to exercise its bar and any abilities that trigger on that change.
pub(super) fn reach_level(def: &'static CardDef, place: Place, level: u8) -> Option<Opening> {
    let mut opening = Opening::new(def, place, format!("reach Class level {level}"));
    opening.stimuli.extend(level_bars(def, place, level)?);
    Some(opening)
}

pub(super) fn openings(def: &'static CardDef, place: Place) -> Vec<Opening> {
    if place == Place::Hand {
        return cast_prepare_spell(def, place)
            .into_iter()
            .chain(special_action_then_cast(def, place))
            .collect();
    }
    let Place::Battlefield(face) = place else {
        return Vec::new();
    };
    let mut openings = Vec::new();
    for ability in def.face(face).abilities {
        let (Designation::AtLevel(level), Some(event)) = (ability.designation(), ability.trigger())
        else {
            continue;
        };
        for recipe in trigger(*event) {
            if matches!(recipe, Recipe::ClassLevel(_)) {
                continue;
            }
            let (Some(mut opening), Some(bars)) = (
                open_recipe(def, place, recipe),
                level_bars(def, place, level),
            ) else {
                continue;
            };
            let beginning = preamble(def, place).len();
            opening.stimuli.splice(beginning..beginning, bars);
            opening.label = format!("{} at Class level {level}", opening.label);
            if let Some(mut with_targets) = with_filter_partners(def, place, &opening.start) {
                let mut interaction =
                    [opening.start.interaction, with_targets.interaction].concat();
                interaction.sort_unstable();
                interaction.dedup();
                with_targets.interaction = Vec::leak(interaction);
                opening.start = with_targets;
            }
            openings.push(opening);
        }
    }
    if let Some(solve) = solve_with_empty_hand(def, place, def.face(face).abilities) {
        openings.push(solve);
    }
    openings
}

/// The inset can be cast after the creature resolves and its entry replacement prepares it.
fn cast_prepare_spell(def: &'static CardDef, place: Place) -> Option<Opening> {
    if def.shape != Shape::Prepared
        || !def.front().abilities.iter().any(|ability| {
            ability
                .replacement()
                .is_some_and(|replacement| replacement.rewrite == Rewrite::EntersPrepared)
        })
    {
        return None;
    }
    let mut opening = Opening::new(def, place, "cast the prepare spell");
    opening.stimuli.extend([
        Stimulus::CastFrom(P0, def.face_name(FaceIx::FRONT), Zone::Hand),
        Stimulus::CastFrom(P0, def.face_name(FaceIx::BACK), Zone::Exile),
    ]);
    Some(opening)
}

/// Start early enough to solve the Case and reach its controller's next upkeep.
/// The same empty-hand condition is used for any Case that checks hand size.
fn solve_with_empty_hand(
    def: &'static CardDef,
    place: Place,
    abilities: &[Ability],
) -> Option<Opening> {
    let empty_hand = vellum_card::prelude::hand_of(&vellum_card::Players::You);
    if !abilities.iter().any(|a| {
        a.designation() == Designation::ToSolve
            && matches!(
                a.condition(),
                Some(Condition::Compare(Amount::Count(cards), Comparison::Equal, Amount::Fixed(0)))
                    if **cards == empty_hand
            )
    }) {
        return None;
    }
    let mut opening = Opening::new(def, place, "solve with an empty hand and reach upkeep");
    opening.start = opening
        .start
        .at(TURN - 2, P0, TurnStep::PrecombatMain)
        .hand(P0, &[]);
    opening.stimuli = vec![
        Stimulus::PassUntil(TURN - 2, TurnStep::End),
        Stimulus::PassUntil(TURN, TurnStep::Upkeep),
    ];
    Some(opening)
}

/// Plot or foretell the card from its owner's hand in their main phase, then cast it from
/// exile in their main phase two turns later, plotted or foretold: the starting positions of a
/// plotted and a foretold card in exile (see CR 702.170d and CR 702.143a). A suspended card
/// is not cast from exile at priority: its owner's next upkeep removes a time counter, and the
/// last one's trigger offers the cast (see CR 702.62a), which the play answers as it comes.
fn special_action_then_cast(def: &'static CardDef, place: Place) -> Option<Opening> {
    let abilities = def.front().abilities;
    let index = abilities.iter().position(Ability::is_special_action)?;
    let mut opening = Opening::new(def, place, "take its special action, then cast it later");
    opening.start = opening.start.at(TURN - 2, P0, TurnStep::PrecombatMain);
    opening.stimuli = vec![
        Stimulus::Try(Action::activate(P0, def.name, u8::try_from(index).ok()?)),
        Stimulus::PassUntil(TURN, TurnStep::PrecombatMain),
    ];
    if abilities[index].suspend_time().is_none() {
        opening
            .stimuli
            .push(Stimulus::CastFrom(P0, def.name, Zone::Exile));
    }
    Some(opening)
}
