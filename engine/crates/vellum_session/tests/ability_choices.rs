//! The abilities of one permanent chosen by a click: a land with a mana ability and another,
//! a planeswalker's loyalty abilities, a permanent whose mana ability taps another permanent,
//! and an imprint from the hand. Each is checked against the "Choose One" and the question
//! Arena asks (`jD7VqaT8VC8 35:23.5`, `FHDdnadkX70 15:45` and `41:38`, `RwKoGGUmw2k 54:21`,
//! `3sEoP_s4DQE 31:59`).

use crate::common::english;
use vellum_cards::names::{
    CHROME_MOX, ELDRAZI_DEVASTATOR, ISLAND, TUNDRA, UGIN_EYE_OF_THE_STORMS, UGINS_LABYRINTH,
    THESPIANS_STAGE, URZA_LORD_HIGH_ARTIFICER, WASTELAND,
};
use vellum_engine::TurnStep;
use vellum_engine::state::CounterKind;
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_session::protocol::{Candidate, Kind, Side, ZoneName};

use crate::play::Play;

const MAIN: Scenario =
    Scenario::new("abilities of one permanent").at(3, P0, TurnStep::PrecombatMain);

const WASTELAND_LAND: Scenario = MAIN
    .permanents(P0, &[Permanent::new(WASTELAND)])
    .permanents(P1, &[Permanent::new(TUNDRA)])
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

const LABYRINTH_IN_HAND: Scenario = MAIN
    .hand(P0, &[UGINS_LABYRINTH, ELDRAZI_DEVASTATOR])
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

const UGIN_AT_SEVEN: Scenario = MAIN
    .permanents(
        P0,
        &[Permanent::new(UGIN_EYE_OF_THE_STORMS).counters(CounterKind::Loyalty, 7)],
    )
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

const URZA_WITH_MOX: Scenario = MAIN
    .permanents(
        P0,
        &[
            Permanent::new(URZA_LORD_HIGH_ARTIFICER),
            Permanent::new(CHROME_MOX),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
        ],
    )
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

/// A land with a mana ability and a second ability opens "Choose One" with both, even when
/// only one can be used, as Arena does for Wasteland.
#[test]
fn a_land_with_two_abilities_opens_choose_one() {
    let mut play = Play::scenario(&WASTELAND_LAND);
    let land = play.named(WASTELAND, ZoneName::Battlefield, Side::YOU)[0];
    let ways = play.on(land).expect("the choice opens");
    assert!(
        ways.starts_with(&format!("mode act: Choose One\nabout #{land}\n")),
        "{ways}"
    );
    assert!(ways.contains("Wasteland: {T}, Sacrifice"), "{ways}");
    assert!(ways.contains("Tap Wasteland for {C}"), "{ways}");
    assert!(ways.ends_with("decline[Cancel]\n"), "{ways}");
}

/// The Labyrinth's imprint asks about a colorless card of mana value 7 or greater, and its
/// land then offers its mana ability and the return of the exiled card.
#[test]
fn an_imprint_from_the_hand_names_its_filter_and_the_land_then_offers_both_abilities() {
    let mut play = Play::scenario(&LABYRINTH_IN_HAND);
    play.choose(|c| matches!(c, vellum_session::protocol::Candidate::PlayLand { .. }));
    while play.decision().kind == vellum_session::protocol::Kind::Priority {
        play.choose(|c| *c == vellum_session::protocol::Candidate::Pass);
    }
    let prompt = &play.decision().prompt;
    assert_eq!(
        english(&prompt.title),
        "Exile a colorless card with mana value 7 or greater?"
    );
    let labels = prompt
        .buttons
        .iter()
        .map(|b| (english(&b.label), b.enabled))
        .collect::<Vec<_>>();
    assert_eq!(
        labels,
        [("Submit 0".to_owned(), false), ("Decline".to_owned(), true)]
    );
    let seven = play.named(ELDRAZI_DEVASTATOR, ZoneName::Hand, Side::YOU)[0];
    assert!(play.on(seven).unwrap().contains("Submit 1"));
    assert!(
        play.press(vellum_session::prompt::ButtonId::Confirm)
            .is_none()
    );
}

/// A planeswalker's three loyalty abilities show in their card's order with the one whose
/// loyalty cost cannot be paid dimmed.
#[test]
fn ugins_loyalty_abilities_are_chosen_in_order_with_the_unaffordable_one_dimmed() {
    let mut play = Play::scenario(&UGIN_AT_SEVEN);
    let ugin = play.named(UGIN_EYE_OF_THE_STORMS, ZoneName::Battlefield, Side::YOU)[0];
    let ways = play.on(ugin).expect("the choice opens");
    assert!(
        ways.starts_with(&format!("mode act: Choose One\nabout #{ugin}\n")),
        "{ways}"
    );
    assert!(
        ways.contains("ability2("),
        "the \u{2212}11 is dimmed: {ways}"
    );
    assert!(
        ways.contains("1[Ugin, Eye of the Storms: +2] 2[Ugin, Eye of the Storms: 0]"),
        "{ways}"
    );
}

/// A permanent whose mana ability taps another permanent opens "Choose One" with that
/// ability and its other one.
#[test]
fn urzas_mana_ability_and_its_other_ability_are_chosen_between() {
    let mut play = Play::scenario(&URZA_WITH_MOX);
    let urza = play.named(URZA_LORD_HIGH_ARTIFICER, ZoneName::Battlefield, Side::YOU)[0];
    let ways = play.on(urza).expect("the choice opens");
    assert!(
        ways.starts_with(&format!("mode act: Choose One\nabout #{urza}\n")),
        "{ways}"
    );
}

const TWO_STAGES: Scenario = MAIN
    .permanents(
        P0,
        &[
            Permanent::new(THESPIANS_STAGE),
            Permanent::new(THESPIANS_STAGE),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
            Permanent::new(ISLAND),
        ],
    )
    .library(P0, &[ISLAND; 6])
    .library(P1, &[ISLAND; 6]);

/// A Thespian's Stage that became a copy of the other one, "except it has this ability", has
/// the ability twice. The choice of ways for it lists the two alike activations as one, so
/// the player is not asked to tell apart two buttons that read the same.
#[test]
fn two_alike_activations_of_a_copied_stage_are_one_way() {
    let mut play = Play::scenario(&TWO_STAGES);
    let [first, second] = play.named(THESPIANS_STAGE, ZoneName::Battlefield, Side::YOU)[..] else {
        panic!("two Stages");
    };
    play.choose(|c| matches!(c, Candidate::Activate { slot, .. } if *slot == first));
    while play.decision().kind != Kind::Priority {
        let target = |c: &Candidate| matches!(c, Candidate::Object { slot } if *slot == second);
        if play.decision().candidates.iter().any(|c| target(&c.option)) {
            play.follow(target);
        } else {
            play.follow(|_| true);
        }
    }
    // The copy resolves, and the Stage that made it untaps in the next turn of its controller.
    while play.view.turn.number < 5 || play.decision().kind != Kind::Priority {
        play.choose(|c| *c == Candidate::Pass);
    }
    let ways = play.on(first).expect("the choice opens");
    let label = "Thespian's Stage: {2}, {T}";
    assert_eq!(ways.matches(label).count(), 1, "{ways}");
}
