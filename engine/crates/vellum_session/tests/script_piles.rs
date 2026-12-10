//! The scripts of cards leaving and entering piles beyond a hand and the battlefield, and of
//! cards revealed: a hand-written expectation for each, from both seats, beside
//! `script_build.rs`'s.

use crate::common;
use crate::common::fixtures::{
    FACE_DOWN_CREATURE_LEAVES, JACE_MILLS_THEN_DRAWS, MAP_EXPLORES_LAND, MAP_EXPLORES_NONLAND,
    SNAPCASTER_MAGE, SPELLBINDER, STOCK_UP, SUBTLETY_EVOKED, SUBTLETY_HARD_CAST,
    TRINKET_MAGE_FINDS_MANA_CRYPT,
};

use common::{script, text, views};
use vellum_card::prelude::{Castings, FaceIx};
use vellum_cards::CARDS;
use vellum_cards::names::{
    COUNTERSPELL, ISLAND, OUST, OVERLORD_OF_THE_BALEMURK, PORTABLE_HOLE, QUANTUM_RIDDLER, SWAMP,
};
use vellum_engine::state::{Continuous, Duration, Permission};
use vellum_engine::{Observation, Seat, State, TurnStep, Zone, ZoneKey};
use vellum_protocol::protocol::{
    CardType, Counter, ObjectId, ObjectView, PlayerView, Side, StackItem, ZoneName,
};
use vellum_protocol::script::{Act, Table, Tally};
use vellum_scenario::prelude::{Action, P0, P1, Resolve, Scenario, advance_to};
use vellum_session::StopsSetting;
use vellum_session::protocol::{Moment, player_view};
use vellum_session::script::{Heard, Screen};

#[test]
fn warp_trigger_shows_its_reminder_words_to_both_players() {
    const SCENE: Scenario = Scenario::new("Warp and exile")
        .hand(P0, &[QUANTUM_RIDDLER])
        .battlefield(P0, &[ISLAND; 5])
        .library(P0, &[ISLAND; 8])
        .actions(&[
            Action::Cast {
                player: P0,
                card: QUANTUM_RIDDLER,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            Resolve,
            Resolve,
            advance_to(1, TurnStep::End),
            Resolve,
        ]);
    let recorded = views(&SCENE, |_, _, _| {});
    for seat in 0..2 {
        assert!(recorded.iter().any(|views| views[seat].stack.iter().any(|item| {
            matches!(item, StackItem::Ability { text: Some(text), .. }
                if text == "Exile this at the beginning of the next end step. You may cast it from exile on a later turn.")
        })));
    }
}

/// Milled cards are marked as mills from both seats. They share one beat for staggered
/// playback, and the draw that follows has a beat of its own.
#[test]
fn milled_cards_share_a_beat_before_the_draw() {
    let [first, second] = script(JACE_MILLS_THEN_DRAWS, 3);
    let lines = |drawn: &str, at: &str| {
        text(&[
            "fly #256 (Plains) library>graveyard mill <- a1".to_owned(),
            "& fly #258 (Plains) library>graveyard mill <- a1".to_owned(),
            format!("fly #2 {drawn}library>hand draw <- a1"),
            "-point source a1 > #0".to_owned(),
            format!("& -point hostile-target a1 > {at}"),
            "vanish a1 stack>gone resolve <- a1".to_owned(),
        ])
    };
    assert_eq!(first, lines("(Island) ", "opponent"));
    assert_eq!(second, lines("", "you"));
}

/// Both seats see the new creature type and stats on the step that takes off the last
/// time counter. Playback uses that record to move the card from one row to the other.
#[test]
fn the_last_time_counter_updates_the_creatures_row_and_stats() {
    const SCENE: Scenario = Scenario::new("The last time counter makes the enchantment a creature")
        .hand(P0, &[OVERLORD_OF_THE_BALEMURK])
        .battlefield(P0, &[SWAMP; 2])
        .library(P0, &[ISLAND; 10])
        .library(P1, &[ISLAND; 5])
        .actions(&[
            Action::Cast {
                player: P0,
                card: OVERLORD_OF_THE_BALEMURK,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            Resolve,
            Resolve,
            advance_to(1, TurnStep::End),
            Resolve,
            advance_to(3, TurnStep::End),
            Resolve,
            advance_to(5, TurnStep::End),
            Resolve,
            advance_to(7, TurnStep::End),
            Resolve,
            advance_to(9, TurnStep::End),
            Resolve,
        ]);
    let recorded = views(&SCENE, |_, _, _| {});
    for seat in 0..2 {
        let countdown: Vec<_> = recorded
            .iter()
            .filter_map(|views| views[seat].script.as_ref())
            .flat_map(|script| script.beats.iter().flatten())
            .filter_map(|step| match &step.act {
                Act::Count {
                    tally:
                        Tally::Counters {
                            counter: Counter::Time,
                            object,
                            ..
                        },
                } if object.name.as_deref() == Some(OVERLORD_OF_THE_BALEMURK) => Some(object),
                _ => None,
            })
            .collect();
        let (last, earlier) = countdown.split_last().expect("the time counter steps");
        assert!(
            earlier
                .iter()
                .any(|card| card.impending && card.pt.is_none())
        );
        assert!(!last.impending);
        assert!(!last.counters.iter().any(|c| c.kind == Counter::Time));
        assert!(last.types.contains(&CardType::Creature));
        assert_eq!(last.pt.map(|pt| (pt.power, pt.toughness)), Some((5, 5)));
    }
}

/// `fly` of a card cast from a graveyard: from its pile to the stack, as one cast from a hand.
#[test]
fn a_card_cast_with_flashback_flies_from_the_graveyard() {
    let [first, second] = script(SNAPCASTER_MAGE, 5);
    let cast = |who: &str| {
        let mut lines = vec![
            format!("fly #0 (Counterspell) graveyard>stack cast flashback at #257 <- {who}"),
            "& +point hostile-target #0 > #257".to_owned(),
            format!("tap #4 (Island) <- {who}"),
            format!("& tap #5 (Island) <- {who}"),
            "& streak #4 > #0 blue 1 <- #4".to_owned(),
            "& streak #5 > #0 blue 1 <- #5".to_owned(),
        ];
        if who == "opponent" {
            lines.push("dwell #0".to_owned());
        }
        lines.extend([
            "-point hostile-target #0 > #257".to_owned(),
            "vanish #257 (Timetwister) stack>graveyard counter <- #0".to_owned(),
            "& vanish #0 (Counterspell) stack>exile resolve <- #0".to_owned(),
        ]);
        text(&lines)
    };
    assert_eq!(first, cast("you"));
    assert_eq!(second, cast("opponent"));
}

/// A card its owner may cast from their graveyard is marked so in both players' views, from the
/// moment Snapcaster Mage's trigger gives it flashback until it is cast, so that each table
/// shows it in its owner's hand row only while they may cast it, as MTG Arena shows an
/// opponent's playable graveyard cards in that opponent's hand.
#[test]
fn a_card_with_flashback_is_marked_castable_in_both_views() {
    let views = views(SNAPCASTER_MAGE, |_, _, _| {});
    let marked = |seat: usize| -> Vec<bool> {
        views
            .iter()
            .map(|seats| {
                seats[seat].objects.iter().any(|object| {
                    object.castable_from_graveyard
                        && object.zone == ZoneName::Graveyard
                        && object.name.as_deref() == Some("Counterspell")
                })
            })
            .collect()
    };
    // The reset, Timetwister cast, Snapcaster Mage cast, Snapcaster and its trigger resolved,
    // Timetwister's controller passing, Counterspell cast with flashback, and what follows.
    let mut owner = [false; 9];
    owner[3..5].fill(true);
    assert_eq!(marked(0), owner);
    assert_eq!(marked(1), owner);
}

#[test]
fn spellbinders_card_is_marked_from_exile_until_it_is_cast() {
    let views = views(SPELLBINDER, |_, _, _| {});
    let mut seen_in_exile = false;
    for [other, owner] in &views {
        assert!(other.objects.iter().all(|o| !o.castable_from_exile));
        for object in &owner.objects {
            let expected =
                object.zone == ZoneName::Exile && object.name.as_deref() == Some(PORTABLE_HOLE);
            assert_eq!(object.castable_from_exile, expected, "{object:?}");
            seen_in_exile |= expected;
        }
    }
    assert!(seen_in_exile);
    assert!(views[10][1].objects.iter().any(|o| {
        o.zone == ZoneName::Stack
            && o.name.as_deref() == Some(PORTABLE_HOLE)
            && !o.castable_from_exile
    }));
}

#[test]
fn an_exile_permission_marks_only_known_spells_for_its_holder_and_expires() {
    let scenario = Scenario::new("One seat may cast another seat's exiled cards this turn")
        .at(1, Seat::P1, TurnStep::PrecombatMain)
        .exile(Seat::P1, &[PORTABLE_HOLE, OUST, ISLAND, COUNTERSPELL]);
    let (table, mut state) = vellum_scenario::position(&CARDS, &scenario).unwrap();
    let slot = |name| {
        state
            .zone(ZoneKey::Of(Seat::P1, Zone::Exile))
            .filter(|slot| state.definition_name(&table, slot) == name)
            .sole()
            .unwrap()
    };
    let (known, hidden, land) = (slot(PORTABLE_HOLE), slot(OUST), slot(ISLAND));
    state.forget(Seat::P0, hidden);
    let terms = Permission {
        increase: 2,
        ..Permission::new(Seat::P0)
    };
    let source = state.card_behind(known).unwrap();
    for slot in [known, hidden, land] {
        state
            .start_effect(
                source,
                Continuous::Cast(state.object_ref(slot), terms),
                Duration::EndOfTurn,
            )
            .unwrap();
    }
    let view = |state: &State, seat| {
        player_view(
            &table,
            Observation::new(state, seat),
            Moment::Playing,
            StopsSetting::SMART,
            &[],
        )
    };
    let active = view(&state, Seat::P0);
    assert_eq!(active.turn.active, Side::OPPONENT);
    let known = ObjectId::of(known);
    let hidden = ObjectId::of(hidden);
    let marked = |view: &PlayerView| {
        view.objects
            .iter()
            .filter(|o| o.castable_from_exile)
            .map(|o| o.slot)
            .collect::<Vec<_>>()
    };
    let permission = |v: &PlayerView| {
        v.objects
            .iter()
            .find(|o| o.slot == known)
            .unwrap()
            .exile_permission
    };
    let eot = Some(vellum_session::protocol::CastDuration::EndOfTurn);
    assert_eq!(marked(&active), [known]);
    assert_eq!(permission(&active), eot);
    assert!(
        active
            .objects
            .iter()
            .any(|o| o.slot == hidden && o.name.is_none())
    );
    let opponent = view(&state, Seat::P1);
    assert!(marked(&opponent).is_empty());
    assert_eq!(permission(&opponent), eot);

    let mut screen = Screen::default();
    let heard = Heard::default();
    screen.script(&active, &heard);
    state.expire(Duration::EndOfTurn);
    let expired = view(&state, Seat::P0);
    assert!(marked(&expired).is_empty());
    let script = screen.script(&expired, &heard);
    assert!(script.reset.is_none());
    assert!(script.beats.iter().flatten().any(|step| matches!(
        &step.act,
        Act::Fly {
            from: ZoneName::Exile,
            object,
            ..
        } if object.slot == known && !object.castable_from_exile
    )));
    let mut shown = Table::of(&active);
    for step in script.beats.iter().flatten() {
        shown.apply(&step.act).unwrap();
    }
    let card = &shown.objects[&known];
    assert_eq!(card.zone, ZoneName::Exile);
    assert!(!card.castable_from_exile);
    assert_eq!(card.exile_permission, None);

    let old_record = serde_json::to_value(card).unwrap();
    assert!(old_record.get("castableFromExile").is_none());
    assert!(
        !serde_json::from_value::<ObjectView>(old_record)
            .unwrap()
            .castable_from_exile
    );
}

#[test]
fn a_later_turn_cast_permission_marks_only_its_holder_and_opens_next_turn() {
    let scenario = Scenario::new("An exiled spell can be cast on later turns")
        .at(1, Seat::P0, TurnStep::End)
        .exile(Seat::P0, &[PORTABLE_HOLE]);
    let (table, mut state) = vellum_scenario::position(&CARDS, &scenario).unwrap();
    let slot = state
        .zone(ZoneKey::Of(Seat::P0, Zone::Exile))
        .sole()
        .unwrap();
    let source = state.card_behind(slot).unwrap();
    let terms = Permission {
        unavailable_on_turn: Some(state.turn().number()),
        ..Permission::new(Seat::P0)
    };
    state
        .start_effect(
            source,
            Continuous::Cast(state.object_ref(slot), terms),
            Duration::Indefinite,
        )
        .unwrap();
    let marks = |state: &State, seat| {
        let view = player_view(
            &table,
            Observation::new(state, seat),
            Moment::Playing,
            StopsSetting::SMART,
            &[],
        );
        let card = view
            .objects
            .iter()
            .find(|o| o.slot == ObjectId::of(slot))
            .unwrap();
        (card.castable_from_exile, card.castable_from_exile_later)
    };
    assert_eq!(marks(&state, Seat::P0), (false, true));
    assert_eq!(marks(&state, Seat::P1), (false, false));
    state.begin_turn().unwrap();
    assert_eq!(marks(&state, Seat::P0), (true, false));
    assert_eq!(marks(&state, Seat::P1), (false, false));
}

/// `fly` of a card cast from exile: from the pile Elite Spellbinder put it in to the stack.
#[test]
fn a_card_cast_from_exile_flies_to_the_stack() {
    let [first, second] = script(SPELLBINDER, 10);
    let cast = |who: &str| {
        let mut lines = vec![format!(
            "fly #260 (Portable Hole) exile>stack cast <- {who}"
        )];
        // The three lands tap together, and then each sends its mana, which is its own
        // ability's doing.
        let lands = [257, 259, 261];
        for (i, land) in lands.into_iter().enumerate() {
            let and = if i == 0 { "" } else { "& " };
            lines.push(format!("{and}tap #{land} (Plains) <- {who}"));
        }
        for land in lands {
            lines.push(format!("& streak #{land} > #260 white 1 <- #{land}"));
        }
        text(&lines)
    };
    assert_eq!(first, cast("opponent"));
    assert_eq!(second, cast("you"));
}

/// `showcase` of a card found by a search: it is held up where it lies, in the library, for
/// the opponent only, and then goes to the hand. The searcher already knows the card, so
/// their seat gets only its flight to the hand.
#[test]
fn a_card_found_and_revealed_is_held_up_before_it_goes_to_the_hand() {
    let [first, second] = script(TRINKET_MAGE_FINDS_MANA_CRYPT, 6);
    let found = ["fly #5 (Mana Crypt) library>hand effect <- a1"];
    let held = ["showcase #5 (Mana Crypt) <- a1"];
    let own = [
        "set you library 5 <- a1",
        "-point source a1 > #4",
        "vanish a1 stack>gone resolve <- a1",
        // The searcher forgets the cards the shuffle hid again.
        "flip #2",
        "& flip #3",
        "& flip #7",
        "& flip #8",
        "& flip #9",
    ];
    let theirs = [
        "set opponent library 5 <- a1",
        "-point source a1 > #4",
        "vanish a1 stack>gone resolve <- a1",
    ];
    assert_eq!(first, text(&[&found[..], &own[..]].concat()));
    let look = ["-lift opponent library all"];
    assert_eq!(
        second,
        text(&[&look[..], &held[..], &found[..], &theirs[..]].concat())
    );
}

/// `showcase` of an explore's card: revealed on top of the library, it is held up for the
/// opponent only, before the land goes to the hand, and where a nonland stays on top it is
/// held up all the same.
#[test]
fn an_explored_card_is_held_up_whether_it_leaves_the_library_or_stays() {
    let [theirs, own] = script(MAP_EXPLORES_LAND, 6);
    let held = "showcase #261 (Plains) <- a1\nfly #261 (Plains) library>hand effect <- a1\n";
    assert!(theirs.contains(held), "{theirs}");
    assert!(!own.contains("showcase"), "{own}");
    let rest = [
        "count #257 (Geist of the Moors) plusOne 1 <- a1",
        "-point friendly-target a1 > #257",
        "vanish a1 stack>gone resolve <- a1",
    ];
    let held = text(&[&["showcase #261 (Oust) <- a1"][..], &rest[..]].concat());
    assert_eq!(script(MAP_EXPLORES_NONLAND, 4), [held, text(&rest)]);
}

/// `showcase` of a face-down permanent that leaves for a zone that shows no face: it is held
/// up as it goes, in the beat that takes it.
#[test]
fn a_face_down_permanent_put_into_a_library_is_held_up_as_it_goes() {
    let [first, second] = script(FACE_DOWN_CREATURE_LEAVES, 7);
    let lines = |gains: &str| {
        text(&[
            "-point hostile-target #256 > #0".to_owned(),
            "appear #0 (Wetland Sambar) battlefield>library bottom effect <- #256".to_owned(),
            "& showcase #0 (Wetland Sambar) <- #256".to_owned(),
            format!("count {gains} life 23 <- #256"),
            "vanish #256 (Oust) stack>graveyard resolve <- #256".to_owned(),
        ])
    };
    assert_eq!(first, lines("you"));
    assert_eq!(second, lines("opponent"));
}

/// No `showcase` of a card that only changes zone, however public the zone it goes to: a
/// milled card's flight shows it.
#[test]
fn a_card_that_is_not_revealed_is_not_held_up() {
    for milled in script(JACE_MILLS_THEN_DRAWS, 3) {
        assert!(!milled.contains("showcase"), "{milled}");
    }
}

/// `announce` of a top-or-bottom choice: when the opponent puts their spell on the top or the
/// bottom of their library, a pill names the end they chose as the card goes there. The seat
/// that chose sees no pill.
#[test]
fn the_opponents_choice_of_top_or_bottom_is_announced() {
    let cases = [
        (
            SUBTLETY_HARD_CAST,
            7,
            "#261 (Geist of the Moors)",
            "top",
            &[
                "-point source a1 > #0",
                "vanish a1 stack>gone resolve <- a1",
            ][..],
        ),
        (
            SUBTLETY_EVOKED,
            10,
            "#258 (Teferi, Time Raveler)",
            "bottom",
            &["vanish a1 stack>gone resolve <- a1"][..],
        ),
    ];
    for (scenario, n, spell, end, after) in cases {
        let name = scenario.name;
        let [first, second] = script(scenario, n);
        let lines = |told: bool| {
            let mut lines = vec![
                format!("-point hostile-target a1 > {}", &spell[..4]),
                format!("vanish {spell} stack>library {end} effect <- a1"),
            ];
            if told {
                lines.push(format!("& announce end opponent {end} <- a1"));
            }
            lines.extend(after.iter().map(|&line| line.to_owned()));
            text(&lines)
        };
        assert_eq!(first, lines(true), "{name}");
        assert_eq!(second, lines(false), "{name}");
    }
}

/// `fly` of the cards a look takes, seen by the opponent: Stock Up takes two of the top five
/// to the hand and puts the other three on the bottom one choice at a time. As in Arena
/// (`3sEoP_s4DQE 46:04.0`, `0VsYGs88NXA 1:13:06.3`), the opponent's library lies as it was
/// while they choose: nothing is lifted, the two cards taken fly from the library to the
/// hand once each, and the three left never visibly move.
#[test]
fn a_look_that_is_not_a_scry_lifts_nothing_and_its_cards_leave_once() {
    let theirs: String = common::scripts(STOCK_UP)
        .into_iter()
        .map(|[_, theirs]| theirs)
        .collect();
    assert!(!theirs.contains("lift "), "{theirs}");
    let taken: Vec<&str> = theirs
        .lines()
        .filter(|l| l.contains("library>hand effect"))
        .collect();
    assert_eq!(
        taken,
        [
            "fly #9 library>hand effect <- #4",
            "& fly #3 library>hand effect <- #4"
        ],
        "{theirs}"
    );
}

#[test]
fn an_intermediate_zone_move_keeps_the_cards_printing() {
    use vellum_protocol::card_records::PrintingIx;
    use vellum_protocol::protocol::{GameEvent, PlayerState, Why};

    let slot = ObjectId(1);
    let mut card = ObjectView::card(slot, "Dandân", ZoneName::Hand, Side::YOU, Side::YOU);
    card.printing = Some(PrintingIx(1));
    let mut before = PlayerView::neutral(PlayerState::neutral(20), PlayerState::neutral(20));
    before.objects.push(card.clone());

    let mut after = PlayerView::neutral(PlayerState::neutral(20), PlayerState::neutral(20));
    after.players.you_mut().graveyard.push(slot);
    after.objects.push(ObjectView {
        zone: ZoneName::Graveyard,
        ..card
    });
    after.events = vec![
        GameEvent::ZoneChange {
            slot,
            from: ZoneName::Hand,
            to: ZoneName::Battlefield,
            reason: Why::Effect,
            library_top: None,
            count: 1,
        },
        GameEvent::ZoneChange {
            slot,
            from: ZoneName::Battlefield,
            to: ZoneName::Graveyard,
            reason: Why::Sacrifice,
            library_top: None,
            count: 1,
        },
    ];

    let mut screen = Screen::default();
    screen.script(&before, &Heard::default());
    let script = screen.script(&after, &Heard::default());
    let arrived_on_battlefield = script
        .beats
        .iter()
        .flatten()
        .find_map(|step| match &step.act {
            Act::Fly { object, .. }
                if object.slot == slot && object.zone == ZoneName::Battlefield =>
            {
                Some(object)
            }
            _ => None,
        })
        .expect("intermediate battlefield step");
    assert_eq!(arrived_on_battlefield.printing, Some(PrintingIx(1)));
}

/// Simultaneous hidden-choice arrivals from Show and Tell enter in one beat with the second
/// flight starting alongside the first (`with: true`), and only the opponent's card joins
/// Revealed Cards (`showcase`) once its flight lands.
#[test]
fn simultaneous_hidden_picks_enter_in_one_beat_and_showcase_the_opponents_card() {
    use crate::common::fixtures::SHOW_AND_TELL;
    use vellum_session::protocol::Why;

    let views = common::views(SHOW_AND_TELL, |_, _, _| {});
    for (seat, expected_shown) in [(0, "Wetland Sambar"), (1, "Griselbrand")] {
        let script = views
            .iter()
            .filter_map(|pair| pair[seat].script.as_ref())
            .find(|script| {
                script.beats.iter().flatten().any(|step| {
                    matches!(
                        &step.act,
                        Act::Fly {
                            from: ZoneName::Hand,
                            why: Why::HiddenPick,
                            object,
                            ..
                        } if object.zone == ZoneName::Battlefield
                    )
                })
            })
            .expect("a script with Show and Tell's hidden-pick arrivals");
        let mut step_index = 0;
        let mut arrival_beat = None;
        for beat in &script.beats {
            let start = step_index;
            step_index += beat.len();
            if beat.iter().any(|step| {
                matches!(
                    &step.act,
                    Act::Fly {
                        from: ZoneName::Hand,
                        why: Why::HiddenPick,
                        ..
                    }
                )
            }) {
                arrival_beat = Some((beat, &script.timing[start..step_index]));
                break;
            }
        }
        let (beat, timings) = arrival_beat.expect("hidden-pick arrival beat");
        let flights: Vec<(usize, &ObjectView)> = beat
            .iter()
            .enumerate()
            .filter_map(|(i, step)| match &step.act {
                Act::Fly {
                    from: ZoneName::Hand,
                    why: Why::HiddenPick,
                    object,
                    ..
                } if object.zone == ZoneName::Battlefield => Some((i, object)),
                _ => None,
            })
            .collect();
        assert_eq!(
            flights.len(),
            2,
            "both chosen cards arrive in one beat: {beat:?}"
        );
        assert!(
            !timings[flights[0].0].with && timings[flights[1].0].with,
            "second hidden-pick arrival starts with the first: {timings:?}"
        );
        let showcases: Vec<(usize, &ObjectView)> = beat
            .iter()
            .enumerate()
            .filter_map(|(i, step)| match &step.act {
                Act::Showcase { object } => Some((i, object)),
                _ => None,
            })
            .collect();
        assert_eq!(
            showcases.len(),
            1,
            "only the opponent's card is showcased: {beat:?}"
        );
        let (showcase_i, shown) = showcases[0];
        assert_eq!(shown.name.as_deref(), Some(expected_shown));
        assert_eq!(shown.owner, Side::OPPONENT);
        assert_eq!(
            timings[showcase_i].after,
            vec![vellum_session::script::Subject::Object { slot: shown.slot }],
            "showcase waits for the opponent's card to land: {:?}",
            timings[showcase_i]
        );
    }
}

/// Cabal Therapy reveals the target's hand to the caster (showcasing cards that stay in hand
/// while discarded cards fly to the graveyard), and does not showcase the target's own hand
/// back to them.
#[test]
fn cabal_therapy_reveals_targets_hand_to_caster_and_discards_named_cards() {
    use vellum_cards::names::{CABAL_THERAPY, PLAINS};
    use vellum_scenario::prelude::{ME, THEM};

    const THERAPY_REVEAL: Scenario = Scenario::new("therapy reveal")
        .at(3, P0, TurnStep::PrecombatMain)
        .hand(P0, &[CABAL_THERAPY])
        .hand(P1, &[COUNTERSPELL, PORTABLE_HOLE])
        .battlefield(P0, &[SWAMP])
        .library(P0, &[PLAINS; 6])
        .library(P1, &[PLAINS; 6])
        .actions(&[
            ME.casts(CABAL_THERAPY),
            ME.targets_player(THEM),
            Resolve,
            ME.names(COUNTERSPELL),
        ]);

    let [caster, target] = script(&THERAPY_REVEAL, 4);
    assert!(
        caster.contains("showcase #257 (Portable Hole)"),
        "caster should see un-discarded revealed card in Revealed Cards:\n{caster}"
    );
    assert!(
        caster.contains("(Counterspell) hand>graveyard discard"),
        "caster should see named card discarded:\n{caster}"
    );
    assert!(
        !target.contains("showcase"),
        "target already sees their own hand:\n{target}"
    );
    assert!(
        target.contains("(Counterspell) hand>graveyard discard"),
        "target should see named card discarded:\n{target}"
    );
}
