//! Suspend: the special action that exiles a card from its owner's hand with time counters,
//! the upkeep trigger that removes them one at a time, and the free cast as the last one comes
//! off, with haste for a creature until its controller loses control of it. Tested through the
//! decisions of games with test-only cards.

use vellum_card::effect::build::gain_life;
use vellum_card::{
    Governed, Keywords, Malformed, Players, RuleChange, SUSPEND_CAST, SUSPEND_UPKEEP, When,
};

use super::LAND;
use super::cast::Game;
use crate::facade::card::{Ability, CardDef, Face, FaceIx, ManaCost, Types};
use crate::facade::decision::{Choice, Decision, DecisionKind, Opt};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event;
use crate::facade::state::{Continuous, CounterKind, Duration, LayerChange, TurnStep, Zone};
use crate::facade::{CardTable, Decklist, Profile};

const W: ManaCost = ManaCost::new(0, [1, 0, 0, 0, 0, 0]);
/// {3}{W}{W}: more than the test's lands pay, so a cast that pays nothing shows.
const EXPENSIVE: ManaCost = ManaCost::new(3, [2, 0, 0, 0, 0, 0]);

static GAIN_THREE: vellum_card::Effect = gain_life(Players::You, 3);

/// A sorcery with no mana cost and "Suspend 3—{W}", as Living End is: "You gain 3 life."
static SUSPENDED_SORCERY: CardDef = vellum_card::definition::card(
    "Test Suspended Sorcery",
    &[Face {
        types: Types::SORCERY,
        abilities: &[
            Ability::spell().effect(&GAIN_THREE),
            Ability::suspend(3, W),
            SUSPEND_UPKEEP,
            SUSPEND_CAST,
        ],
        has_mana_cost: false,
        ..Face::EMPTY
    }],
);

/// A 2/2 creature with "Suspend 1—{W}".
static SUSPENDED_BEAR: CardDef = vellum_card::definition::card(
    "Test Suspended Bear",
    &[Face {
        types: Types::CREATURE,
        cost: EXPENSIVE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::suspend(1, W), SUSPEND_UPKEEP, SUSPEND_CAST],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Players can't cast sorcery spells."
static NO_SORCERIES_RULE: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::CastSpells(Filter::Types(Types::SORCERY)),
    when: When::Never,
};
static NO_SORCERIES: CardDef = vellum_card::definition::card(
    "Test No Sorceries",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::rule_change(&NO_SORCERIES_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &SUSPENDED_SORCERY, &SUSPENDED_BEAR, &NO_SORCERIES]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Suspended Sorcery"),
    (2, "Test Suspended Bear"),
    (2, "Test No Sorceries"),
];

/// A game with the starting player in their main phase, holding `name` in hand and one
/// untapped land.
fn holding(name: &str) -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    (g, slot)
}

/// The special action of the card in `slot` the decision offers, if any.
fn action_of(d: &Decision, slot: Slot) -> Option<Opt> {
    (0..d.len())
        .filter_map(|i| d.candidates.option(Choice(i as u16)))
        .find(|o| matches!(o, Opt::Activate { slot: s, .. } if *s == slot))
}

fn offers_suspend(g: &mut Game, slot: Slot) -> bool {
    action_of(&g.current(), slot).is_some()
}

fn suspend(g: &mut Game, slot: Slot) {
    let d = g.decide();
    let action = action_of(&d, slot).unwrap_or_else(|| panic!("no suspend in {d:?}"));
    g.pick(action);
}

fn time_counters(g: &Game, slot: Slot) -> i64 {
    vellum_kernel::Number::to_i64(g.s.counters_of(slot, CounterKind::Time))
}

fn life(g: &Game) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(g.me).life())
}

/// Plays on, answering every decision with its first option, until `stop` holds of the open
/// decision.
fn play_until(g: &mut Game, stop: impl Fn(&Game, &Decision) -> bool) -> Decision {
    for _ in 0..400 {
        let d = g.decide();
        if stop(g, &d) {
            return d;
        }
        g.choose(Choice(0));
    }
    panic!("the test did not reach the decision it waited for");
}

/// Plays on until the card in `slot` has fewer time counters than it has now.
fn until_a_counter_comes_off(g: &mut Game, slot: Slot) {
    let before = time_counters(g, slot);
    play_until(g, |g, _| time_counters(g, slot) < before);
}

/// Plays on until suspend's cast trigger offers the cast.
fn until_the_cast_is_offered(g: &mut Game) -> Decision {
    play_until(g, |_, d| d.kind == DecisionKind::CastOffer)
}

/// The option of `d` that casts the card in `slot`.
fn cast_choice(d: &Decision, slot: Slot) -> Choice {
    (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Cast { slot: s, .. }) if s == slot))
        .unwrap_or_else(|| panic!("no cast of the card offered in {d:?}"))
}

/// The option of `d` that declines the cast.
fn decline_choice(d: &Decision) -> Choice {
    (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| !matches!(d.candidates.option(c), Some(Opt::Cast { .. })))
        .unwrap_or_else(|| panic!("no way to decline in {d:?}"))
}

#[test]
fn a_card_with_no_mana_cost_is_suspended_and_not_cast_from_hand() {
    let (mut g, slot) = holding(SUSPENDED_SORCERY.name);
    assert!(!g.offers_cast(slot), "CR 118.6: its mana cost is unpayable");
    // CR 702.62a: only when it could be cast, so as a sorcery.
    g.at(g.me, TurnStep::BeginningOfCombat);
    assert!(!offers_suspend(&mut g, slot));
    g.main(g.them);
    g.s.board().set_priority(g.me);
    assert!(!offers_suspend(&mut g, slot));
    g.main(g.me);
    assert!(offers_suspend(&mut g, slot));
    suspend(&mut g, slot);

    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    assert_eq!(g.s.object(slot).face(), FaceIx::FRONT, "exiled face up");
    assert_eq!(time_counters(&g, slot), 3);
    assert!(
        g.s.stack().is_empty(),
        "CR 702.62a: it doesn't use the stack"
    );
    assert_eq!(
        g.s.turn().priority(),
        g.me,
        "CR 116.3: the player keeps priority"
    );
}

#[test]
fn a_rule_that_prohibits_casting_the_card_prohibits_suspending_it() {
    let (mut g, slot) = holding(SUSPENDED_SORCERY.name);
    g.give(g.them, NO_SORCERIES.name, Zone::Battlefield);
    assert!(
        !offers_suspend(&mut g, slot),
        "CR 116.2f: only if they could begin to cast it"
    );
}

#[test]
fn a_time_counter_comes_off_each_upkeep_and_the_last_casts_it_free() {
    let (mut g, slot) = holding(SUSPENDED_SORCERY.name);
    suspend(&mut g, slot);
    for left in [2, 1] {
        until_a_counter_comes_off(&mut g, slot);
        assert_eq!(time_counters(&g, slot), left);
        // The counter came off in the upkeep, and the play went on to the first decision.
        assert_eq!(g.s.turn().active(), g.me, "only its owner's upkeeps count");
    }
    let d = until_the_cast_is_offered(&mut g);
    assert_eq!(time_counters(&g, slot), 0);
    let before = life(&g);
    g.choose(cast_choice(&d, slot));
    play_until(&mut g, |g, _| g.s.object(slot).zone() == Zone::Graveyard);
    assert_eq!(life(&g), before + 3);
}

#[test]
fn declining_the_cast_leaves_the_card_exiled_and_no_longer_suspended() {
    let (mut g, slot) = holding(SUSPENDED_BEAR.name);
    suspend(&mut g, slot);
    let d = until_the_cast_is_offered(&mut g);
    g.choose(decline_choice(&d));
    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    assert_eq!(time_counters(&g, slot), 0);
    // Its next upkeep finds it with no time counter: nothing triggers again.
    let turn = g.s.turn().number();
    let d = play_until(&mut g, |g, d| {
        d.kind == DecisionKind::CastOffer || g.s.turn().number() >= turn + 3
    });
    assert_ne!(d.kind, DecisionKind::CastOffer);
    assert!(g.s.triggers().is_empty());
    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
}

#[test]
fn removing_the_last_counter_some_other_way_also_offers_the_cast() {
    let (mut g, slot) = holding(SUSPENDED_SORCERY.name);
    suspend(&mut g, slot);
    let object = g.s.current(g.s.object_ref(slot)).unwrap();
    let e = g.s.remove_counters(object, CounterKind::Time, 3, false);
    event::settle(&mut g.s, &g.t, &mut g.x.events, e).unwrap();
    assert_eq!(g.s.triggers().len(), 1);
    let d = until_the_cast_is_offered(&mut g);
    g.choose(cast_choice(&d, slot));
    play_until(&mut g, |g, _| g.s.object(slot).zone() == Zone::Graveyard);
}

#[test]
fn a_creature_cast_this_way_has_haste_until_its_controller_loses_control_of_it() {
    let (mut g, slot) = holding(SUSPENDED_BEAR.name);
    suspend(&mut g, slot);
    let d = until_the_cast_is_offered(&mut g);
    g.choose(cast_choice(&d, slot));
    play_until(&mut g, |g, _| g.s.object(slot).zone() == Zone::Battlefield);
    let _ = g.current();
    assert!(g.s.derived(slot).keywords.contains(Keywords::HASTE));
    assert_eq!(g.s.controller(slot), g.me);

    let source = g.s.definition(slot).record(&g.t).0;
    let stolen = Continuous::Layer(
        g.s.permanent_at(slot).unwrap(),
        LayerChange::Control(g.them),
    );
    g.s.start_effect(source, stolen, Duration::Indefinite)
        .unwrap();
    // The state-based checks before the next priority end the haste.
    g.decide();
    let _ = g.current();
    assert_eq!(g.s.controller(slot), g.them);
    assert!(!g.s.derived(slot).keywords.contains(Keywords::HASTE));
}

/// Suspend's special action without its cast trigger after its upkeep trigger.
static ALONE: CardDef = CardDef {
    name: "Test Suspend Alone",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::suspend(2, W), SUSPEND_UPKEEP],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

#[test]
fn suspend_renders_its_keyword_line_and_needs_its_two_triggers() {
    let render = |def: &CardDef| vellum_card::render::render_face(def, FaceIx::FRONT);
    assert_eq!(
        render(&SUSPENDED_SORCERY),
        "You gain 3 life.\nSuspend 3\u{2014}{W} (Rather than cast this card from your hand, you \
         may pay {W} and exile it with three time counters on it. At the beginning of your \
         upkeep, remove a time counter. When the last is removed, you may cast it without \
         paying its mana cost.)"
    );
    assert_eq!(
        render(&SUSPENDED_BEAR),
        "Suspend 1\u{2014}{W} (Rather than cast this card from your hand, you may pay {W} and \
         exile it with a time counter on it. At the beginning of your upkeep, remove a time \
         counter. When the last is removed, you may cast it without paying its mana cost. It \
         has haste.)"
    );
    assert_eq!(ALONE.check(), Err(Malformed::Suspend));
}
