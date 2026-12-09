//! Batched trigger queuing, coalescing, stack-entry peeling, per-member Prowess resolution,
//! and O(1) closed-form linear batch resolution in `State<Large>`.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    add_counters, counter, create_copy, create_tokens, deal_damage_to, destroy, draw, gain_life,
    if_else, lose_life, mill, permanents, target, you,
};
use vellum_card::phrases::tap_and_sacrifice;
use vellum_card::{
    Ability, Amount, CardDef, Comparison, Condition, CounterKind, Face, Filter, Objects, Players,
    SpecIx, Subject, TargetSpec, Trigger, TriggerEvent, Types,
};
use vellum_kernel::format::Format;
use vellum_kernel::ids::LargeSlot;
use vellum_kernel::stacks::TriggerBatch as _;
use vellum_kernel::state::Zone;

use crate::facade::decision::Outcome;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, Seat, State, Step, TurnStep, apply, next,
};

use super::LAND;

macro_rules! creature_card {
    ($name:expr, $abilities:expr $(,)?) => {
        CardDef {
            name: $name,
            shape: Shape::Single,
            faces: &[Face {
                types: Types::CREATURE,
                power: Some(1),
                toughness: Some(1),
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
            tokens: &[],
        }
    };
}

macro_rules! ench_card {
    ($name:expr, $abilities:expr $(,)?) => {
        CardDef {
            name: $name,
            shape: Shape::Single,
            faces: &[Face {
                types: Types::ENCHANTMENT,
                abilities: $abilities,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
            tokens: &[],
        }
    };
}

mod zone_changes;

static INSECT_TOKEN: CardDef = creature_card!("Test Insect Token", &[]);
static SOLDIER_TOKEN: CardDef = creature_card!("Test Soldier Token", &[]);
static MONK_TOKEN: CardDef = creature_card!("Test Monk Token", &[Ability::prowess()]);

const LAND_YOU_CONTROL: Filter =
    Filter::All(&[Filter::Types(Types::LAND), Filter::Whose(&Players::You)]);
const YOUR_LANDS: Objects = permanents(LAND_YOU_CONTROL);
const SIX_OR_MORE_LANDS: Condition = Condition::Compare(
    Amount::Count(&YOUR_LANDS),
    Comparison::AtLeast,
    Amount::Fixed(6),
);

static SCUTE_SWARM: CardDef = CardDef {
    name: "Test Scute Swarm",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            Subject::A(LAND_YOU_CONTROL),
        ))
        .effect(&if_else(
            SIX_OR_MORE_LANDS,
            &create_copy(you(), Objects::This),
            &create_tokens(you(), &INSECT_TOKEN, 1),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[&INSECT_TOKEN],
};

static STRIP_MINE: CardDef = CardDef {
    name: "Test Strip Mine",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::activated(tap_and_sacrifice())
            .target(&TargetSpec::permanent(Filter::Types(Types::LAND)))
            .effect(&destroy(target()))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static SOUL_WARDEN: CardDef = creature_card!(
    "Test Soul Warden",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::Another(Filter::Types(Types::CREATURE)),
    ))
    .effect(&gain_life(you(), 1))],
);

const CREATURE_YOU_CONTROL: Filter =
    Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]);

static IMPACT_TREMORS: CardDef = ench_card!(
    "Test Impact Tremors",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::A(CREATURE_YOU_CONTROL),
    ))
    .effect(&deal_damage_to(Players::EachOpponent, 1))],
);

static STIFLE: CardDef = CardDef {
    name: "Test Stifle",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        has_mana_cost: true,
        abilities: &[Ability::spell()
            .target(&TargetSpec::ability())
            .effect(&counter(target()))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static NONCREATURE_SPELL: CardDef = CardDef {
    name: "Test Noncreature Spell",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::INSTANT,
        has_mana_cost: true,
        abilities: &[Ability::spell().effect(&gain_life(you(), 0))],
        ..Face::EMPTY
    }],
    tokens: &[&SOLDIER_TOKEN, &MONK_TOKEN],
};

static LOSE_LIFE_TRIGGER: CardDef = ench_card!(
    "Test Lose Life Trigger",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::A(CREATURE_YOU_CONTROL),
    ))
    .effect(&lose_life(Players::EachOpponent, 1))],
);

static TARGETED_LOSE_LIFE_TRIGGER: CardDef = ench_card!(
    "Test Targeted Lose Life Trigger",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::A(CREATURE_YOU_CONTROL),
    ))
    .target(&TargetSpec::player())
    .effect(&lose_life(Players::Target(SpecIx::new(0)), 1))],
);

static COUNTER_TRIGGER: CardDef = creature_card!(
    "Test Counter Trigger",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::Another(Filter::Types(Types::CREATURE)),
    ))
    .effect(&add_counters(Objects::This, CounterKind::PlusOne, 1))],
);

static MILL_TRIGGER: CardDef = ench_card!(
    "Test Mill Trigger",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::A(CREATURE_YOU_CONTROL),
    ))
    .effect(&mill(Players::EachOpponent, 1))],
);

static DRAW_TRIGGER: CardDef = ench_card!(
    "Test Draw Trigger",
    &[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        Subject::A(CREATURE_YOU_CONTROL),
    ))
    .effect(&draw(you(), 1))],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &INSECT_TOKEN,
    &SOLDIER_TOKEN,
    &MONK_TOKEN,
    &SCUTE_SWARM,
    &STRIP_MINE,
    &SOUL_WARDEN,
    &IMPACT_TREMORS,
    &STIFLE,
    &NONCREATURE_SPELL,
    &LOSE_LIFE_TRIGGER,
    &TARGETED_LOSE_LIFE_TRIGGER,
    &COUNTER_TRIGGER,
    &MILL_TRIGGER,
    &DRAW_TRIGGER,
]);

const DECK: &Decklist = &[
    (40, "Test Land"),
    (2, "Test Scute Swarm"),
    (2, "Test Strip Mine"),
    (2, "Test Soul Warden"),
    (2, "Test Impact Tremors"),
    (4, "Test Stifle"),
    (4, "Test Noncreature Spell"),
    (2, "Test Lose Life Trigger"),
    (2, "Test Targeted Lose Life Trigger"),
    (2, "Test Counter Trigger"),
    (2, "Test Mill Trigger"),
    (2, "Test Draw Trigger"),
];

fn large_game() -> (GameTable, State<Large>) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::<Large>::deal(&t, 7, Profile::EXACT).unwrap();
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

fn pass_priority(t: &GameTable, s: &mut State<Large>) -> Step<Large> {
    let mut x = Scratch::new();
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                let idx = options(&d)
                    .position(|opt| opt == Opt::Pass)
                    .expect("pass option");
                apply(s, t, &mut x, &mut Replay, Choice(idx as u16));
                return next(s, t, &mut x, &mut Replay);
            }
            Step::Decide(_) => {
                apply(s, t, &mut x, &mut Replay, Choice(0));
            }
            over @ Step::Over(_) => return over,
        }
    }
}

fn decide_priority_of(t: &GameTable, s: &mut State<Large>, who: Seat) -> Decision<Large> {
    let mut x = Scratch::new();
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority && d.player == who => return d,
            Step::Decide(d) if d.kind == DecisionKind::Priority => {
                let idx = options(&d)
                    .position(|opt| opt == Opt::Pass)
                    .expect("pass option");
                apply(s, t, &mut x, &mut Replay, Choice(idx as u16));
            }
            Step::Decide(_) => apply(s, t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("unexpected game over waiting for {who:?}: {o:?}"),
        }
    }
}

fn decide_priority(t: &GameTable, s: &mut State<Large>) -> Decision<Large> {
    let mut x = Scratch::new();
    loop {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(d) if d.kind == DecisionKind::Priority => return d,
            Step::Decide(_) => apply(s, t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("unexpected game over: {o:?}"),
        }
    }
}

fn resolve_stack(t: &GameTable, s: &mut State<Large>) {
    let mut x = Scratch::new();
    while !s.stack().is_empty() || !s.triggers().is_empty() {
        match next(s, t, &mut x, &mut Replay) {
            Step::Decide(_) => apply(s, t, &mut x, &mut Replay, Choice(0)),
            Step::Over(o) => panic!("unexpected game over while resolving stack: {o:?}"),
        }
    }
}

fn put_card(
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

fn create_tokens_via_rules(
    t: &GameTable,
    s: &mut State<Large>,
    controller: Seat,
    def: &'static CardDef,
    count: u64,
) {
    let mut sink = vellum_kernel::event::Sink::off();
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
}

fn total_by_name(t: &GameTable, s: &State<Large>, name: &str) -> u64 {
    s.battlefield()
        .iter()
        .filter(|&&slot| t.def(s.definition(slot).record(t).0).name == name)
        .map(|&slot| s.multiplicity(slot))
        .sum()
}

fn slots_by_name(t: &GameTable, s: &State<Large>, name: &str) -> usize {
    s.battlefield()
        .iter()
        .filter(|&&slot| t.def(s.definition(slot).record(t).0).name == name)
        .count()
}

#[test]
fn scute_swarm_doubles_to_one_million_across_20_landfalls() {
    let (t, mut s) = large_game();
    let p0 = Seat::P0;
    put_card(&t, &mut s, p0, &SCUTE_SWARM, Zone::Battlefield);
    for _ in 0..5 {
        put_card(&t, &mut s, p0, &LAND, Zone::Battlefield);
    }

    for landfall in 1..=20u32 {
        // Advance to P0's precombat main with an empty stack.
        let mut x = Scratch::new();
        loop {
            if s.turn().active() == p0
                && s.turn().step() == TurnStep::PrecombatMain
                && s.stack().is_empty()
                && s.triggers().is_empty()
                && s.player(p0).lands_played() == 0
            {
                break;
            }
            match next(&mut s, &t, &mut x, &mut Replay) {
                Step::Decide(_) => apply(&mut s, &t, &mut x, &mut Replay, Choice(0)),
                Step::Over(o) => panic!("unexpected game over on landfall {landfall}: {o:?}"),
            }
        }
        // Ensure a land is in P0's hand and play it.
        let land = put_card(&t, &mut s, p0, &LAND, Zone::Hand);
        let d = decide(&t, &mut s);
        choose(&t, &mut s, &d, |opt| opt == Opt::PlayLand(land));
        resolve_stack(&t, &mut s);

        let expected = 1u64 << landfall;
        assert_eq!(
            total_by_name(&t, &s, SCUTE_SWARM.name),
            expected,
            "landfall {landfall} should double Scute Swarms to {expected}"
        );
        // Advance past P0's turn so cleanup/untap coalesce token stacks.
        if landfall < 20 {
            let turn_num = s.turn().number();
            loop {
                if s.turn().number() > turn_num {
                    break;
                }
                match next(&mut s, &t, &mut x, &mut Replay) {
                    Step::Decide(_) => apply(&mut s, &t, &mut x, &mut Replay, Choice(0)),
                    Step::Over(o) => panic!("unexpected game over advancing turn: {o:?}"),
                }
            }
        }
    }

    assert_eq!(total_by_name(&t, &s, SCUTE_SWARM.name), 1_048_576);
    assert!(
        slots_by_name(&t, &s, SCUTE_SWARM.name) <= 45,
        "1,048,576 Scute Swarms should occupy O(landfalls) stacked slots, got {}",
        slots_by_name(&t, &s, SCUTE_SWARM.name)
    );
}

#[test]
fn strip_mine_interrupts_between_scute_swarm_triggers() {
    let (t, mut s) = large_game();
    let (p0, p1) = (Seat::P0, Seat::P1);
    put_card(&t, &mut s, p0, &SCUTE_SWARM, Zone::Battlefield);
    for _ in 0..5 {
        put_card(&t, &mut s, p0, &LAND, Zone::Battlefield);
    }
    let _strip_mine = put_card(&t, &mut s, p1, &STRIP_MINE, Zone::Battlefield);

    // Spawn 100 stacked Scute Swarm tokens (1 slot of multiplicity 100 + 1 original card).
    create_tokens_via_rules(&t, &mut s, p0, &SCUTE_SWARM, 100);
    assert_eq!(total_by_name(&t, &s, SCUTE_SWARM.name), 101);

    // Play 6th land: 2 triggers fire (1 for original card, 1 batched count=100 for token stack).
    let sixth_land = put_card(&t, &mut s, p0, &LAND, Zone::Hand);
    let d = decide(&t, &mut s);
    choose(&t, &mut s, &d, |opt| opt == Opt::PlayLand(sixth_land));

    // Put both waiting triggers on the stack (pick the single-copy original on top so it resolves first).
    while !s.triggers().is_empty() {
        let d = decide(&t, &mut s);
        if d.kind == DecisionKind::TriggerOrder {
            // Put the batched count=100 trigger on the stack first (bottom), single copy second (top).
            let batch_idx = s
                .triggers()
                .iter()
                .position(|tr| tr.batch.count() == 100)
                .unwrap_or(0);
            choose(
                &t,
                &mut s,
                &d,
                |opt| matches!(opt, Opt::Trigger(i) if usize::from(i) == batch_idx),
            );
        } else {
            let mut x = Scratch::new();
            apply(&mut s, &t, &mut x, &mut Replay, Choice(0));
        }
    }
    assert_eq!(s.stack().len(), 2);
    assert_eq!(s.stack()[0].batch.count(), 100);
    assert_eq!(s.stack()[1].batch.count(), 1);

    // Resolve the top (1-copy) Scute Swarm trigger -> 102 Scute Swarms.
    while s.stack().len() > 1 {
        let _ = pass_priority(&t, &mut s);
    }
    assert_eq!(total_by_name(&t, &s, SCUTE_SWARM.name), 102);
    assert_eq!(s.stack().len(), 1);
    assert_eq!(s.stack()[0].batch.count(), 100);

    // P1 interrupts with Strip Mine targeting P0's 6th land before the 100-copy batch resolves.
    let d = decide_priority_of(&t, &mut s, p1);
    choose_with(
        &t,
        &mut s,
        &d,
        |s, opt| matches!(opt, Opt::Activate { slot, .. } if s.card_def(&t, slot).is_some_and(|c| c.name == STRIP_MINE.name)),
    );
    let d = decide(&t, &mut s);
    assert_eq!(d.kind, DecisionKind::Target);
    let mut x = Scratch::new();
    apply(&mut s, &t, &mut x, &mut Replay, Choice(0));

    // Resolve Strip Mine + the remaining batched Scute Swarm trigger.
    resolve_stack(&t, &mut s);

    // Strip Mine dropped P0 to 5 lands before the 100-copy batch resolved, so it made 100 Insects!
    assert_eq!(total_by_name(&t, &s, SCUTE_SWARM.name), 102);
    assert_eq!(total_by_name(&t, &s, INSECT_TOKEN.name), 100);
    assert_eq!(slots_by_name(&t, &s, INSECT_TOKEN.name), 1);
}

#[test]
fn one_million_soul_warden_triggers_gain_one_million_life() {
    let (t, mut s) = large_game();
    let p0 = Seat::P0;
    put_card(&t, &mut s, p0, &SOUL_WARDEN, Zone::Battlefield);

    // Create 1,000,000 Soldier tokens in 1 stacked slot -> 1 PendingTrigger with count == 1_000_000.
    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].batch.count(), 1_000_000);

    let _ = decide(&t, &mut s); // puts the single waiting trigger on the stack silently
    assert_eq!(s.stack().len(), 1);
    assert_eq!(s.stack()[0].batch.count(), 1_000_000);

    resolve_stack(&t, &mut s);
    assert_eq!(s.player(p0).life(), 1_000_020);
}

#[test]
fn self_observing_another_trigger_scales_by_ms_times_ms_minus_one() {
    let (t, mut s) = large_game();
    let p0 = Seat::P0;

    // Create 1,000 stacked Soul Warden tokens simultaneously -> 1,000 * 999 = 999,000 triggers.
    create_tokens_via_rules(&t, &mut s, p0, &SOUL_WARDEN, 1_000);
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].batch.count(), 999_000);

    let _ = decide(&t, &mut s);
    assert_eq!(s.stack().len(), 1);
    assert_eq!(s.stack()[0].batch.count(), 999_000);

    resolve_stack(&t, &mut s);
    assert_eq!(s.player(p0).life(), 999_020);
}

#[test]
fn impact_tremors_lethal_short_circuit() {
    let (t, mut s) = large_game();
    let (p0, p1) = (Seat::P0, Seat::P1);
    put_card(&t, &mut s, p0, &IMPACT_TREMORS, Zone::Battlefield);

    // Create 1,000,000 Soldier tokens -> 1 batched Impact Tremors trigger of count 1,000,000.
    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    let _ = decide(&t, &mut s);
    assert_eq!(s.stack().len(), 1);
    assert_eq!(s.stack()[0].batch.count(), 1_000_000);

    // Both players pass -> short-circuits at 20 damage and ends the game via CR 704.5a.
    let _ = pass_priority(&t, &mut s);
    let step = pass_priority(&t, &mut s);
    assert_eq!(step, Step::Over(Outcome::Win(p0)));
    assert_eq!(s.player(p1).life(), 0);
}

#[test]
fn one_million_prowess_monks_get_plus_one_once_and_stifle_splits_one() {
    let (t, mut s) = large_game();
    let (p0, p1) = (Seat::P0, Seat::P1);

    // Create 1,000,000 stacked Monk tokens with Prowess.
    create_tokens_via_rules(&t, &mut s, p0, &MONK_TOKEN, 1_000_000);
    assert_eq!(total_by_name(&t, &s, MONK_TOKEN.name), 1_000_000);
    assert_eq!(slots_by_name(&t, &s, MONK_TOKEN.name), 1);

    // Cast first noncreature spell -> 1 batched Prowess trigger (count=1_000_000, per_member=true).
    let spell1 = put_card(&t, &mut s, p0, &NONCREATURE_SPELL, Zone::Hand);
    let d = decide_priority(&t, &mut s);
    choose(
        &t,
        &mut s,
        &d,
        |opt| matches!(opt, Opt::Cast { slot, .. } if slot == spell1),
    );
    let _ = decide_priority(&t, &mut s);
    let prowess_entry = s.stack().last().expect("prowess on stack");
    assert_eq!(prowess_entry.batch.count(), 1_000_000);
    assert!(prowess_entry.batch.per_member());

    resolve_stack(&t, &mut s);
    assert_eq!(slots_by_name(&t, &s, MONK_TOKEN.name), 1);
    let monk_slot = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| t.def(s.definition(slot).record(&t).0).name == MONK_TOKEN.name)
        .unwrap();
    assert_eq!({ s.derived(monk_slot).power }, 2);
    assert_eq!({ s.derived(monk_slot).toughness }, 2);

    // Cast second noncreature spell; P1 Stifles 1 copy of the batched Prowess trigger.
    let _spell2 = put_card(&t, &mut s, p0, &NONCREATURE_SPELL, Zone::Hand);
    let _stifle = put_card(&t, &mut s, p1, &STIFLE, Zone::Hand);
    let d = decide_priority_of(&t, &mut s, p0);
    choose_with(
        &t,
        &mut s,
        &d,
        |s, opt| matches!(opt, Opt::Cast { slot, .. } if s.card_def(&t, slot).is_some_and(|c| c.name == NONCREATURE_SPELL.name)),
    );
    let d = decide_priority_of(&t, &mut s, p1);
    choose_with(
        &t,
        &mut s,
        &d,
        |s, opt| matches!(opt, Opt::Cast { slot, .. } if s.card_def(&t, slot).is_some_and(|c| c.name == STIFLE.name)),
    );
    // The lone ability on the stack is targeted silently; Stifle is now on top of the stack.

    resolve_stack(&t, &mut s);

    // 999,999 Monks got the second +1/+1 (3/3) and 1 Monk was split cleanly and stayed 2/2.
    let mut pts: Vec<(u64, i64, i64)> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&slot| t.def(s.definition(slot).record(&t).0).name == MONK_TOKEN.name)
        .map(|slot| {
            (
                s.multiplicity(slot),
                s.derived(slot).power,
                s.derived(slot).toughness,
            )
        })
        .collect();
    pts.sort_unstable();
    assert_eq!(pts, vec![(1, 2, 2), (999_999, 3, 3)]);
}

#[test]
fn stifling_one_copy_of_batched_trigger_leaves_count_minus_one() {
    let (t, mut s) = large_game();
    let (p0, p1) = (Seat::P0, Seat::P1);
    put_card(&t, &mut s, p0, &SOUL_WARDEN, Zone::Battlefield);
    let _stifle = put_card(&t, &mut s, p1, &STIFLE, Zone::Hand);

    create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
    // Soul Warden trigger (count == 1_000_000) goes on the stack; P1 responds with Stifle.
    let d = decide_priority_of(&t, &mut s, p1);
    choose_with(
        &t,
        &mut s,
        &d,
        |s, opt| matches!(opt, Opt::Cast { slot, .. } if s.card_def(&t, slot).is_some_and(|c| c.name == STIFLE.name)),
    );
    // Target is chosen silently since Soul Warden's trigger is the only ability on the stack.
    let _ = decide(&t, &mut s);

    // Stack now has: [Soul Warden batch (999_999), peeled Soul Warden (1), Stifle].
    assert_eq!(s.stack().len(), 3);
    assert_eq!(s.stack()[0].batch.count(), 999_999);
    assert_eq!(s.stack()[1].batch.count(), 1);

    // Resolve Stifle -> counters the peeled copy, leaving 999_999 on the stack.
    while s.stack().len() > 1 {
        let _ = pass_priority(&t, &mut s);
    }
    assert_eq!(s.stack().len(), 1);
    assert_eq!(s.stack()[0].batch.count(), 999_999);

    resolve_stack(&t, &mut s);
    assert_eq!(s.player(p0).life(), 1_000_019);
}

#[test]
fn linear_batch_lose_life_counters_mill_draw_and_large_targeted_pile() {
    // 1. LoseLife SBA short-circuit.
    {
        let (t, mut s) = large_game();
        let (p0, p1) = (Seat::P0, Seat::P1);
        put_card(&t, &mut s, p0, &LOSE_LIFE_TRIGGER, Zone::Battlefield);
        create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
        let _ = pass_priority(&t, &mut s);
        let step = pass_priority(&t, &mut s);
        assert_eq!(step, Step::Over(Outcome::Win(p0)));
        assert_eq!(s.player(p1).life(), 0);
    }

    // 2. Non-Lore AddCounters in O(1).
    {
        let (t, mut s) = large_game();
        let p0 = Seat::P0;
        let grower = put_card(&t, &mut s, p0, &COUNTER_TRIGGER, Zone::Battlefield);
        create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
        resolve_stack(&t, &mut s);
        assert_eq!(s.counters_of(grower, CounterKind::PlusOne), 1_000_000);
    }

    // 3. Mill clamped to library size in O(1).
    {
        let (t, mut s) = large_game();
        let (p0, p1) = (Seat::P0, Seat::P1);
        put_card(&t, &mut s, p0, &MILL_TRIGGER, Zone::Battlefield);
        let lib_before = s.library(p1).len();
        assert!(lib_before > 0);
        create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
        resolve_stack(&t, &mut s);
        assert_eq!(s.library(p1).len(), 0);
    }

    // 4. Draw empty-library SBA short-circuit (CR 704.5b).
    {
        let (t, mut s) = large_game();
        let (p0, p1) = (Seat::P0, Seat::P1);
        put_card(&t, &mut s, p0, &DRAW_TRIGGER, Zone::Battlefield);
        create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
        let _ = pass_priority(&t, &mut s);
        let step = pass_priority(&t, &mut s);
        assert_eq!(step, Step::Over(Outcome::Win(p1)));
        assert_eq!(s.library(p0).len(), 0);
    }

    // 5. Large targeted trigger pile (1,000,000 targeted LoseLife triggers) resolves without
    //    overflowing `decisions_per_turn`.
    {
        let (t, mut s) = large_game();
        let (p0, p1) = (Seat::P0, Seat::P1);
        put_card(
            &t,
            &mut s,
            p0,
            &TARGETED_LOSE_LIFE_TRIGGER,
            Zone::Battlefield,
        );
        create_tokens_via_rules(&t, &mut s, p0, &SOLDIER_TOKEN, 1_000_000);
        // Target P1 once for the huge 1,000,000-count targeted batch.
        let d = decide(&t, &mut s);
        choose(&t, &mut s, &d, |opt| opt == Opt::Player(p1));
        assert_eq!(s.stack().len(), 1);
        assert_eq!(s.stack()[0].batch.count(), 1_000_000);
        let _ = pass_priority(&t, &mut s);
        let step = pass_priority(&t, &mut s);
        assert_eq!(step, Step::Over(Outcome::Win(p0)));
        assert_eq!(s.player(p1).life(), 0);
    }
}
