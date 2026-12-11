//! What a view says of a permanent's state that its card does not: phased out, the cards
//! merged under it, and the card a copy really is. And what the table reads of its card: that
//! it has a mana ability.

use crate::common::fixtures::{
    COPY_MERGED_CREATURE, GEMRAZER_OVER_FACE_DOWN_CARD, GEMRAZER_UNDER_CREATURE, TEFERIS_PROTECTION,
};
use vellum_cards::names;
use vellum_engine::TurnStep;
use vellum_scenario::prelude::{ME, Resolve, advance_to};
use vellum_scenario::{P0, P1, Permanent, Scenario};
use vellum_session::protocol::{Facing, ObjectView, PlayerView, Side, ZoneName};

use crate::common;
use crate::play::Play;

/// The objects named `name` in `view`.
fn named<'a>(view: &'a PlayerView, name: &str) -> Vec<&'a ObjectView> {
    (view.objects.iter())
        .filter(|o| o.name.as_deref() == Some(name))
        .collect()
}

#[test]
fn both_seats_see_the_controllers_delirium_progress() {
    const CARD: &str = names::DRAGONS_RAGE_CHANNELER;
    const THREE: &[&str] = &[
        names::ISLAND,
        names::BRAINSTORM,
        names::COUNTERSPELL,
        names::PONDER,
    ];
    const FOUR: &[&str] = &[
        names::ISLAND,
        names::BRAINSTORM,
        names::PONDER,
        names::BLOODGHAST,
    ];
    const BELOW: Scenario = Scenario::new("three types in one graveyard")
        .battlefield(P0, &[CARD])
        .graveyard(P0, THREE)
        .graveyard(P1, &[names::BLOODGHAST]);
    const MET: Scenario = Scenario::new("four types in one graveyard")
        .battlefield(P0, &[CARD])
        .graveyard(P0, FOUR);
    for (scenario, count, power) in [(&BELOW, 3, 1), (&MET, 4, 3)] {
        let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, scenario).unwrap();
        vellum_engine::rederive(&mut state, &table).unwrap();
        for viewer in [P0, P1] {
            let view = vellum_session::protocol::player_view(
                &table,
                vellum_engine::Observation::new(&state, viewer),
                vellum_session::protocol::Moment::Playing,
                vellum_session::StopsSetting::SMART,
                &[],
            );
            let card = named(&view, CARD)[0];
            let [fact] = card.condition_progress.as_slice() else {
                panic!(
                    "one progress entry for the ability: {:?}",
                    card.condition_progress
                );
            };
            assert_eq!(fact.label, "Delirium");
            assert_eq!((fact.count, fact.of), (count, 4));
            assert_eq!(fact.items.len() as u32, count);
            assert_eq!(fact.items.iter().any(|kind| kind == "Creature"), count == 4);
            assert_eq!(card.pt.unwrap().power, power);
        }
    }
}

/// A condition that holds while a count stays low has no progress toward it: Quantum Riddler's
/// "one or fewer cards in hand" never reads as "Cards in your hand 3/1".
#[test]
fn a_condition_on_a_low_count_shows_no_progress() {
    const CARD: &str = names::QUANTUM_RIDDLER;
    const SCENARIO: Scenario = Scenario::new("three cards in hand")
        .battlefield(P0, &[CARD])
        .hand(P0, &[names::ISLAND, names::BRAINSTORM, names::PONDER]);
    let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, &SCENARIO).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();
    let view = vellum_session::protocol::player_view(
        &table,
        vellum_engine::Observation::new(&state, P0),
        vellum_session::protocol::Moment::Playing,
        vellum_session::StopsSetting::SMART,
        &[],
    );
    assert_eq!(named(&view, CARD)[0].condition_progress, []);
}

#[test]
fn the_other_face_is_sent_only_for_known_cards() {
    const JACE: &str = names::JACE_VRYNS_PRODIGY;
    const BACK: &str = names::JACE_TELEPATH_UNBOUND;
    const SCENARIO: Scenario = Scenario::new("both faces of a known card")
        .hand(P0, &[JACE])
        .permanents(P0, &[Permanent::new(JACE).transformed()]);
    let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, &SCENARIO).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();
    let [mine, theirs] = [P0, P1].map(|seat| {
        vellum_session::protocol::player_view(
            &table,
            vellum_engine::Observation::new(&state, seat),
            vellum_session::protocol::Moment::Thinking {
                resolving: None,
                decision: None,
            },
            vellum_session::StopsSetting::SMART,
            &[],
        )
    });

    let [front] = named(&mine, JACE)[..] else {
        panic!("one Jace in hand");
    };
    assert_eq!(front.zone, ZoneName::Hand);
    assert_eq!(front.other_face.as_deref(), Some(BACK));
    let hidden = theirs
        .objects
        .iter()
        .find(|object| object.slot == front.slot)
        .unwrap();
    assert!(hidden.name.is_none());
    assert!(hidden.other_face.is_none());
    for view in [&mine, &theirs] {
        let [back] = named(view, BACK)[..] else {
            panic!("one Jace on the battlefield");
        };
        assert_eq!(back.facing, Facing::Up);
        assert_eq!(back.other_face.as_deref(), Some(JACE));
    }
}

/// Both players see a transforming permanent change its face, even though it stays face up.
#[test]
fn transforming_a_permanent_emits_a_flip_for_both_seats() {
    const SCENARIO: Scenario = Scenario::new("a transforming permanent's flip")
        .at(2, P1, TurnStep::End)
        .battlefield(P0, &[names::DELVER_OF_SECRETS])
        .library(P0, &[names::LIGHTNING_BOLT, names::ISLAND])
        .actions(&[advance_to(3, TurnStep::Upkeep), Resolve, ME.yes()]);
    let scripts = common::scripts(&SCENARIO);
    for seat in 0..2 {
        assert!(
            scripts.iter().any(|views| {
                views[seat]
                    .lines()
                    .any(|line| line.contains("flip ") && line.contains("Insectile Aberration"))
            }),
            "seat {seat} did not see the transformation: {scripts:?}"
        );
    }
}

/// Gemrazer mutating under Blood Artist leaves Gemrazer's card in the merged zone, and both
/// seats' views send it as part of the permanent ([CR 731.2b]): "As an object merges with a
/// permanent, that object leaves its previous zone and becomes part of an object on the
/// battlefield".
///
/// [CR 731.2b]: https://yawgatog.com/resources/magic-rules/#R7312b
#[test]
fn a_merged_permanents_other_cards_are_sent_as_part_of_it() {
    let views = common::views(GEMRAZER_UNDER_CREATURE, |_, _, _| {});
    for view in views.last().expect("a view") {
        let [artist] = named(view, "Blood Artist")[..] else {
            panic!("one Blood Artist");
        };
        let [gemrazer] = named(view, "Gemrazer")[..] else {
            panic!("one Gemrazer");
        };
        assert_eq!(artist.zone, ZoneName::Battlefield);
        assert_eq!(gemrazer.zone, ZoneName::Merged);
        assert_eq!(gemrazer.part_of, Some(artist.slot));
        assert!(!view.battlefield.contains(&gemrazer.slot));
    }
}

/// Glasspool Mimic entering as a copy of Gemrazer's merged creature shows Gemrazer, and says
/// it is really Glasspool Mimic ([CR 707.2]). The merged creature itself, though a copy effect
/// gives it its values, says nothing: its cards are drawn under it.
///
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
#[test]
fn a_copy_says_what_card_it_really_is() {
    let views = common::views(COPY_MERGED_CREATURE, |_, _, _| {});
    let copied = |view: &PlayerView| {
        named(view, "Gemrazer")
            .into_iter()
            .filter(|o| o.zone == ZoneName::Battlefield)
            .filter_map(|o| o.really.clone())
            .collect::<Vec<_>>()
    };
    let seen = views
        .iter()
        .find(|seats| seats.iter().all(|v| !copied(v).is_empty()))
        .expect("a view with the copy on the battlefield");
    for view in seen {
        assert_eq!(copied(view), vec!["Glasspool Mimic".to_owned()]);
    }
}

#[test]
fn both_seats_see_the_subtype_and_flying_a_copy_gained() {
    use vellum_session::protocol::Keyword;

    const COPY: Scenario = Scenario::new("Mockingbird copies Mother of Runes")
        .battlefield(P0, &[names::ISLAND])
        .battlefield(P1, &[names::MOTHER_OF_RUNES])
        .hand(P0, &[names::MOCKINGBIRD])
        .actions(&[
            ME.casts(names::MOCKINGBIRD),
            Resolve,
            ME.picks_up_to(names::MOTHER_OF_RUNES),
        ]);
    let views = common::views(&COPY, |_, _, _| {});
    let after = views.last().expect("a view after the copy choice");
    for view in after {
        let copy = named(view, names::MOTHER_OF_RUNES)
            .into_iter()
            .find(|object| object.really.as_deref() == Some(names::MOCKINGBIRD))
            .expect("Mockingbird entered as a copy");
        assert_eq!(
            copy.type_line.as_deref(),
            Some("Creature — Human Cleric Bird")
        );
        assert!(copy.keywords.contains(&Keyword::Flying));
    }
}

/// Gemrazer mutating over a creature Abhorrent Oculus manifested makes a face-up Gemrazer that
/// both seats see, while the card under it stays face down: its controller's view names it, and
/// the opponent's draws it face down with no name ([CR 731.2e]): "If a merged permanent contains face-up
/// and face-down components, the permanent's status is determined by its topmost component."
///
/// [CR 731.2e]: https://yawgatog.com/resources/magic-rules/#R7312e
#[test]
fn a_face_down_card_under_a_merged_permanent_stays_hidden() {
    let views = common::views(GEMRAZER_OVER_FACE_DOWN_CARD, |_, _, _| {});
    // The card drawn under the merged Gemrazer: its name and whether it is face down.
    let under = |view: &PlayerView| {
        let [gemrazer] = named(view, "Gemrazer")[..] else {
            panic!("one Gemrazer in {:?}", view.objects);
        };
        assert_eq!(gemrazer.zone, ZoneName::Battlefield);
        assert_eq!(gemrazer.facing, Facing::Up);
        let [card] = (view.objects.iter())
            .filter(|o| o.part_of == Some(gemrazer.slot))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one card under Gemrazer");
        };
        (card.name.clone(), card.facing)
    };
    let [mine, theirs] = views.last().expect("a view");
    assert_eq!(
        under(mine),
        (Some("Wetland Sambar".to_owned()), Facing::Up),
        "its controller knows the card under it"
    );
    assert_eq!(
        under(theirs),
        (None, Facing::Down),
        "the opponent never saw the card under it"
    );
}

/// Teferi's Protection phases out its controller's permanents ([CR 702.26b]): they stay on
/// the battlefield, marked phased out in both seats' views.
///
/// [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
#[test]
fn phased_out_permanents_stay_on_the_battlefield_marked() {
    let views = common::views(TEFERIS_PROTECTION, |_, _, _| {});
    let phased = |view: &PlayerView| {
        (view.objects.iter())
            .filter(|o| o.phased_out)
            .map(|o| (o.zone, o.controller))
            .collect::<Vec<_>>()
    };
    let [mine, theirs] = views
        .iter()
        .find(|seats| seats.iter().all(|v| !phased(v).is_empty()))
        .expect("a view with phased-out permanents");
    assert!(
        (phased(mine).iter())
            .all(|&(zone, side)| zone == ZoneName::Battlefield && side == Side::YOU)
    );
    assert!(
        (phased(theirs).iter())
            .all(|&(zone, side)| zone == ZoneName::Battlefield && side == Side::OPPONENT)
    );
}

/// A phased-out Saga has no layer results to read its subtypes from ([CR 702.26b]): "a
/// phased-out permanent is treated as though it does not exist". Building a view that holds one
/// once panicked with "derived characteristics of a permanent".
///
/// [CR 702.26b]: https://yawgatog.com/resources/magic-rules/#R70226b
#[test]
fn a_phased_out_saga_still_has_a_view() {
    const PHASED_SAGA: Scenario = Scenario::new("a Saga phased out by Teferi's Protection")
        .at(2, P0, TurnStep::PrecombatMain)
        .battlefield(
            P0,
            &[
                names::PLAINS,
                names::PLAINS,
                names::PLAINS,
                names::THE_ELDEST_REBORN,
            ],
        )
        .hand(P0, &[names::TEFERIS_PROTECTION])
        .library(P0, &[names::PLAINS; 3])
        .library(P1, &[names::PLAINS; 3])
        .actions(&[ME.casts(names::TEFERIS_PROTECTION), Resolve]);
    let views = common::views(&PHASED_SAGA, |_, _, _| {});
    assert!(
        views
            .iter()
            .flatten()
            .any(|v| named(v, names::THE_ELDEST_REBORN)
                .iter()
                .any(|o| o.phased_out))
    );
}

/// Mana Crypt and an Island have mana abilities ([CR 605.1a]): "An activated ability is a
/// mana ability if it meets all of the following criteria". Leonin Scimitar has none.
///
/// [CR 605.1a]: https://yawgatog.com/resources/magic-rules/#R6051a
#[test]
fn a_view_says_which_permanents_have_a_mana_ability() {
    const ARTIFACTS: Scenario = Scenario::new("artifacts")
        .at(3, P0, TurnStep::PrecombatMain)
        .permanents(
            P0,
            &[
                Permanent::new(names::MANA_CRYPT),
                Permanent::new(names::LEONIN_SCIMITAR),
            ],
        )
        .permanents(P1, &[Permanent::new(names::ISLAND)])
        .library(P0, &[names::PLAINS; 6])
        .library(P1, &[names::PLAINS; 6]);
    let play = Play::against(&ARTIFACTS, None);
    for (name, side, has) in [
        (names::MANA_CRYPT, Side::YOU, true),
        (names::LEONIN_SCIMITAR, Side::YOU, false),
        (names::ISLAND, Side::OPPONENT, true),
    ] {
        let [slot] = play.named(name, ZoneName::Battlefield, side)[..] else {
            panic!("one {name}");
        };
        assert_eq!(play.object(slot).mana_ability, has, "{name}");
    }
}

#[test]
fn both_seats_see_the_abilities_a_permanent_is_granted() {
    // The Tabernacle at Pendrell Vale gives every creature an upkeep trigger, which no
    // paragraph of the creature's printed text says. The battlefield is public, so each seat
    // is told it for either side's creature, and a permanent with nothing granted gets none.
    const GRANTING: Scenario = Scenario::new("the Tabernacle over each side's creature")
        .battlefield(
            P0,
            &[
                names::THE_TABERNACLE_AT_PENDRELL_VALE,
                names::HILL_GIANT,
                names::ISLAND,
            ],
        )
        .battlefield(P1, &[names::GRIZZLY_BEARS]);
    let (table, mut state) = vellum_scenario::position(&vellum_cards::CARDS, &GRANTING).unwrap();
    vellum_engine::rederive(&mut state, &table).unwrap();
    for viewer in [P0, P1] {
        let view = vellum_session::protocol::player_view(
            &table,
            vellum_engine::Observation::new(&state, viewer),
            vellum_session::protocol::Moment::Playing,
            vellum_session::StopsSetting::SMART,
            &[],
        );
        for creature in [names::HILL_GIANT, names::GRIZZLY_BEARS] {
            let [object] = named(&view, creature)[..] else {
                panic!("one {creature}");
            };
            assert_eq!(
                object.granted,
                ["At the beginning of your upkeep, destroy this permanent unless you pay {1}."],
                "{creature} seen by {viewer:?}"
            );
            assert_eq!(object.text, None, "nothing changed its text");
        }
        assert!(named(&view, names::ISLAND)[0].granted.is_empty());
    }
}
