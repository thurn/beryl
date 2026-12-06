//! Chosen activation costs through the same decisions used to cast spells.

use beryl_card::definition::card;
use beryl_card::effect::build::{gain_life, you};
use beryl_card::{Ability, CardDef, Cost, CostPart, Face, Filter, ObjectAbility, Purpose, Types};

use super::LAND;
use super::cast::{BEAR, Game, ISLAND, index_of, object_index};
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

static OUTLET: CardDef = card(
    "Test Card Outlet",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::part(&CostPart::discard(Filter::Any)))
                .effect(&gain_life(you(), 1)),
            Ability::activated(Cost::part(&CostPart::exile(
                3,
                Zone::Graveyard,
                Filter::Any,
            )))
            .effect(&gain_life(you(), 2)),
        ],
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&OUTLET, &LAND, &ISLAND, &BEAR]);
const DECK: &Decklist = &[
    (4, OUTLET.name),
    (14, LAND.name),
    (14, ISLAND.name),
    (8, BEAR.name),
];

fn game(ability: u8) -> (Game, Opt) {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = game.give(game.me, OUTLET.name, Zone::Battlefield);
    let activate = Opt::Activate {
        slot,
        ability: ObjectAbility::own(ability),
    };
    (game, activate)
}

#[test]
fn discard_activation_moves_only_the_chosen_card_from_the_players_hand() {
    let (mut game, activate) = game(0);
    let opponent_hand = game.give(game.them, BEAR.name, Zone::Hand);
    let own_graveyard = game.give(game.me, BEAR.name, Zone::Graveyard);
    assert!(index_of(&game.current(), activate).is_none());

    let keep = game.give(game.me, LAND.name, Zone::Hand);
    let discard = game.give(game.me, ISLAND.name, Zone::Hand);
    game.pick(activate);
    let picking = game.current();
    assert_eq!(picking.kind, DecisionKind::ChooseObject);
    assert_eq!(picking.prompt.purpose, Purpose::Discard);
    assert_eq!(picking.len(), 2);
    assert!(object_index(&picking, keep).is_some());
    assert!(object_index(&picking, discard).is_some());
    game.pick_object(discard);
    assert_eq!(game.s.object(discard).zone(), Zone::Graveyard);
    assert_eq!(game.s.object(keep).zone(), Zone::Hand);
    assert_eq!(game.s.object(opponent_hand).zone(), Zone::Hand);
    assert_eq!(game.s.object(own_graveyard).zone(), Zone::Graveyard);
    assert_eq!(game.s.player(game.me).life(), 20);
    game.pass_both();
    assert_eq!(game.s.player(game.me).life(), 21);
}

#[test]
fn graveyard_activation_exiles_three_distinct_cards_as_one_payment() {
    let (mut game, activate) = game(1);
    let opponent_graveyard = game.give(game.them, ISLAND.name, Zone::Graveyard);
    let own_hand = game.give(game.me, BEAR.name, Zone::Hand);
    let first = game.give(game.me, BEAR.name, Zone::Graveyard);
    let keep = game.give(game.me, LAND.name, Zone::Graveyard);
    assert!(index_of(&game.current(), activate).is_none());

    let third = game.give(game.me, ISLAND.name, Zone::Graveyard);
    let fourth = game.give(game.me, OUTLET.name, Zone::Graveyard);
    game.pick(activate);
    let picking = game.current();
    assert_eq!(picking.prompt.purpose, Purpose::ExileCost);
    assert_eq!(picking.prompt.most, 3);
    assert_eq!(picking.len(), 2);
    assert!(object_index(&picking, first).is_some());
    assert!(object_index(&picking, keep).is_some());
    game.pick_object(first);
    let picking = game.current();
    assert_eq!(picking.prompt.most, 2);
    assert!(object_index(&picking, first).is_none());
    assert_eq!(game.s.object(first).zone(), Zone::Graveyard);
    game.pick_object(third);

    for slot in [first, third, fourth] {
        assert_eq!(game.s.object(slot).zone(), Zone::Exile);
    }
    assert_eq!(game.s.object(keep).zone(), Zone::Graveyard);
    assert_eq!(game.s.object(opponent_graveyard).zone(), Zone::Graveyard);
    assert_eq!(game.s.object(own_hand).zone(), Zone::Hand);
    assert!(index_of(&game.current(), activate).is_none());
    assert_eq!(game.s.player(game.me).life(), 20);
    game.pass_both();
    assert_eq!(game.s.player(game.me).life(), 22);
}
