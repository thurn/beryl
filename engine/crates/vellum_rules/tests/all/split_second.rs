//! Split second (see CR 702.61) with test-only cards: while a spell with it is on the stack,
//! players may only pass, activate mana abilities and take special actions; triggered
//! abilities still trigger, and once the spell leaves the stack players may cast again.
//!
//! Implements: none. Exercises the priority options while a split-second spell is on the stack.

use vellum_card::effect::build::{counter, gain_life, target, you};
use vellum_card::{
    Ability, CardDef, CastingOption, Cost, Face, ManaColor, ManaCost, TargetSpec, Types, card,
};

use super::LAND;
use super::cast::{Game, cast, index_of};
use crate::facade::decision::Decision;
use crate::facade::game;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

const fn instant(cost: u8) -> Face {
    Face::EMPTY
        .cost(ManaCost::generic(cost))
        .types(Types::INSTANT)
}

const GAIN: vellum_card::Effect = gain_life(you(), 1);

/// "Split second. You gain 1 life." for {1}.
static SPLIT: CardDef = card(
    "Test Split Second",
    &[instant(1).abilities(&[Ability::split_second(), Ability::spell().effect(&GAIN)])],
);
/// A second split-second spell, for two on the stack at once.
static SPLIT_TWO: CardDef = card(
    "Test Split Second Two",
    &[instant(1).abilities(&[Ability::split_second(), Ability::spell().effect(&GAIN)])],
);
/// "You gain 1 life." for {1}, with no split second.
static SLOW: CardDef = card(
    "Test Slow",
    &[instant(1).abilities(&[Ability::spell().effect(&GAIN)])],
);
/// "Counter target spell." for {1}.
static COUNTER: CardDef = card(
    "Test Counter",
    &[instant(1).abilities(&[Ability::spell()
        .target(&TargetSpec::spell())
        .effect(&counter(target()))])],
);
/// "Split second. Cascade." for {4}.
static CASCADER: CardDef = card(
    "Test Split Cascade",
    &[instant(4).abilities(&[Ability::split_second(), Ability::cascade()])],
);
/// "Split second. Storm. You gain 1 life." for {1}.
static STORMER: CardDef = card(
    "Test Split Storm",
    &[instant(1).abilities(&[
        Ability::split_second(),
        Ability::storm(),
        Ability::spell().effect(&GAIN),
    ])],
);
/// A sorcery for {1}, the card cascade finds.
static HIT: CardDef = card(
    "Test Hit",
    &[Face::EMPTY.cost(ManaCost::generic(1)).types(Types::SORCERY)],
);
/// An artifact with "{0}: You gain 1 life.", an activated ability that isn't a mana ability.
static PINGER: CardDef = card(
    "Test Pinger",
    &[Face::EMPTY
        .types(Types::ARTIFACT)
        .abilities(&[Ability::activated(Cost::NONE).effect(&GAIN)])],
);
/// A 2/2 creature for {1} with "Morph {1}".
static MORPH: CardDef = card(
    "Test Morph",
    &[Face::EMPTY
        .cost(ManaCost::generic(1))
        .types(Types::CREATURE)
        .power_toughness(2, 2)
        .casting(&[CastingOption::Morph(Cost::mana(ManaCost::generic(1)))])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &SPLIT, &SPLIT_TWO, &SLOW, &COUNTER, &CASCADER, &STORMER, &HIT, &PINGER, &MORPH,
]);

const DECK: &Decklist = &[
    (16, LAND.name),
    (1, SPLIT.name),
    (1, SPLIT_TWO.name),
    (1, SLOW.name),
    (2, COUNTER.name),
    (1, CASCADER.name),
    (1, STORMER.name),
    (2, HIT.name),
    (1, PINGER.name),
    (1, MORPH.name),
];

/// A game in the first player's main phase. They have `card` in hand and six white mana
/// floating; their opponent has an untapped land, Test Counter in hand and Test Pinger on the
/// battlefield.
fn prepare(card: &CardDef) -> (Game, Slot, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let source = g.give(g.me, card.name, Zone::Hand);
    let counter = g.give(g.them, COUNTER.name, Zone::Hand);
    g.give(g.them, LAND.name, Zone::Battlefield);
    g.give(g.them, PINGER.name, Zone::Battlefield);
    let added = g.s.add_mana(g.me, None, ManaColor::White, 6).unwrap();
    g.x.events.push(added);
    (g, source, counter)
}

/// Whether the decision offers a cast or an activation that isn't a mana ability.
fn offers_action(d: &Decision) -> bool {
    (0..d.len()).any(|i| {
        matches!(
            d.candidates.option(Choice(i as u16)),
            Some(Opt::Cast { .. } | Opt::Activate { .. })
        )
    })
}

/// Passes the open priority, and returns the next priority decision as it stands.
fn pass(g: &mut Game) -> Decision {
    g.choose(Choice(0));
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::Priority, "{d:?}");
    d
}

/// The opponent, with Test Counter and an untapped land, is offered no cast and no activation
/// while the spell is on the stack, but may still activate the land's mana ability. Its
/// counterpart, a spell without split second, leaves both offered.
#[test]
fn the_opponent_may_only_pass_or_make_mana_while_a_split_second_spell_is_on_the_stack() {
    let (mut g, split, counter) = prepare(&SPLIT);
    let mut profile = g.s.profile();
    profile.taps_mana = Some(g.them);
    g.s.set_profile(profile);
    g.pick(cast(split));
    let mine = g.current();
    assert!(!offers_action(&mine), "the caster is locked too: {mine:?}");
    let theirs = pass(&mut g);
    assert_eq!(theirs.player, g.them);
    assert!(!offers_action(&theirs), "{theirs:?}");
    let mana = (0..theirs.len()).any(|i| {
        matches!(
            theirs.candidates.option(Choice(i as u16)),
            Some(Opt::Mana { .. })
        )
    });
    assert!(mana, "the land's mana ability is still offered: {theirs:?}");
    // Both passed: the spell resolves.
    g.choose(Choice(0));
    assert_eq!(g.s.object(split).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(counter).zone(), Zone::Hand);

    let (mut g, slow, counter) = prepare(&SLOW);
    g.pick(cast(slow));
    let theirs = pass(&mut g);
    assert!(index_of(&theirs, cast(counter)).is_some(), "{theirs:?}");
    assert!(offers_action(&theirs));
}

/// Turning a face-down creature face up is a special action (see CR 116.2b), which split
/// second allows.
#[test]
fn a_face_down_creature_may_be_turned_face_up() {
    let (mut g, split, _) = prepare(&SPLIT);
    let morph = g.give(g.me, MORPH.name, Zone::Hand);
    let face_down = (0..g.current().len())
        .map(|i| g.current().candidates.option(Choice(i as u16)))
        .find_map(|o| match o {
            Some(o @ Opt::Cast { slot, face, .. })
                if slot == morph && face == crate::facade::card::FaceIx::DOWN =>
            {
                Some(o)
            }
            _ => None,
        })
        .expect("the morph is castable face down");
    g.pick(face_down);
    g.pass_both();
    assert_eq!(g.s.object(morph).zone(), Zone::Battlefield);
    g.main(g.me);
    g.pick(cast(split));
    let d = g.current();
    assert!(!offers_action(&d), "{d:?}");
    assert!(index_of(&d, Opt::TurnFaceUp(morph)).is_some(), "{d:?}");
}

/// Cascade triggers as its spell is cast and goes on the stack above it, but the cascade's
/// offer to cast the card it finds offers nothing while its split-second spell is still on
/// the stack (ruling: "If the resolution of a triggered ability involves casting a spell, that
/// spell can't be cast if a spell with split second is on the stack.").
#[test]
fn a_triggered_ability_triggers_but_its_cast_offers_nothing() {
    let (mut g, source, _) = prepare(&CASCADER);
    let hit = g.on_top(g.me, HIT.name);
    g.pick(cast(source));
    assert_eq!(
        g.s.stack().len(),
        2,
        "the cascade trigger is above its spell"
    );
    g.pass_both();
    let d = g.current();
    if d.kind == DecisionKind::CastOffer {
        assert_eq!(d.len(), 1, "only declining is offered: {d:?}");
        g.choose(Choice(0));
    }
    assert_ne!(g.s.object(hit).zone(), Zone::Stack, "the hit was not cast");
    assert_eq!(g.s.stack().len(), 1, "the split-second spell is left");
}

/// Once the split-second spell resolves, the opponent may cast again before the spell beneath
/// it resolves.
#[test]
fn players_may_cast_again_once_the_split_second_spell_leaves_the_stack() {
    let (mut g, slow, counter) = prepare(&SLOW);
    let split = g.give(g.me, SPLIT.name, Zone::Hand);
    g.pick(cast(slow));
    g.pick(cast(split));
    let theirs = pass(&mut g);
    assert!(!offers_action(&theirs), "{theirs:?}");
    g.choose(Choice(0));
    assert_eq!(g.s.object(split).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(slow).zone(), Zone::Stack);
    let d = g.current();
    assert!(index_of(&d, cast(counter)).is_some() || offers_action(&d) || d.player == g.me);
    // The active player gets priority first after a resolution (CR 117.3b); once they pass,
    // the opponent may counter the spell still on the stack.
    let theirs = if d.player == g.me { pass(&mut g) } else { d };
    assert_eq!(theirs.player, g.them);
    assert!(index_of(&theirs, cast(counter)).is_some(), "{theirs:?}");
}

/// A split-second spell countered by an effect leaves the stack too, and players may cast
/// again at once.
#[test]
fn a_countered_split_second_spell_stops_locking() {
    let (mut g, split, _) = prepare(&SPLIT);
    let slow = g.give(g.me, SLOW.name, Zone::Hand);
    g.pick(cast(split));
    assert!(!g.offers_cast(slow));
    let spell = g.s.spell(g.s.object_ref(split)).unwrap();
    let mut game = game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    assert!(crate::facade::actions::counter::counter(&mut game, spell, Zone::Graveyard).unwrap());
    assert!(g.s.stack().is_empty());
    assert!(g.offers_cast(slow));
}

/// A copy of a split-second spell has split second too: with its original countered, the
/// copy alone on the stack still locks.
#[test]
fn a_copy_of_a_split_second_spell_locks() {
    let (mut g, source, _) = prepare(&STORMER);
    // One spell cast before it this turn, so storm copies it once.
    g.s.count(&g.t, crate::facade::state::Count::SpellsCast, g.me)
        .unwrap();
    g.pick(cast(source));
    // The storm trigger resolves, putting the copy above the original.
    g.pass_both();
    assert_eq!(g.s.stack().len(), 2, "the original and its copy");
    let spell = g.s.spell(g.s.object_ref(source)).unwrap();
    let mut game = game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    assert!(crate::facade::actions::counter::counter(&mut game, spell, Zone::Graveyard).unwrap());
    assert_eq!(g.s.stack().len(), 1, "the copy is left");
    let d = g.current();
    assert!(!offers_action(&d), "{d:?}");
    let theirs = pass(&mut g);
    assert!(!offers_action(&theirs), "{theirs:?}");
}

/// With one split-second spell on the stack, a second can't be cast on it; once the first
/// resolves, the second can be cast.
#[test]
fn a_second_split_second_spell_waits_for_the_first() {
    let (mut g, first, _) = prepare(&SPLIT);
    let second = g.give(g.me, SPLIT_TWO.name, Zone::Hand);
    g.pick(cast(second));
    assert!(
        !g.offers_cast(first),
        "nothing can be cast on a split-second spell"
    );
    let d = g.current();
    assert!(!offers_action(&d), "{d:?}");
    g.pass_both();
    assert_eq!(g.s.object(second).zone(), Zone::Graveyard);
    assert!(g.offers_cast(first), "the lock ends with the spell");
}

/// Spells already on the stack stay there and resolve as usual beneath the split-second spell.
#[test]
fn spells_already_on_the_stack_are_unaffected() {
    let (mut g, slow, _) = prepare(&SLOW);
    let split = g.give(g.me, SPLIT.name, Zone::Hand);
    let life = g.s.player(g.me).life();
    g.pick(cast(slow));
    g.pick(cast(split));
    g.pass_both();
    g.pass_both();
    assert_eq!(g.s.object(slow).zone(), Zone::Graveyard);
    assert_eq!(g.s.player(g.me).life(), life + 2);
}
