//! Scenarios of more than two players, and of Commander games.

use vellum_engine::card::{CardDef, Face, Supertypes, Types};
use vellum_engine::{CardTable, DecisionKind, GameTable, Layout, State, TurnStep, Zone, ZoneKey};

use super::{ISLAND, L, LAND, count};
use crate::prelude::{Player, advance_to};
use crate::{
    Failure, GameFormat, P0, P1, P2, P3, P4, P5, Scenario, Slots, run, to_json, with_layout,
};

static COMMANDER: CardDef = CardDef {
    name: "Test Commander",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &COMMANDER]);

const C: &str = "Test Commander";

/// A four-seat Commander game in the third turn, which the third seat takes. The third seat
/// holds a land, so that it has something to do at its priority.
const POD: Scenario = Scenario::new("commander pod")
    .seats(4)
    .format(GameFormat::Commander)
    .at(3, P2, TurnStep::PrecombatMain)
    .life(P1, 33)
    .command_zone(P0, &[C])
    .command_zone(P1, &[C])
    .command_zone(P2, &[C])
    .command_zone(P3, &[C])
    .hand(P2, &[L])
    .battlefield(P3, &[L, L])
    .library(P0, &[L, L])
    .library(P3, &[L, L, L]);

/// Each seat's life, the cards it starts with, and the turn order: the turn after the third
/// seat's is the fourth seat's, and the one after that wraps around to the first seat's.
#[test]
fn a_four_seat_commander_game_sets_up_and_passes_turns_in_seat_order() {
    const S: Scenario = POD.actions(&[
        Player(P0).life(40),
        Player(P1).life(33),
        Player(P2).life(40),
        Player(P3).life(40),
        count(P3, Zone::Battlefield, 2),
        count(P3, Zone::Library, 3),
        count(P2, Zone::Library, 1),
        advance_to(4, TurnStep::PrecombatMain),
        Player(P3).deciding(DecisionKind::Priority, 2),
        count(P3, Zone::Hand, 1),
        count(P3, Zone::Library, 2),
        advance_to(5, TurnStep::PrecombatMain),
        Player(P0).deciding(DecisionKind::Priority, 2),
        count(P0, Zone::Hand, 1),
    ]);
    run(&CARDS, &S).unwrap();
}

/// The commander leads each deck from outside it: the table names it as the seat's
/// commander, and no library or hand holds it.
#[test]
fn a_commander_setup_leads_each_deck_with_its_command_zone_card() {
    #[allow(
        clippy::needless_pass_by_value,
        clippy::unnecessary_wraps,
        reason = "the signature `with_layout` calls"
    )]
    fn check<L: Layout>(t: GameTable, s: State<L>, (): ()) -> Result<(), Failure> {
        assert_eq!(t.seats(), 4);
        let commander = t.index_named::<L::Card>(C).unwrap();
        for seat in s.seated().in_seat_order() {
            assert_eq!(
                t.commander::<L::Card>(seat).collect::<Vec<_>>(),
                [commander]
            );
            for zone in [Zone::Library, Zone::Hand, Zone::Battlefield] {
                assert!(
                    s.zone(ZoneKey::Of(seat, zone))
                        .all(|slot| s.name(&t, slot) != C)
                );
            }
        }
        Ok(())
    }
    with_layout(&CARDS, &POD, Slots::Dealt, (), check, check).unwrap();
}

/// The oracles' dump names the format and has an entry, with its commander and command
/// zone, for each of the four seats.
#[test]
fn a_commander_scenario_dumps_its_format_seats_and_command_zones() {
    const S: Scenario = POD.actions(&[Player(P1).life(33)]);
    let json: serde_json::Value =
        serde_json::from_str(&to_json(&CARDS, &[("Test Commander", &[S])])).unwrap();
    let setup = &json[0]["setup"];
    assert_eq!(setup["format"], "Commander");
    let players = setup["players"].as_array().unwrap();
    assert_eq!(players.len(), 4);
    for player in players {
        assert_eq!(player["commander"], C);
        assert_eq!(player["command"], serde_json::json!([C]));
    }
    assert_eq!(players[1]["life"], 33);
    assert_eq!(json[0]["failure"], serde_json::Value::Null);
}

/// A scenario names its own setup failure where the engine cannot start from the position
/// it asks for.
#[test]
fn a_commander_setup_refuses_what_the_engine_cannot_place() {
    const ON_BATTLEFIELD: Scenario = POD
        .command_zone(P0, &[])
        .commander(P0, C)
        .battlefield(P0, &[C]);
    const NONE: Scenario = Scenario::new("no commander")
        .format(GameFormat::Commander)
        .command_zone(P0, &[C]);
    const CONSTRUCTED: Scenario = Scenario::new("constructed").command_zone(P0, &[C]);
    let failure = run(&CARDS, &ON_BATTLEFIELD).unwrap_err();
    assert!(
        failure
            .message
            .contains("must start alone in the command zone")
    );
    let failure = run(&CARDS, &NONE).unwrap_err();
    assert!(failure.message.contains("P1 has no commander"));
    let failure = run(&CARDS, &CONSTRUCTED).unwrap_err();
    assert!(failure.message.contains("only a Commander setup"));
}

/// A six-seat constructed game runs through the same path: the last seat's turn passes to
/// the first seat's.
#[test]
fn a_six_seat_game_passes_the_last_seats_turn_to_the_first() {
    const S: Scenario = Scenario::new("six seats")
        .seats(6)
        .at(2, P5, TurnStep::PrecombatMain)
        .life(P4, 9)
        .library(P0, &[L])
        .actions(&[
            Player(P4).life(9),
            Player(P5).life(20),
            advance_to(3, TurnStep::PrecombatMain),
            Player(P0).deciding(DecisionKind::Priority, 2),
            count(P0, Zone::Hand, 1),
        ]);
    run(&CARDS, &S).unwrap();
}
