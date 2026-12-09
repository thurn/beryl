//! Chosen activation costs through the same decisions used to cast spells.

use vellum_card::definition::card;
use vellum_card::effect::build::{gain_life, you};
use vellum_card::{
    Ability, Amount, CardDef, Cost, CostPart, Face, Filter, ManaColor, ObjectAbility, Objects,
    Players, Purpose, Supertypes, Types, mana,
};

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
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

const DISCOUNT: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Supertypes(Supertypes::LEGENDARY),
        Filter::Whose(&Players::You),
    ]),
});

const LEGENDARY_FACE: Face = Face {
    supertypes: Supertypes::LEGENDARY,
    types: Types::CREATURE,
    power: Some(2),
    toughness: Some(2),
    has_mana_cost: true,
    ..Face::EMPTY
};
static LEGEND: CardDef = card("Test Legendary Creature", &[LEGENDARY_FACE]);
static OTHER_LEGEND: CardDef = card("Other Test Legendary Creature", &[LEGENDARY_FACE]);

static DISCOUNTED: CardDef = card(
    "Test Discounted Activation",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::mana(mana("{1}{G}")))
                .costs_less_by(&DISCOUNT)
                .effect(&gain_life(you(), 1)),
            Ability::activated(Cost::of(mana("{1}{G}"), &[CostPart::DISCARD]))
                .costs_less_by(&DISCOUNT)
                .in_hand()
                .effect(&gain_life(you(), 1)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &OUTLET,
    &LAND,
    &ISLAND,
    &BEAR,
    &LEGEND,
    &OTHER_LEGEND,
    &DISCOUNTED,
]);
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

#[test]
fn dynamic_reduction_only_removes_generic_mana() {
    const DISCOUNT_DECK: &Decklist = &[
        (4, DISCOUNTED.name),
        (4, LEGEND.name),
        (4, OTHER_LEGEND.name),
        (28, ISLAND.name),
    ];
    for (zone, ability, legends) in [
        (Zone::Battlefield, 0, 0),
        (Zone::Battlefield, 0, 1),
        (Zone::Battlefield, 0, 2),
        (Zone::Hand, 1, 1),
    ] {
        let mut game = Game::with(&CARDS, DISCOUNT_DECK, Profile::EXACT);
        let source = game.give(game.me, DISCOUNTED.name, zone);
        let activation = Opt::Activate {
            slot: source,
            ability: ObjectAbility::own(ability),
        };
        game.give(game.them, LEGEND.name, Zone::Battlefield);
        for legend in [LEGEND.name, OTHER_LEGEND.name].into_iter().take(legends) {
            game.give(game.me, legend, Zone::Battlefield);
        }
        assert!(index_of(&game.current(), activation).is_none());

        let _ = game.s.add_mana(game.me, None, ManaColor::Green, 1).unwrap();
        if legends == 0 {
            assert!(index_of(&game.current(), activation).is_none());
            let _ = game.s.add_mana(game.me, None, ManaColor::Blue, 1).unwrap();
        }
        assert!(
            index_of(&game.current(), activation).is_some(),
            "{zone:?}, {legends} legends"
        );
        game.pick(activation);
        game.pass_both();
        if zone == Zone::Hand {
            assert_eq!(game.s.object(source).zone(), Zone::Graveyard);
        }
        assert_eq!(game.s.player(game.me).life(), 21);
    }
}
