//! Scenarios of more than two players, and of Commander games.

use vellum_engine::card::{CardDef, Face, ManaCost, Supertypes, Types};
use vellum_engine::{
    CardTable, DecisionKind, GameTable, Layout, Seat, State, TurnStep, Zone, ZoneKey,
};

use super::{ISLAND, L, LAND, count};
use crate::prelude::{Player, advance_to, wins};
use crate::{
    Action, Assertion, Failure, GameFormat, P0, P1, P2, P3, P4, P5, Pick, Scenario, Slots, run,
    to_json, with_layout,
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

/// A commander with a mana cost, for the tests of the commander tax.
static COSTLY: CardDef = CardDef {
    name: "Costly Commander",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        cost: ManaCost::generic(1),
        has_mana_cost: true,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &COMMANDER, &COSTLY]);

const C: &str = "Test Commander";
const COSTLY_C: &str = "Costly Commander";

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

/// A scenario names its own setup failure where the setup contradicts itself.
#[test]
fn a_commander_setup_refuses_what_it_cannot_mean() {
    const NONE: Scenario = Scenario::new("no commander")
        .format(GameFormat::Commander)
        .command_zone(P0, &[C]);
    const CONSTRUCTED: Scenario = Scenario::new("constructed").command_zone(P0, &[C]);
    const NOWHERE: Scenario = POD.command_zone(P0, &[]).commander(P0, C);
    let failure = run(&CARDS, &NONE).unwrap_err();
    assert!(failure.message.contains("P1 has no commander"));
    let failure = run(&CARDS, &CONSTRUCTED).unwrap_err();
    assert!(failure.message.contains("only a Commander setup"));
    let failure = run(&CARDS, &NOWHERE).unwrap_err();
    assert!(failure.message.contains("in no zone of the setup"));
}

/// A commander the setup puts in a graveyard starts there, still a commander, and no longer
/// in the command zone.
#[test]
fn a_commander_starts_in_a_graveyard() {
    const S: Scenario = POD
        .command_zone(P0, &[])
        .commander(P0, C)
        .graveyard(P0, &[C])
        .actions(&[
            count(P0, Zone::Graveyard, 1),
            Player(P0).has(Zone::Command, C, 0),
            Player(P1).has(Zone::Command, C, 1),
        ]);
    run(&CARDS, &S).unwrap();
    #[allow(
        clippy::needless_pass_by_value,
        clippy::unnecessary_wraps,
        reason = "the signature `with_layout` calls"
    )]
    fn check<L: Layout>(t: GameTable, s: State<L>, (): ()) -> Result<(), Failure> {
        let slot = s.zone(ZoneKey::Of(Seat::P0, Zone::Graveyard)).sole();
        let slot = slot.expect("the commander is in the graveyard");
        assert_eq!(s.name(&t, slot), C);
        assert!(s.is_commander(slot));
        assert!(!s.in_command_zone(slot));
        Ok(())
    }
    with_layout(&CARDS, &S, Slots::Dealt, (), check, check).unwrap();
}

/// A commander the setup puts on the battlefield, hand or exile is the same card.
#[test]
fn a_commander_starts_in_a_hand_or_on_the_battlefield() {
    const IN_HAND: Scenario = POD
        .command_zone(P0, &[])
        .commander(P0, C)
        .hand(P0, &[C])
        .actions(&[count(P0, Zone::Hand, 1), count(P0, Zone::Library, 2)]);
    const IN_PLAY: Scenario = POD
        .command_zone(P0, &[])
        .commander(P0, C)
        .battlefield(P0, &[C])
        .actions(&[Player(P0).controls(C, 1)]);
    run(&CARDS, &IN_HAND).unwrap();
    run(&CARDS, &IN_PLAY).unwrap();
}

const fn can_cast_commander(available: bool) -> Action {
    Action::Assert {
        assertion: Assertion::CastAvailable {
            player: P0,
            zone: Zone::Command,
            card: COSTLY_C,
            available,
        },
    }
}

/// [CR 903.8]: a commander costs {2} more for each time it was cast from the command zone.
/// A commander of cost {1} cast twice before costs {5}.
///
/// [CR 903.8]: https://yawgatog.com/resources/magic-rules/#R9038
#[test]
fn two_prior_casts_make_the_next_cast_cost_four_more() {
    const BASE: Scenario = Scenario::new("commander tax")
        .format(GameFormat::Commander)
        .at(3, P0, TurnStep::PrecombatMain)
        .command_zone(P0, &[COSTLY_C])
        .command_zone(P1, &[COSTLY_C]);
    const UNTAXED: Scenario = BASE
        .hand(P0, &[L])
        .battlefield(P0, &[L])
        .actions(&[can_cast_commander(true)]);
    const FOUR_LANDS: Scenario = BASE
        .commander_casts(P0, 2)
        .hand(P0, &[L])
        .battlefield(P0, &[L, L, L, L])
        .actions(&[can_cast_commander(false)]);
    const FIVE_LANDS: Scenario = BASE
        .commander_casts(P0, 2)
        .hand(P0, &[L])
        .battlefield(P0, &[L, L, L, L, L])
        .actions(&[can_cast_commander(true)]);
    run(&CARDS, &UNTAXED).unwrap();
    run(&CARDS, &FOUR_LANDS).unwrap();
    run(&CARDS, &FIVE_LANDS).unwrap();
}

/// [CR 704.6c]: 20 commander damage from before, and 2 more in combat, is a loss.
///
/// [CR 704.6c]: https://yawgatog.com/resources/magic-rules/#R7046c
#[test]
fn twenty_prior_commander_damage_plus_one_more_is_a_loss() {
    const BASE: Scenario = Scenario::new("commander damage")
        .format(GameFormat::Commander)
        .at(3, P0, TurnStep::PrecombatMain)
        .command_zone(P0, &[])
        .commander(P0, C)
        .battlefield(P0, &[C])
        .command_zone(P1, &[C]);
    const LOSS: Scenario = BASE.commander_damage(P1, P0, 20).actions(&[
        Action::assert(Assertion::CommanderDamage {
            victim: P1,
            commander: P0,
            damage: 20,
        }),
        advance_to(3, TurnStep::BeginningOfCombat),
        Player(P0).answers(DecisionKind::Priority, Pick::Pass),
        Player(P0).attacks_with(C),
        wins(Player(P0)),
    ]);
    const SURVIVES: Scenario = BASE.commander_damage(P1, P0, 18).actions(&[
        advance_to(3, TurnStep::BeginningOfCombat),
        Player(P0).answers(DecisionKind::Priority, Pick::Pass),
        Player(P0).attacks_with(C),
        advance_to(3, TurnStep::EndOfCombat),
        Action::assert(Assertion::CommanderDamage {
            victim: P1,
            commander: P0,
            damage: 20,
        }),
        Player(P1).life(38),
    ]);
    run(&CARDS, &LOSS).unwrap();
    run(&CARDS, &SURVIVES).unwrap();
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
