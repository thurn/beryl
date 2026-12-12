//! "When you cycle this card" (CR 702.29c), X in a cycling cost (CR 107.3a), and the X/X
//! tokens such an ability or a cast trigger creates ("create an X/X blue Shark creature token
//! with flying"), with test cards of Shark Typhoon's shape.
//!
//! The caller is an enchantment with "Whenever you cast a noncreature spell, create an X/X
//! Shark, where X is that spell's mana value", "Cycling {X}{1}" and "When you cycle this card,
//! create an X/X Shark".

use vellum_card::effect::build::{
    add_counters, counter, create_copy, discard, exile, gain_life, sequence, target,
    typecycling_search, you,
};
use vellum_card::{
    Ability, AbilityIx, Amount, CardDef, CounterKind, Effect, Face, Filter, Keywords, ManaCost,
    ObjectAbility, Objects, Players, Replacement, SizedTokens, Subtype, TargetSpec, Trigger, Types,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    vellum_card::prelude::card(name, std::slice::from_ref(face))
}

/// A flying Shark whose power and toughness are each its X.
static SHARK: CardDef = card(
    "Test Shark",
    &Face::EMPTY
        .types(Types::CREATURE)
        .power_toughness(0, 0)
        .keywords(Keywords::FLYING)
        .abilities(&[Ability::sized_by_x()]),
);

static CAST_SHARK: SizedTokens = SizedTokens {
    player: Players::You,
    token: &SHARK,
    count: Amount::Fixed(1),
    size: Amount::ManaValue(Objects::TriggeredOn),
};

static CYCLED_SHARK: SizedTokens = SizedTokens {
    size: Amount::X,
    ..CAST_SHARK
};

/// Shark Typhoon's shape, with a cycling cost of {X}{1}.
static CALLER: CardDef = card(
    "Test Shark Caller",
    &Face::EMPTY
        .cost(ManaCost::generic(6))
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::casts(
                Players::You,
                Filter::Not(&Filter::Types(Types::CREATURE)),
            ))
            .effect(&Effect::CreateSizedTokens(&CAST_SHARK)),
            Ability::cycling(vellum_card::prelude::mana("{X}{1}")),
            Ability::when_cycled(&Effect::CreateSizedTokens(&CYCLED_SHARK)),
        ]),
)
.creating(&[&SHARK]);

/// "Plainscycling {1}. When you cycle this card, you gain 5 life."
static PLAINSCYCLER: CardDef = card(
    "Test Plainscycler",
    &Face::EMPTY
        .cost(ManaCost::generic(3))
        .types(Types::CREATURE)
        .power_toughness(2, 2)
        .abilities(&[
            Ability::typecycling(
                ManaCost::generic(1),
                &typecycling_search(Filter::Subtype(Subtype::Plains)),
            ),
            Ability::when_cycled(&gain_life(you(), 5)),
        ]),
);

/// "Cycling {1}" alone.
static CYCLER: CardDef = card(
    "Test Cycler",
    &Face::EMPTY
        .cost(ManaCost::generic(2))
        .types(Types::SORCERY)
        .abilities(&[Ability::cycling(ManaCost::generic(1))]),
);

/// "Whenever you discard a card, you gain 1 life": what "cycle or discard" is.
static MOURNER: CardDef = card(
    "Test Mourner",
    &Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::triggered(&Trigger::discards(Players::You)).effect(&gain_life(you(), 1))
        ]),
);

/// "Whenever a player cycles another card, you gain 2 life."
static WATCHER: CardDef = card(
    "Test Cycle Watcher",
    &Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(&Trigger::cycles(
            Players::EachPlayer,
            vellum_card::Subject::A(Filter::Any),
        ))
        .effect(&gain_life(you(), 2))]),
);

/// Rest in Peace's replacement: "If a card or token would be put into a graveyard from
/// anywhere, exile it instead."
static EXILER: CardDef = card(
    "Test Exiler",
    &Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(&Replacement::put_into(
            &Filter::Any,
            Zone::Graveyard,
            Zone::Exile,
        ))]),
);

/// Stifle: "Counter target activated or triggered ability."
static STIFLE: CardDef = card(
    "Test Stifle",
    &Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::ability())
            .effect(&counter(target()))]),
);

/// A sorcery costing {X}: "You gain X life."
static BLAZE: CardDef = card(
    "Test X Sorcery",
    &Face::EMPTY
        .cost(ManaCost::X)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::X,
        })]),
);

/// Fractured Identity's shape: "Exile target nonland permanent. You create a token that's a
/// copy of it."
static IDENTITY: CardDef = card(
    "Test Identity",
    &Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::permanent(Filter::Not(&Filter::Types(
                Types::LAND,
            ))))
            .effect(&sequence(&[exile(target()), create_copy(you(), target())]))]),
);

/// "Put two +1/+1 counters on target creature."
static GROW: CardDef = card(
    "Test Grow",
    &Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::creature())
            .effect(&add_counters(target(), CounterKind::PlusOne, 2))]),
);

/// "Discard a card."
static LOOT: CardDef = card(
    "Test Discard",
    &Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&discard(you(), 1))]),
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &CALLER,
    &PLAINSCYCLER,
    &CYCLER,
    &MOURNER,
    &WATCHER,
    &EXILER,
    &STIFLE,
    &BLAZE,
    &IDENTITY,
    &GROW,
    &LOOT,
]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Shark Caller"),
    (1, "Test Plainscycler"),
    (1, "Test Cycler"),
    (1, "Test Mourner"),
    (1, "Test Cycle Watcher"),
    (1, "Test Exiler"),
    (1, "Test Stifle"),
    (1, "Test X Sorcery"),
    (1, "Test Identity"),
    (1, "Test Grow"),
    (1, "Test Discard"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn lands(g: &mut Game, n: u8) {
    for _ in 0..n {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
}

fn life(g: &Game) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(g.me).life())
}

fn hand(g: &Game) -> u64 {
    g.s.count_objects(g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Hand)))
}

/// The Sharks on the battlefield, by power and toughness.
fn sharks(g: &mut Game) -> Vec<(i64, i64)> {
    let _ = g.current();
    let mut found: Vec<(i64, i64)> = (g.s.battlefield().iter())
        .filter(|&&slot| g.s.definition_name(&g.t, slot) == SHARK.name)
        .map(|&slot| {
            let d = g.s.derived(slot);
            (
                vellum_kernel::Number::to_i64(d.power),
                vellum_kernel::Number::to_i64(d.toughness),
            )
        })
        .collect();
    found.sort_unstable();
    found
}

/// Activates the cycling ability (the face's ability `ability`) of `card` in `me`'s hand,
/// paying `x` for X when it asks.
fn cycle(g: &mut Game, card: Slot, ability: u8, x: Option<u8>) {
    g.pick(Opt::Activate {
        slot: card,
        ability: ObjectAbility::Own(AbilityIx::new(ability)),
    });
    if let Some(x) = x {
        assert_eq!(g.current().kind, DecisionKind::X);
        g.pick(Opt::Number(x));
    }
}

/// Both players pass until the stack is empty.
fn settle(g: &mut Game) {
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
}

/// The trigger goes on the stack above the cycling ability and resolves first: the Shark is
/// there before the card is drawn.
#[test]
fn the_cycling_trigger_resolves_before_the_draw() {
    let mut g = game();
    lands(&mut g, 3);
    let caller = g.give(g.me, CALLER.name, Zone::Hand);
    cycle(&mut g, caller, 1, Some(2));
    assert_eq!(g.s.object(caller).zone(), Zone::Graveyard);
    assert_eq!(g.s.stack().len(), 2, "the cycling ability and its trigger");
    g.pass_both();
    assert_eq!(sharks(&mut g), [(2, 2)]);
    assert_eq!(hand(&g), 0, "the cycling ability has not drawn yet");
    g.pass_both();
    assert_eq!(hand(&g), 1);
}

/// X may be 0: the Shark is 0/0 and dies.
#[test]
fn cycling_for_zero_makes_a_shark_that_dies() {
    let mut g = game();
    lands(&mut g, 2);
    let caller = g.give(g.me, CALLER.name, Zone::Hand);
    cycle(&mut g, caller, 1, Some(0));
    settle(&mut g);
    // The state-based actions run as a player would get priority.
    let _ = g.decide();
    assert_eq!(sharks(&mut g), []);
    assert_eq!(hand(&g), 1);
}

/// Stifle counters the cycling ability: the card stays discarded and draws nothing, but the
/// trigger, on the stack above it, still makes a Shark of the X paid.
#[test]
fn a_countered_cycling_ability_still_leaves_its_trigger_with_its_x() {
    let mut g = game();
    lands(&mut g, 4);
    let (me, them) = (g.me, g.them);
    let caller = g.give(me, CALLER.name, Zone::Hand);
    let stifle = g.give(them, STIFLE.name, Zone::Hand);
    cycle(&mut g, caller, 1, Some(3));
    // Stifle's controller answers with the trigger on top, targeting the cycling ability.
    g.pick(Opt::Pass);
    g.pick(cast(stifle));
    if g.current().kind == DecisionKind::Target {
        g.pick(Opt::Ability(0));
    }
    settle(&mut g);
    assert_eq!(sharks(&mut g), [(3, 3)]);
    assert_eq!(hand(&g), 0, "the countered cycling ability drew nothing");
}

/// A card a replacement exiles instead of putting into the graveyard triggers from exile.
#[test]
fn the_card_exiled_instead_still_triggers_from_exile() {
    let mut g = game();
    lands(&mut g, 2);
    g.give(g.me, EXILER.name, Zone::Battlefield);
    let caller = g.give(g.me, CALLER.name, Zone::Hand);
    cycle(&mut g, caller, 1, Some(1));
    assert_eq!(g.s.object(caller).zone(), Zone::Exile);
    settle(&mut g);
    assert_eq!(sharks(&mut g), [(1, 1)]);
}

/// Typecycling is cycling: the card's "when you cycle" ability triggers.
#[test]
fn typecycling_triggers_when_you_cycle() {
    let mut g = game();
    lands(&mut g, 1);
    let card = g.give(g.me, PLAINSCYCLER.name, Zone::Hand);
    let before = life(&g);
    cycle(&mut g, card, 0, None);
    g.pass_both();
    assert_eq!(life(&g), before + 5);
}

/// Discarding the card another way is no cycling.
#[test]
fn discarding_the_card_another_way_does_not_trigger() {
    let mut g = game();
    let caller = g.give(g.me, CALLER.name, Zone::Hand);
    let loot = g.give(g.me, LOOT.name, Zone::Hand);
    g.pick(cast(loot));
    settle(&mut g);
    assert_eq!(g.s.object(caller).zone(), Zone::Graveyard);
    assert_eq!(sharks(&mut g), []);
}

/// "Whenever you discard a card" sees the cycling discard once: "cycle or discard" needs no
/// trigger of its own and triggers once.
#[test]
fn a_discard_trigger_sees_the_cycling_discard_once() {
    let mut g = game();
    lands(&mut g, 1);
    g.give(g.me, MOURNER.name, Zone::Battlefield);
    let cycler = g.give(g.me, CYCLER.name, Zone::Hand);
    let before = life(&g);
    cycle(&mut g, cycler, 0, None);
    settle(&mut g);
    assert_eq!(life(&g), before + 1);
}

/// "Whenever a player cycles a card" on the battlefield sees each player's cycling, and the
/// cycled card's own "when you cycle" is not about another card.
#[test]
fn whenever_a_player_cycles_sees_any_cycling() {
    let mut g = game();
    lands(&mut g, 1);
    g.give(g.me, WATCHER.name, Zone::Battlefield);
    let cycler = g.give(g.me, CYCLER.name, Zone::Hand);
    let before = life(&g);
    cycle(&mut g, cycler, 0, None);
    settle(&mut g);
    assert_eq!(life(&g), before + 2);
}

/// Cycling another card with the caller in the graveyard makes no Shark.
#[test]
fn cycling_another_card_does_not_trigger_this_card() {
    let mut g = game();
    lands(&mut g, 1);
    g.give(g.me, CALLER.name, Zone::Graveyard);
    let cycler = g.give(g.me, CYCLER.name, Zone::Hand);
    cycle(&mut g, cycler, 0, None);
    settle(&mut g);
    assert_eq!(sharks(&mut g), []);
}

/// The cast trigger's X is the spell's mana value, which counts the X it was cast with.
#[test]
fn the_cast_trigger_counts_x_in_the_spells_mana_value() {
    let mut g = game();
    lands(&mut g, 3);
    g.give(g.me, CALLER.name, Zone::Battlefield);
    let blaze = g.give(g.me, BLAZE.name, Zone::Hand);
    g.pick(cast(blaze));
    g.pick(Opt::Number(3));
    settle(&mut g);
    assert_eq!(sharks(&mut g), [(3, 3)]);
}

/// A token copy of a 3/3 Shark, made after the Shark was exiled, is 3/3: its size is one of
/// its copiable values.
#[test]
fn a_copy_of_a_three_three_shark_is_three_three() {
    let mut g = game();
    lands(&mut g, 4);
    let caller = g.give(g.me, CALLER.name, Zone::Hand);
    cycle(&mut g, caller, 1, Some(3));
    settle(&mut g);
    assert_eq!(sharks(&mut g), [(3, 3)]);
    let shark =
        *g.s.battlefield()
            .iter()
            .find(|&&slot| g.s.definition_name(&g.t, slot) == SHARK.name)
            .unwrap();
    let identity = g.give(g.me, IDENTITY.name, Zone::Hand);
    g.pick(cast(identity));
    if g.current().kind == DecisionKind::Target {
        g.pick_object(shark);
    }
    settle(&mut g);
    assert_eq!(sharks(&mut g), [(3, 3)]);
}

/// +1/+1 counters on a Shark add to the X that sets its power and toughness.
#[test]
fn counters_add_to_a_sharks_size() {
    let mut g = game();
    lands(&mut g, 3);
    let caller = g.give(g.me, CALLER.name, Zone::Hand);
    cycle(&mut g, caller, 1, Some(1));
    settle(&mut g);
    let shark =
        *g.s.battlefield()
            .iter()
            .find(|&&slot| g.s.definition_name(&g.t, slot) == SHARK.name)
            .unwrap();
    let grow = g.give(g.me, GROW.name, Zone::Hand);
    g.pick(cast(grow));
    if g.current().kind == DecisionKind::Target {
        g.pick_object(shark);
    }
    settle(&mut g);
    assert_eq!(sharks(&mut g), [(3, 3)]);
}
