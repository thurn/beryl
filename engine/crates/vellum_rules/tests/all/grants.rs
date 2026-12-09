//! The table of grants: one row for each effect that grants an ability, written as the
//! layer 6 changes apply ([CR 613.1f]): "Layer 6: Ability-adding effects, keyword counters,
//! ability-removing effects, and effects that say an object can't have an ability are
//! applied." Each permanent has a bit for each row that grants it an ability.
//!
//! [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f

use vellum_card::effect::build::{destroy, draw, sequence, target, you};
use vellum_card::{
    Cost, GrantIx, ManaColor, Objects, Subject, Subtype, SubtypeWords, Subtypes, TargetSpec, Term,
    TextWord, Trigger, TriggerEvent, Words,
};

use super::LAND;
use super::cast::Game;
use crate::facade::card::{Ability, CardDef, Face, LayerSpec, Modification, ObjectAbility, Types};
use crate::facade::decision::{Choice, Decision};
use crate::facade::filter::Filter;
use crate::facade::fixed::Full;
use crate::facade::ids::{Slot, SlotId};
use crate::facade::replacement::event::{self, Reason, Sink};
use crate::facade::state::{Continuous, Duration, LayerChange, Zone};
use crate::facade::{
    CardTable, Decklist, Large, Layout, Opt, Profile, continuous::layers, reference,
};

/// A vanilla 1/1 creature.
static GRUNT: CardDef = CardDef {
    name: "Test Grunt",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "{T}: Draw a card."
static TAP_TO_DRAW: [Ability; 1] = [Ability::activated(Cost::TAP).effect(&draw(you(), 1))];

const CREATURES: Objects = Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::Types(Types::CREATURE),
};

/// "Creatures have [the face's first grant]."
static CREATURES_HAVE: [Ability; 1] = [Ability::static_ability(&LayerSpec {
    affected: CREATURES,
    condition: None,
    modifications: &[Modification::grant(0)],
})];

/// "Creatures have '{T}: Draw a card.'"
static BANNER: CardDef = CardDef {
    name: "Test Banner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &CREATURES_HAVE,
        grants: &TAP_TO_DRAW,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// The same as Test Banner, on a card of its own.
static PENNANT: CardDef = CardDef {
    name: "Test Pennant",
    ..BANNER
};

/// "Creatures lose all abilities."
static PLAIN: CardDef = CardDef {
    name: "Test Plain",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::LoseAllAbilities],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &GRUNT, &BANNER, &PENNANT, &PLAIN]);
const DECK: &Decklist = &[
    (4, "Test Grunt"),
    (20, "Test Banner"),
    (2, "Test Pennant"),
    (2, "Test Plain"),
    (20, "Test Land"),
];

/// A game at the first player's precombat main phase with a Test Grunt on the battlefield.
pub(super) fn grunt() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let grunt = g.give(g.me, "Test Grunt", Zone::Battlefield);
    (g, grunt)
}

/// Puts `n` of the first player's `card` onto the battlefield, one after another.
pub(super) fn give(g: &mut Game, card: &str, n: usize) {
    for _ in 0..n {
        g.give(g.me, card, Zone::Battlefield);
    }
}

/// Refreshes the layers and checks them against their references.
fn refresh(g: &mut Game) {
    layers::refresh(&mut g.s, &g.t, &mut Sink::off()).unwrap();
    reference::check_references(&g.s, &g.t).unwrap();
}

/// The abilities other objects granted the permanent in `slot`.
fn granted(g: &Game, slot: Slot) -> Vec<ObjectAbility> {
    (g.s.abilities(&g.t, slot))
        .map(|(ability, _)| ability)
        .filter(|a| matches!(a, ObjectAbility::Granted(_)))
        .collect()
}

/// The abilities of the permanent in `slot` a priority decision offers to activate.
fn offered(d: &Decision, slot: Slot) -> Vec<ObjectAbility> {
    (0..d.len() as u16)
        .filter_map(|i| match d.candidates.option(Choice(i)) {
            Some(Opt::Activate { slot: s, ability }) if s == slot => Some(ability),
            _ => None,
        })
        .collect()
}

/// Five permanents that each grant an ability give a creature five, in a `Small` game: the
/// table has a row for each and the creature a bit for each, where four slots once held them.
#[test]
fn five_grants_on_one_permanent_stay_in_small() {
    let (mut g, grunt) = grunt();
    give(&mut g, "Test Banner", 5);
    refresh(&mut g);
    assert_eq!(g.s.grant_rows().len(), 5);
    assert_eq!(
        granted(&g, grunt),
        (0..5).map(ObjectAbility::Granted).collect::<Vec<_>>()
    );
    assert!(g.s.has(grunt, ObjectAbility::Granted(4)));
    assert!(!g.s.has(grunt, ObjectAbility::Granted(5)));
}

/// A seventeenth row has no place in a `Small` table, and the recompute says so for the
/// game to go on in `Large`, where the same game has all seventeen.
#[test]
fn seventeen_rows_are_full_in_small_and_fit_in_large() {
    let (mut g, grunt) = grunt();
    give(&mut g, "Test Banner", 17);
    let mut large = g.s.widen();
    assert_eq!(
        layers::refresh(&mut g.s, &g.t, &mut Sink::off()),
        Err(Full::here())
    );
    layers::refresh(&mut large, &g.t, &mut Sink::off()).unwrap();
    reference::check_references(&large, &g.t).unwrap();
    assert_eq!(large.grant_rows().len(), 17);
    let grunt: <Large as Layout>::Slot = SlotId::to(grunt).unwrap();
    assert!(large.has(grunt, ObjectAbility::Granted(16)));
}

/// Two effects that grant the same ability give two instances of it (see [CR 113.2c]): "If an
/// object has multiple instances of the same ability, each instance functions
/// independently." Activating either is activating the same ability, so the player is
/// offered it once, as the first granted, and the same ability from another card apart.
///
/// [CR 113.2c]: https://yawgatog.com/resources/magic-rules/#R1132c
#[test]
fn two_rows_of_one_grant_are_one_activation_candidate() {
    let (mut g, grunt) = grunt();
    give(&mut g, "Test Banner", 2);
    give(&mut g, "Test Pennant", 1);
    refresh(&mut g);
    assert_eq!(granted(&g, grunt).len(), 3);
    let d = g.decide();
    assert_eq!(
        offered(&d, grunt),
        [ObjectAbility::Granted(0), ObjectAbility::Granted(2)]
    );
}

#[test]
fn grants_from_the_same_card_keep_each_permanents_wording() {
    let (mut g, grunt) = grunt();
    let first = g.give(g.me, BANNER.name, Zone::Battlefield);
    let second = g.give(g.me, BANNER.name, Zone::Battlefield);
    let card = g.s.definition(first).record(&g.t).0;
    for (slot, land_type) in [
        (first, Subtype::Forest),
        (second, Subtype::Mountain),
        (grunt, Subtype::Swamp),
    ] {
        let change = TextWord::LandType(Subtype::Island)
            .to(TextWord::LandType(land_type))
            .unwrap();
        let effect = Continuous::Text(g.s.object_ref(slot), change);
        g.s.start_effect(card, effect, Duration::Indefinite)
            .unwrap();
    }
    let captured = TextWord::LandType(Subtype::Island)
        .to(TextWord::LandType(Subtype::Plains))
        .unwrap();
    let effect = LayerChange::Grant(GrantIx::new(0), Words::NONE.changing(captured));
    g.s.start_effect(
        card,
        Continuous::Layer(g.s.permanent_at(grunt).unwrap(), effect),
        Duration::Indefinite,
    )
    .unwrap();
    refresh(&mut g);

    // The grants share one printed ability but retain different word maps.
    assert_eq!(
        offered(&g.decide(), grunt),
        [
            ObjectAbility::Granted(0),
            ObjectAbility::Granted(1),
            ObjectAbility::Granted(2),
        ]
    );
}

/// An effect that removes all abilities removes those granted by effects with earlier
/// timestamps, and not those granted by later ones ([CR 613.7]): "An effect with an earlier
/// timestamp is applied before an effect with a later timestamp."
///
/// [CR 613.7]: https://yawgatog.com/resources/magic-rules/#R6137
#[test]
fn losing_all_abilities_removes_only_the_grants_before_it() {
    let (mut g, grunt) = grunt();
    give(&mut g, "Test Banner", 1);
    give(&mut g, "Test Plain", 1);
    give(&mut g, "Test Pennant", 1);
    refresh(&mut g);
    // Both effects wrote a row; the Grunt has the later one's alone.
    assert_eq!(g.s.grant_rows().len(), 2);
    assert_eq!(granted(&g, grunt), [ObjectAbility::Granted(0)]);
    let pennant = g.s.granted_ability(grunt, 0).unwrap();
    assert_eq!(pennant.card, g.s.grant_rows()[1].card);
    assert_ne!(pennant.card, g.s.grant_rows()[0].card);
    let d = g.decide();
    assert_eq!(offered(&d, grunt), [ObjectAbility::Granted(0)]);
}

const ISLAND: Filter = Filter::Subtype(Subtype::Island);
const ISLANDS: Objects = Objects::All {
    zone: Zone::Battlefield,
    filter: ISLAND,
};

/// Gives creatures mana, activated, triggered, and static abilities that name Island.
static WORD_BANNER: CardDef = CardDef {
    name: "Test Word Banner",
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            modifications: &[
                Modification::grant(0),
                Modification::grant(1),
                Modification::grant(2),
                Modification::grant(3),
            ],
            affected: CREATURES,
            condition: None,
        })],
        grants: &[
            Ability::mana_of(Cost::TAP, &[Term::could_produce(&ISLAND)]),
            Ability::activated(Cost::NONE)
                .targeting(&[TargetSpec::permanent(ISLAND)])
                .effect(&sequence(&[destroy(target()), destroy(ISLANDS)])),
            Ability::triggered(&Trigger::of(TriggerEvent::Enters, Subject::A(ISLAND)))
                .effect(&destroy(ISLANDS)),
            Ability::static_ability(&LayerSpec {
                affected: ISLANDS,
                condition: None,
                modifications: &[Modification::AddTypes(Types::ARTIFACT)],
            }),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    ..BANNER
};

static GROVE: CardDef = CardDef {
    name: "Test Grove",
    faces: &[Face {
        types: Types::LAND,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Forest])),
        ..Face::EMPTY
    }],
    ..LAND
};

static WORD_CARDS: CardTable = CardTable::new(&[&LAND, &GRUNT, &WORD_BANNER, &GROVE]);
const WORD_DECK: &Decklist = &[
    (4, "Test Grunt"),
    (4, "Test Word Banner"),
    (8, "Test Grove"),
    (20, "Test Land"),
];

#[test]
fn granted_mana_activation_and_trigger_read_the_grantors_words() {
    let mut g = Game::with(&WORD_CARDS, WORD_DECK, Profile::EXACT);
    let grunt = g.give(g.me, "Test Grunt", Zone::Battlefield);
    let banner = g.give(g.me, "Test Word Banner", Zone::Battlefield);
    let grove = g.give(g.me, "Test Grove", Zone::Battlefield);
    let incoming = g.give(g.me, "Test Grove", Zone::Hand);
    let card = g.s.definition(banner).record(&g.t).0;
    for (slot, to) in [(banner, Subtype::Forest), (grunt, Subtype::Mountain)] {
        let change = TextWord::LandType(Subtype::Island)
            .to(TextWord::LandType(to))
            .unwrap();
        let effect = Continuous::Text(g.s.object_ref(slot), change);
        g.s.start_effect(card, effect, Duration::Indefinite)
            .unwrap();
    }
    refresh(&mut g);

    assert!(g.s.derived(grove).types.contains(Types::ARTIFACT));

    // Green mana comes from the grant even though the Grunt's text reads "Mountain."
    g.s.set_profile(Profile {
        taps_mana: Some(g.me),
        ..Profile::EXACT
    });
    g.pick(Opt::Activate {
        slot: grunt,
        ability: ObjectAbility::Granted(0),
    });
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Green], 1);

    // The activation is offered with only Forests available and can target one.
    g.pick(Opt::Activate {
        slot: grunt,
        ability: ObjectAbility::Granted(1),
    });
    g.pass_both();
    assert_eq!(g.s.object(grove).zone(), Zone::Graveyard);

    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        incoming,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    assert_eq!(g.s.triggers().len(), 1);
    // The trigger already has its wording when the grantor goes away before it reaches the stack.
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        banner,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();
    g.decide();
    g.pass_both();
    assert_eq!(g.s.object(incoming).zone(), Zone::Graveyard);
}

#[test]
fn a_stacked_activation_keeps_the_selected_grants_wording() {
    let mut g = Game::with(&WORD_CARDS, WORD_DECK, Profile::EXACT);
    let grunt = g.give(g.me, GRUNT.name, Zone::Battlefield);
    let forest_banner = g.give(g.me, WORD_BANNER.name, Zone::Battlefield);
    let plains_banner = g.give(g.me, WORD_BANNER.name, Zone::Battlefield);
    let target = g.give(g.me, GROVE.name, Zone::Battlefield);
    let other_forest = g.give(g.them, GROVE.name, Zone::Battlefield);
    let plains = g.give(g.me, LAND.name, Zone::Battlefield);
    let card = g.s.definition(forest_banner).record(&g.t).0;
    let island = TextWord::LandType(Subtype::Island);
    let forest_text = island.to(TextWord::LandType(Subtype::Forest)).unwrap();
    let plains_text = island.to(TextWord::LandType(Subtype::Plains)).unwrap();
    for (slot, change) in [(forest_banner, forest_text), (plains_banner, plains_text)] {
        let effect = Continuous::Text(g.s.object_ref(slot), change);
        g.s.start_effect(card, effect, Duration::Indefinite)
            .unwrap();
    }

    let activations = offered(&g.decide(), grunt);
    assert_eq!(activations.len(), 2);
    let ability = activations
        .into_iter()
        .find(|&ability| g.s.ability_words(grunt, ability) == Words::NONE.changing(forest_text))
        .expect("the activation that names Forest");
    g.pick(Opt::Activate {
        slot: grunt,
        ability,
    });
    g.pick_object(target);

    // The other grant now occupies the first grant's row when the layers refresh.
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        forest_banner,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();
    g.pass_both();

    assert_eq!(g.s.object(target).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(other_forest).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(plains).zone(), Zone::Battlefield);
}

#[test]
fn a_resolved_grant_keeps_the_words_the_effect_started_with() {
    let mut g = Game::with(&WORD_CARDS, WORD_DECK, Profile::EXACT);
    let grunt = g.give(g.me, "Test Grunt", Zone::Battlefield);
    let banner = g.give(g.me, "Test Word Banner", Zone::Graveyard);
    let grove = g.give(g.me, "Test Grove", Zone::Battlefield);
    let card = g.s.definition(banner).record(&g.t).0;
    let change = TextWord::LandType(Subtype::Island)
        .to(TextWord::LandType(Subtype::Forest))
        .unwrap();
    let words = vellum_card::Words::NONE.changing(change);
    let effect = LayerChange::resolve(Modification::grant(1), g.me, &words, || {
        vellum_card::Colors::NONE
    })
    .unwrap()
    .expect("a grant needs no additional inputs");
    g.s.start_effect(
        card,
        Continuous::Layer(g.s.permanent_at(grunt).unwrap(), effect),
        Duration::Indefinite,
    )
    .unwrap();
    refresh(&mut g);

    g.pick(Opt::Activate {
        slot: grunt,
        ability: ObjectAbility::Granted(0),
    });
    g.pass_both();
    assert_eq!(g.s.object(grove).zone(), Zone::Graveyard);
}
