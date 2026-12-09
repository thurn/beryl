//! Mana an effect offers to take as it resolves (`Effect::MayPay`), through a test device
//! shaped like Eldrazi Obligator's "you may pay {1}{C}. If you do, gain control of target
//! creature" (see CR 118.12, CR 118.3, CR 608.2g and CR 608.2b).
//!
//! Implements: none. Exercises the payment, its decline, a player who cannot pay and a
//! target that is gone.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{destroy, if_then, if_you_do, may_pay, sequence, target};
use vellum_card::{
    Ability, CardDef, Cost, Face, ManaCost, ObjectAbility, Players, Purpose, TargetSpec, Types,
};

use super::LAND;
use super::cast::Game;
use crate::facade::ids::Slot;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// "{0}: You may pay {1}. If you do, destroy target creature." and "{0}: Destroy target
/// creature."
static DEVICE: CardDef = CardDef {
    name: "Test Payment Device",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE)
                .target(&TargetSpec::creature())
                .effect(&sequence(&[
                    may_pay(Players::You, ManaCost::generic(1)),
                    if_then(if_you_do(), &destroy(target())),
                ])),
            Ability::activated(Cost::NONE)
                .target(&TargetSpec::creature())
                .effect(&destroy(target())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &DEVICE, &BEAR]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Payment Device"),
    (4, "Test Bear"),
];

struct Board {
    game: Game,
    device: Slot,
    bear: Slot,
    land: Option<Slot>,
}

/// The device on the starting player's battlefield, with a land of theirs if `land`, and
/// a bear on the other player's.
fn board(land: bool) -> Board {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let device = game.give(game.me, DEVICE.name, Zone::Battlefield);
    let land = land.then(|| game.give(game.me, LAND.name, Zone::Battlefield));
    let bear = game.give(game.them, BEAR.name, Zone::Battlefield);
    Board {
        game,
        device,
        bear,
        land,
    }
}

/// How many cards are in the other player's graveyard.
fn graveyard(b: &Board) -> u32 {
    b.game
        .s
        .zone(ZoneKey::Of(b.game.them, Zone::Graveyard))
        .count()
}

/// Activates the device's ability `index` at the bear, the only creature to target.
fn activate(b: &mut Board, index: u8) {
    b.game.pick(Opt::Activate {
        slot: b.device,
        ability: ObjectAbility::own(index),
    });
    assert!(!b.game.s.stack().is_empty());
}

/// The paying player is asked about the cost itself, and pays by tapping their land in the
/// middle of the resolution (CR 608.2g).
#[test]
fn a_payment_taps_a_land_as_it_resolves_and_the_effect_happens() {
    let mut b = board(true);
    activate(&mut b, 0);
    b.game.pass_both();
    let d = b.game.current();
    assert_eq!(d.kind, DecisionKind::YesNo);
    assert_eq!(d.player, b.game.me);
    assert_eq!(d.prompt.purpose, Purpose::MayPay);
    assert_eq!(d.prompt.cost, ManaCost::generic(1));
    b.game.pick(Opt::Yes);
    assert!(b.game.s.object(b.land.unwrap()).is_tapped());
    assert_eq!(graveyard(&b), 1);
}

#[test]
fn a_declined_payment_leaves_the_land_untapped_and_the_effect_undone() {
    let mut b = board(true);
    let bear = b.bear;
    activate(&mut b, 0);
    b.game.pass_both();
    b.game.pick(Opt::No);
    assert!(!b.game.s.object(b.land.unwrap()).is_tapped());
    assert_eq!(b.game.s.object(bear).zone(), Zone::Battlefield);
    assert!(b.game.s.stack().is_empty());
}

/// A player without the mana is not asked (CR 118.3), and the effect does not happen.
#[test]
fn a_player_who_cannot_pay_is_not_asked() {
    let mut b = board(false);
    let bear = b.bear;
    activate(&mut b, 0);
    b.game.pass_both();
    assert_eq!(b.game.current().kind, DecisionKind::Priority);
    assert!(b.game.s.stack().is_empty());
    assert_eq!(b.game.s.object(bear).zone(), Zone::Battlefield);
}

/// An ability whose only target is gone does not resolve (CR 608.2b), so nobody is asked to
/// pay.
#[test]
fn an_ability_whose_target_is_gone_asks_nothing() {
    let mut b = board(true);
    activate(&mut b, 0);
    activate(&mut b, 1);
    b.game.pass_both();
    assert_eq!(graveyard(&b), 1);
    b.game.pass_both();
    assert_eq!(b.game.current().kind, DecisionKind::Priority);
    assert!(b.game.s.stack().is_empty());
    assert!(!b.game.s.object(b.land.unwrap()).is_tapped());
}
