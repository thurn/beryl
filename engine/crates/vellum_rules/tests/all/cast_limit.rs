//! Cast restrictions use the proposed spell's mana value and its caster's lands.

use vellum_card::{
    Ability, Amount, CardDef, CastingOption, Castings, Face, FaceIx, Filter, Governed, ManaColor,
    ManaCost, Objects, Players, RuleChange, Types, When,
    definition::{Shape, card, card_with_shape},
    mana,
};
use vellum_kernel::event::Sink;
use vellum_kernel::ids::{LargeSlot, SlotId as _};
use vellum_kernel::table::Capability;
use vellum_kernel::zone::Place;

use super::cast::{Game, ISLAND, cast, index_of};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Opt, Profile, Scratch};

static LAND_COUNT: Amount = Amount::Count(&Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[
        Filter::Types(Types::LAND),
        Filter::Whose(&Players::ThatPlayer),
    ]),
});

static LIMIT: CardDef = card(
    "Test Land Cast Limit",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachOpponent,
            what: Governed::CastSpells(Filter::All(&[
                Filter::Not(&Filter::Types(Types::CREATURE)),
                Filter::ManaValueGreaterThan(&LAND_COUNT),
            ])),
            when: When::Never,
        })])],
);

static CREATURE: CardDef = card(
    "Test Cast Limit Creature",
    &[Face {
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
            .types(Types::CREATURE)
            .cost(ManaCost::generic(2))
    }],
);

static ARTIFACT: CardDef = card(
    "Test Cast Limit Artifact",
    &[Face::EMPTY
        .types(Types::ARTIFACT)
        .cost(ManaCost::generic(3))],
);

static ALTERNATIVE: CardDef = card(
    "Test Cast Limit Alternative",
    &[Face::EMPTY
        .types(Types::ARTIFACT)
        .cost(mana("{3}{B}"))
        .casting(&[CastingOption::Alternative {
            condition: None,
            cost: ManaCost::NONE,
            parts: &[],
        }])],
);

static ADVENTURE: CardDef = card_with_shape(
    "Test Cast Limit Adventurer",
    Shape::Adventure,
    &[
        Face {
            power: Some(2),
            toughness: Some(2),
            has_mana_cost: true,
            ..Face::EMPTY.types(Types::CREATURE).cost(mana("{1}{U}{U}"))
        },
        Face::EMPTY
            .named("Test Cast Limit Errand")
            .types(Types::INSTANT)
            .cost(mana("{1}{U}"))
            .for_shape(Shape::Adventure, FaceIx::BACK),
    ],
);

const SPLIT: Shape = Shape::Split { fuse: true };
const LEFT: Face = Face::EMPTY
    .named("Test Cast Limit Left")
    .types(Types::SORCERY)
    .cost(mana("{1}{R}"))
    .for_shape(SPLIT, FaceIx::FRONT);
const RIGHT: Face = Face::EMPTY
    .named("Test Cast Limit Right")
    .types(Types::SORCERY)
    .cost(mana("{W}"))
    .for_shape(SPLIT, FaceIx::BACK);
static FUSED: CardDef = card_with_shape(
    "Test Cast Limit Left // Test Cast Limit Right",
    SPLIT,
    &[
        LEFT,
        RIGHT,
        Face::fused(
            "Test Cast Limit Left // Test Cast Limit Right",
            &LEFT,
            &RIGHT,
            &[],
        ),
    ],
);

static DOUBLE_X: CardDef = card(
    "Test Cast Limit Double X",
    &[Face::EMPTY.types(Types::ARTIFACT).cost(mana("{X}{X}"))],
);
static WHITE_X: CardDef = card(
    "Test Cast Limit White X",
    &[Face::EMPTY.types(Types::SORCERY).cost(mana("{X}{W}{W}"))],
);

fn game() -> Game {
    static CARDS: CardTable = CardTable::new(&[
        &ISLAND,
        &LIMIT,
        &CREATURE,
        &ARTIFACT,
        &ALTERNATIVE,
        &ADVENTURE,
        &FUSED,
        &DOUBLE_X,
        &WHITE_X,
    ]);
    Game::with(
        &CARDS,
        &[
            (16, ISLAND.name),
            (1, LIMIT.name),
            (1, CREATURE.name),
            (1, ARTIFACT.name),
            (1, ALTERNATIVE.name),
            (1, ADVENTURE.name),
            (1, FUSED.name),
            (1, DOUBLE_X.name),
            (1, WHITE_X.name),
        ],
        Profile::EXACT,
    )
}

fn install_limit(g: &mut Game, player: crate::facade::ids::Seat) {
    g.give(player, LIMIT.name, Zone::Battlefield);
    assert!(g.t.can(Capability::DynamicCastLimit));
}

fn x_values(g: &mut Game) -> Vec<u8> {
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::X);
    (0..d.len())
        .map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Number(n)) => n,
            option => panic!("expected an X value, got {option:?}"),
        })
        .collect()
}

#[test]
fn cast_limit_applies_to_opponents_and_only_to_noncreature_spells() {
    for restricted in [false, true] {
        let mut g = game();
        let controller = if restricted { g.them } else { g.me };
        install_limit(&mut g, controller);

        g.give(g.me, ISLAND.name, Zone::Battlefield);
        let opposing_land = g.give(g.them, ISLAND.name, Zone::Battlefield);
        g.s.add_mana(g.me, None, ManaColor::Colorless, 3).unwrap();
        let creature = g.give(g.me, CREATURE.name, Zone::Hand);
        let artifact = g.give(g.me, ARTIFACT.name, Zone::Hand);
        assert!(g.offers_cast(creature));
        assert_eq!(g.offers_cast(artifact), !restricted);

        // A tapped land counts for its controller, even if someone else owns it.
        g.s.board().set_controller(opposing_land, g.me);
        g.s.board().set_tapped(opposing_land, true);
        g.give(g.me, ISLAND.name, Zone::Battlefield);
        assert!(g.offers_cast(artifact));
    }
}

#[test]
fn cast_limit_reads_printed_mana_value_for_normal_and_alternative_costs() {
    let mut g = game();
    let opponent = g.them;
    install_limit(&mut g, opponent);

    for _ in 0..3 {
        g.give(g.me, ISLAND.name, Zone::Battlefield);
    }
    g.s.add_mana(g.me, None, ManaColor::Black, 1).unwrap();
    let spell = g.give(g.me, ALTERNATIVE.name, Zone::Hand);
    let alt = cast_face(spell, FaceIx::FRONT, Castings::only(0));
    let d = g.current();
    assert!(index_of(&d, cast(spell)).is_none());
    assert!(index_of(&d, alt).is_none());

    g.give(g.me, ISLAND.name, Zone::Battlefield);
    let d = g.current();
    assert!(index_of(&d, cast(spell)).is_some());
    assert!(index_of(&d, alt).is_some());
}

fn cast_face(slot: Slot, face: FaceIx, costs: Castings) -> Opt {
    Opt::Cast { slot, face, costs }
}

#[test]
fn cast_limit_reads_the_adventure_and_fused_faces_separately() {
    let mut g = game();
    let opponent = g.them;
    install_limit(&mut g, opponent);
    g.give(g.me, ISLAND.name, Zone::Battlefield);
    g.s.add_mana(g.me, None, ManaColor::Blue, 2).unwrap();

    let adventure = g.give(g.me, ADVENTURE.name, Zone::Hand);
    let errand = cast_face(adventure, FaceIx::BACK, Castings::NONE);
    let d = g.current();
    assert!(index_of(&d, cast(adventure)).is_some());
    assert!(index_of(&d, errand).is_none());

    g.give(g.me, ISLAND.name, Zone::Battlefield);
    g.s.add_mana(g.me, None, ManaColor::White, 1).unwrap();
    g.s.add_mana(g.me, None, ManaColor::Red, 1).unwrap();

    let split = g.give(g.me, FUSED.name, Zone::Hand);
    let right_half = cast_face(split, FaceIx::BACK, Castings::NONE);
    let fused = cast_face(split, FaceIx::FUSED, Castings::FUSE);
    let d = g.current();
    for opt in [errand, cast(split), right_half] {
        assert!(index_of(&d, opt).is_some(), "{opt:?}");
    }
    assert!(index_of(&d, fused).is_none());

    g.give(g.me, ISLAND.name, Zone::Battlefield);
    assert!(index_of(&g.current(), fused).is_some());
}

#[test]
fn cast_limit_caps_x_even_when_more_mana_is_available() {
    fn setup() -> Game {
        let mut g = game();
        let opponent = g.them;
        install_limit(&mut g, opponent);
        g.give(g.me, ISLAND.name, Zone::Battlefield);
        g.s.add_mana(g.me, None, ManaColor::Colorless, 5).unwrap();
        g
    }

    let mut g = setup();
    g.give(g.me, ISLAND.name, Zone::Battlefield);
    let double_x = g.give(g.me, DOUBLE_X.name, Zone::Hand);
    g.pick(cast(double_x));
    // The artifact has two X symbols in its mana cost.
    assert_eq!(x_values(&mut g), [0, 1]);

    let mut g = setup();
    g.s.add_mana(g.me, None, ManaColor::White, 2).unwrap();
    let white_x = g.give(g.me, WHITE_X.name, Zone::Hand);
    assert!(!g.offers_cast(white_x));
    g.give(g.me, ISLAND.name, Zone::Battlefield);
    g.pick(cast(white_x));
    // Only X = 0 is legal, so it was chosen automatically.
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert_eq!(g.s.stack().last().unwrap().x, 0);
}

#[test]
fn cast_limit_counts_each_land_in_a_large_token_stack() {
    let mut g = game();
    let opponent = g.them;
    install_limit(&mut g, opponent);
    g.give(g.me, ARTIFACT.name, Zone::Hand);
    g.s.add_mana(g.me, None, ManaColor::Colorless, 3).unwrap();
    let island = g.give(g.me, ISLAND.name, Zone::Graveyard);

    let mut state = g.s.widen();
    let island = LargeSlot::from(island);
    let land = state.copiable(island);
    let stack = LargeSlot::pool()
        .find(|&slot| state.object(slot).zone() == Zone::Nowhere)
        .unwrap();
    state
        .make_token_stack(&g.t, stack, g.me, land, 70_000)
        .unwrap();
    state
        .move_object(&mut Sink::off(), stack, Zone::Battlefield, Place::Top)
        .unwrap();
    let mut scratch = Scratch::new();
    crate::facade::continuous::layers::refresh(&mut state, &g.t, &mut scratch.events).unwrap();
    let decision = crate::facade::engine::decision(&state, &g.t, &mut scratch.events).unwrap();
    assert!(decision.candidates.options().any(|option| matches!(
        option, Opt::Cast { slot, .. } if state.definition_name(&g.t, slot) == ARTIFACT.name
    )));
}

static FIXED_LIMIT: CardDef = CardDef {
    name: "Test Fixed Cast Limit",
    faces: &[Face {
        name: "Test Fixed Cast Limit",
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::CastSpells(Filter::ManaValueGreaterThan(&Amount::Fixed(3))),
            when: When::Never,
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    ..ISLAND
};

static VARIABLE_COST: CardDef = CardDef {
    name: "Test Variable Cast",
    faces: &[Face {
        name: "Test Variable Cast",
        types: Types::ARTIFACT,
        has_mana_cost: true,
        cost: mana("{1}{X}"),
        ..Face::EMPTY
    }],
    ..ISLAND
};

#[test]
fn cast_limit_also_supports_a_fixed_threshold() {
    static TABLE: CardTable = CardTable::new(&[&ISLAND, &FIXED_LIMIT, &VARIABLE_COST]);
    let mut g = Game::with(
        &TABLE,
        &[
            (12, ISLAND.name),
            (1, FIXED_LIMIT.name),
            (1, VARIABLE_COST.name),
        ],
        Profile::EXACT,
    );
    g.give(g.them, FIXED_LIMIT.name, Zone::Battlefield);
    g.s.add_mana(g.me, None, ManaColor::Colorless, 5).unwrap();
    let spell = g.give(g.me, VARIABLE_COST.name, Zone::Hand);
    g.pick(cast(spell));
    assert_eq!(x_values(&mut g), [0, 1, 2]);
}
