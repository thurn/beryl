//! Triggers on casting a spell: a spell's mana value compared with an amount read only as the
//! spell is cast (Chalice of the Void's shape), "when you cast this spell" with a target (Ugin,
//! Eye of the Storms' shape), and a spell's own "can't be countered" (Emrakul, the Aeons
//! Torn's).

use vellum_card::effect::build::{counter, exile, gain_life, target, you};
use vellum_card::{
    Ability, Amount, CardDef, CounterKind, Face, Filter, Governed, ManaCost, Objects, Players,
    RuleChange, TargetSpec, Trigger, Types, When,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// "The number of charge counters on this artifact."
static CHARGE: Amount = Amount::Counters(Objects::This, CounterKind::Charge);

/// "Whenever a player casts a spell with mana value equal to the number of charge counters on
/// this artifact, counter that spell."
static CHALICE: CardDef = CardDef {
    name: "Test Chalice",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::triggered(&Trigger::casts(
            Players::EachPlayer,
            Filter::ManaValueIs(&CHARGE),
        ))
        .effect(&counter(Objects::TriggeredOn))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An instant costing {1}: "You gain 1 life."
static ONE_DROP: CardDef = CardDef {
    name: "Test One Drop",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(1, [0; 6]),
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An instant costing {X}: "You gain 1 life."
static X_SPELL: CardDef = CardDef {
    name: "Test X Spell",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::X,
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// An instant costing {1}: "Counter target spell."
static COUNTERSPELL: CardDef = CardDef {
    name: "Test Counterspell",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(1, [0; 6]),
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A 1/1 creature costing {2}: "When you cast this spell, exile target land."
static EXILER: CardDef = CardDef {
    name: "Test Cast Exiler",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(2, [0; 6]),
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .target(&TargetSpec::permanent(Filter::Types(Types::LAND)))
            .effect(&exile(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// "This spell can't be countered."
static CANT_BE_COUNTERED: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::Counter(Objects::This),
    when: When::Never,
};

/// A 1/1 creature costing {1}: "This spell can't be countered."
static UNCOUNTERABLE: CardDef = CardDef {
    name: "Test Uncounterable",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(1, [0; 6]),
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::rule_change(&CANT_BE_COUNTERED)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &CHALICE,
    &ONE_DROP,
    &X_SPELL,
    &COUNTERSPELL,
    &EXILER,
    &UNCOUNTERABLE,
]);

const DECK: &Decklist = &[
    (20, "Test Land"),
    (2, "Test Chalice"),
    (2, "Test One Drop"),
    (2, "Test X Spell"),
    (2, "Test Counterspell"),
    (2, "Test Cast Exiler"),
    (2, "Test Uncounterable"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// A Chalice of the opponent's with `charge` charge counters.
fn chalice(g: &mut Game, charge: u8) -> crate::facade::ids::Slot {
    let chalice = g.give(g.them, CHALICE.name, Zone::Battlefield);
    g.s.board()
        .set_counters(chalice, CounterKind::Charge, charge)
        .unwrap();
    chalice
}

/// The trigger reads the charge counters as the spell is cast, and has no intervening "if"
/// (see CR 603.4): a counter added while it waits on the stack does not save the spell.
#[test]
fn a_spell_of_the_counted_mana_value_is_countered_whatever_the_count_becomes() {
    let mut g = game();
    let chalice = chalice(&mut g, 1);
    let spell = g.give(g.me, ONE_DROP.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.pick(cast(spell));
    assert_eq!(g.s.stack().len(), 2, "the spell and the Chalice's trigger");
    g.s.board()
        .set_counters(chalice, CounterKind::Charge, 2)
        .unwrap();
    g.pass_both();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard, "countered");
    assert!(g.s.stack().is_empty());
}

/// A spell whose mana value is another number does not trigger it.
#[test]
fn a_spell_of_another_mana_value_does_not_trigger() {
    let mut g = game();
    chalice(&mut g, 2);
    let spell = g.give(g.me, ONE_DROP.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    g.pick(cast(spell));
    assert_eq!(g.s.stack().len(), 1, "no trigger");
}

/// A spell on the stack counts the value chosen for its X in its mana value (see CR 202.3e),
/// so {X} cast with X 2 meets two charge counters and X 1 does not.
#[test]
fn x_counts_in_the_mana_value_of_a_spell_being_cast() {
    for x in [1_u8, 2] {
        let mut g = game();
        chalice(&mut g, 2);
        let spell = g.give(g.me, X_SPELL.name, Zone::Hand);
        g.give(g.me, LAND.name, Zone::Battlefield);
        g.give(g.me, LAND.name, Zone::Battlefield);
        g.pick(cast(spell));
        assert_eq!(g.decide().kind, DecisionKind::X);
        g.pick(Opt::Number(x));
        let triggered = x == 2;
        assert_eq!(g.s.stack().len(), 1 + usize::from(triggered), "X = {x}");
        g.pass_both();
        let zone = g.s.object(spell).zone();
        if triggered {
            assert_eq!(zone, Zone::Graveyard, "countered by the trigger");
            assert!(g.s.stack().is_empty());
        } else {
            assert_eq!(zone, Zone::Graveyard, "resolved");
            assert_eq!(
                g.s.player(g.me).life(),
                g.s.player(g.them).life() + 1,
                "its effect happened"
            );
        }
    }
}

/// "When you cast this spell" goes on the stack above the spell, so it resolves first, and it
/// is independent of the spell: countering the spell leaves the trigger to resolve.
#[test]
fn a_cast_trigger_with_a_target_resolves_first_and_survives_a_counter() {
    for countered in [false, true] {
        let mut g = game();
        let exiler = g.give(g.me, EXILER.name, Zone::Hand);
        g.give(g.me, LAND.name, Zone::Battlefield);
        g.give(g.me, LAND.name, Zone::Battlefield);
        let theirs = g.give(g.them, LAND.name, Zone::Battlefield);
        g.pick(cast(exiler));
        if g.current().kind == DecisionKind::Target {
            g.pick_object(theirs);
        }
        assert_eq!(g.s.stack().len(), 2, "the spell and its trigger");
        if countered {
            let counterspell = g.give(g.them, COUNTERSPELL.name, Zone::Hand);
            g.give(g.them, LAND.name, Zone::Battlefield);
            // The caster passes; the opponent counters the creature spell under its trigger.
            g.choose(crate::facade::Choice(0));
            g.pick(cast(counterspell));
            if g.current().kind == DecisionKind::Target {
                g.pick_object(exiler);
            }
            g.pass_both();
            assert_eq!(g.s.object(exiler).zone(), Zone::Graveyard, "countered");
            assert_eq!(g.s.stack().len(), 1, "the trigger waits");
        }
        g.pass_both();
        assert_eq!(g.s.object(theirs).zone(), Zone::Exile);
        if countered {
            assert!(g.s.stack().is_empty());
        } else {
            assert_eq!(
                g.s.object(exiler).zone(),
                Zone::Stack,
                "the spell resolves after"
            );
            g.pass_both();
            assert_eq!(g.s.object(exiler).zone(), Zone::Battlefield);
        }
    }
}

/// A spell's own "can't be countered" works on the stack: a counterspell may target it, and
/// resolves without countering it (see CR 101.2).
#[test]
fn a_spell_that_cant_be_countered_stays_when_targeted_by_a_counterspell() {
    let mut g = game();
    let creature = g.give(g.me, UNCOUNTERABLE.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let counterspell = g.give(g.them, COUNTERSPELL.name, Zone::Hand);
    g.give(g.them, LAND.name, Zone::Battlefield);
    g.pick(cast(creature));
    g.choose(crate::facade::Choice(0));
    assert!(g.offers_cast(counterspell), "it is a legal target");
    g.pick(cast(counterspell));
    if g.current().kind == DecisionKind::Target {
        g.pick_object(creature);
    }
    assert_eq!(g.s.stack().len(), 2);
    g.pass_both();
    assert_eq!(g.s.object(counterspell).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(creature).zone(), Zone::Stack, "not countered");
    g.pass_both();
    assert_eq!(g.s.object(creature).zone(), Zone::Battlefield);
}

/// Only a cast trigger's subject evaluates [`Filter::ManaValueIs`]. Using it in a target,
/// effect or condition filter is refused both by [`CardDef::check`] and when building a
/// [`crate::facade::GameTable`], rather than silently comparing mana value against X (usually 0).
#[test]
fn mana_value_is_is_refused_outside_cast_trigger_subjects() {
    use vellum_card::{Condition, Malformed};
    use vellum_kernel::format::Format;
    use vellum_kernel::table::{GameTable, TableError};

    static BAD_TARGET: CardDef = CardDef {
        name: "Test Bad Target",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            cost: ManaCost::new(1, [0; 6]),
            types: Types::INSTANT,
            abilities: &[Ability::spell()
                .target(&TargetSpec::permanent(Filter::ManaValueIs(&CHARGE)))
                .effect(&exile(target()))],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static BAD_EFFECT: CardDef = CardDef {
        name: "Test Bad Effect",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            cost: ManaCost::new(1, [0; 6]),
            types: Types::INSTANT,
            abilities: &[Ability::spell().effect(&exile(Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::ManaValueIs(&CHARGE),
            }))],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static BAD_CONDITION: CardDef = CardDef {
        name: "Test Bad Condition",
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            cost: ManaCost::new(1, [0; 6]),
            types: Types::ARTIFACT,
            abilities: &[Ability::triggered(&Trigger::ENTERS)
                .only_if(&Condition::Is(Objects::This, Filter::ManaValueIs(&CHARGE)))
                .effect(&gain_life(you(), 1))],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static BAD_CARDS: CardTable =
        CardTable::new(&[&LAND, &BAD_TARGET, &BAD_EFFECT, &BAD_CONDITION]);

    assert_eq!(CHALICE.check(), Ok(()));
    for card in [&BAD_TARGET, &BAD_EFFECT, &BAD_CONDITION] {
        assert_eq!(card.check(), Err(Malformed::ManaValueIs), "{}", card.name);
        let built = GameTable::new(
            Format::CONSTRUCTED,
            &BAD_CARDS,
            [&[(1, card.name)], &[(1, LAND.name)]],
        );
        assert_eq!(
            built.err(),
            Some(TableError::ManaValue { card: card.name }),
            "{}",
            card.name
        );
    }
}
