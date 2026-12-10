//! Mana colors answer in one click. An optional imprint waits for the player to choose a card.

use crate::common::english;
use vellum_cards::names::{CHROME_MOX, FOREST, ISLAND, MANAMORPHOSE};
use vellum_engine::card::Purpose;
use vellum_scenario::{P0, Scenario};
use vellum_session::prompt::{ButtonId, Click, ShapeBody};
use vellum_session::protocol::{Candidate, Kind, Mana, Side, ZoneName};

use crate::play::Play;

#[test]
fn choosing_two_mana_colors_needs_only_two_clicks() {
    let scenario = Scenario::new("two mana colors")
        .battlefield(P0, &[FOREST, FOREST])
        .hand(P0, &[MANAMORPHOSE])
        .library(P0, &[ISLAND]);
    let mut play = Play::scenario(&scenario);
    cast_to_prompt(&mut play);

    for (entry, remaining, picked) in [(1, 2, &[][..]), (1, 1, &[Mana::Blue][..])] {
        let prompt = &play.decision().prompt;
        assert!(prompt.is(Purpose::ManaColor));
        assert!(prompt.buttons.is_empty());
        let ShapeBody::Catalog {
            mana: Some(mana), ..
        } = &prompt.body
        else {
            panic!("mana wheel missing from {prompt:?}");
        };
        assert_eq!(mana.remaining, Some(remaining));
        assert_eq!(mana.picked, picked);
        assert_eq!(mana.choices[usize::from(entry)], Mana::Blue);

        // A click outside the offered entries leaves the same decision open.
        if remaining == 2 {
            assert!(play.click(Click::Entry { index: 5 }).is_some());
        }
        assert!(play.click(Click::Entry { index: entry }).is_none());
    }
    assert_eq!(play.view.players.you().mana.blue, 2);
    assert!(!play.decision().prompt.is(Purpose::ManaColor));
}

#[test]
fn imprint_starts_empty_and_its_source_offers_only_the_picked_cards_colors() {
    let scenario = Scenario::new("imprint one eligible card")
        .hand(P0, &[CHROME_MOX, MANAMORPHOSE, ISLAND])
        .library(P0, &[ISLAND]);
    let mut play = Play::scenario(&scenario);
    cast_to_prompt(&mut play);

    let prompt = &play.decision().prompt;
    assert_eq!(
        crate::common::english(&prompt.title),
        "Exile a nonartifact, nonland card?"
    );
    assert_eq!(
        prompt
            .buttons
            .iter()
            .map(|button| (english(&button.label), button.enabled))
            .collect::<Vec<_>>(),
        [("Submit 0".to_owned(), false), ("Decline".to_owned(), true)]
    );
    let source = play.named(CHROME_MOX, ZoneName::Battlefield, Side::YOU)[0];
    let chosen = play.named(MANAMORPHOSE, ZoneName::Hand, Side::YOU)[0];
    assert!(play.on(chosen).unwrap().contains("Submit 1"));
    assert!(play.press(ButtonId::Confirm).is_none());
    assert_eq!(play.object(chosen).exiled_with, Some(source));

    play.choose(|c| matches!(c, Candidate::Activate { slot, .. } if *slot == source));
    let prompt = &play.decision().prompt;
    assert!(prompt.is(Purpose::ManaColor));
    let ShapeBody::Catalog {
        mana: Some(mana), ..
    } = &prompt.body
    else {
        panic!("mana wheel missing from {prompt:?}");
    };
    assert_eq!(mana.choices, [Mana::Red, Mana::Green]);
    assert_eq!(mana.remaining, None);
    assert!(play.click(Click::Entry { index: 0 }).is_none());
    assert_eq!(play.view.players.you().mana.red, 1);
}

fn cast_to_prompt(play: &mut Play) {
    play.choose(|c| matches!(c, Candidate::Cast { .. }));
    while play.decision().kind == Kind::Priority {
        play.choose(|c| *c == Candidate::Pass);
    }
}
