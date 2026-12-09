//! Annihilator (CR 702.86) with test-only cards: "Whenever this creature attacks, defending
//! player sacrifices N permanents", where the defending player is the one the creature
//! attacks or the controller of the planeswalker it attacks (CR 508.5).

use super::Game;
use crate::facade::card::{Ability, CardDef, Face, Purpose, Types};
use crate::facade::state::{AttackTarget, Zone};
use crate::facade::{CardTable, DecisionKind, Decklist, GameTable, Opt};
use vellum_kernel::format::Format;

/// A 4/4 with "Annihilator 2".
static ELDRAZI: CardDef = CardDef {
    name: "Eldrazi",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(4),
        toughness: Some(4),
        abilities: &[Ability::annihilator(2)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static BEAR: CardDef = CardDef {
    name: "Bear",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static WALKER: CardDef = CardDef {
    name: "Walker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::PLANESWALKER,
        loyalty: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&ELDRAZI, &BEAR, &WALKER, &crate::LAND]);

const DECK: &Decklist = &[
    (1, "Eldrazi"),
    (1, "Bear"),
    (1, "Walker"),
    (37, "Test Land"),
];

fn game() -> Game {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    Game::with_table(t, 3)
}

/// The Eldrazi attacks the planeswalker: the planeswalker's controller is the defending
/// player, who chooses two of three permanents. Sacrificing the planeswalker removes it from combat,
/// and the Eldrazi goes on attacking, attacking nothing (CR 506.4c), so it deals no damage.
#[test]
fn annihilator_on_a_planeswalker_attack_makes_its_controller_sacrifice() {
    let mut g = game();
    let (a, d) = (g.attacker, g.defender());
    let eldrazi = g.put(a, "Eldrazi");
    let walker = g.put(d, "Walker");
    let bear = g.put(d, "Bear");
    let land = g.put(d, "Test Land");
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(eldrazi));
    // With no other creature to declare, the declaration ends there, and with no legal
    // action neither player is given priority over the trigger.
    g.pick(DecisionKind::AttackTarget, Opt::Defender(Some(walker)));
    let pick = g.decide();
    assert_eq!(
        (
            pick.kind,
            pick.prompt.purpose,
            pick.prompt.most,
            pick.player
        ),
        (DecisionKind::ChooseObject, Purpose::Sacrifice, 2, d),
        "{pick:?}"
    );
    g.pick_object(DecisionKind::ChooseObject, walker);
    g.pick_object(DecisionKind::ChooseObject, bear);

    assert!(!g.on_battlefield(walker) && !g.on_battlefield(bear));
    assert!(g.on_battlefield(land));
    assert_eq!(
        g.s.object(eldrazi).attack_target(),
        Some(AttackTarget::Removed),
        "the Eldrazi is still attacking"
    );
    let life = g.life(d);
    g.finish_combat();
    assert_eq!(g.life(d), life);
}

/// Attacking the player, the player sacrifices: with two permanents, both, unasked.
#[test]
fn annihilator_on_a_player_attack_makes_that_player_sacrifice() {
    let mut g = game();
    let (a, d) = (g.attacker, g.defender());
    let eldrazi = g.put(a, "Eldrazi");
    let mine = g.put(a, "Bear");
    let bear = g.put(d, "Bear");
    let land = g.put(d, "Test Land");
    g.pass_to_combat();
    g.pick(DecisionKind::Attacker, Opt::attack(eldrazi));
    g.pick(DecisionKind::Attacker, Opt::Done);
    g.finish_combat();

    assert!(!g.on_battlefield(bear) && !g.on_battlefield(land));
    assert!(g.on_battlefield(mine) && g.on_battlefield(eldrazi));
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    assert_eq!(g.life(d), 16);
}
