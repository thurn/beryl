//! Abilities that trigger when a player sacrifices a permanent ([`TriggerEvent::Sacrifices`]),
//! each shown with test cards. Such an ability looks back in time (CR 603.10a), so it triggers
//! for a permanent sacrificed together with its own source, reads the permanent as it last
//! existed, and still triggers when a replacement effect exiles the permanent instead.
//!
//! Most listeners gain their controller 10 life each time they trigger, so a life total shows
//! how many times they triggered.

use vellum_card::CounterKind;
use vellum_card::effect::build::{gain_life, you};

use super::LAND;
use super::cast::Game;
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, Cost, CostPart, Effect, Face, ManaColor, ManaSet, ObjectAbility, Players,
    Replacement, Subject, Trigger, TriggerEvent, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{EventKind, Reason};
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decklist, Opt, Payment, Profile};

const CREATURE: Filter = Filter::Types(Types::CREATURE);
const LANDS: Filter = Filter::Types(Types::LAND);
const GAIN: Effect = gain_life(you(), 10);

/// "Whenever you sacrifice a land, you gain 10 life." and "Sacrifice a land: You gain 1 life."
static LAND_EATER: CardDef = vellum_card::definition::card(
    "Test Land Eater",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            Ability::triggered(&const { Trigger::sacrifices(Players::You, Subject::A(LANDS)) })
                .effect(&GAIN),
            Ability::activated(Cost::part(&CostPart::sacrifice(LANDS)))
                .effect(&gain_life(you(), 1)),
        ],
        ..Face::EMPTY
    }],
);
/// "Whenever you sacrifice another creature, you gain 10 life."
static TAKER: CardDef = vellum_card::definition::card(
    "Test Taker",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::triggered(
            &const { Trigger::sacrifices(Players::You, Subject::Another(CREATURE)) },
        )
        .effect(&GAIN)],
        ..Face::EMPTY
    }],
);
/// "Whenever a player sacrifices a permanent, you gain 10 life."
static MAYHEM: CardDef = vellum_card::definition::card(
    "Test Mayhem",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::sacrifices(Players::EachPlayer, Subject::A(Filter::Any)) },
        )
        .effect(&GAIN)])],
);
/// "Whenever you sacrifice a creature with power 3 or greater, you gain 10 life."
static WEIGHER: CardDef = vellum_card::definition::card(
    "Test Weigher",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const {
                Trigger::sacrifices(
                    Players::You,
                    Subject::A(Filter::All(&[CREATURE, Filter::PowerAtLeast(3)])),
                )
            },
        )
        .effect(&GAIN)])],
);
/// "{T}, Sacrifice this land: Add {W}."
static FETCH: CardDef = vellum_card::definition::card(
    "Test Sac Land",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]),
            ManaSet::one(ManaColor::White),
        )],
        ..Face::EMPTY
    }],
);
/// "If a card would be put into a graveyard from anywhere, exile it instead."
static REST: CardDef = vellum_card::definition::card(
    "Test Rest",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Exile,
        ))])],
);
static BEAR: CardDef = vellum_card::definition::card(
    "Test Sac Bear",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &LAND_EATER,
    &TAKER,
    &MAYHEM,
    &WEIGHER,
    &FETCH,
    &REST,
    &BEAR,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (1, LAND_EATER.name),
    (2, TAKER.name),
    (1, MAYHEM.name),
    (1, WEIGHER.name),
    (2, FETCH.name),
    (1, REST.name),
    (6, BEAR.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn mine(g: &mut Game, name: &str) -> Slot {
    g.give(g.me, name, Zone::Battlefield)
}

fn theirs(g: &mut Game, name: &str) -> Slot {
    g.give(g.them, name, Zone::Battlefield)
}

fn life(g: &Game) -> i32 {
    g.s.player(g.me).life().into()
}

fn resolve(g: &mut Game) {
    loop {
        g.decide();
        if g.s.stack().is_empty() && g.s.triggers().is_empty() {
            return;
        }
        g.choose(Choice(0));
    }
}

/// Sacrifices the permanents in `slots` at once, as an effect does.
fn sacrifice(g: &mut Game, slots: &[Slot]) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let mut set = Bitboard::EMPTY;
    for &slot in slots {
        set.insert(slot);
    }
    let permanents = game.state.permanents_in(set);
    crate::facade::actions::sacrifice::sacrifice_all(&mut game, permanents).unwrap();
}

/// Moves the permanent in `slot` to its owner's graveyard for `reason`.
fn put_into_graveyard(g: &mut Game, slot: Slot, reason: Reason) {
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Graveyard,
        reason,
    )
    .unwrap();
}

#[test]
fn a_land_sacrificed_to_pay_a_cost_triggers() {
    let mut g = game();
    let eater = mine(&mut g, LAND_EATER.name);
    let land = mine(&mut g, LAND.name);
    g.pick(Opt::Activate {
        slot: eater,
        ability: ObjectAbility::own(1),
    });
    assert_eq!(g.s.object(land).zone(), Zone::Graveyard);
    resolve(&mut g);
    assert_eq!(life(&g), 20 + 1 + 10);
}

#[test]
fn a_land_sacrificed_by_an_effect_triggers_and_one_destroyed_does_not() {
    let mut g = game();
    mine(&mut g, LAND_EATER.name);
    let destroyed = mine(&mut g, LAND.name);
    put_into_graveyard(&mut g, destroyed, Reason::Destroy);
    assert!(
        g.s.triggers().is_empty(),
        "a land destroyed was not sacrificed"
    );
    let land = mine(&mut g, LAND.name);
    sacrifice(&mut g, &[land]);
    assert_eq!(g.s.triggers().len(), 1);
    let trigger = &g.s.triggers()[0];
    assert_eq!(trigger.info.player(), g.me, "the player who sacrificed it");
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn a_land_sacrificed_by_a_mana_ability_triggers() {
    let mut g = Game::with(
        &CARDS,
        DECK,
        Profile {
            payment: Payment::Manual,
            ..Profile::EXACT
        },
    );
    g.s.set_profile(crate::facade::Profile {
        full_control: Some(g.me),
        ..g.s.profile()
    });
    mine(&mut g, LAND_EATER.name);
    let fetch = mine(&mut g, FETCH.name);
    g.pick(Opt::Mana {
        slot: fetch,
        color: ManaColor::White,
    });
    assert_eq!(g.s.object(fetch).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(g.me).mana().amounts(), [1, 0, 0, 0, 0, 0]);
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn the_listener_sacrificed_together_with_a_land_still_triggers() {
    let mut g = game();
    let eater = mine(&mut g, LAND_EATER.name);
    let land = mine(&mut g, LAND.name);
    sacrifice(&mut g, &[eater, land]);
    assert_eq!(g.s.object(eater).zone(), Zone::Graveyard);
    assert_eq!(g.s.triggers().len(), 1, "it looks back in time");
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn a_sacrificed_permanent_exiled_instead_was_still_sacrificed() {
    let mut g = game();
    mine(&mut g, REST.name);
    mine(&mut g, LAND_EATER.name);
    let land = mine(&mut g, LAND.name);
    sacrifice(&mut g, &[land]);
    assert_eq!(g.s.object(land).zone(), Zone::Exile);
    assert_eq!(g.s.triggers().len(), 1);
}

#[test]
fn another_creature_excludes_the_listener_itself() {
    let mut g = game();
    let taker = mine(&mut g, TAKER.name);
    mine(&mut g, TAKER.name);
    let bear = mine(&mut g, BEAR.name);
    sacrifice(&mut g, &[bear]);
    assert_eq!(g.s.triggers().len(), 2, "each Taker sees the Bear");
    resolve(&mut g);
    sacrifice(&mut g, &[taker]);
    assert_eq!(
        g.s.triggers().len(),
        1,
        "the other Taker sees it, it does not see itself"
    );
    resolve(&mut g);
    assert_eq!(life(&g), 20 + 30);
}

#[test]
fn an_opponents_sacrifice_does_not_match_you_but_matches_a_player() {
    let mut g = game();
    mine(&mut g, LAND_EATER.name);
    mine(&mut g, MAYHEM.name);
    let land = theirs(&mut g, LAND.name);
    sacrifice(&mut g, &[land]);
    assert_eq!(g.s.triggers().len(), 1, "only the Mayhem's");
    assert_eq!(g.s.triggers()[0].info.player(), g.them);
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn the_sacrificed_creature_is_read_as_it_last_existed() {
    let mut g = game();
    mine(&mut g, WEIGHER.name);
    let plain = mine(&mut g, BEAR.name);
    let grown = mine(&mut g, BEAR.name);
    g.s.board()
        .set_counters(grown, CounterKind::PlusOne, 3)
        .unwrap();
    sacrifice(&mut g, &[plain, grown]);
    assert_eq!(
        g.s.triggers().len(),
        1,
        "only the creature that was 5/5 as it left"
    );
    assert_eq!(
        g.s.triggers()[0].info.object.map(|r| r.slot),
        Some(grown),
        "the trigger names the creature"
    );
    resolve(&mut g);
    assert_eq!(life(&g), 30);
}

#[test]
fn sacrifice_triggers_classify_as_sacrificed_and_decks_without_them_do_not_listen() {
    assert_eq!(
        vellum_kernel::listener::ClassifiedTrigger::classify(TriggerEvent::Sacrifices)
            .unwrap()
            .kind(),
        EventKind::Sacrificed
    );
    let deck: &Decklist = &[(30, LAND.name), (10, BEAR.name)];
    let g = Game::with(&CARDS, deck, Profile::EXACT);
    assert!(!g.t.listens_anywhere().hears(EventKind::Sacrificed));
}
