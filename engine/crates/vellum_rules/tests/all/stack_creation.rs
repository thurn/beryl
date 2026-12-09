//! Stackable token creation, non-stackable exclusions, eager copy-on-write splits on partial selection,
//! board-wide operations without splitting, and coalescing on untap/cleanup in `State<Large>`.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{creature, destroy, gain_life, unless, you};
use vellum_card::{
    Ability, Amount, CardDef, Cost, CostAction, CostPart, Effect, Face, Filter, Governed,
    LayerSpec, ManaColor, ManaCost, ManaSet, Measure, Modification, Objects, PlayerRules, Players,
    Replacement, RuleChange, SpecIx, Subtype, SubtypeWords, Subtypes, TargetSpec, Types, When,
    Zone as CardZone,
};
use vellum_kernel::format::Format;
use vellum_kernel::ids::LargeSlot;
use vellum_kernel::stacks::TokenMultiplicity as _;
use vellum_kernel::state::Zone;

use crate::facade::card::Chosen;
use crate::facade::replacement::event::Event;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, Seat, State, Step, apply, next,
};

use super::LAND;

static SOLDIER_TOKEN: CardDef = CardDef {
    name: "Test Soldier Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ARTIFACTS_YOU_CONTROL: Amount = Amount::Count(&Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::ARTIFACT), Filter::Whose(&Players::You)]),
});

static SELF_STATIC_LAYER: LayerSpec = LayerSpec {
    affected: Objects::This,
    condition: None,
    modifications: &[Modification::ModifyPtBy(
        &ARTIFACTS_YOU_CONTROL,
        &ARTIFACTS_YOU_CONTROL,
    )],
};

static SELF_STATIC_TOKEN: CardDef = CardDef {
    name: "Test Self Static Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(0),
        toughness: Some(0),
        abilities: &[Ability::static_ability(&SELF_STATIC_LAYER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ANTHEM_LAYER: LayerSpec = LayerSpec {
    affected: Objects::All {
        zone: CardZone::Battlefield,
        filter: Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]),
    },
    condition: None,
    modifications: &[Modification::ModifyPt(1, 1)],
};

static NON_SELF_STATIC_TOKEN: CardDef = CardDef {
    name: "Test Non-Self Static Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::static_ability(&ANTHEM_LAYER)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static REPLACEMENT_TOKEN: CardDef = CardDef {
    name: "Test Replacement Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::replacing(&Replacement::ENTERS_TAPPED)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static NO_MAX_HAND_RULE: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Player(PlayerRules::NO_MAXIMUM_HAND_SIZE),
    when: When::AsUsual,
};

static RULE_TOKEN: CardDef = CardDef {
    name: "Test Rule Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::rule_change(&NO_MAX_HAND_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static AURA_TOKEN: CardDef = CardDef {
    name: "Test Aura Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Aura])),
        abilities: &[Ability::spell().targeting(&[TargetSpec::creature()])],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TREASURE_TOKEN: CardDef = CardDef {
    name: "Test Treasure Token",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE]),
            ManaSet::one(ManaColor::Red),
        )],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static MAKE_HUNDRED_SOLDIERS: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &SOLDIER_TOKEN,
    count: Amount::Fixed(100),
};

static MAKE_TEN_CONSTRUCTS: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &SELF_STATIC_TOKEN,
    count: Amount::Fixed(10),
};

static MAKE_THREE_ANTHEMS: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &NON_SELF_STATIC_TOKEN,
    count: Amount::Fixed(3),
};

static MAKE_THREE_REPLACEMENTS: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &REPLACEMENT_TOKEN,
    count: Amount::Fixed(3),
};

static MAKE_THREE_RULES: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &RULE_TOKEN,
    count: Amount::Fixed(3),
};

static MAKE_TWO_AURAS: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &AURA_TOKEN,
    count: Amount::Fixed(2),
};

static MAKE_HUNDRED_TREASURES: Effect = Effect::CreateTokens {
    player: Players::You,
    token: &TREASURE_TOKEN,
    count: Amount::Fixed(100),
};

static SPAWNER_ARTIFACT: CardDef = CardDef {
    name: "Test Spawner Artifact",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::NONE).effect(&MAKE_HUNDRED_SOLDIERS),
            Ability::activated(Cost::NONE).effect(&MAKE_TEN_CONSTRUCTS),
            Ability::activated(Cost::NONE).effect(&MAKE_THREE_ANTHEMS),
            Ability::activated(Cost::NONE).effect(&MAKE_THREE_REPLACEMENTS),
            Ability::activated(Cost::NONE).effect(&MAKE_THREE_RULES),
            Ability::activated(Cost::NONE).effect(&MAKE_TWO_AURAS),
            Ability::activated(Cost::NONE).effect(&MAKE_HUNDRED_TREASURES),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[
        &SOLDIER_TOKEN,
        &SELF_STATIC_TOKEN,
        &NON_SELF_STATIC_TOKEN,
        &REPLACEMENT_TOKEN,
        &RULE_TOKEN,
        &AURA_TOKEN,
        &TREASURE_TOKEN,
    ],
};

static DESTROY_ONE_TARGET: Effect = destroy(Objects::Target(SpecIx::new(0)));
static DESTROY_ALL_CREATURES: Effect = destroy(Objects::All {
    zone: CardZone::Battlefield,
    filter: Filter::Types(Types::CREATURE),
});
static TAP_ONE_TARGET: Effect = Effect::Tap(Objects::Target(SpecIx::new(0)));

static KILL_ONE_SPELL: CardDef = CardDef {
    name: "Test Kill One",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::creature()])
            .effect(&DESTROY_ONE_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static KILL_TWO_SPELL: CardDef = CardDef {
    name: "Test Kill Two",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec {
                count: 2,
                ..TargetSpec::creature()
            }])
            .effect(&DESTROY_ONE_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static SAC_THREE_SPELL: CardDef = CardDef {
    name: "Test Sac Three",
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

static OPTIONAL_SACRIFICE: CardDef = vellum_card::definition::card(
    "Test Optional Sacrifice",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&unless(
            &gain_life(you(), 1),
            you(),
            Cost::of_parts(&[CostPart::sacrifice(creature())]),
        ))])],
);

static AURA_SPELL: CardDef = CardDef {
    name: "Test Aura Spell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        subtypes: SubtypeWords::new(Subtypes::of(&[Subtype::Aura])),
        abilities: &[Ability::spell().targeting(&[TargetSpec::creature()])],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static WRATH_SPELL: CardDef = CardDef {
    name: "Test Wrath",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&DESTROY_ALL_CREATURES)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TAP_ONE_SPELL: CardDef = CardDef {
    name: "Test Tap One",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::creature()])
            .effect(&TAP_ONE_TARGET)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static RED_THREE_SPELL: CardDef = CardDef {
    name: "Test Red Three",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        cost: ManaCost::new(0, [0, 0, 0, 3, 0, 0]),
        has_mana_cost: true,
        abilities: &[Ability::spell().effect(&gain_life(you(), 3))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &SPAWNER_ARTIFACT,
    &SOLDIER_TOKEN,
    &SELF_STATIC_TOKEN,
    &NON_SELF_STATIC_TOKEN,
    &REPLACEMENT_TOKEN,
    &RULE_TOKEN,
    &AURA_TOKEN,
    &TREASURE_TOKEN,
    &KILL_ONE_SPELL,
    &KILL_TWO_SPELL,
    &SAC_THREE_SPELL,
    &OPTIONAL_SACRIFICE,
    &AURA_SPELL,
    &WRATH_SPELL,
    &TAP_ONE_SPELL,
    &RED_THREE_SPELL,
]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (4, "Test Spawner Artifact"),
    (4, "Test Kill One"),
    (4, "Test Kill Two"),
    (4, "Test Sac Three"),
    (4, OPTIONAL_SACRIFICE.name),
    (4, "Test Aura Spell"),
    (4, "Test Wrath"),
    (4, "Test Tap One"),
    (4, "Test Red Three"),
];

fn large_game() -> (GameTable, State<Large>) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::<Large>::deal(&t, 7, Profile::EXACT).unwrap();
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

fn decide(t: &GameTable, s: &mut State<Large>) -> Decision<Large> {
    let mut x = Scratch::new();
    match next(s, t, &mut x, &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("unexpected game over: {o:?}"),
    }
}

fn options(d: &Decision<Large>) -> impl Iterator<Item = Opt<Large>> + '_ {
    (0..d.len()).filter_map(|i| d.candidates.option(Choice(i as u16)))
}

fn put_card_in_zone(
    t: &GameTable,
    s: &mut State<Large>,
    owner: Seat,
    def: &CardDef,
    to: Zone,
) -> LargeSlot {
    let slot = s
        .library(owner)
        .iter()
        .copied()
        .chain(s.hand_by_definition(owner).as_slice().iter().copied())
        .find(|&slot| s.card_def(t, slot).is_some_and(|c| c.name == def.name))
        .expect("card in player's library or hand");
    if s.object(slot).zone() != to {
        s.move_object(
            &mut vellum_kernel::event::Sink::off(),
            slot,
            to,
            vellum_kernel::zone::Place::Top,
        )
        .unwrap();
    }
    slot
}

fn activate_spawner(t: &GameTable, s: &mut State<Large>, ability_ix: usize) -> Vec<Event<Large>> {
    let d = decide(t, s);
    let player = d.player;
    let first_act = options(&d)
        .position(|opt| matches!(opt, Opt::Activate { .. }))
        .expect("spawner activate option");
    let mut x = Scratch::new();
    x.events = vellum_kernel::event::Sink::recording();
    apply(
        s,
        t,
        &mut x,
        &mut Replay,
        Choice((first_act + ability_ix) as u16),
    );
    let mut recorded = Vec::new();
    loop {
        recorded.extend_from_slice(x.events.events());
        x.events = vellum_kernel::event::Sink::recording();
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d)
                if d.kind == DecisionKind::Priority
                    && d.player == player
                    && s.stack().is_empty() =>
            {
                recorded.extend_from_slice(x.events.events());
                break;
            }
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                let pass = options(&d)
                    .position(|opt| matches!(opt, Opt::Pass))
                    .expect("pass");
                apply(s, t, &mut x, &mut Replay, Choice(pass as u16));
            }
            Step::Decide(_) => {
                apply(s, t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    recorded
}

fn cast_and_resolve(
    t: &GameTable,
    s: &mut State<Large>,
    spell_slot: LargeSlot,
) -> Vec<Event<Large>> {
    let d = decide(t, s);
    let player = d.player;
    let cast = options(&d)
        .position(|opt| matches!(opt, Opt::Cast { slot, .. } if slot == spell_slot))
        .expect("cast option for spell");
    let mut x = Scratch::new();
    x.events = vellum_kernel::event::Sink::recording();
    apply(s, t, &mut x, &mut Replay, Choice(cast as u16));
    let mut recorded = Vec::new();
    loop {
        recorded.extend_from_slice(x.events.events());
        x.events = vellum_kernel::event::Sink::recording();
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d)
                if d.kind == DecisionKind::Priority
                    && d.player == player
                    && s.stack().is_empty() =>
            {
                recorded.extend_from_slice(x.events.events());
                break;
            }
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                let pass = options(&d)
                    .position(|opt| matches!(opt, Opt::Pass))
                    .expect("pass");
                apply(s, t, &mut x, &mut Replay, Choice(pass as u16));
            }
            Step::Decide(_) => {
                apply(s, t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
    recorded
}

fn create_tokens_via_rules(
    t: &GameTable,
    s: &mut State<Large>,
    controller: Seat,
    def: &'static CardDef,
    count: u64,
) -> Vec<Event<Large>> {
    let mut sink = vellum_kernel::event::Sink::recording();
    let what = vellum_rules::zones::tokens::predefined(t, def);
    let mut game = vellum_rules::game::Game::new(s, t, &mut sink);
    vellum_rules::zones::tokens::create(
        &mut game,
        controller,
        what,
        count,
        vellum_rules::zones::tokens::TokenEntry::default(),
    )
    .unwrap();
    sink.events().to_vec()
}

fn creature_slots(s: &State<Large>) -> Vec<LargeSlot> {
    s.battlefield()
        .iter()
        .copied()
        .filter(|&slot| s.derived(slot).types.contains(Types::CREATURE))
        .collect()
}

#[test]
fn create_one_million_stackable_tokens_and_self_static_tokens() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);

    let events = create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    let soldiers = creature_slots(&s);
    assert_eq!(
        soldiers.len(),
        1,
        "1,000,000 stackable tokens use 1 pool slot"
    );
    assert_eq!(s.multiplicity(soldiers[0]), 1_000_000);
    assert!(s.has_stacks());

    let etb_count: u64 = events
        .iter()
        .filter_map(|e| match *e {
            Event::ZoneChange {
                to: Zone::Battlefield,
                multiplicity,
                ..
            } => Some(multiplicity.get()),
            _ => None,
        })
        .sum();
    assert_eq!(etb_count, 1_000_000);

    // Also verify Effect::CreateTokens via an activated ability stacks into 1 slot.
    activate_spawner(&t, &mut s, 0);
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 2);
    let hundred_slot = creatures
        .into_iter()
        .find(|&slot| slot != soldiers[0])
        .unwrap();
    assert_eq!(s.multiplicity(hundred_slot), 100);

    // Self-only static (`Objects::This`, like Urza's Saga Construct) also stacks.
    activate_spawner(&t, &mut s, 1);
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 3);
    let construct_slot = creatures
        .into_iter()
        .find(|&slot| slot != soldiers[0] && slot != hundred_slot)
        .unwrap();
    assert_eq!(s.multiplicity(construct_slot), 10);
}

#[test]
fn non_stackable_tokens_allocate_individual_slots() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);

    // Non-self static layer effect (anthem) -> 3 individual slots.
    activate_spawner(&t, &mut s, 2);
    assert_eq!(creature_slots(&s).len(), 3);
    assert!(!s.has_stacks());

    // Replacement effect token -> 3 more individual slots.
    activate_spawner(&t, &mut s, 3);
    assert_eq!(creature_slots(&s).len(), 6);
    assert!(!s.has_stacks());

    // Player-rule modifier token -> 3 more individual slots.
    activate_spawner(&t, &mut s, 4);
    assert_eq!(creature_slots(&s).len(), 9);
    assert!(!s.has_stacks());

    // Aura token (ChoosesAsEnters) -> 2 individual enchantment slots attached to creatures.
    activate_spawner(&t, &mut s, 5);
    let aura_count = s
        .battlefield()
        .iter()
        .filter(|&&slot| s.derived(slot).types.contains(Types::ENCHANTMENT))
        .count();
    assert_eq!(aura_count, 2);
    assert!(!s.has_stacks());
}

#[test]
fn target_one_and_two_tokens_from_one_million_stack() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);
    let kill_one = put_card_in_zone(&t, &mut s, p0, &KILL_ONE_SPELL, Zone::Hand);
    let kill_two = put_card_in_zone(&t, &mut s, p0, &KILL_TWO_SPELL, Zone::Hand);

    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    assert_eq!(s.count_objects(s.in_zone(Zone::Battlefield)), 1_000_001);

    // Target 1 token from the stack and destroy it -> 999,999 remain in 1 slot.
    cast_and_resolve(&t, &mut s, kill_one);
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 1);
    assert_eq!(s.multiplicity(creatures[0]), 999_999);

    // Target 2 tokens from the stack and destroy both -> 999,997 remain in 1 slot.
    cast_and_resolve(&t, &mut s, kill_two);
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 1);
    assert_eq!(s.multiplicity(creatures[0]), 999_997);
}

#[test]
fn sacrifice_three_tokens_for_cost_from_one_million_stack() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);
    let sac_three = put_card_in_zone(&t, &mut s, p0, &SAC_THREE_SPELL, Zone::Hand);

    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    cast_and_resolve(&t, &mut s, sac_three);

    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 1);
    assert_eq!(s.multiplicity(creatures[0]), 999_997);
}

#[test]
fn optional_sacrifice_takes_one_token_from_the_only_eligible_stack() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    let spell = put_card_in_zone(&t, &mut s, p0, &OPTIONAL_SACRIFICE, Zone::Hand);
    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);

    let life = s.player(p0).life();
    cast_and_resolve(&t, &mut s, spell);
    assert_eq!(s.player(p0).life(), life);
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 1);
    assert_eq!(s.multiplicity(creatures[0]), 999_999);
}

#[test]
fn attach_aura_to_one_token_from_one_million_stack() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);
    let aura = put_card_in_zone(&t, &mut s, p0, &AURA_SPELL, Zone::Hand);

    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    cast_and_resolve(&t, &mut s, aura);

    let creatures = creature_slots(&s);
    assert_eq!(
        creatures.len(),
        2,
        "1 enchanted token peeled from the stack"
    );
    let attached_to = s.object(aura).attached_to().expect("aura attached");
    assert_eq!(s.multiplicity(attached_to), 1);
    let rest = creatures
        .into_iter()
        .find(|&slot| slot != attached_to)
        .unwrap();
    assert_eq!(s.multiplicity(rest), 999_999);
}

#[test]
fn pay_mana_with_stacked_treasure_tokens() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);
    let red_three = put_card_in_zone(&t, &mut s, p0, &RED_THREE_SPELL, Zone::Hand);

    // Create 1,000,000 Treasure tokens in 1 slot, then cast {R}{R}{R} using 3 of them.
    create_tokens_via_rules(&t, &mut s, p0, &TREASURE_TOKEN, 1_000_000);
    let life_before = s.player(p0).life();
    cast_and_resolve(&t, &mut s, red_three);

    assert_eq!(s.player(p0).life(), life_before + 3);
    let treasures: Vec<_> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&slot| s.object(slot).is_token())
        .collect();
    assert_eq!(treasures.len(), 1);
    assert_eq!(s.multiplicity(treasures[0]), 999_997);
}

#[test]
fn board_wipe_one_million_tokens_without_splitting() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);
    let wrath = put_card_in_zone(&t, &mut s, p0, &WRATH_SPELL, Zone::Hand);

    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    let events = cast_and_resolve(&t, &mut s, wrath);

    assert!(creature_slots(&s).is_empty());
    assert!(!s.has_stacks());
    let gy_events: Vec<u64> = events
        .iter()
        .filter_map(|e| match *e {
            Event::ZoneChange {
                from: Zone::Battlefield,
                to: Zone::Graveyard,
                multiplicity,
                ..
            } => Some(multiplicity.get()),
            _ => None,
        })
        .collect();
    assert_eq!(gy_events, vec![1_000_000]);
}

#[test]
fn coalesce_split_stacks_on_untap() {
    let (t, mut s) = large_game();
    let p0 = decide(&t, &mut s).player;
    put_card_in_zone(&t, &mut s, p0, &SPAWNER_ARTIFACT, Zone::Battlefield);
    let tap_one = put_card_in_zone(&t, &mut s, p0, &TAP_ONE_SPELL, Zone::Hand);

    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    create_tokens_via_rules(&t, &mut s, p0, &NON_SELF_STATIC_TOKEN, 2);
    cast_and_resolve(&t, &mut s, tap_one);

    // 1 tapped Soldier peeled off, 999,999 untapped Soldiers, plus 2 unstacked anthem tokens.
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 4);
    assert_eq!(
        s.count_objects(creatures.iter().copied().collect()),
        1_000_002
    );

    // Advance turns by passing priority until p0's next turn (after p0's untap step).
    let start_turn = s.turn().number();
    let mut x = Scratch::new();
    loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if s.turn().active() == p0 && s.turn().number() > start_turn {
                    break;
                }
                let choice = if d.kind == DecisionKind::Priority {
                    options(&d)
                        .position(|opt| matches!(opt, Opt::Pass))
                        .unwrap_or(0)
                } else {
                    0
                };
                apply(&mut s, &t, &mut x, &mut Replay, Choice(choice as u16));
            }
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }

    // After p0's untap step, the Soldiers coalesced back into 1 stack of 1,000,000 while the
    // two non-stackable anthem tokens remained 2 separate unstacked slots.
    let creatures = creature_slots(&s);
    assert_eq!(creatures.len(), 3);
    let mut mults: Vec<u64> = creatures.iter().map(|&slot| s.multiplicity(slot)).collect();
    mults.sort_unstable();
    assert_eq!(mults, vec![1, 1, 1_000_000]);
}
