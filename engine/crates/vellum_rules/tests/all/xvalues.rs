//! Numbers read from X and from the battlefield: a permanent that enters with X counters
//! (Chalice of the Void's shape), "up to X targets" (Kozilek's Command's fourth mode), "+1/+1
//! for each artifact you control" (the Construct token's), a search for a card by its printed
//! mana cost (Urza's Saga's chapter III), and the order in which a spell with modes and X asks
//! them.

use vellum_card::effect::build::{gain_life, return_to_hand, search, target, you};
use vellum_card::{
    Ability, Amount, CardDef, Cost, CounterKind, Face, Filter, Found, LayerSpec, ManaColor,
    ManaCost, ManaSet, Modal, Mode, Modification, ObjectAbility, Objects, Players, Purpose,
    Replacement, RuleChange, SpellCost, TargetKind, TargetSpec, Types,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

static X: Amount = Amount::X;

/// An artifact costing {X}: "This artifact enters with X charge counters on it."
static CHARGED: CardDef = CardDef {
    name: "Test Charged",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::X,
        has_mana_cost: true,
        types: Types::ARTIFACT,
        abilities: &[Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &X,
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static UP_TO_X_CREATURES: &[TargetSpec] = &[TargetSpec::up_to_x(
    TargetKind::Permanent,
    Filter::Types(Types::CREATURE),
)];

/// An instant costing {X}: "Return up to X target creatures to their owners' hands."
static SCATTER: CardDef = CardDef {
    name: "Test Scatter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::X,
        has_mana_cost: true,
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(UP_TO_X_CREATURES)
            .effect(&return_to_hand(target()))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static MODES: &[Mode] = &[
    Mode::new(&return_to_hand(target()), UP_TO_X_CREATURES),
    Mode::new(&gain_life(you(), 1), &[]),
];

/// An instant costing {X}: "Choose one — • Return up to X target creatures to their owners'
/// hands. • You gain 1 life."
static COMMAND: CardDef = CardDef {
    name: "Test Command",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::X,
        has_mana_cost: true,
        types: Types::INSTANT,
        abilities: &[Ability::modal(&Modal {
            tiered: false,
            choose: 1,
            repeat: false,
            modes: MODES,
            extra: None,
            spree: false,
        })],
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// The same modes as [`COMMAND`] at a cost of {1}, with no X.
static CHARM: CardDef = CardDef {
    name: "Test Charm",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::generic(1),
        ..COMMAND.faces[0]
    }],
    tokens: &[],
};

static ARTIFACTS_YOU_CONTROL: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
});

/// A 0/0 artifact creature: "This creature gets +1/+1 for each artifact you control."
static CONSTRUCT: CardDef = CardDef {
    name: "Test Construct",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(0),
        toughness: Some(0),
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPtBy(
                &ARTIFACTS_YOU_CONTROL,
                &ARTIFACTS_YOU_CONTROL,
            )],
        })],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ONE: Amount = Amount::Fixed(1);

/// "Creatures have base power and toughness 1/1."
static HUMBLING: CardDef = CardDef {
    name: "Test Humbling",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::SetBasePt(&ONE, &ONE)],
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static COSTS_ZERO_OR_ONE: &[ManaCost] = &[ManaCost::NONE, ManaCost::generic(1)];

/// An artifact with no abilities, of a face that has its cost.
const fn artifact(name: &'static str, faces: &'static [Face]) -> CardDef {
    CardDef {
        name,
        shape: vellum_card::definition::Shape::Single,
        faces,
        tokens: &[],
    }
}

const ARTIFACT: Face = Face {
    types: Types::ARTIFACT,
    ..Face::EMPTY
};

/// Mana cost {0}.
static ZERO: CardDef = artifact("Test Zero", &[ARTIFACT.cost(ManaCost::NONE)]);
/// Mana cost {1}.
static GENERIC_ONE: CardDef = artifact("Test Generic One", &[ARTIFACT.cost(ManaCost::generic(1))]);
/// Mana cost {U}: mana value 1, and no cost {1}.
static BLUE_ONE: CardDef = artifact(
    "Test Blue One",
    &[ARTIFACT.cost(ManaCost::new(0, [0, 1, 0, 0, 0, 0]))],
);
/// No mana cost at all, which is not the cost {0} (see CR 202.1b).
static COSTLESS: CardDef = artifact("Test Costless", &[ARTIFACT]);

/// "Search your library for an artifact card with mana cost {0} or {1}, reveal it, put it into
/// your hand", and "search your library for an artifact card and put it onto the
/// battlefield".
static FINDER: CardDef = CardDef {
    name: "Test Finder",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&search(
                you(),
                Filter::All(&[
                    Filter::Types(Types::ARTIFACT),
                    Filter::ManaCostIs(COSTS_ZERO_OR_ONE),
                ]),
                Found::RevealToHand,
            )),
            Ability::activated(Cost::NONE).effect(&search(
                you(),
                Filter::Types(Types::ARTIFACT),
                Found::OntoBattlefield,
            )),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CREATURE: CardDef = CardDef {
    name: "Test Bear",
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

static REDUCTION: RuleChange = RuleChange::spell_costs(
    Players::You,
    Filter::Not(&Filter::ManaValueAtMost(6)),
    SpellCost::Less(1),
);
static REDUCER: CardDef = CardDef {
    name: "Test High Mana Value Discount",
    faces: &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::rule_change(&REDUCTION)])],
    ..LAND
};
static COLORLESS_LAND: CardDef = CardDef {
    name: "Test Colorless Land",
    faces: &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))])],
    ..LAND
};
static COLORLESS_X: CardDef = CardDef {
    name: "Test Colorless X",
    faces: &[Face {
        cost: vellum_card::mana::mana("{X}{C}{C}"),
        has_mana_cost: true,
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        ..Face::EMPTY
    }],
    ..LAND
};

static GENERIC_X: CardDef = CardDef {
    name: "Test Generic X",
    faces: &[Face {
        cost: vellum_card::mana::mana("{X}{6}"),
        ..COLORLESS_X.faces[0]
    }],
    ..COLORLESS_X
};

static DISCOUNT_CARDS: CardTable =
    CardTable::new(&[&LAND, &REDUCER, &COLORLESS_LAND, &COLORLESS_X, &GENERIC_X]);
const DISCOUNT_DECK: &Decklist = &[
    (12, LAND.name),
    (2, REDUCER.name),
    (6, COLORLESS_LAND.name),
    (1, COLORLESS_X.name),
    (1, GENERIC_X.name),
];

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &CHARGED,
    &SCATTER,
    &COMMAND,
    &CHARM,
    &CONSTRUCT,
    &HUMBLING,
    &ZERO,
    &GENERIC_ONE,
    &BLUE_ONE,
    &COSTLESS,
    &FINDER,
    &CREATURE,
]);

const DECK: &Decklist = &[
    (12, "Test Land"),
    (2, "Test Charged"),
    (1, "Test Scatter"),
    (1, "Test Command"),
    (1, "Test Charm"),
    (1, "Test Construct"),
    (1, "Test Humbling"),
    (2, "Test Zero"),
    (1, "Test Generic One"),
    (1, "Test Blue One"),
    (1, "Test Costless"),
    (1, "Test Finder"),
    (3, "Test Bear"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn lands(g: &mut Game, n: u8) {
    for _ in 0..n {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
}

/// Casts `spell` for X `x` and lets it resolve.
fn cast_for(g: &mut Game, spell: Slot, x: u8) {
    g.pick(cast(spell));
    if x > 0 || g.current().kind == DecisionKind::X {
        g.pick(Opt::Number(x));
    }
}

/// Chooses `slot` as a target, unless the game already chose it as the only one left.
fn choose_target(g: &mut Game, slot: Slot) {
    if g.current().kind == DecisionKind::Target {
        g.pick_object(slot);
    }
}

/// A permanent cast for X enters with X counters, X being its spell's (see CR 107.3m).
#[test]
fn a_permanent_cast_for_x_enters_with_x_counters() {
    for x in [0_u8, 1, 3] {
        let mut g = game();
        lands(&mut g, 3);
        let charged = g.give(g.me, CHARGED.name, Zone::Hand);
        cast_for(&mut g, charged, x);
        g.pass_both();
        assert_eq!(g.s.object(charged).zone(), Zone::Battlefield, "X = {x}");
        assert_eq!(g.s.counters_of(charged, CounterKind::Charge), x, "X = {x}");
    }
}

/// A permanent put onto the battlefield without being cast has no X, so it enters with none.
#[test]
fn a_permanent_put_onto_the_battlefield_enters_with_no_x_counters() {
    let mut g = game();
    let finder = g.give(g.me, FINDER.name, Zone::Battlefield);
    let charged = g.on_top(g.me, CHARGED.name);
    g.pick(Opt::Activate {
        slot: finder,
        ability: ObjectAbility::own(1),
    });
    g.pass_both();
    g.pick(Opt::Object(charged));
    assert_eq!(g.s.object(charged).zone(), Zone::Battlefield);
    assert_eq!(g.s.counters_of(charged, CounterKind::Charge), 0);
}

/// "Up to X targets" offers from none to X targets once X is announced (see CR 601.2c), and
/// the spell affects as many as were chosen.
#[test]
fn up_to_x_targets_takes_from_none_to_x() {
    for n in 0_u8..=2 {
        let mut g = game();
        lands(&mut g, 2);
        let bears: Vec<Slot> = (0..3)
            .map(|_| g.give(g.them, CREATURE.name, Zone::Battlefield))
            .collect();
        let scatter = g.give(g.me, SCATTER.name, Zone::Hand);
        cast_for(&mut g, scatter, 2);
        let d = g.decide();
        assert_eq!(d.kind, DecisionKind::TargetCount);
        let counts: Vec<_> = (0..d.len())
            .filter_map(|i| d.candidates.option(Choice(i as u16)))
            .collect();
        assert_eq!(
            counts,
            [Opt::Number(0), Opt::Number(1), Opt::Number(2)],
            "X = 2 offers none to two targets"
        );
        g.pick(Opt::Number(n));
        for &bear in &bears[..usize::from(n)] {
            choose_target(&mut g, bear);
        }
        g.pass_both();
        let returned = bears
            .iter()
            .filter(|&&bear| g.s.object(bear).zone() == Zone::Hand)
            .count();
        assert_eq!(returned, usize::from(n), "{n} targets chosen");
    }
}

/// The Construct counts itself and every other artifact its controller has, as the layers
/// apply, so it grows and shrinks as artifacts arrive and leave. Under an effect that sets
/// its base power and toughness to 1/1 (layer 7b) it still gets the count in layer 7c.
#[test]
fn plus_one_for_each_artifact_follows_the_artifacts() {
    let mut g = game();
    let construct = g.give(g.me, CONSTRUCT.name, Zone::Battlefield);
    let pt = |g: &mut Game| {
        g.current();
        (g.s.power(&g.t, construct), g.s.toughness(&g.t, construct))
    };
    assert_eq!(pt(&mut g), (1, 1), "it counts itself");
    let first = g.give(g.me, ZERO.name, Zone::Battlefield);
    g.give(g.me, ZERO.name, Zone::Battlefield);
    assert_eq!(pt(&mut g), (3, 3), "two more artifacts");
    g.give(g.them, GENERIC_ONE.name, Zone::Battlefield);
    assert_eq!(pt(&mut g), (3, 3), "an opponent's artifact does not count");
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        first,
        Zone::Graveyard,
        crate::facade::zone::Place::Top,
    )
    .unwrap();
    assert_eq!(pt(&mut g), (2, 2), "one artifact left");
    g.give(g.me, HUMBLING.name, Zone::Battlefield);
    assert_eq!(pt(&mut g), (3, 3), "base 1/1, then +2/+2");
}

/// A search for "mana cost {0} or {1}" finds a card whose printed cost is one of those, and
/// not one with no mana cost, with {X}, or with mana value 1 as {U}.
#[test]
fn a_printed_mana_cost_is_found_and_a_mana_value_is_not() {
    let mut g = game();
    let finder = g.give(g.me, FINDER.name, Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: finder,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
    let d = g.decide();
    assert_eq!(d.prompt.purpose, Purpose::Search);
    let mut found: Vec<&str> = (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Object(slot)) => Some(slot),
            _ => d.candidates.object(Choice(i as u16)),
        })
        .map(|slot| g.s.definition_name(&g.t, slot))
        .collect();
    found.sort_unstable();
    found.dedup();
    assert_eq!(found, [GENERIC_ONE.name, ZERO.name]);
}

/// A spell with modes and X announces its modes, then X, then its targets (see CR 601.2b).
#[test]
fn a_spell_with_modes_and_x_asks_its_modes_then_x_then_its_targets() {
    let mut g = game();
    lands(&mut g, 1);
    let bear = g.give(g.them, CREATURE.name, Zone::Battlefield);
    let command = g.give(g.me, COMMAND.name, Zone::Hand);
    g.pick(cast(command));
    assert_eq!(g.decide().kind, DecisionKind::Mode);
    g.pick(Opt::Number(0));
    assert_eq!(g.decide().kind, DecisionKind::X);
    g.pick(Opt::Number(1));
    assert_eq!(g.decide().kind, DecisionKind::TargetCount);
    g.pick(Opt::Number(1));
    choose_target(&mut g, bear);
    g.pass_both();
    assert_eq!(g.s.object(bear).zone(), Zone::Hand);
}

/// A spell with X and no modes asks X and then its targets, and one with modes and no X asks
/// its modes and then its targets, as before.
#[test]
fn a_spell_with_only_x_or_only_modes_is_asked_as_before() {
    let mut g = game();
    lands(&mut g, 1);
    g.give(g.them, CREATURE.name, Zone::Battlefield);
    let scatter = g.give(g.me, SCATTER.name, Zone::Hand);
    g.pick(cast(scatter));
    assert_eq!(g.decide().kind, DecisionKind::X);
    g.pick(Opt::Number(1));
    assert_eq!(g.decide().kind, DecisionKind::TargetCount);

    let mut g = game();
    lands(&mut g, 1);
    g.give(g.them, CREATURE.name, Zone::Battlefield);
    let charm = g.give(g.me, CHARM.name, Zone::Hand);
    g.pick(cast(charm));
    assert_eq!(g.decide().kind, DecisionKind::Mode);
    g.pick(Opt::Number(0));
    // "Up to X" with no X to announce is up to none.
    assert_ne!(g.current().kind, DecisionKind::X);
}

/// The announced X counts toward mana value on the stack (see CR 202.3e). An
/// X of 5 turns on both reductions even though X of 4 cannot be paid.
#[test]
fn mana_value_discounts_can_make_x_payable_after_a_gap() {
    for (reducers, lands, offered) in [
        (1, 5, &[0, 1, 2, 3][..]),
        (1, 6, &[0, 1, 2, 3, 4, 5][..]),
        (2, 5, &[0, 1, 2, 3, 5][..]),
    ] {
        let mut g = Game::with(&DISCOUNT_CARDS, DISCOUNT_DECK, Profile::EXACT);
        for _ in 0..reducers {
            g.give(g.me, REDUCER.name, Zone::Battlefield);
        }
        for _ in 0..lands {
            g.give(g.me, COLORLESS_LAND.name, Zone::Battlefield);
        }
        let spell = g.give(g.me, COLORLESS_X.name, Zone::Hand);
        g.pick(cast(spell));

        let d = g.decide();
        assert_eq!(d.kind, DecisionKind::X);
        let options: Vec<_> = (0..d.len())
            .map(|i| match d.candidates.option(Choice(i as u16)) {
                Some(Opt::Number(x)) => x,
                other => panic!("expected X, got {other:?}"),
            })
            .collect();
        assert_eq!(options, offered);

        g.pick(Opt::Number(*offered.last().unwrap()));
        assert_eq!(g.s.stack().last().unwrap().x, *offered.last().unwrap());
        g.pass_both();
        assert_eq!(g.s.player(g.me).life(), 21);
    }
}

#[test]
fn a_discount_can_make_a_spell_castable_only_above_its_minimum_x() {
    let mut g = Game::with(&DISCOUNT_CARDS, DISCOUNT_DECK, Profile::EXACT);
    for _ in 0..2 {
        g.give(g.me, REDUCER.name, Zone::Battlefield);
    }
    lands(&mut g, 5);
    let spell = g.give(g.me, GENERIC_X.name, Zone::Hand);
    g.pick(cast(spell));
    assert_eq!(g.s.stack().last().unwrap().x, 1);
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), 21);
}
