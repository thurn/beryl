//! The choosers a cast opens beyond its ways: a spree spell's modes, toggled and paid
//! together, and a hand card's special actions captioned beside its cast.

use crate::play::Play;
use vellum_cards::names::{ISLAND, PLAINS};
use vellum_engine::TurnStep;
use vellum_engine::card::Purpose;
use vellum_scenario::{P0, P1, Scenario};
use vellum_session::prompt::{ButtonId, ShapeBody};
use vellum_session::protocol::{Candidate, Side, ZoneName};

/// The button of the answer at `index` of the open decision.
const fn option(index: u16) -> ButtonId {
    ButtonId::Option { index }
}

/// The index of the open decision's candidate `wanted` names.
fn index(play: &Play, wanted: impl Fn(&Candidate) -> bool) -> u16 {
    let candidates = &play.decision().candidates;
    let found = candidates.iter().position(|c| wanted(&c.option));
    u16::try_from(found.expect("the candidate is offered")).unwrap()
}

/// A spree spell's modes are toggled in one chooser and answered together by its Pay button,
/// which shows the spell's cost plus the picked modes' (`iRr-GeSF0lI 24:13.0`).
#[test]
fn spree_modes_are_toggled_and_paid_together() {
    use vellum_cards::names::THREE_STEPS_AHEAD;

    const SPREE: Scenario = Scenario::new("Three Steps Ahead spree")
        .at(1, P0, TurnStep::PrecombatMain)
        .hand(P0, &[THREE_STEPS_AHEAD])
        .battlefield(P0, &[ISLAND; 6])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6]);

    let mut play = Play::scenario(&SPREE);
    let spell = play.named(THREE_STEPS_AHEAD, ZoneName::Hand, Side::YOU)[0];
    assert_eq!(play.on(spell), None);
    let prompt = &play.decision().prompt;
    assert_eq!(crate::common::english(&prompt.title), "Spree");
    assert_eq!(
        crate::common::english(&prompt.subtitle),
        "Choose one or more additional costs"
    );
    let ShapeBody::Mode {
        selection: Some(selection),
        ..
    } = &prompt.body
    else {
        panic!("Three Steps Ahead should ask for its modes");
    };
    assert_eq!(selection.spree.as_deref(), Some("{U}"));
    let draw = selection.options[2].candidate.unwrap();
    let unpicked = play.prompt();
    assert!(unpicked.contains("Pay {U}"), "{unpicked}");
    // Pay does nothing until a mode is picked, and a second press of a mode takes it back.
    assert_eq!(
        play.press(ButtonId::Confirm).as_deref(),
        Some(unpicked.as_str())
    );
    let picked = play.press(option(draw)).unwrap();
    assert!(picked.contains("Pay {2}{U}"), "{picked}");
    assert_eq!(play.press(option(draw)).as_deref(), Some(unpicked.as_str()));
    assert_eq!(play.press(option(draw)).as_deref(), Some(picked.as_str()));
    assert_eq!(play.press(ButtonId::Confirm), None);
    assert!(!play.decision().prompt.is(Purpose::Modes));
}

/// A hand card with plot shows its cast face beside its plot action, captioned "Plot" as
/// channel's ability is captioned "Channel", and the action plots it.
#[test]
fn a_special_action_is_a_captioned_way_from_the_hand() {
    use vellum_cards::names::{MOUNTAIN, SLICKSHOT_SHOW_OFF};

    const PLOT: Scenario = Scenario::new("Slickshot Show-Off plot")
        .at(1, P0, TurnStep::PrecombatMain)
        .hand(P0, &[SLICKSHOT_SHOW_OFF])
        .battlefield(P0, &[MOUNTAIN; 2])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6]);

    let mut play = Play::scenario(&PLOT);
    let card = play.named(SLICKSHOT_SHOW_OFF, ZoneName::Hand, Side::YOU)[0];
    let (cast, plot) = (
        index(
            &play,
            |c| matches!(c, Candidate::Cast { costs, .. } if costs.is_empty()),
        ),
        index(&play, |c| matches!(c, Candidate::Activate { .. })),
    );
    assert!(play.on(card).is_some());
    let ShapeBody::Mode { displays, .. } = &play.decision().prompt.body else {
        panic!("Slickshot Show-Off should offer its ways");
    };
    let captions = |button| {
        (displays.iter())
            .find(|display| display.button == button)
            .map(|display| {
                (display.captions.iter())
                    .map(|caption| crate::common::english(&caption.name))
                    .collect::<Vec<_>>()
            })
    };
    assert_eq!(captions(option(cast)), Some(Vec::new()));
    assert_eq!(captions(option(plot)), Some(vec!["Plot".to_owned()]));
    assert_eq!(play.press(option(plot)), None);
    assert!(
        play.named(SLICKSHOT_SHOW_OFF, ZoneName::Exile, Side::YOU)
            .len()
            == 1
    );
}
