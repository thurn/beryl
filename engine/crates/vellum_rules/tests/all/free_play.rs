//! A permission to play cards from exile without paying their mana costs, as Mind's Desire and
//! Urza, Lord High Artificer give: a spell cast for free with X at zero, a land played from
//! exile with the turn's land play, and the permission's end with the turn.

use vellum_card::effect::build::{
    choose, exile, permit_cast, sequence, those, top_of_library, you,
};
use vellum_card::{
    Amount, CastTerms, Cost, CostPart, CounterKind, Duration, Effect, Objects, Prompt, Purpose,
};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::card::{Ability, CardDef, Face, ManaCost, Players, Types};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};

/// "Until end of turn, you may play those cards without paying their mana costs."
const PLAY_FREE: Effect = permit_cast(
    you(),
    those(),
    Duration::EndOfTurn,
    CastTerms::PLAIN.played().free(),
);

/// "Exile the top card of your library. Until end of turn, you may play that card without
/// paying its mana cost."
const DESIRE_ONE: Effect = sequence(&[exile(top_of_library(&Players::You, 1)), PLAY_FREE]);

/// The same for the top two cards: one permission for a set of cards.
const DESIRE_TWO: Effect = sequence(&[exile(top_of_library(&Players::You, 2)), PLAY_FREE]);

/// A sorcery of {W} that exiles the top card and lets its caster play it free this turn.
static DESIRE: CardDef = CardDef {
    name: "Test Desire",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&DESIRE_ONE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// The same for the top two cards.
static DOUBLE_DESIRE: CardDef = CardDef {
    name: "Test Double Desire",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&DESIRE_TWO)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// A creature of {5}{W}{W}, more than the test's one land pays for.
static GIANT: CardDef = CardDef {
    name: "Test Giant",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(5, [2, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(7),
        toughness: Some(7),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// A sorcery of {X}{W}: "Draw X cards."
static SURGE: CardDef = CardDef {
    name: "Test Surge",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost {
            x: 1,
            ..ManaCost::new(0, [1, 0, 0, 0, 0, 0])
        },
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::Draw {
            player: Players::You,
            count: Amount::X,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

const CHOOSE_VOID: Effect = sequence(&[
    choose(
        you(),
        Objects::All {
            zone: Zone::Exile,
            filter: Filter::All(&[
                Filter::Owned(&Players::EachOpponent),
                Filter::WithCounter(CounterKind::Void),
            ]),
        },
        Prompt::new(Purpose::Choose),
    ),
    PLAY_FREE,
]);

static EXILE_PLAYER: CardDef = CardDef {
    name: "Test Exile Player",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(2),
        abilities: &[
            Ability::activated(Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]))
                .effect(&CHOOSE_VOID),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &DESIRE,
    &DOUBLE_DESIRE,
    &GIANT,
    &SURGE,
    &EXILE_PLAYER,
    &super::replace::VOID,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Desire"),
    (2, "Test Double Desire"),
    (3, "Test Giant"),
    (3, "Test Surge"),
    (2, "Test Exile Player"),
    (2, "Test Void"),
];

/// A game in `me`'s precombat main phase in which they cast `desire` with their one land,
/// with the cards named in `top` on top of their library, the first named on top, and the
/// spell resolved: the cards named are in exile under its permission.
fn desired(desire: &CardDef, top: &[&str]) -> (Game, Vec<Slot>) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = g.give(g.me, desire.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let mut exiled: Vec<Slot> = top.iter().rev().map(|name| g.on_top(g.me, name)).collect();
    exiled.reverse();
    g.pick(cast(spell));
    g.pass_both();
    for &slot in &exiled {
        assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    }
    (g, exiled)
}

fn offers_land(g: &mut Game, slot: Slot) -> bool {
    index_of(&g.current(), Opt::PlayLand(slot)).is_some()
}

#[test]
fn a_permitted_card_is_cast_from_exile_without_paying_its_mana_cost() {
    let (mut g, exiled) = desired(&DESIRE, &[GIANT.name]);
    let giant = exiled[0];
    // The one land paid for the permission's spell, so nothing pays the giant's {5}{W}{W}.
    g.pick(cast(giant));
    assert_eq!(g.s.stack()[0].x, 0);
    g.pass_both();
    assert_eq!(g.s.object(giant).zone(), Zone::Battlefield);
}

#[test]
fn a_spell_cast_free_from_exile_has_x_zero() {
    let (mut g, exiled) = desired(&DESIRE, &[SURGE.name]);
    let surge = exiled[0];
    let hand =
        g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand))
            .count();
    // CR 107.3b: the only legal choice for X is 0, so no value is asked for.
    g.pick(cast(surge));
    assert_eq!(g.s.stack()[0].x, 0);
    g.pass_both();
    assert_eq!(g.s.object(surge).zone(), Zone::Graveyard);
    let after =
        g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand))
            .count();
    assert_eq!(after, hand, "X was zero, so the spell drew nothing");
}

#[test]
fn a_permitted_land_is_played_from_exile_with_the_land_play() {
    let (mut g, exiled) = desired(&DESIRE, &[LAND.name]);
    let land = exiled[0];
    assert_eq!(g.s.player(g.me).lands_played(), 0);
    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert_eq!(g.s.player(g.me).lands_played(), 1);
    assert_eq!(g.s.controller(land), g.me);
}

#[test]
fn a_permitted_land_is_played_only_at_land_timing() {
    let (mut g, exiled) = desired(&DESIRE, &[LAND.name]);
    let land = exiled[0];
    assert!(offers_land(&mut g, land));
    // Not in combat, nor with a land already played this turn.
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_land(&mut g, land));
    g.main(g.me);
    g.s.board().set_lands_played(g.me, 1);
    assert!(!offers_land(&mut g, land));
    // Nor by casting it: a land is only played (CR 305.9).
    g.s.board().set_lands_played(g.me, 0);
    assert!(!g.offers_cast(land));
    assert!(offers_land(&mut g, land));
}

#[test]
fn the_permission_ends_with_the_turn_and_the_card_stays_exiled() {
    let (mut g, exiled) = desired(&DESIRE, &[GIANT.name]);
    let giant = exiled[0];
    assert!(g.offers_cast(giant));
    let turn = g.s.turn().number();
    for _ in 0..60 {
        if g.s.turn().number() != turn {
            break;
        }
        g.decide();
        if g.s.turn().number() != turn {
            break;
        }
        g.choose(Choice(0));
    }
    assert_ne!(g.s.turn().number(), turn, "the test reached the next turn");
    assert_eq!(g.s.object(giant).zone(), Zone::Exile);
    assert!(g.s.cast_permissions().next().is_none());
    g.main(g.me);
    assert!(!g.offers_cast(giant));
}

#[test]
fn one_permission_lets_each_of_several_exiled_cards_be_played() {
    let (mut g, exiled) = desired(&DOUBLE_DESIRE, &[LAND.name, GIANT.name]);
    let (land, giant) = (exiled[0], exiled[1]);
    assert!(g.offers_cast(giant));
    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    g.pick(cast(giant));
    g.pass_both();
    assert_eq!(g.s.object(giant).zone(), Zone::Battlefield);
}

fn choose_exiled_card(card: Option<&str>) -> (Game, Option<Slot>) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, EXILE_PLAYER.name, Zone::Battlefield);
    let eligible = card.map(|name| {
        let card = g.give(g.them, name, Zone::Exile);
        let current = g.s.current(g.s.object_ref(card)).unwrap();
        g.s.add_counters(current, CounterKind::Void, 1, false)
            .unwrap();
        card
    });
    g.give(g.them, GIANT.name, Zone::Exile); // No void counter.
    let own = g.give(g.me, GIANT.name, Zone::Exile);
    let current = g.s.current(g.s.object_ref(own)).unwrap();
    g.s.add_counters(current, CounterKind::Void, 1, false)
        .unwrap();
    g.pick(Opt::Activate {
        slot,
        ability: vellum_card::ObjectAbility::own(0),
    });
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
    assert!(!g.offers_cast(own));
    (g, eligible)
}

#[test]
fn choosing_an_exiled_card_with_a_counter_and_no_candidates_does_nothing() {
    let (g, _) = choose_exiled_card(None);
    assert!(g.s.cast_permissions().next().is_none());
}

#[test]
fn choosing_an_opponents_exiled_card_with_a_counter_lets_it_be_played_free() {
    let (mut g, land) = choose_exiled_card(Some(LAND.name));
    let land = land.unwrap();
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_land(&mut g, land));
    g.main(g.me);
    g.pick(Opt::PlayLand(land));
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert_eq!(g.s.controller(land), g.me);

    let (mut g, surge) = choose_exiled_card(Some(SURGE.name));
    let surge = surge.unwrap();
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!g.offers_cast(surge));
    g.main(g.me);
    g.pick(cast(surge));
    assert_eq!(g.s.stack()[0].x, 0);
    g.pass_both();
    assert_eq!(g.s.object(surge).zone(), Zone::Graveyard);
}

#[test]
fn choosing_an_exiled_card_with_a_counter_renders_its_permission() {
    let text = vellum_card::render::render(&EXILE_PLAYER);
    assert!(text.contains("Choose an exiled card an opponent owns with a void counter on it. You may play it this turn without paying its mana cost."), "{text}");
}

#[test]
fn exile_counters_follow_a_spell_as_it_leaves_the_stack() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.give(g.me, super::replace::VOID.name, Zone::Battlefield);
    g.give(g.them, LAND.name, Zone::Battlefield);
    let spell = g.give(g.them, DESIRE.name, Zone::Hand);
    g.main(g.them);
    g.pick(cast(spell));
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Exile);
    assert_eq!(g.s.counters_of(spell, CounterKind::Void), 1);
}
