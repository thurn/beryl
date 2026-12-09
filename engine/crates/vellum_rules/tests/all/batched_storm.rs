//! Batched Storm / `CopySpell` spell copies, O(1) closed-form spell-copy resolution,
//! countering and retargeting peeled copies, non-stacked trigger coalescing on insert,
//! `captured_words` deduplication, and `decisions_per_turn` budget preservation.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    counter, create_tokens, gain_life, lose_life, mill, sequence, target, target_player, you,
};
use vellum_card::{
    Ability, Amount, CardDef, Colors, Effect, Face, Filter, Players, Recipients, Subject,
    TargetSpec, Trigger, TriggerEvent, Types, Words,
};
use vellum_kernel::format::Format;
use vellum_kernel::ids::LargeSlot;
use vellum_kernel::stacks::{Batch, TriggerBatch as _};
use vellum_kernel::state::{AbilityRef, PendingTrigger, TriggerInfo, Zone};
use vellum_kernel::trackers::Count;

use crate::facade::decision::Outcome;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, Seat, State, Step, TurnStep, apply, next,
};

use super::LAND;

static GOBLIN_TOKEN: CardDef = CardDef {
    name: "Test Goblin Token",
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

static EMPTY_THE_WARRENS: CardDef = CardDef {
    name: "Test Empty the Warrens",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[
            Ability::spell().effect(&create_tokens(you(), &GOBLIN_TOKEN, 2)),
            Ability::storm(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[&GOBLIN_TOKEN],
};

static TENDRILS_OF_AGONY: CardDef = CardDef {
    name: "Test Tendrils of Agony",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[
            Ability::spell()
                .target(&TargetSpec::player())
                .effect(&sequence(&[
                    lose_life(target_player(), 2),
                    gain_life(you(), 2),
                ])),
            Ability::storm(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static GRAPESHOT: CardDef = CardDef {
    name: "Test Grapeshot",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[
            Ability::spell()
                .target(&TargetSpec::any_target())
                .effect(&Effect::DealDamage {
                    to: Recipients::Both(target_player(), target()),
                    amount: Amount::Fixed(1),
                }),
            Ability::storm(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BRAIN_FREEZE: CardDef = CardDef {
    name: "Test Brain Freeze",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[
            Ability::spell()
                .target(&TargetSpec::player())
                .effect(&mill(target_player(), 3)),
            Ability::storm(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static COUNTERSPELL: CardDef = CardDef {
    name: "Test Counterspell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static LIFE_ENCHANTMENT: CardDef = CardDef {
    name: "Test Life Enchantment",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            Subject::A(Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::You),
            ])),
        ))
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &GOBLIN_TOKEN,
    &EMPTY_THE_WARRENS,
    &TENDRILS_OF_AGONY,
    &GRAPESHOT,
    &BRAIN_FREEZE,
    &COUNTERSPELL,
    &LIFE_ENCHANTMENT,
]);

const DECK: &Decklist = &[
    (40, "Test Land"),
    (4, "Test Empty the Warrens"),
    (4, "Test Tendrils of Agony"),
    (4, "Test Grapeshot"),
    (4, "Test Brain Freeze"),
    (4, "Test Counterspell"),
    (4, "Test Life Enchantment"),
];

fn large_game() -> (GameTable, State<Large>) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::<Large>::deal(&t, 11, Profile::EXACT).unwrap();
    let mut x = Scratch::new();
    loop {
        match next(&mut s, &t, &mut x, &mut Replay) {
            Step::Decide(d)
                if d.kind == DecisionKind::Priority
                    && d.player == Seat::P0
                    && s.turn().active() == Seat::P0
                    && s.turn().step() == TurnStep::PrecombatMain =>
            {
                break;
            }
            Step::Decide(_) => apply(&mut s, &t, &mut x, &mut Replay, Choice(0)),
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

fn choose_with(
    t: &GameTable,
    s: &mut State<Large>,
    d: &Decision<Large>,
    pred: impl Fn(&State<Large>, Opt<Large>) -> bool,
) {
    let idx = options(d).position(|opt| pred(s, opt)).unwrap_or_else(|| {
        panic!(
            "expected option in decision {:?} for {:?}",
            d.kind, d.player
        )
    });
    let mut x = Scratch::new();
    apply(s, t, &mut x, &mut Replay, Choice(idx as u16));
}

fn choose(
    t: &GameTable,
    s: &mut State<Large>,
    d: &Decision<Large>,
    pred: impl Fn(Opt<Large>) -> bool,
) {
    choose_with(t, s, d, |_, opt| pred(opt));
}

fn pass_one_priority(t: &GameTable, s: &mut State<Large>) -> Step<Large> {
    let mut x = Scratch::new();
    match next(s, t, &mut x, &mut Replay) {
        Step::Decide(d) if d.kind == DecisionKind::Priority => {
            let idx = options(&d)
                .position(|opt| opt == Opt::Pass)
                .expect("pass option");
            apply(s, t, &mut x, &mut Replay, Choice(idx as u16));
            next(s, t, &mut x, &mut Replay)
        }
        Step::Decide(d) => panic!("expected Priority decision, got {:?}", d.kind),
        over @ Step::Over(_) => over,
    }
}

fn resolve_stack(t: &GameTable, s: &mut State<Large>) {
    let mut x = Scratch::new();
    while !s.stack().is_empty() || !s.triggers().is_empty() {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                let idx = options(&d)
                    .position(|opt| opt == Opt::Pass)
                    .expect("pass option");
                apply(s, t, &mut x, &mut Replay, Choice(idx as u16));
            }
            Step::Decide(_) => apply(s, t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("unexpected game over while resolving stack: {o:?}"),
        }
    }
}

fn put_card(
    t: &GameTable,
    s: &mut State<Large>,
    who: Seat,
    def: &CardDef,
    zone: Zone,
) -> LargeSlot {
    let slot = s
        .library(who)
        .iter()
        .copied()
        .chain(s.hand_by_definition(who).as_slice().iter().copied())
        .find(|&slot| s.card_def(t, slot).is_some_and(|c| c.name == def.name))
        .unwrap_or_else(|| panic!("no {} in {:?}'s library or hand", def.name, who));
    if s.object(slot).zone() != zone {
        s.move_object(
            &mut vellum_kernel::event::Sink::off(),
            slot,
            zone,
            vellum_kernel::zone::Place::Top,
        )
        .unwrap();
    }
    slot
}

fn bump_storm_count(t: &GameTable, s: &mut State<Large>, who: Seat, count: u64) {
    for _ in 0..count {
        s.count(t, Count::SpellsCast, who).unwrap();
    }
}

fn cast_from_hand(t: &GameTable, s: &mut State<Large>, who: Seat, slot: LargeSlot) {
    let mut x = Scratch::new();
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority && d.player == who => {
                choose(
                    t,
                    s,
                    &d,
                    |opt| matches!(opt, Opt::Cast { slot: sl, .. } if sl == slot),
                );
                return;
            }
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                choose(t, s, &d, |opt| opt == Opt::Pass);
            }
            Step::Decide(_) => apply(s, t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
}

#[test]
fn storm_empty_the_warrens_creates_twenty_thousand_stacked_tokens_in_one_slot() {
    let (t, mut s) = large_game();
    let p0 = Seat::P0;
    let spell = put_card(&t, &mut s, p0, &EMPTY_THE_WARRENS, Zone::Hand);
    bump_storm_count(&t, &mut s, p0, 10_000);

    cast_from_hand(&t, &mut s, p0, spell);
    // Stack has [Empty the Warrens, Storm trigger]. Pass priority to resolve Storm.
    while !s.triggers().is_empty() || s.stack().last().is_some_and(|e| e.spell().is_none()) {
        let _ = pass_one_priority(&t, &mut s);
    }

    // Storm created 10,000 copies in 1 batched StackEntry (1 pool slot), not 10,000 slots.
    assert_eq!(s.stack().len(), 2);
    assert_eq!(s.stack()[0].batch.count(), 1);
    assert_eq!(s.stack()[1].batch.count(), 10_000);
    s.check_invariants(&t).unwrap();

    resolve_stack(&t, &mut s);
    s.check_invariants(&t).unwrap();

    let goblins: Vec<LargeSlot> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&slot| t.def(s.definition(slot).record(&t).0).name == GOBLIN_TOKEN.name)
        .collect();
    assert!(goblins.len() <= 2);
    let total_goblins: u64 = goblins.iter().map(|&slot| s.multiplicity(slot)).sum();
    assert_eq!(total_goblins, 20_002);
}

#[test]
fn storm_tendrils_and_grapeshot_short_circuit_on_lethal() {
    // 1. Tendrils of Agony: Sequence([LoseLife(target, 2), GainLife(you, 2)]), Storm 10,000.
    {
        let (t, mut s) = large_game();
        let (p0, p1) = (Seat::P0, Seat::P1);
        let spell = put_card(&t, &mut s, p0, &TENDRILS_OF_AGONY, Zone::Hand);
        bump_storm_count(&t, &mut s, p0, 10_000);

        cast_from_hand(&t, &mut s, p0, spell);
        // Choose P1 as target of the original Tendrils.
        let d = decide(&t, &mut s);
        choose(&t, &mut s, &d, |opt| opt == Opt::Player(p1));
        // Resolve Storm trigger; keep P1 as target on the single retarget prompt.
        let step = loop {
            let step = pass_one_priority(&t, &mut s);
            if matches!(
                step,
                Step::Decide(ref d) if d.kind == DecisionKind::Target
            ) {
                break step;
            }
        };
        let Step::Decide(d) = step else {
            unreachable!();
        };
        choose(&t, &mut s, &d, |opt| opt == Opt::Player(p1));

        assert_eq!(s.stack().len(), 2);
        assert_eq!(s.stack()[1].batch.count(), 10_000);
        s.check_invariants(&t).unwrap();

        // Resolving the batched copies short-circuits at lethal (k = 10 -> P1 at 0, P0 at 40).
        let step = loop {
            let step = pass_one_priority(&t, &mut s);
            if matches!(step, Step::Over(_)) {
                break step;
            }
        };
        assert_eq!(step, Step::Over(Outcome::Win(p0)));
        assert_eq!(s.player(p1).life(), 0);
        assert_eq!(s.player(p0).life(), 40);
    }

    // 2. Grapeshot: DealDamage(any target, 1), Storm 10,000.
    {
        let (t, mut s) = large_game();
        let (p0, p1) = (Seat::P0, Seat::P1);
        let spell = put_card(&t, &mut s, p0, &GRAPESHOT, Zone::Hand);
        bump_storm_count(&t, &mut s, p0, 10_000);

        cast_from_hand(&t, &mut s, p0, spell);
        let d = decide(&t, &mut s);
        choose(&t, &mut s, &d, |opt| opt == Opt::Player(p1));
        // Resolve Storm trigger; keep P1 as target.
        let step = loop {
            let step = pass_one_priority(&t, &mut s);
            if matches!(
                step,
                Step::Decide(ref d) if d.kind == DecisionKind::Target
            ) {
                break step;
            }
        };
        let Step::Decide(d) = step else {
            unreachable!();
        };
        choose(&t, &mut s, &d, |opt| opt == Opt::Player(p1));

        assert_eq!(s.stack().len(), 2);
        assert_eq!(s.stack()[1].batch.count(), 10_000);
        s.check_invariants(&t).unwrap();

        let step = loop {
            let step = pass_one_priority(&t, &mut s);
            if matches!(step, Step::Over(_)) {
                break step;
            }
        };
        assert_eq!(step, Step::Over(Outcome::Win(p0)));
        assert_eq!(s.player(p1).life(), 0);
    }
}

#[test]
fn storm_brain_freeze_retargets_one_copy_and_mills_remaining_batch_in_o1() {
    let (t, mut s) = large_game();
    let (p0, p1) = (Seat::P0, Seat::P1);
    let spell = put_card(&t, &mut s, p0, &BRAIN_FREEZE, Zone::Hand);
    let p0_lib_before = s.library(p0).len();
    assert!(!s.library(p1).is_empty());
    bump_storm_count(&t, &mut s, p0, 10_000);

    cast_from_hand(&t, &mut s, p0, spell);
    let d = decide(&t, &mut s);
    choose(&t, &mut s, &d, |opt| opt == Opt::Player(p1));

    // Resolve Storm trigger: retarget 1 copy to P0, then keep remaining 9,999 on P1.
    let step = loop {
        let step = pass_one_priority(&t, &mut s);
        if matches!(
            step,
            Step::Decide(ref d) if d.kind == DecisionKind::Target
        ) {
            break step;
        }
    };
    let Step::Decide(d1) = step else {
        unreachable!();
    };
    choose(&t, &mut s, &d1, |opt| opt == Opt::Player(p0));

    let d2 = decide(&t, &mut s);
    assert_eq!(d2.kind, DecisionKind::Target);
    choose(&t, &mut s, &d2, |opt| opt == Opt::Player(p1));

    // Stack: [original (1, P1), peeled copy (1, P0), batched copies (9,999, P1)].
    assert_eq!(s.stack().len(), 3);
    assert_eq!(s.stack()[0].batch.count(), 1);
    assert_eq!(s.stack()[1].batch.count(), 1);
    assert_eq!(s.stack()[2].batch.count(), 9_999);
    s.check_invariants(&t).unwrap();

    resolve_stack(&t, &mut s);
    s.check_invariants(&t).unwrap();
    assert_eq!(s.library(p1).len(), 0);
    assert_eq!(s.library(p0).len(), p0_lib_before - 3);
}

#[test]
fn countering_one_batched_storm_copy_peels_one_and_leaves_rest_batched() {
    let (t, mut s) = large_game();
    let (p0, p1) = (Seat::P0, Seat::P1);
    let warrens = put_card(&t, &mut s, p0, &EMPTY_THE_WARRENS, Zone::Hand);
    let counterspell = put_card(&t, &mut s, p1, &COUNTERSPELL, Zone::Hand);
    bump_storm_count(&t, &mut s, p0, 10_000);

    cast_from_hand(&t, &mut s, p0, warrens);
    // Resolve Storm trigger -> [Empty the Warrens (1), batched copies (10,000)].
    while !s.triggers().is_empty() || s.stack().last().is_some_and(|e| e.spell().is_none()) {
        let _ = pass_one_priority(&t, &mut s);
    }
    assert_eq!(s.stack().len(), 2);
    assert_eq!(s.stack()[1].batch.count(), 10_000);
    let batch_slot = s.stack()[1].spell().expect("batched spell copy").slot;

    // P0 passes; P1 responds with Counterspell targeting the batched copy.
    cast_from_hand(&t, &mut s, p1, counterspell);
    let d = decide(&t, &mut s);
    assert_eq!(d.kind, DecisionKind::Target);
    let idx = (0..d.len())
        .position(|i| {
            let c = Choice(i as u16);
            d.candidates.object(c) == Some(batch_slot)
                || d.candidates.option(c) == Some(Opt::Object(batch_slot))
        })
        .expect("batched spell copy in Counterspell target candidates");
    let mut x = Scratch::new();
    apply(&mut s, &t, &mut x, &mut Replay, Choice(idx as u16));

    // Peeling 1 copy leaves 9,999 batched below the peeled 1-copy and Counterspell on top.
    assert_eq!(s.stack().len(), 4);
    assert_eq!(s.stack()[0].batch.count(), 1);
    assert_eq!(s.stack()[1].batch.count(), 9_999);
    assert_eq!(s.stack()[2].batch.count(), 1);
    assert_eq!(s.stack()[3].batch.count(), 1);
    s.check_invariants(&t).unwrap();

    // Resolve Counterspell -> counters the peeled copy, leaving 9,999 + original.
    while s.stack().len() > 2 {
        let _ = pass_one_priority(&t, &mut s);
    }
    assert_eq!(s.stack().len(), 2);
    assert_eq!(s.stack()[1].batch.count(), 9_999);

    resolve_stack(&t, &mut s);
    s.check_invariants(&t).unwrap();
    let goblins: Vec<LargeSlot> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&slot| t.def(s.definition(slot).record(&t).0).name == GOBLIN_TOKEN.name)
        .collect();
    assert!(goblins.len() <= 2);
    let total_goblins: u64 = goblins.iter().map(|&slot| s.multiplicity(slot)).sum();
    assert_eq!(total_goblins, 20_000);
}

#[test]
fn non_stacked_ten_thousand_triggers_coalesce_without_stall_and_words_deduplicate() {
    // 1. 10,000 identical triggers from a non-stacked source coalesce on insert in State<Large>
    //    and resolve in O(1) without tripping Budgets::decisions_per_turn.
    {
        let (t, mut s) = large_game();
        let p0 = Seat::P0;
        let source_slot = put_card(&t, &mut s, p0, &LIFE_ENCHANTMENT, Zone::Battlefield);
        assert_eq!(s.multiplicity(source_slot), 1);

        let card = s.copiable(source_slot).record(&t).0;
        let tr = PendingTrigger {
            of: AbilityRef {
                source: Some(s.object_ref(source_slot)),
                card,
                controller: p0.into(),
                ..AbilityRef::default()
            },
            info: TriggerInfo::default(),
            words: None,
            batch: Batch::default(),
        };

        let decisions_before = s.budgets().decisions;
        for _ in 0..10_000 {
            s.queue_trigger(tr).unwrap();
        }
        assert_eq!(s.triggers().len(), 1);
        assert_eq!(s.triggers()[0].batch.count(), 10_000);

        resolve_stack(&t, &mut s);
        s.check_invariants(&t).unwrap();
        assert_eq!(s.player(p0).life(), 10_020);
        assert!(
            s.budgets().decisions - decisions_before < 50,
            "batched resolution should use O(1) decisions, used {}",
            s.budgets().decisions - decisions_before
        );
    }

    // 2. >255 triggers with identical captured Words share 1 captured_words index (no u8 overflow).
    {
        let (t, mut s) = large_game();
        let p0 = Seat::P0;
        let source_slot = put_card(&t, &mut s, p0, &LIFE_ENCHANTMENT, Zone::Battlefield);
        let card = s.copiable(source_slot).record(&t).0;
        let words = Words::NONE.changing_color(Colors::WHITE, Colors::BLUE);

        let mut first_ix = None;
        for _ in 0..300 {
            let ix = s.capture_ability_words(words).unwrap();
            match first_ix {
                None => first_ix = Some(ix),
                Some(prev) => assert_eq!(ix, prev),
            }
            let tr = PendingTrigger {
                of: AbilityRef {
                    source: Some(s.object_ref(source_slot)),
                    card,
                    controller: p0.into(),
                    ..AbilityRef::default()
                },
                info: TriggerInfo::default(),
                words: Some(ix),
                batch: Batch::default(),
            };
            s.queue_trigger(tr).unwrap();
        }
        assert_eq!(first_ix, Some(1));
        assert_eq!(s.triggers().len(), 1);
        assert_eq!(s.triggers()[0].batch.count(), 300);

        resolve_stack(&t, &mut s);
        s.check_invariants(&t).unwrap();
        assert_eq!(s.player(p0).life(), 320);
    }
}
