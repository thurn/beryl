//! Retrace printed on a card, and the retrace an effect grants during its controller's turn,
//! with test-only cards.

use vellum_card::effect::build::{gain_life, you};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, Condition, Face, FaceIx, LayerSpec, ManaCost,
    Modification, Objects, Players, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::{CardTable, Decklist, Opt, Profile};

/// "You gain 2 life. Retrace."
static RETRACE_INSTANT: CardDef = vellum_card::card(
    "Test Retrace Instant",
    &[Face {
        types: Types::INSTANT,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        casting: &[CastingOption::Retrace],
        abilities: &[Ability::spell().effect(&gain_life(you(), 2))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static BEAR: CardDef = vellum_card::card(
    "Test Retrace Bear",
    &[Face {
        types: Types::CREATURE,
        cost: ManaCost::generic(2),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A land with no ability, to be discarded or to sit in a graveyard.
static WASTE: CardDef = vellum_card::card("Test Retrace Waste", &[Face::EMPTY.types(Types::LAND)]);

/// Six's "During your turn, nonland permanent cards in your graveyard have retrace."
static GRANT: LayerSpec = LayerSpec {
    affected: Objects::Everywhere(Filter::All(&[
        Filter::Owned(&Players::You),
        Filter::InZone(Zone::Graveyard),
        Filter::Types(Types::NONLAND_PERMANENT),
    ])),
    condition: Some(Condition::TurnOf(Players::You)),
    modifications: &[Modification::GrantRetrace],
};

static GRANTER: CardDef = vellum_card::card(
    "Test Retrace Granter",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&GRANT)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &RETRACE_INSTANT, &BEAR, &WASTE, &GRANTER]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (2, RETRACE_INSTANT.name),
    (4, BEAR.name),
    (6, WASTE.name),
    (1, GRANTER.name),
];

/// The printed retrace option, the first the face lists.
const RETRACE: Castings = Castings::only(0);

fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..3 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g
}

#[test]
fn printed_retrace_discards_a_land_card_and_the_instant_returns_to_be_retraced_again() {
    let mut g = game();
    let instant = g.give(g.me, RETRACE_INSTANT.name, Zone::Graveyard);
    // Without a land card in hand there is nothing to discard.
    assert!(!g.offers_cast(instant));
    let first = g.give(g.me, WASTE.name, Zone::Hand);
    let second = g.give(g.me, WASTE.name, Zone::Hand);
    assert!(index_of(&g.current(), cast(instant)).is_none());
    // The two land cards are alike, so the one discarded is chosen without asking.
    g.pick(cast_with(instant, RETRACE));
    assert_eq!(g.s.stack()[0].costs(), RETRACE);
    let in_hand = |g: &Game| {
        [first, second]
            .iter()
            .filter(|&&c| g.s.object(c).zone() == Zone::Hand)
            .count()
    };
    assert_eq!(in_hand(&g), 1);
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), 22);
    // Retrace changes nothing about where the spell goes: back to the graveyard.
    assert_eq!(g.s.object(instant).zone(), Zone::Graveyard);

    assert!(g.offers_cast(instant));
    g.pick(cast_with(instant, RETRACE));
    assert_eq!(in_hand(&g), 0);
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), 24);
    assert_eq!(g.s.object(instant).zone(), Zone::Graveyard);
}

#[test]
fn printed_retrace_is_not_offered_from_hand_and_needs_a_land_card_not_another_card() {
    let mut g = game();
    let instant = g.give(g.me, RETRACE_INSTANT.name, Zone::Hand);
    g.give(g.me, WASTE.name, Zone::Hand);
    assert!(index_of(&g.current(), cast(instant)).is_some());
    assert!(index_of(&g.current(), cast_with(instant, RETRACE)).is_none());

    let mut g = game();
    let instant = g.give(g.me, RETRACE_INSTANT.name, Zone::Graveyard);
    g.give(g.me, BEAR.name, Zone::Hand);
    assert!(!g.offers_cast(instant));
}

#[test]
fn granted_retrace_casts_a_permanent_card_during_your_turn_only() {
    let mut g = game();
    g.give(g.me, GRANTER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Graveyard);
    let waste = g.give(g.me, WASTE.name, Zone::Hand);
    let retrace = cast_with(bear, Castings::NONE.with_retrace());
    assert!(index_of(&g.current(), cast(bear)).is_none());
    assert!(index_of(&g.current(), retrace).is_some());
    let castable =
        |g: &Game, player| crate::facade::casting::castable_from_graveyard(&g.s, &g.t, player);
    assert!(castable(&g, g.me).contains(bear));
    assert!(!castable(&g, g.them).contains(bear));

    // Not on the opponent's turn: the card has no retrace then.
    g.at(g.them, TurnStep::PrecombatMain);
    g.current();
    assert!(!castable(&g, g.me).contains(bear));

    g.main(g.me);
    g.pick(retrace);
    assert_eq!(g.s.object(waste).zone(), Zone::Graveyard);
    assert!(g.s.stack()[0].costs().retraces());
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Battlefield);
}

#[test]
fn granted_retrace_gives_nothing_to_land_cards_or_instants_and_needs_a_land_card() {
    let mut g = game();
    g.give(g.me, GRANTER.name, Zone::Battlefield);
    let land = g.give(g.me, WASTE.name, Zone::Graveyard);
    let bear = g.give(g.me, BEAR.name, Zone::Graveyard);
    let castable = crate::facade::casting::castable_from_graveyard(&g.s, &g.t, g.me);
    assert!(!castable.contains(land));
    // The bear has retrace, but there is no land card in hand to discard.
    assert!(!g.offers_cast(bear));
    g.give(g.me, BEAR.name, Zone::Hand);
    assert!(!g.offers_cast(bear));
    g.give(g.me, WASTE.name, Zone::Hand);
    assert!(g.offers_cast(bear));
    assert!(!g.offers_cast(land));
}

#[test]
fn a_creature_retraced_with_the_grant_can_be_retraced_again_after_it_dies() {
    let mut g = game();
    g.give(g.me, GRANTER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Graveyard);
    let first = g.give(g.me, WASTE.name, Zone::Hand);
    let second = g.give(g.me, WASTE.name, Zone::Hand);
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    let retrace = cast_with(bear, Castings::NONE.with_retrace());
    g.pick(retrace);
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Battlefield);
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        bear,
        Zone::Graveyard,
        crate::facade::replacement::event::Reason::Destroy,
    )
    .unwrap();
    assert_eq!(g.s.object(bear).zone(), Zone::Graveyard);
    assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Graveyard)).count(), 2);
    g.pick(cast_with(bear, Castings::NONE.with_retrace()));
    assert_eq!(g.s.object(first).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(second).zone(), Zone::Graveyard);
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Battlefield);
}
