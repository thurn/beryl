//! Costs paid from a graveyard that later abilities read: the cards delve exiled, which the
//! permanent the spell becomes counts as "exiled with" it, and an escape cost of "any number of
//! other cards with four or more card types among them". Also a power defined by the card
//! types in its owner's graveyard, read off the battlefield.

use vellum_card::{Amount, Effect, Keywords, Objects, Players};

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, CostPart, Face, FaceIx, LayerSpec, ManaCost,
    Modification, Trigger, Types,
};
use crate::facade::decision::Choice;
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, Decision, Decklist, Opt, Profile};

/// "When this creature enters, you gain 1 life for each card exiled with it."
static GAIN_PER_EXILED: Effect = Effect::GainLife {
    player: Players::You,
    amount: Amount::Count(&Objects::ExiledWithThis),
};

/// A {4}{W} creature with delve that counts the cards exiled with it as it enters.
static DELVER: CardDef = vellum_card::card(
    "Test Delve Reader",
    &[Face {
        types: Types::CREATURE,
        cost: ManaCost::new(4, [1, 0, 0, 0, 0, 0]),
        power: Some(2),
        toughness: Some(2),
        keywords: Keywords::DELVE,
        abilities: &[Ability::triggered(&Trigger::ENTERS).effect(&GAIN_PER_EXILED)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "The number of card types among cards in your graveyard".
static OWN_TYPES: Amount =
    Amount::CardTypesAmong(&vellum_card::prelude::graveyard_of(&Players::You));

/// A {W} creature whose power is the card types in its owner's graveyard and toughness that
/// plus 1, with "Escape—{W}, Exile any number of other cards from your graveyard with four or
/// more card types among them."
static ESCAPER: CardDef = vellum_card::card(
    "Test Type Escaper",
    &[Face {
        types: Types::CREATURE,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        power: Some(0),
        toughness: Some(1),
        casting: &[CastingOption::Escape {
            cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
            parts: &[CostPart::exile_other_with_card_types(
                4,
                Zone::Graveyard,
                Filter::Any,
            )],
        }],
        abilities: &[
            Ability::static_ability(&LayerSpec {
                affected: Objects::This,
                condition: None,
                modifications: &[Modification::SetPt(
                    &OWN_TYPES,
                    &Amount::Plus(1, &OWN_TYPES),
                )],
            }),
            Ability::escape(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static INSTANT: CardDef = vellum_card::card(
    "Test Graveyard Instant",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)],
);
static SORCERY: CardDef = vellum_card::card(
    "Test Graveyard Sorcery",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)],
);
static ENCHANTMENT: CardDef = vellum_card::card(
    "Test Graveyard Enchantment",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)],
);
static ARTIFACT_CREATURE: CardDef = vellum_card::card(
    "Test Graveyard Artifact Creature",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &DELVER,
    &ESCAPER,
    &INSTANT,
    &SORCERY,
    &ENCHANTMENT,
    &ARTIFACT_CREATURE,
]);
const DECK: &Decklist = &[
    (24, LAND.name),
    (4, DELVER.name),
    (4, ESCAPER.name),
    (4, INSTANT.name),
    (4, SORCERY.name),
    (4, ENCHANTMENT.name),
    (4, ARTIFACT_CREATURE.name),
];
const ESCAPE: Castings = Castings::only(0);

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn cast(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

fn options(d: &Decision) -> Vec<Opt> {
    (0..d.len())
        .filter_map(|i| d.candidates.option(Choice(i as u16)))
        .collect()
}

fn exiled(g: &Game) -> u32 {
    g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).count()
}

#[test]
fn a_permanent_cast_with_delve_reads_the_cards_delve_exiled() {
    let mut g = game();
    let delver = g.give(g.me, DELVER.name, Zone::Hand);
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    for _ in 0..3 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    g.pick(cast(delver, Castings::NONE));
    // Two lands cannot pay the rest, and the three graveyard lands are one answer, so delve
    // takes all three without a question.
    assert_eq!(exiled(&g), 3);
    g.pass_both();
    assert_eq!(g.s.object(delver).zone(), Zone::Battlefield);
    g.pass_both();
    assert_eq!(
        g.s.player(g.me).life(),
        23,
        "a life for each card delve exiled"
    );
}

#[test]
fn a_permanent_cast_without_delving_reads_no_exiled_cards() {
    let mut g = game();
    let delver = g.give(g.me, DELVER.name, Zone::Hand);
    for _ in 0..5 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    for _ in 0..3 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    g.pick(cast(delver, Castings::NONE));
    g.pick(Opt::Done);
    assert_eq!(exiled(&g), 0);
    g.pass_both();
    assert_eq!(g.s.object(delver).zone(), Zone::Battlefield);
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), 20);
}

/// The escaper at the bottom of its owner's graveyard, a land to cast it with, and `cards`
/// above it, bottom first.
fn escaper_beside(cards: &[&str]) -> (Game, Slot, Vec<Slot>) {
    let mut g = game();
    let escaper = g.give(g.me, ESCAPER.name, Zone::Graveyard);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let slots = cards
        .iter()
        .map(|&name| g.give(g.me, name, Zone::Graveyard))
        .collect();
    (g, escaper, slots)
}

/// The answers that pick `slots`, in the order a decision lists them: by slot.
fn objects(slots: &[Slot]) -> Vec<Opt> {
    let mut slots = slots.to_vec();
    slots.sort();
    slots.into_iter().map(Opt::Object).collect()
}

#[test]
fn escape_needs_four_types_among_the_other_cards() {
    // A land, an instant and a sorcery are three types; the escaper's own creature type would
    // make four, but the cost takes only other cards.
    let (mut g, escaper, _) = escaper_beside(&[LAND.name, INSTANT.name, SORCERY.name]);
    assert!(index_of(&g.current(), cast(escaper, ESCAPE)).is_none());

    // With an enchantment every card is needed, so nothing is asked.
    let (mut g, escaper, _) =
        escaper_beside(&[LAND.name, INSTANT.name, SORCERY.name, ENCHANTMENT.name]);
    assert!(index_of(&g.current(), cast(escaper, ESCAPE)).is_some());
    g.pick(cast(escaper, ESCAPE));
    assert_eq!(exiled(&g), 4);
    assert_eq!(
        g.s.object(escaper).zone(),
        Zone::Stack,
        "never exiles itself"
    );
    g.pass_both();
    assert_eq!(g.s.object(escaper).zone(), Zone::Battlefield);
}

#[test]
fn a_card_with_two_types_counts_for_both() {
    // Land, artifact, creature and instant: four types among three cards.
    let (mut g, escaper, _) = escaper_beside(&[LAND.name, ARTIFACT_CREATURE.name, INSTANT.name]);
    g.pick(cast(escaper, ESCAPE));
    assert_eq!(exiled(&g), 3);
    assert_eq!(g.s.object(escaper).zone(), Zone::Stack);
}

#[test]
fn the_pick_skips_cards_that_add_no_type_or_cannot_complete_the_types() {
    let (mut g, escaper, cards) = escaper_beside(&[
        INSTANT.name,
        LAND.name,
        LAND.name,
        SORCERY.name,
        ENCHANTMENT.name,
        ARTIFACT_CREATURE.name,
    ]);
    let [instant, land, second_land, sorcery, enchantment, _] = cards[..] else {
        unreachable!()
    };
    g.pick(cast(escaper, ESCAPE));
    // The enchantment is not offered: with only the cards above it there are three types. The
    // second land is the same answer as the first.
    assert_eq!(options(&g.current()), objects(&[instant, land, sorcery]));
    // After a land the second land adds no type, and the artifact creature with the land is
    // three types.
    g.pick(Opt::Object(land));
    assert_eq!(options(&g.current()), objects(&[sorcery, enchantment]));
    // After the enchantment only the artifact creature completes the types, and nothing is
    // left above it.
    g.pick(Opt::Object(enchantment));
    assert_eq!(exiled(&g), 3);
    assert_eq!(g.s.graveyard(g.me), &[instant, second_land, sorcery]);
}

#[test]
fn once_the_types_are_met_the_end_comes_first_and_more_cards_may_follow() {
    let (mut g, escaper, cards) = escaper_beside(&[
        ARTIFACT_CREATURE.name,
        LAND.name,
        INSTANT.name,
        SORCERY.name,
        ENCHANTMENT.name,
    ]);
    let [artifact, land, instant, sorcery, enchantment] = cards[..] else {
        unreachable!()
    };
    g.pick(cast(escaper, ESCAPE));
    assert_eq!(options(&g.current()), objects(&[artifact, land]));
    g.pick(Opt::Object(artifact));
    g.pick(Opt::Object(land));
    assert_eq!(
        options(&g.current()),
        objects(&[instant, sorcery, enchantment])
    );
    g.pick(Opt::Object(instant));
    let met = options(&g.current());
    assert_eq!(
        met,
        [&[Opt::Done][..], &objects(&[sorcery, enchantment])].concat()
    );
    g.pick(Opt::Object(enchantment));
    assert_eq!(exiled(&g), 4, "nothing is left above the enchantment");
    assert_eq!(g.s.graveyard(g.me), &[sorcery]);
}

#[test]
fn a_defined_power_counts_the_graveyard_from_the_graveyard_and_the_stack() {
    let mut g = game();
    let escaper = g.give(g.me, ESCAPER.name, Zone::Graveyard);
    g.give(g.me, LAND.name, Zone::Graveyard);
    g.give(g.me, INSTANT.name, Zone::Graveyard);
    // In the graveyard it counts its own creature type beside the land and the instant.
    assert_eq!(
        (g.s.power(&g.t, escaper), g.s.toughness(&g.t, escaper)),
        (3, 4)
    );

    let mut g = game();
    let spell = g.give(g.me, ESCAPER.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Graveyard);
    g.give(g.me, INSTANT.name, Zone::Graveyard);
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.pick(cast(spell, Castings::NONE));
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    // On the stack only the land and the instant count.
    assert_eq!((g.s.power(&g.t, spell), g.s.toughness(&g.t, spell)), (2, 3));
}

#[test]
fn the_escape_renders_its_cost() {
    let rules = vellum_card::render::render_face(&ESCAPER, FaceIx::FRONT);
    assert_eq!(
        rules.lines().last().unwrap(),
        "Escape—{W}, Exile any number of other cards from your graveyard with four or more \
         card types among them. (You may cast this card from your graveyard for its escape \
         cost.)"
    );
}
