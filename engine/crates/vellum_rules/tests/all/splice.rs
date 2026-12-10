//! Splice ([CR 702.47]): cards revealed from their caster's hand as an Arcane spell is cast,
//! whose text the spell gains after its own, paying their splice costs too. With test-only
//! cards.
//!
//! [CR 702.47]: https://yawgatog.com/resources/magic-rules/#R70247

use vellum_card::prelude::{Ability, CardDef, Face, Types, gain_life, you};
use vellum_card::{
    Effect, Filter, Objects, Players, SpecIx, Subtype, SubtypeWord, SubtypeWords, Subtypes,
    TargetSpec, Trigger, mana,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::Purpose;
use crate::facade::ids::Slot;
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

static ARCANE: Filter = Filter::SubtypeWord(SubtypeWord::new(Subtype::Arcane));
const ARCANE_TYPE: SubtypeWords = SubtypeWords::new(Subtypes::of(&[Subtype::Arcane]));

/// {W} Instant — Arcane: "Test Splice Ray deals 2 damage to any target. Splice onto Arcane
/// {1}{W}" (as Glacial Ray).
static RAY: CardDef = vellum_card::card(
    "Test Splice Ray",
    &[Face {
        cost: mana("{W}"),
        types: Types::INSTANT,
        subtypes: ARCANE_TYPE,
        abilities: &[
            Ability::spell()
                .target(&TargetSpec::any_target())
                .effect(&vellum_card::effect::build::deal_damage_to_any_target(2)),
            Ability::splice_onto(&ARCANE, mana("{1}{W}")),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {W} Instant — Arcane: "You gain 3 life. Splice onto Arcane {W}".
static RITUAL: CardDef = vellum_card::card(
    "Test Splice Ritual",
    &[Face {
        cost: mana("{W}"),
        types: Types::INSTANT,
        subtypes: ARCANE_TYPE,
        abilities: &[
            Ability::spell().effect(&gain_life(you(), 3)),
            Ability::splice_onto(&ARCANE, mana("{W}")),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {W} Instant — Arcane: "Destroy target creature. Splice onto Arcane {W}".
static SLAY: CardDef = vellum_card::card(
    "Test Splice Slay",
    &[Face {
        cost: mana("{W}"),
        types: Types::INSTANT,
        subtypes: ARCANE_TYPE,
        abilities: &[
            Ability::spell().target(&TargetSpec::creature()).effect(
                &vellum_card::effect::build::destroy(Objects::Target(SpecIx::new(0))),
            ),
            Ability::splice_onto(&ARCANE, mana("{W}")),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {W} Instant: "You gain 1 life." Not Arcane.
static PLAIN: CardDef = vellum_card::card(
    "Test Plain Instant",
    &[Face {
        cost: mana("{W}"),
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {0} Instant: "Counter target spell."
static COUNTER: CardDef = vellum_card::card(
    "Test Splice Counter",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&Effect::Counter(Objects::Target(SpecIx::new(0))))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {W} Instant — Arcane: "At the beginning of the next end step, you gain 4 life. Splice onto
/// Arcane {W}". The delayed ability is the third ability of this face, not of the spell it is
/// spliced onto.
static LATER: CardDef = vellum_card::card(
    "Test Splice Later",
    &[Face {
        cost: mana("{W}"),
        types: Types::INSTANT,
        subtypes: ARCANE_TYPE,
        abilities: &[
            Ability::spell().effect(&vellum_card::effect::build::delay(2)),
            Ability::splice_onto(&ARCANE, mana("{W}")),
            Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
                .effect(&gain_life(you(), 4)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {W} Instant — Arcane: "Discard a card. Splice onto Arcane {W}": its text asks which card.
static DISCARDS: CardDef = vellum_card::card(
    "Test Splice Discards",
    &[Face {
        cost: mana("{W}"),
        types: Types::INSTANT,
        subtypes: ARCANE_TYPE,
        abilities: &[
            Ability::spell().effect(&vellum_card::effect::build::discard(you(), 1)),
            Ability::splice_onto(&ARCANE, mana("{W}")),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &RAY, &RITUAL, &SLAY, &PLAIN, &COUNTER, &LATER, &DISCARDS,
]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (3, "Test Splice Ray"),
    (3, "Test Splice Ritual"),
    (2, "Test Splice Slay"),
    (2, "Test Plain Instant"),
    (2, "Test Splice Counter"),
    (2, "Test Splice Later"),
    (2, "Test Splice Discards"),
];

/// A game in which each player has `lands` untapped lands that tap for {W}.
fn setup(lands: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    assert!(g.t.can(Capability::Splice));
    for player in [g.me, g.them] {
        for _ in 0..lands {
            g.give(player, LAND.name, Zone::Battlefield);
        }
    }
    g
}

/// Casts the card in `slot` and returns the open decision, which is the splice question if
/// there is one.
fn cast_spell(g: &mut Game, slot: Slot) -> crate::facade::Decision {
    g.pick(cast(slot));
    g.current()
}

/// The cards the splice question `d` offers, after its end.
fn offered(d: &crate::facade::Decision) -> Vec<Slot> {
    (1..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Object(slot)) => Some(slot),
            _ => None,
        })
        .collect()
}

#[test]
fn a_spliced_card_is_revealed_paid_for_and_its_text_follows_the_spells() {
    let mut g = setup(3);
    let (me, them) = (g.me, g.them);
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    let ray = g.give(me, RAY.name, Zone::Hand);
    let d = cast_spell(&mut g, ritual);
    assert_eq!(d.prompt.purpose, Purpose::Splice, "{d:?}");
    assert_eq!(d.kind, DecisionKind::ChooseUpTo);
    assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Done));
    assert_eq!(offered(&d), vec![ray]);
    assert!(!g.s.knows(them, ray));

    g.pick(Opt::Object(ray));
    assert!(g.s.knows(them, ray), "the spliced card is revealed");
    assert_eq!(g.s.object(ray).zone(), Zone::Hand, "it stays in hand");
    // The spliced card's target is chosen after the spell's own, which has none.
    let target = g.current();
    assert_eq!(target.kind, DecisionKind::Target, "{target:?}");
    g.pick(Opt::Player(them));
    // {W} for the spell and {1}{W} for the splice: every land is tapped.
    assert_eq!(g.s.stack().len(), 1);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 23);
    assert_eq!(g.s.player(them).life(), 18);
    assert_eq!(g.s.object(ritual).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(ray).zone(), Zone::Hand);
}

#[test]
fn declining_to_splice_casts_the_spell_alone() {
    let mut g = setup(3);
    let me = g.me;
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    g.give(me, RAY.name, Zone::Hand);
    cast_spell(&mut g, ritual);
    g.pick(Opt::Done);
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 23);
    assert_eq!(g.s.player(g.them).life(), 20);
}

#[test]
fn a_card_is_spliced_once_and_a_second_copy_may_be_too() {
    let mut g = setup(6);
    let (me, them) = (g.me, g.them);
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    let ray = g.give(me, RAY.name, Zone::Hand);
    g.give(me, RAY.name, Zone::Hand);
    let d = cast_spell(&mut g, ritual);
    assert_eq!(offered(&d).len(), 2);
    g.pick(Opt::Object(ray));
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Splice);
    // The spell remembers a Ray, not which one, so the Ray offered may be either copy.
    let left = offered(&d);
    assert_eq!(left.len(), 1, "one Ray is left to splice: {d:?}");
    g.pick(Opt::Object(left[0]));
    // Both spliced cards' targets, in the order spliced.
    g.pick(Opt::Player(them));
    g.pick(Opt::Player(them));
    g.pass_both();
    assert_eq!(g.s.player(them).life(), 16);
}

#[test]
fn a_card_whose_text_has_no_legal_target_cant_be_spliced() {
    let mut g = setup(3);
    let me = g.me;
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    g.give(me, SLAY.name, Zone::Hand);
    // No creature is on the battlefield, so Slay's text can't have its target chosen.
    let d = cast_spell(&mut g, ritual);
    assert_ne!(d.prompt.purpose, Purpose::Splice, "{d:?}");
    assert_eq!(g.s.stack().len(), 1);
}

#[test]
fn a_spell_that_isnt_arcane_asks_nothing() {
    let mut g = setup(3);
    let me = g.me;
    let plain = g.give(me, PLAIN.name, Zone::Hand);
    g.give(me, RAY.name, Zone::Hand);
    let d = cast_spell(&mut g, plain);
    assert_ne!(d.prompt.purpose, Purpose::Splice, "{d:?}");
}

#[test]
fn a_splice_cost_that_cant_be_paid_is_not_offered() {
    let mut g = setup(2);
    let me = g.me;
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    g.give(me, RAY.name, Zone::Hand);
    // {W} for the spell leaves one land, short of Ray's {1}{W}.
    let d = cast_spell(&mut g, ritual);
    assert_ne!(d.prompt.purpose, Purpose::Splice, "{d:?}");
}

#[test]
fn a_countered_spell_loses_its_spliced_text() {
    let mut g = setup(3);
    let (me, them) = (g.me, g.them);
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    let ray = g.give(me, RAY.name, Zone::Hand);
    let counter = g.give(them, COUNTER.name, Zone::Hand);
    cast_spell(&mut g, ritual);
    g.pick(Opt::Object(ray));
    g.pick(Opt::Player(them));
    assert_eq!(
        g.s.memos(ritual).iter().count(),
        1,
        "the spell remembers Ray"
    );
    // I pass, and they counter it: the spell is the only target.
    g.choose(Choice(0));
    g.pick(cast(counter));
    g.pass_both();
    assert_eq!(g.s.object(ritual).zone(), Zone::Graveyard);
    assert_eq!(g.s.memos(ritual).iter().count(), 0);
    assert_eq!(g.s.player(them).life(), 20);
    assert_eq!(g.s.player(me).life(), 20);
    assert!(g.s.zone(ZoneKey::Of(me, Zone::Hand)).contains(ray));
}

/// The delayed ability a spliced card's text creates is the spliced card's own ([CR 702.47c]):
/// "The spell has the characteristics of the main spell, plus the text boxes of each of the
/// spliced cards." It is the third ability of the spliced card's face, not of the spell's.
///
/// [CR 702.47c]: https://yawgatog.com/resources/magic-rules/#R70247c
#[test]
fn a_delayed_ability_in_spliced_text_is_the_spliced_cards() {
    let mut g = setup(2);
    let me = g.me;
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    let later = g.give(me, LATER.name, Zone::Hand);
    cast_spell(&mut g, ritual);
    g.pick(Opt::Object(later));
    g.pass_both();
    assert_eq!(g.s.player(me).life(), 23, "the Ritual's own text ran");
    // Both players pass until the end step's delayed ability has gone on the stack and resolved.
    g.at(me, TurnStep::PostcombatMain);
    for _ in 0..60 {
        if g.s.player(me).life() == 27 {
            break;
        }
        g.pass_both();
    }
    assert_eq!(
        g.s.player(me).life(),
        27,
        "the spliced text's delayed ability ran"
    );
}

/// Spliced text that asks its controller a question pauses the spell's resolution like any other
/// ([CR 702.47c]: the spliced text is followed in order after the spell's own).
///
/// [CR 702.47c]: https://yawgatog.com/resources/magic-rules/#R70247c
#[test]
fn spliced_text_that_asks_a_question_pauses_the_resolution() {
    let mut g = setup(2);
    let me = g.me;
    let ritual = g.give(me, RITUAL.name, Zone::Hand);
    let discards = g.give(me, DISCARDS.name, Zone::Hand);
    g.give(me, PLAIN.name, Zone::Hand);
    g.give(me, PLAIN.name, Zone::Hand);
    cast_spell(&mut g, ritual);
    g.pick(Opt::Object(discards));
    g.pass_both();
    let d = g.current();
    assert_eq!(d.prompt.purpose, Purpose::Discard, "{d:?}");
    g.choose(Choice(0));
    assert_eq!(g.s.zone(ZoneKey::Of(me, Zone::Hand)).count(), 2);
}
