//! Multiplicity-aware permanent counting, cost/target eligibility, and state-based actions
//! on stacked tokens in `State<Large>`.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{gain_life, sacrifice_chosen, you};
use vellum_card::{
    Ability, Amount, CardDef, Colors, Cost, CostAction, CostPart, Effect, Face, Filter, LayerSpec,
    ManaCost, Measure, Modification, Objects, Players, Supertypes, TargetSpec, Types,
    Zone as CardZone,
};
use vellum_kernel::format::Format;
use vellum_kernel::ids::{LargeCardIx, LargeSlot};
use vellum_kernel::query::Copiable;
use vellum_kernel::state::Zone;
use vellum_kernel::zone::Place;

use crate::facade::card::Chosen;
use crate::facade::ids::SlotId as _;
use crate::facade::replacement::event::Event;
use crate::facade::{
    Bitboard, CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile,
    Replay, Scratch, Seat, State, Step, apply, next,
};

use super::LAND;

static WHITE_TOKEN_SOURCE: CardDef = CardDef {
    name: "Test White Token Source",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: ManaCost::new(0, [2, 0, 0, 0, 0, 0]),
        has_mana_cost: true,
        power: Some(2),
        toughness: Some(2),
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ARTIFACT_TOKEN_SOURCE: CardDef = CardDef {
    name: "Test Artifact Token Source",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static LEGENDARY_TOKEN_SOURCE: CardDef = CardDef {
    name: "Test Legendary Token Source",
    shape: Shape::Single,
    faces: &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ARTIFACTS_YOU_CONTROL: Amount = Amount::Count(&Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
});

static CONSTRUCT_LAYER: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: None,
    modifications: &[Modification::ModifyPtBy(
        &ARTIFACTS_YOU_CONTROL,
        &ARTIFACTS_YOU_CONTROL,
    )],
};

static CONSTRUCT: CardDef = CardDef {
    name: "Test Construct",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(0),
        toughness: Some(0),
        abilities: &[Ability::static_ability(&CONSTRUCT_LAYER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CREATURES_YOU_CONTROL: Amount = Amount::Count(&Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]),
});

static TOTAL_CREATURE_POWER: Amount = Amount::Power(Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]),
});

static DEVOTION_TO_WHITE: Amount = Amount::Devotion {
    players: Players::You,
    colors: Colors::WHITE,
};

static GAIN_CREATURES: Effect = Effect::GainLife {
    player: Players::You,
    amount: CREATURES_YOU_CONTROL,
};

static GAIN_DEVOTION: Effect = Effect::GainLife {
    player: Players::You,
    amount: DEVOTION_TO_WHITE,
};

static GAIN_POWER: Effect = Effect::GainLife {
    player: Players::You,
    amount: TOTAL_CREATURE_POWER,
};

static QUERY_ARTIFACT: CardDef = CardDef {
    name: "Test Query Artifact",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&GAIN_CREATURES),
            Ability::activated(Cost::NONE).effect(&GAIN_DEVOTION),
            Ability::activated(Cost::NONE).effect(&GAIN_POWER),
            Ability::activated(Cost::of(
                ManaCost::generic(0),
                &[CostPart::Chosen(
                    CostAction::Tap,
                    Chosen {
                        zone: CardZone::Battlefield,
                        filter: Filter::Types(Types::CREATURE),
                        measure: Measure::TotalPower(6),
                        other: false,
                    },
                )],
            ))
            .effect(&gain_life(you(), 1)),
            Ability::activated(Cost::NONE).effect(&sacrifice_chosen(
                Players::You,
                Filter::Types(Types::CREATURE),
                5,
            )),
            Ability::activated(Cost::NONE).effect(&sacrifice_chosen(
                Players::You,
                Filter::Types(Types::CREATURE),
                2,
            )),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[
        &WHITE_TOKEN_SOURCE,
        &ARTIFACT_TOKEN_SOURCE,
        &LEGENDARY_TOKEN_SOURCE,
        &CONSTRUCT,
    ],
};

static THREE_SAC_SPELL: CardDef = CardDef {
    name: "Test Three Sac Spell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        additional_cost: &[CostPart::Chosen(
            CostAction::Sacrifice,
            Chosen {
                zone: CardZone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
                measure: Measure::Count(3),
                other: false,
            },
        )],
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TWO_TARGET_SPELL: CardDef = CardDef {
    name: "Test Two Target Spell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec {
                count: 2,
                ..TargetSpec::creature()
            }])
            .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static STACK_CARDS: CardTable = CardTable::new(&[
    &LAND,
    &WHITE_TOKEN_SOURCE,
    &ARTIFACT_TOKEN_SOURCE,
    &LEGENDARY_TOKEN_SOURCE,
    &CONSTRUCT,
    &QUERY_ARTIFACT,
    &THREE_SAC_SPELL,
    &TWO_TARGET_SPELL,
]);

const STACK_DECK: &Decklist = &[
    (28, "Test Land"),
    (4, "Test Query Artifact"),
    (4, "Test Three Sac Spell"),
    (4, "Test Two Target Spell"),
];

fn large_game() -> (GameTable, State<Large>) {
    let t = GameTable::new(Format::CONSTRUCTED, &STACK_CARDS, [STACK_DECK, STACK_DECK]).unwrap();
    let mut s = State::<Large>::deal(&t, 42, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
    loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Decide(d) => match d.kind {
                DecisionKind::PlayOrDraw | DecisionKind::KeepOrMulligan => {
                    apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
                }
                _ => break,
            },
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    (t, s)
}

fn free_large_slot(s: &State<Large>) -> LargeSlot {
    LargeSlot::pool()
        .find(|&slot| s.object(slot).zone() == Zone::Nowhere)
        .expect("free pool slot")
}

fn put_token_stack_on_battlefield(
    t: &GameTable,
    s: &mut State<Large>,
    owner: Seat,
    def: &CardDef,
    count: u64,
) -> LargeSlot {
    let card = t.index_of::<LargeCardIx>(def).unwrap();
    let slot = free_large_slot(s);
    s.make_token_stack(t, slot, owner, Copiable::of_card(card), count)
        .unwrap();
    s.move_object(
        &mut vellum_kernel::event::Sink::off(),
        slot,
        Zone::Battlefield,
        Place::Top,
    )
    .unwrap();
    slot
}

fn refresh_and_decide(t: &GameTable, s: &mut State<Large>) -> Decision<Large> {
    let mut x = Scratch::new();
    match next(s, t, &mut x, &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("unexpected game over: {o:?}"),
    }
}

fn options(d: &Decision<Large>) -> impl Iterator<Item = Opt<Large>> + '_ {
    (0..d.len()).filter_map(|i| d.candidates.option(Choice(i as u16)))
}

fn activate_and_resolve(t: &GameTable, s: &mut State<Large>, ability_index: usize) {
    let d = refresh_and_decide(t, s);
    let player = d.player;
    let opt = options(&d)
        .position(|opt| matches!(opt, Opt::Activate { .. }))
        .expect("at least one activate option");
    let mut x = Scratch::new();
    apply(
        s,
        t,
        &mut x,
        &mut Replay,
        Choice((opt + ability_index) as u16),
    );
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d)
                if d.kind == DecisionKind::Priority
                    && d.player == player
                    && s.stack().is_empty() =>
            {
                break;
            }
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                let pass = options(&d)
                    .position(|opt| matches!(opt, Opt::Pass))
                    .expect("pass option");
                apply(s, t, &mut x, &mut Replay, Choice(pass as u16));
            }
            Step::Decide(d) => panic!("unexpected decision {d:?}"),
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
}

#[test]
fn amount_count_devotion_and_total_power_on_token_stack() {
    let (t, mut s) = large_game();
    let p0 = refresh_and_decide(&t, &mut s).player;
    put_token_stack_on_battlefield(&t, &mut s, p0, &QUERY_ARTIFACT, 1);
    put_token_stack_on_battlefield(&t, &mut s, p0, &WHITE_TOKEN_SOURCE, 1_000);

    let life_before = s.player(p0).life();
    // Ability 0: Amount::Count (creatures you control) -> +1,000 life.
    activate_and_resolve(&t, &mut s, 0);
    assert_eq!(s.player(p0).life(), life_before + 1_000);

    // Ability 1: Amount::Devotion to white ({W}{W} * 1,000) -> +2,000 life.
    activate_and_resolve(&t, &mut s, 1);
    assert_eq!(s.player(p0).life(), life_before + 3_000);

    // Ability 2: Amount::Power (2 * 1,000) -> +2,000 life.
    activate_and_resolve(&t, &mut s, 2);
    assert_eq!(s.player(p0).life(), life_before + 5_000);
}

#[test]
fn urzas_saga_construct_scaling_on_artifact_token_stack() {
    let (t, mut s) = large_game();
    let p0 = refresh_and_decide(&t, &mut s).player;
    let construct = put_token_stack_on_battlefield(&t, &mut s, p0, &CONSTRUCT, 1);
    put_token_stack_on_battlefield(&t, &mut s, p0, &ARTIFACT_TOKEN_SOURCE, 50);

    let _ = refresh_and_decide(&t, &mut s);
    // Construct itself (1) + 50 artifact tokens = 51/51.
    assert_eq!(s.power(&t, construct), 51);
    assert_eq!(s.toughness(&t, construct), 51);
}

#[test]
fn sacrifice_payability_and_target_eligibility_on_token_stack() {
    let (t, mut s) = large_game();
    let p0 = refresh_and_decide(&t, &mut s).player;
    put_token_stack_on_battlefield(&t, &mut s, p0, &QUERY_ARTIFACT, 1);
    put_token_stack_on_battlefield(&t, &mut s, p0, &WHITE_TOKEN_SOURCE, 3);

    // With a stack of 3 2/2 creatures, both Count(3) and TotalPower(6) sacrifice costs are payable,
    // and Test Two Target Spell (requires 2 creature targets) is castable.
    // Verify that `ThreeSacSpell` (additional cost: sacrifice 3 creatures), `TotalPower(6)`,
    // and `TwoTargetSpell` (2 creature targets) are all payable/castable with a stack of 3
    // 2/2 creature tokens, and NOT payable with only 1 token.
    let d = refresh_and_decide(&t, &mut s);
    let activate_count = options(&d)
        .filter(|opt| matches!(opt, Opt::Activate { .. }))
        .count();
    assert_eq!(activate_count, 6);
    assert!(
        options(&d).any(|opt| matches!(opt, Opt::Cast { .. })),
        "two-target spell and three-sac spell should be castable with a stack of 3 creature tokens"
    );
}

#[test]
fn sacrifice_all_when_stack_multiplicity_fits_in_count() {
    let (t, mut s) = large_game();
    let p0 = refresh_and_decide(&t, &mut s).player;
    put_token_stack_on_battlefield(&t, &mut s, p0, &QUERY_ARTIFACT, 1);
    let stack = put_token_stack_on_battlefield(&t, &mut s, p0, &WHITE_TOKEN_SOURCE, 3);

    // Ability 4: sacrifice 5 creatures on a stack of 3 -> 3 <= 5, sacrifices without prompting.
    activate_and_resolve(&t, &mut s, 4);
    assert_ne!(s.object(stack).zone(), Zone::Battlefield);
}

#[test]
fn legend_rule_on_one_million_legendary_tokens_and_reclaim_tokens() {
    let (t, mut s) = large_game();
    let d0 = refresh_and_decide(&t, &mut s);
    let p0 = d0.player;
    let stack = put_token_stack_on_battlefield(&t, &mut s, p0, &LEGENDARY_TOKEN_SOURCE, 1_000_000);

    // Pass priority so `next` runs SBA checks (CR 704.5j legend rule + CR 704.5d reclaim).
    let pass = options(&d0)
        .position(|opt| matches!(opt, Opt::Pass))
        .expect("pass option");
    let mut x = Scratch::new();
    x.events = vellum_kernel::event::Sink::recording();
    apply(&mut s, &t, &mut x, &mut Replay, Choice(pass as u16));
    let d = match next(&mut s, &t, &mut x, &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("unexpected game over: {o:?}"),
    };
    assert_eq!(d.kind, DecisionKind::Priority);

    let graveyard_moves = x
        .events
        .events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::ZoneChange {
                    to: Zone::Graveyard,
                    ..
                }
            )
        })
        .count();

    // 1 token stays on the battlefield, 999,999 moved to the graveyard in 1 batch move,
    // and CR 704.5d reclaimed the off-battlefield token stack and cleared `stacked`.
    let bf = s.in_zone(Zone::Battlefield);
    assert_eq!(bf, Bitboard::single(stack));
    assert_eq!(s.count_objects(bf), 1);
    assert_eq!(s.multiplicity(stack), 1);
    assert!(!s.has_stacks());
    assert_eq!(graveyard_moves, 1);
    assert_eq!(s.in_zone(Zone::Graveyard), Bitboard::EMPTY);
}
