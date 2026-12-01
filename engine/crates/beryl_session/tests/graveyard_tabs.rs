//! Picking a target from either player's graveyard.

use beryl_cards::names::{ELITE_SPELLBINDER, REANIMATE, SNAPCASTER_MAGE, SWAMP};
use beryl_engine::TurnStep;
use beryl_scenario::{P0, P1, Scenario};
use beryl_session::prompt::{ButtonId, Lies, PromptView, Purpose, ShapeBody};
use beryl_session::protocol::{Candidate, Side, ZoneName};

use crate::play::Play;

const BOTH: Scenario = Scenario::new("two graveyards")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[REANIMATE])
    .battlefield(P0, &[SWAMP])
    .graveyard(P0, &[ELITE_SPELLBINDER])
    .graveyard(P1, &[SNAPCASTER_MAGE, SWAMP])
    .library(P0, &[SWAMP; 6])
    .library(P1, &[SWAMP; 6]);

fn shown(prompt: &PromptView) -> Side {
    let Some(Lies {
        player,
        zone: ZoneName::Graveyard,
    }) = prompt.from
    else {
        panic!("expected a graveyard chooser");
    };
    player
}

#[test]
fn either_graveyard_can_supply_a_target() {
    let mut play = Play::scenario(&BOTH);
    let reanimate = play.named(REANIMATE, ZoneName::Hand, Side::You)[0];
    let your_creature = play.named(ELITE_SPELLBINDER, ZoneName::Graveyard, Side::You)[0];
    let their_creature = play.named(SNAPCASTER_MAGE, ZoneName::Graveyard, Side::Opponent)[0];
    let their_land = play.named(SWAMP, ZoneName::Graveyard, Side::Opponent)[0];
    assert_eq!(play.on(reanimate), None);
    let decision = play.decision();
    assert!(decision.prompt.is(Purpose::Target));
    assert_eq!(shown(&decision.prompt), Side::Opponent);
    assert_eq!(decision.prompt.subtitle, "Target a creature card.");
    let ShapeBody::Pick { tray, blocked, .. } = &decision.prompt.body else {
        panic!("expected a pick from the graveyard");
    };
    assert_eq!(tray, &play.view.players.opponent.graveyard);
    assert!(tray.contains(&their_creature));
    assert_eq!(blocked, &[their_land]);
    assert_eq!(
        decision
            .prompt
            .buttons
            .iter()
            .filter_map(|button| {
                match button.id {
                    ButtonId::ShowGraveyard { player } => Some(player),
                    _ => None,
                }
            })
            .collect::<Vec<_>>(),
        [Side::You, Side::Opponent],
    );
    let opening = play.prompt();
    assert_eq!(play.on(their_land).as_deref(), Some(opening.as_str()));
    assert_eq!(play.on(your_creature).as_deref(), Some(opening.as_str()));

    play.press(ButtonId::ShowGraveyard { player: Side::You });
    let prompt = &play.decision().prompt;
    assert_eq!(shown(prompt), Side::You);
    assert!(matches!(
        &prompt.body,
        ShapeBody::Pick { tray, blocked, .. } if tray == &[your_creature] && blocked.is_empty()
    ));
    play.press(ButtonId::ShowGraveyard {
        player: Side::Opponent,
    });
    assert_eq!(play.prompt(), opening);

    let mut direct = Play::scenario(&BOTH);
    direct.choose(|candidate| matches!(candidate, Candidate::Cast { .. }));
    direct.choose(|candidate| {
        *candidate
            == Candidate::Object {
                slot: your_creature,
            }
    });
    play.press(ButtonId::ShowGraveyard { player: Side::You });
    assert_eq!(play.on(your_creature), None);
    assert_eq!(play.game.state(), direct.game.state());
}
