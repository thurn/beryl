//! Generated openings that need an opponent's turn or a spell targeting the source.

use vellum_card::{
    CardDef, CastingOption, Castings, Condition, CostAction, CostPart, Filter, Governed, Objects,
    Players, RuleChange, TargetKind, When, Zone,
};
use vellum_engine::{DecisionKind, TurnStep};
use vellum_scenario::{Action, P0, P1, Permanent};

use super::opening::{Opening, matches};
use crate::derive::play::Stimulus;
use crate::derive::position::{LAST_TURN, Place};
use crate::{CARDS, names, props};

pub(in crate::derive) fn openings(def: &'static CardDef) -> Vec<Opening> {
    let mut openings = Vec::new();
    for face_ix in def.printed_face_ixs() {
        let face = def.face(face_ix);
        for (option_index, option) in face.casting.iter().enumerate() {
            if matches!(
                option,
                CastingOption::Alternative { condition: Some(Condition::Not(condition)), .. }
                    if **condition == Condition::TurnOf(Players::You)
            ) {
                let mut opening = opponent_lead(
                    def,
                    "pay an alternative cost on the opponent's turn",
                    props::ARTIFACT.card,
                );
                add_pitch_cards(def, &mut opening, option.parts());
                opening.stimuli.push(Stimulus::TryRespond(
                    P0,
                    Action::Cast {
                        player: P0,
                        card: def.name,
                        face: face_ix,
                        costs: Castings::only(
                            u8::try_from(option_index).expect("casting option index"),
                        ),
                    },
                ));
                openings.push(opening);
            }
        }
        if face.abilities.iter().any(|ability| {
            matches!(
                ability.rule(),
                Some(RuleChange {
                    what: Governed::Counter(Objects::This),
                    when: When::Never,
                    ..
                })
            )
        }) {
            let cast = Action::cast_face(P0, def.name, face_ix);
            let needs_spell = face.abilities.iter().any(|ability| {
                ability
                    .targets()
                    .iter()
                    .any(|target| target.kind == TargetKind::Spell)
            });
            let mut opening = if needs_spell {
                let mut opening = opponent_lead(
                    def,
                    "respond with a spell that can't be countered",
                    props::ARTIFACT.card,
                );
                opening.stimuli.push(Stimulus::TryRespond(P0, cast));
                opening
            } else {
                let mut opening =
                    Opening::new(def, Place::Hand, "cast a spell that can't be countered");
                let setup = &mut opening.start.setup.players[P0.index()];
                let mut permanents = setup.permanents.to_vec();
                let required_mana = usize::from(face.cost.mana_value());
                let extra = required_mana.saturating_sub(permanents.len());
                permanents.extend(std::iter::repeat_n(Permanent::new(names::PLAINS), extra));
                setup.permanents = Vec::leak(permanents);
                opening.stimuli.push(Stimulus::Try(cast));
                opening
            };
            opening.stimuli.extend([
                Stimulus::TryRespond(P1, Action::cast(P1, props::INSTANT.card)),
                Stimulus::Aim(Action::choose(
                    P1,
                    DecisionKind::Target,
                    def.face_name(face_ix),
                )),
            ]);
            openings.push(opening);
        }
        if face.spell_ability().is_some_and(|ability| {
            ability
                .targets()
                .iter()
                .any(|target| target.kind.spells() && target.filter == Filter::Colorless)
        }) {
            let mut opening = opponent_lead(
                def,
                "respond to a colorless spell",
                props::COLORLESS_CREATURE.card,
            );
            opening.stimuli.push(Stimulus::TryRespond(
                P0,
                Action::cast_face(P0, def.name, face_ix),
            ));
            openings.push(opening);
        }
    }
    openings
}

/// Keep the starting hand when it already contains a card that can pay the exile cost.
fn add_pitch_cards(def: &CardDef, opening: &mut Opening, parts: &[CostPart]) {
    for part in parts {
        let CostPart::Chosen(CostAction::Exile, chosen) = part else {
            continue;
        };
        if chosen.zone != Zone::Hand {
            continue;
        }
        let eligible = |name: &str| {
            name != def.name
                && CARDS
                    .get(name)
                    .is_some_and(|card| matches(chosen.filter, card, P0, Zone::Hand))
        };
        let hand = opening.start.setup.players[P0.index()].hand;
        if !hand.iter().any(|card| eligible(card))
            && let Some(prop) = props::ALL.iter().find(|prop| eligible(prop.card))
        {
            opening.hand(P0, prop.card);
        }
    }
}

/// Give the active opponent a spell with no cast-time choices for the source to answer.
/// Leave Counterspell available so the walk records passing priority to resolve the
/// response even when the caster had no choices to make while paying for it.
fn opponent_lead(def: &'static CardDef, label: &str, lead: &'static str) -> Opening {
    let mut opening = Opening::new(def, Place::Hand, label);
    opening.start = opening
        .start
        .at(LAST_TURN, P1, TurnStep::PrecombatMain)
        .hand(P1, Vec::leak(vec![lead, props::INSTANT.card]));
    let setup = &mut opening.start.setup.players[P1.index()];
    // XMage untaps the active player's permanents at the start of a scenario.
    let mut permanents = setup.permanents.to_vec();
    for permanent in &mut permanents {
        permanent.tapped = false;
    }
    permanents.push(Permanent::new(names::PLAINS));
    setup.permanents = Vec::leak(permanents);
    opening.stimuli.push(Stimulus::Act(Action::cast(P1, lead)));
    opening
}
