//! Exact mana spent tracking on spells (`Amount::ManaSpent`, `Condition::SpentMana`) and
//! dynamic mana-value filters (`Filter::ManaValueAtMostOf`): total mana spent with X, taxes,
//! and free casts; per-color pip counts on hybrid spells (auto-pay and manual); zero-mana-spent
//! cast triggers; and `Small` -> `Large` overflow.

use vellum_card::{
    Ability, Amount, CardDef, CastingOption, Castings, Comparison, Condition, CopyChange,
    CopyException, Effect, ExceptIx, Face, FaceIx, Filter, ManaColor, ManaCost, ManaSet, Objects,
    Players, Replacement, RuleChange, SpellCost, Subtype, Trigger, Types, definition::Shape,
};

use super::cast::{Game, ISLAND, cast};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{
    CardTable, Choice, DecisionKind, Large, Layout, Opt, Payment, Profile, Replay, Scratch, Step,
    apply, next,
};

static SPENT_THIS: Amount = Amount::ManaSpent(Objects::This);
static COPY_FILTER: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::ManaValueAtMostOf(&SPENT_THIS),
]);

/// {X}{U} 1/1: "You may have this creature enter as a copy of any creature on the battlefield
/// with mana value less than or equal to the amount of mana spent to cast this creature, except
/// it's a Bird in addition to its other types."
static MOCKING: CardDef = CardDef {
    name: "Test Mocking",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{X}{U}"),
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::replacing(&Replacement::enter_as_copy(
            &COPY_FILTER,
            Some(ExceptIx::new(0)),
        ))],
        excepts: &[CopyException(&[CopyChange::AddSubtype(Subtype::Bird)])],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {X}{U} with free alternative cost ({0}) so we can test 0 mana spent on Mockingbird.
static FREE_MOCKING: CardDef = CardDef {
    name: "Test Free Mocking",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{X}{U}"),
        power: Some(1),
        toughness: Some(1),
        casting: &[CastingOption::Alternative {
            condition: None,
            cost: vellum_card::mana("{0}"),
            parts: &[],
        }],
        abilities: MOCKING.faces[0].abilities,
        excepts: MOCKING.faces[0].excepts,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TAX_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::More(1));

/// "Spells cost {1} more to cast."
static TAXER: CardDef = CardDef {
    name: "Test Taxer",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{1}{W}"),
        power: Some(2),
        toughness: Some(1),
        abilities: &[Ability::rule_change(&TAX_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {0} 0/1 creature.
static MV0: CardDef = CardDef {
    name: "Test MV0",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{0}"),
        power: Some(0),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {U} 1/2 creature.
static MV1: CardDef = CardDef {
    name: "Test MV1",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{U}"),
        power: Some(1),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {1}{U} 2/2 creature.
static MV2: CardDef = CardDef {
    name: "Test MV2",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{1}{U}"),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {2}{U} 3/3 creature.
static MV3: CardDef = CardDef {
    name: "Test MV3",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{2}{U}"),
        power: Some(3),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// {3}{R/G}{R/G} 4/4 with Evoke {R/G}{R/G}:
/// - When this enters, if {R}{R} was spent to cast it, you gain 3 life.
/// - When this enters, if {G}{G} was spent to cast it, you gain 5 life.
static VIBRANT: CardDef = CardDef {
    name: "Test Vibrant",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{3}{R/G}{R/G}"),
        power: Some(4),
        toughness: Some(4),
        casting: &[CastingOption::Evoke {
            cost: vellum_card::mana("{R/G}{R/G}"),
            parts: &[],
        }],
        abilities: &[
            Ability::triggered(&Trigger::ENTERS)
                .only_if(&Condition::SpentMana(vellum_card::mana("{R}{R}")))
                .effect(&Effect::GainLife {
                    player: Players::You,
                    amount: Amount::Fixed(3),
                }),
            Ability::triggered(&Trigger::ENTERS)
                .only_if(&Condition::SpentMana(vellum_card::mana("{G}{G}")))
                .effect(&Effect::GainLife {
                    player: Players::You,
                    amount: Amount::Fixed(5),
                }),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

const LARGE_HYBRID_COST: ManaCost = {
    let mut cost = vellum_card::mana("{1}{R/G}");
    cost.symbols[ManaColor::Red.index()] = 255;
    cost
};

static LARGE_HYBRID: CardDef = CardDef {
    name: "Test Large Hybrid",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: LARGE_HYBRID_COST,
        power: Some(4),
        toughness: Some(4),
        abilities: &[Ability::triggered(&Trigger::ENTERS)
            .only_if(&Condition::SpentMana(LARGE_HYBRID_COST))
            .effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::Fixed(3),
            })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "Whenever an opponent casts a spell, if no mana was spent to cast it, counter that spell."
static LAVINIA_TRIGGER: CardDef = CardDef {
    name: "Test Zero Counterer",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        cost: vellum_card::mana("{W}{U}"),
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            Ability::triggered(&Trigger::casts(Players::EachOpponent, Filter::Any))
                .only_if(&Condition::Compare(
                    Amount::ManaSpent(Objects::TriggeredOn),
                    Comparison::Equal,
                    Amount::Fixed(0),
                ))
                .effect(&Effect::Counter(Objects::TriggeredOn)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static FREE_SPELL: CardDef = CardDef {
    name: "Test Free Alt Spell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        cost: vellum_card::mana("{3}{U}{U}"),
        casting: &[CastingOption::Alternative {
            condition: None,
            cost: vellum_card::mana("{0}"),
            parts: &[],
        }],
        abilities: &[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(4),
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static ONE_MANA_SPELL: CardDef = CardDef {
    name: "Test One Mana Spell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        cost: vellum_card::mana("{U}"),
        abilities: &[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(4),
        })],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static MOUNTAIN: CardDef = CardDef {
    name: "Test Mountain",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Red))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static FOREST: CardDef = CardDef {
    name: "Test Forest",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &MOCKING,
    &FREE_MOCKING,
    &TAXER,
    &MV0,
    &MV1,
    &MV2,
    &MV3,
    &VIBRANT,
    &LARGE_HYBRID,
    &LAVINIA_TRIGGER,
    &FREE_SPELL,
    &ONE_MANA_SPELL,
    &ISLAND,
    &MOUNTAIN,
    &FOREST,
]);

const DECK: &[(u8, &str)] = &[
    (2, "Test Mocking"),
    (2, "Test Free Mocking"),
    (2, "Test Taxer"),
    (2, "Test MV0"),
    (2, "Test MV1"),
    (2, "Test MV2"),
    (2, "Test MV3"),
    (2, "Test Vibrant"),
    (2, LARGE_HYBRID.name),
    (2, "Test Zero Counterer"),
    (2, "Test Free Alt Spell"),
    (2, "Test One Mana Spell"),
    (8, "Test Island"),
    (6, "Test Mountain"),
    (6, "Test Forest"),
];

fn game(payment: Payment) -> Game {
    Game::with(
        &CARDS,
        DECK,
        Profile {
            payment,
            ..Profile::EXACT
        },
    )
}

fn life(g: &Game) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(g.me).life())
}

fn cast_alt(slot: Slot) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    }
}

fn copy_options(g: &mut Game) -> Vec<Slot> {
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::ChooseUpTo);
    (0..d.candidates.len())
        .filter_map(
            |i| match d.candidates.option(Choice(u16::try_from(i).unwrap())) {
                Some(Opt::Object(slot)) => Some(slot),
                _ => None,
            },
        )
        .collect()
}

#[test]
fn mockingbird_with_x_and_tax_counts_total_mana_spent() {
    let mut g = game(Payment::KeepMostPayable);
    for _ in 0..3 {
        g.give(g.me, ISLAND.name, Zone::Battlefield);
    }
    g.give(g.them, TAXER.name, Zone::Battlefield);
    let mv2 = g.give(g.them, MV2.name, Zone::Battlefield);
    let mv3 = g.give(g.them, MV3.name, Zone::Battlefield);
    let bird = g.give(g.me, MOCKING.name, Zone::Hand);

    // Cast {X}{U} with X = 1 under a {1} tax: total cost {2}{U}, 3 mana spent -> can copy MV 3.
    g.pick(cast(bird));
    assert_eq!(g.current().kind, DecisionKind::X);
    g.pick(Opt::Number(1));
    if g.current().kind == DecisionKind::PaymentPlan {
        g.pick(Opt::Plan(0));
    }
    g.pass_both();

    let options = copy_options(&mut g);
    assert!(
        options.contains(&mv2),
        "MV 2 should be eligible for 3 mana spent"
    );
    assert!(
        options.contains(&mv3),
        "MV 3 should be eligible for 3 mana spent"
    );
    g.pick(Opt::Object(mv3));
    assert_eq!(g.s.power(&g.t, bird), 3);
}

#[test]
fn mockingbird_cast_for_free_can_only_copy_mana_value_zero() {
    let mut g = game(Payment::KeepMostPayable);
    let mv0 = g.give(g.them, MV0.name, Zone::Battlefield);
    let mv1 = g.give(g.them, MV1.name, Zone::Battlefield);
    let bird = g.give(g.me, FREE_MOCKING.name, Zone::Hand);

    g.pick(cast_alt(bird));
    g.pass_both();

    let options = copy_options(&mut g);
    assert!(
        options.contains(&mv0),
        "MV 0 should be eligible for 0 mana spent"
    );
    assert!(
        !options.contains(&mv1),
        "MV 1 should not be eligible for 0 mana spent"
    );
}

#[test]
fn hybrid_per_color_pip_counts_fire_matching_etb_triggers() {
    // 1. Evoke with {R}{R} only: +3 life, not +5.
    {
        let mut g = game(Payment::KeepMostPayable);
        for _ in 0..2 {
            g.give(g.me, MOUNTAIN.name, Zone::Battlefield);
        }
        let vibrant = g.give(g.me, VIBRANT.name, Zone::Hand);
        let before = life(&g);
        g.pick(cast_alt(vibrant));
        if g.current().kind == DecisionKind::PaymentPlan {
            g.pick(Opt::Plan(0));
        }
        // Resolve spell, then order triggers (evoke sacrifice first to verify intervening-if
        // still resolves after the permanent leaves the battlefield).
        g.pass_both();
        if g.current().kind == DecisionKind::TriggerOrder {
            let opt = g.current().candidates.option(Choice(0)).expect("a trigger");
            g.pick(opt);
        }
        g.pass_both();
        g.pass_both();
        assert_eq!(life(&g) - before, 3);
    }

    // 2. Evoke with {G}{G} only: +5 life, not +3.
    {
        let mut g = game(Payment::KeepMostPayable);
        for _ in 0..2 {
            g.give(g.me, FOREST.name, Zone::Battlefield);
        }
        let vibrant = g.give(g.me, VIBRANT.name, Zone::Hand);
        let before = life(&g);
        g.pick(cast_alt(vibrant));
        if g.current().kind == DecisionKind::PaymentPlan {
            g.pick(Opt::Plan(0));
        }
        g.pass_both();
        if g.current().kind == DecisionKind::TriggerOrder {
            let opt = g.current().candidates.option(Choice(0)).expect("a trigger");
            g.pick(opt);
        }
        g.pass_both();
        g.pass_both();
        assert_eq!(life(&g) - before, 5);
    }

    // 3. Evoke with {R}{G}: neither trigger fires (0 life gained).
    {
        let mut g = game(Payment::KeepMostPayable);
        g.give(g.me, MOUNTAIN.name, Zone::Battlefield);
        g.give(g.me, FOREST.name, Zone::Battlefield);
        let vibrant = g.give(g.me, VIBRANT.name, Zone::Hand);
        let before = life(&g);
        g.pick(cast_alt(vibrant));
        if g.current().kind == DecisionKind::PaymentPlan {
            g.pick(Opt::Plan(0));
        }
        g.pass_both();
        g.pass_both();
        assert_eq!(life(&g) - before, 0);
    }

    // 4. Hardcast with {1}{R}{R}{G}{G} via manual one-at-a-time payment: BOTH triggers fire (+8).
    {
        let mut g = game(Payment::Manual);
        let m1 = g.give(g.me, MOUNTAIN.name, Zone::Battlefield);
        let m2 = g.give(g.me, MOUNTAIN.name, Zone::Battlefield);
        let f1 = g.give(g.me, FOREST.name, Zone::Battlefield);
        let f2 = g.give(g.me, FOREST.name, Zone::Battlefield);
        let i1 = g.give(g.me, ISLAND.name, Zone::Battlefield);
        let vibrant = g.give(g.me, VIBRANT.name, Zone::Hand);
        let before = life(&g);
        g.pick(cast(vibrant));
        let _ = (m1, m2, f1, f2, i1);
        for want in [
            ManaColor::Red,
            ManaColor::Red,
            ManaColor::Green,
            ManaColor::Green,
            ManaColor::Blue,
        ] {
            if g.current().kind != DecisionKind::ManaPayment {
                break;
            }
            let d = g.current();
            let opt = (0..d.candidates.len())
                .filter_map(|i| d.candidates.option(Choice(u16::try_from(i).unwrap())))
                .find(|opt| matches!(opt, Opt::Mana { color, .. } if *color == want))
                .expect("a mana source of the wanted color");
            g.pick(opt);
        }
        while g.current().kind == DecisionKind::ManaPayment {
            let opt = g
                .current()
                .candidates
                .option(Choice(0))
                .expect("a mana payment option");
            g.pick(opt);
        }
        g.pass_both();
        if g.current().kind == DecisionKind::TriggerOrder {
            let opt = g.current().candidates.option(Choice(0)).expect("a trigger");
            g.pick(opt);
        }
        g.pass_both();
        g.pass_both();
        assert_eq!(life(&g) - before, 8);
    }
}

#[test]
fn zero_mana_spent_cast_trigger_counters_free_spells_but_allows_paid_spells() {
    // 1. {0} creature spell is countered.
    {
        let mut g = game(Payment::KeepMostPayable);
        g.give(g.them, LAVINIA_TRIGGER.name, Zone::Battlefield);
        let mox = g.give(g.me, MV0.name, Zone::Hand);
        g.pick(cast(mox));
        g.pass_both();
        assert_eq!(g.s.object(mox).zone(), Zone::Graveyard);
    }

    // 2. Spell cast for free alternative cost is countered.
    {
        let mut g = game(Payment::KeepMostPayable);
        g.give(g.them, LAVINIA_TRIGGER.name, Zone::Battlefield);
        let free = g.give(g.me, FREE_SPELL.name, Zone::Hand);
        let before = life(&g);
        g.pick(cast_alt(free));
        g.pass_both();
        assert_eq!(g.s.object(free).zone(), Zone::Graveyard);
        assert_eq!(life(&g) - before, 0);
    }

    // 3. {U} spell with 1 mana spent is NOT countered and resolves.
    {
        let mut g = game(Payment::KeepMostPayable);
        g.give(g.them, LAVINIA_TRIGGER.name, Zone::Battlefield);
        g.give(g.me, ISLAND.name, Zone::Battlefield);
        let paid = g.give(g.me, ONE_MANA_SPELL.name, Zone::Hand);
        let before = life(&g);
        g.pick(cast(paid));
        if g.current().kind == DecisionKind::PaymentPlan {
            g.pick(Opt::Plan(0));
        }
        g.pass_both();
        assert_eq!(life(&g) - before, 4);
    }
}

#[test]
fn a_permanent_remembers_256_red_mana_and_meets_its_hybrid_requirement() {
    let mut g = game(Payment::KeepMostPayable);
    let me = g.me;
    let slot = g.give(me, LARGE_HYBRID.name, Zone::Hand);
    // Leave a land in hand so priority stops in this main phase after the trigger resolves.
    g.give(me, ISLAND.name, Zone::Hand);
    let mut s = g.s.widen();
    let slot = <Large as Layout>::Slot::from(slot);
    let before = s.player(me).life();
    s.add_mana(me, None, ManaColor::Red, 256).unwrap();
    s.add_mana(me, None, ManaColor::Colorless, 1).unwrap();

    let mut x = Scratch::new();
    let Step::Decide(d) = next(&mut s, &g.t, &mut x, &mut Replay) else {
        panic!("expected priority to cast the creature");
    };
    let cast = Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    };
    let choice = (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap()))
        .find(|&choice| d.candidates.option(choice) == Some(cast))
        .expect("a cast using 256 red and one colorless mana");
    apply(&mut s, &g.t, &mut x, &mut Replay, choice);
    loop {
        match next(&mut s, &g.t, &mut x, &mut Replay) {
            Step::Decide(d) => {
                if d.kind == DecisionKind::Priority && d.player == me && s.stack().is_empty() {
                    break;
                }
                apply(&mut s, &g.t, &mut x, &mut Replay, Choice(0));
            }
            Step::Over(outcome) => panic!("game ended while resolving the creature: {outcome:?}"),
        }
    }
    assert_eq!(s.object(slot).zone(), Zone::Battlefield);
    assert_eq!(s.mana_spent(slot), 257);
    assert_eq!(s.color_spent(slot, ManaColor::Red), 256);
    assert_eq!(s.color_spent(slot, ManaColor::Colorless), 1);
    assert_eq!(s.player(me).life() - before, 3);
}

#[test]
fn mana_spent_overflows_cleanly_from_small_to_large() {
    let mut g = game(Payment::KeepMostPayable);
    let slot = g.give(g.me, MV1.name, Zone::Battlefield);
    // Small stores L::Count as u8: 255 fits, adding 1 more returns Full.
    assert!(g.s.add_mana_spent(slot, 255).is_ok());
    assert_eq!(g.s.mana_spent(slot), 255);
    assert!(g.s.add_mana_spent(slot, 1).is_err());

    assert!(g.s.add_color_spent(slot, ManaColor::Red, 255).is_ok());
    assert_eq!(g.s.color_spent(slot, ManaColor::Red), 255);
    assert!(g.s.add_color_spent(slot, ManaColor::Red, 1).is_err());

    // Promote to Large: counts above 255 succeed without saturating.
    let mut large =
        g.s.try_relayout::<vellum_kernel::Large>(&g.t)
            .expect("relayout to Large");
    let large_slot = <vellum_kernel::Large as Layout>::Slot::from(slot);
    assert_eq!(large.mana_spent(large_slot), 255);
    assert!(large.add_mana_spent(large_slot, 45).is_ok());
    assert_eq!(large.mana_spent(large_slot), 300);

    assert_eq!(large.color_spent(large_slot, ManaColor::Red), 255);
    assert!(
        large
            .add_color_spent(large_slot, ManaColor::Red, 45)
            .is_ok()
    );
    assert_eq!(large.color_spent(large_slot, ManaColor::Red), 300);

    // Neither memo can accumulate beyond the u32 API, even in Large.
    large.add_mana_spent(large_slot, u32::MAX - 300).unwrap();
    assert!(large.add_mana_spent(large_slot, 1).is_err());
    assert_eq!(large.mana_spent(large_slot), u32::MAX);
    large
        .add_color_spent(large_slot, ManaColor::Red, u32::MAX - 300)
        .unwrap();
    assert!(
        large
            .add_color_spent(large_slot, ManaColor::Red, 1)
            .is_err()
    );
    assert_eq!(large.color_spent(large_slot, ManaColor::Red), u32::MAX);
}
