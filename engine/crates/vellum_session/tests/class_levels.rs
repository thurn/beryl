//! What the views say of a Class's levels: the level bars of its text, from which the client
//! draws a disc for each level and a plate for each level's section, and the levels the
//! chooser that a click on the Class opens offers.

use vellum_cards::names::{ISLAND, STORMCHASERS_TALENT, WIZARD_CLASS};
use vellum_engine::{Observation, TurnStep};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_session::StopsSetting;
use vellum_session::prompt::{ButtonId, ShapeBody};
use vellum_session::protocol::{LevelBar, Moment, Side, ZoneName, player_view};

use crate::play::Play;

/// Both seats are told a Class's level bars on the battlefield, so the client needs no rules
/// text to tell how many levels it has or where each level's paragraphs begin. Both Classes
/// print a bar for level 2 as their first activated ability and one for level 3 as their
/// second. A Class in hand has no bars in its view: it has no level until it is a permanent.
#[test]
fn a_class_view_carries_its_level_bars() {
    const BARS: [LevelBar; 2] = [LevelBar { level: 2, nth: 0 }, LevelBar { level: 3, nth: 1 }];
    const TALENT: Scenario = Scenario::new("Stormchaser's Talent in play and in hand")
        .battlefield(P0, &[STORMCHASERS_TALENT])
        .hand(P0, &[STORMCHASERS_TALENT]);
    const WIZARD: Scenario = Scenario::new("Wizard Class in play and in hand")
        .battlefield(P0, &[WIZARD_CLASS])
        .hand(P0, &[WIZARD_CLASS]);
    for (class, scenario) in [(STORMCHASERS_TALENT, &TALENT), (WIZARD_CLASS, &WIZARD)] {
        let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, scenario).unwrap();
        vellum_engine::rederive(&mut state, &table).unwrap();
        for viewer in [P0, P1] {
            let view = player_view(
                &table,
                Observation::new(&state, viewer),
                Moment::Playing,
                StopsSetting::SMART,
                &[],
            );
            let seen = |zone: ZoneName| {
                (view.objects.iter())
                    .find(|o| o.zone == zone && o.name.as_deref() == Some(class))
                    .unwrap_or_else(|| panic!("{class} in {zone:?} as seat {viewer:?} sees it"))
            };
            let permanent = seen(ZoneName::Battlefield);
            assert_eq!(permanent.class_bars, BARS, "{class}");
            assert_eq!(permanent.class_level_count(), Some(3), "{class}");
            assert_eq!(permanent.class_level(), Some(1), "{class}");
            if viewer == P0 {
                assert!(seen(ZoneName::Hand).class_bars.is_empty(), "{class}");
            }
        }
    }
}

/// A click on a Class at level 1 offers both of its levels. Once it is level 2, level 2 is no
/// longer offered, so the click activates level 3, the only level left, without opening the
/// chooser (`3sEoP_s4DQE` 26:32).
#[test]
fn the_level_chooser_offers_only_levels_above_the_current_one() {
    const TALENT: Scenario = Scenario::new("a Class with mana for both levels")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(STORMCHASERS_TALENT),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
                Permanent::new(ISLAND),
            ],
        )
        .library(P0, &[ISLAND; 6])
        .library(P1, &[ISLAND; 6]);
    let mut play = Play::scenario(&TALENT);
    let class = play.named(STORMCHASERS_TALENT, ZoneName::Battlefield, Side::You)[0];
    let levels = |play: &Play| {
        let ShapeBody::Mode { displays, .. } = &play.decision().prompt.body else {
            panic!("the level chooser: {}", play.prompt());
        };
        displays
            .iter()
            .map(|display| (display.level, display.button))
            .collect::<Vec<_>>()
    };
    let opened = play.on(class).expect("the chooser opens");
    assert!(opened.starts_with("mode act"), "{opened}");
    let offered = levels(&play);
    assert_eq!(
        offered.iter().map(|&(level, _)| level).collect::<Vec<_>>(),
        [Some(2), Some(3)]
    );
    let level_2: ButtonId = offered[0].1;
    assert_eq!(play.press(level_2), None);
    while play.object(class).class_level() != Some(2) {
        play.press(ButtonId::PassOn);
    }
    let after = play.on(class);
    assert!(
        after
            .as_deref()
            .is_none_or(|prompt| !prompt.starts_with("mode act")),
        "the chooser opened again: {after:?}"
    );
}
