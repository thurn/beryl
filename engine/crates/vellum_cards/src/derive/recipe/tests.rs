//! The recipes the scenario generator derives from a card's abilities.

use super::*;

#[test]
fn every_event_has_a_recipe() {
    let events = [
        TriggerEvent::Enters,
        TriggerEvent::Dies,
        TriggerEvent::Leaves,
        TriggerEvent::Attacks,
        TriggerEvent::Blocks,
        TriggerEvent::PlayerAttacks,
        Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER.event,
        Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER_OR_PLANESWALKER.event,
        TriggerEvent::Step(TurnStep::Upkeep),
        TriggerEvent::MainPhase,
        TriggerEvent::CreatesTokens,
        TriggerEvent::Casts,
        TriggerEvent::Discards,
        Trigger::draws(Players::EachPlayer).event,
        TriggerEvent::BecomesTarget,
        TriggerEvent::Mutates,
        TriggerEvent::State(&Condition::Did),
        TriggerEvent::Chapter { first: 1, last: 1 },
        TriggerEvent::ClassLevel(2),
    ];
    for event in events {
        for subject in [Subject::This, Subject::A(Filter::Any)] {
            assert!(
                !trigger(Trigger::of(event, subject)).is_empty(),
                "{event:?}"
            );
        }
    }
    let events = [
        Replaced::ThisEnters,
        Replaced::Draw(Players::You, vellum_card::Draws::Each),
        Replaced::PutInto(&Filter::Any, Zone::Graveyard),
        Replaced::Enters {
            objects: &Filter::Any,
            not_cast: false,
        },
        Replaced::Enters {
            objects: &Filter::Any,
            not_cast: true,
        },
        Replaced::BeginTurn,
        Replaced::Damage,
        Replaced::DamageTo(Players::You),
        Replaced::Tokens {
            players: Players::You,
        },
        Replaced::Counters {
            objects: &Filter::Any,
            kind: None,
            only_effects: true,
        },
    ];
    for event in events {
        assert!(!replacement(event).is_empty(), "{event:?}");
    }
    assert!(replacement(Replaced::None).is_empty());
}
