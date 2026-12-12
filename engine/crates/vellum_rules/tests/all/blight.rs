//! Blight N ([CR 701.68a]): "To 'blight N' means to put N -1/-1 counters on a creature you
//! control." As an additional cost it is one alternative of a choice of costs, "blight 2 or pay
//! {1}", chosen before the total cost is found, and the blight is offered only to a player who
//! controls a creature ([CR 701.68b]).
//!
//! [CR 701.68a]: https://yawgatog.com/resources/magic-rules/#R70168a
//! [CR 701.68b]: https://yawgatog.com/resources/magic-rules/#R70168b

use vellum_card::prelude::*;
use vellum_card::{CostPart, KeywordEffect};

use super::LAND;
use super::cast::Game;
use crate::facade::card::Purpose;
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile, Slot};

const fn creature(power: i8, toughness: i8) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        has_mana_cost: true,
        ..Face::EMPTY
    }
}

static SMALL: CardDef = card("Test Blight One One", &[creature(1, 1)]);
static LARGE: CardDef = card("Test Blight Three Three", &[creature(3, 3)]);

/// "As an additional cost to cast this spell, blight 2 or pay {1}."
const BLIGHT_OR_PAY: &[CostPart] = &[CostPart::OneOf(&[
    Cost::blight(2),
    Cost::mana(ManaCost::generic(1)),
])];

/// {W} sorcery: "As an additional cost to cast this spell, blight 2 or pay {1}. Draw a card."
static DRAW: CardDef = card(
    "Test Blight Draw",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        additional_cost: BLIGHT_OR_PAY,
        abilities: &[Ability::spell().effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// {W} instant: "Counter target spell."
static COUNTER: CardDef = card(
    "Test Blight Counter",
    &[Face {
        types: Types::INSTANT,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        abilities: &[Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&counter(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static BLIGHT_ONE: Effect = Effect::Keyword(&KeywordEffect::Blight {
    player: Players::You,
    count: Amount::Fixed(1),
});

/// {W} sorcery: "Blight 1."
static BLIGHT: CardDef = card(
    "Test Blight Instruction",
    &[Face {
        types: Types::SORCERY,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        abilities: &[Ability::spell().effect(&BLIGHT_ONE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An artifact: "{T} or {3}: Draw a card.", a choice of costs in an activation cost, as
/// forage's.
static FORAGER: CardDef = card(
    "Test Blight Forager",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::of_parts(&[CostPart::OneOf(&[
            Cost::TAP,
            Cost::mana(ManaCost::generic(3)),
        ])]))
        .effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &SMALL, &LARGE, &DRAW, &COUNTER, &BLIGHT, &FORAGER]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Blight One One"),
    (2, "Test Blight Three Three"),
    (1, "Test Blight Draw"),
    (1, "Test Blight Counter"),
    (1, "Test Blight Instruction"),
    (1, "Test Blight Forager"),
];

/// A game at its starting player's main phase with `lands` untapped lands of theirs.
fn game(lands: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..lands {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g
}

fn cast(g: &mut Game, name: &str) -> Slot {
    let slot = g.give(g.me, name, Zone::Hand);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    slot
}

fn minus_ones(g: &Game, slot: Slot) -> u32 {
    g.s.counters_of(slot, CounterKind::MinusOne).into()
}

fn in_graveyard(g: &Game, name: &str) -> usize {
    g.s.graveyard(g.me)
        .iter()
        .filter(|&&slot| g.s.definition_name(&g.t, slot) == name)
        .count()
}

fn untapped_lands(g: &Game) -> usize {
    super::fixture_slots(g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Battlefield)))
        .filter(|&slot| {
            g.s.definition_name(&g.t, slot) == LAND.name && !g.s.object(slot).is_tapped()
        })
        .count()
}

/// The alternatives a choice of costs offers, by index.
fn offered(d: &Decision) -> Vec<u8> {
    assert_eq!(
        (d.kind, d.prompt.purpose),
        (DecisionKind::Mode, Purpose::CostChoice),
        "{d:?}"
    );
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Number(n)) => Some(n),
            _ => None,
        })
        .collect()
}

/// With a creature and the mana for both, the player chooses which alternative to pay, and
/// pays only that one.
#[test]
fn a_choice_of_costs_asks_which_to_pay() {
    for choice in 0..=1u8 {
        let mut g = game(2);
        let large = g.give(g.me, LARGE.name, Zone::Battlefield);
        let spell = cast(&mut g, DRAW.name);
        assert_eq!(offered(&g.decide()), [0, 1]);
        g.pick(Opt::Number(choice));
        assert_eq!(g.s.object(spell).zone(), Zone::Stack);
        let (counters, untapped) = if choice == 0 { (2, 1) } else { (0, 0) };
        assert_eq!(
            (minus_ones(&g, large), untapped_lands(&g)),
            (counters, untapped)
        );
    }
}

/// With no creature the player can't choose to blight (CR 701.68b), so the mana is paid and
/// nothing is asked.
#[test]
fn no_creature_pays_the_mana_without_asking() {
    let mut g = game(2);
    let spell = cast(&mut g, DRAW.name);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!(untapped_lands(&g), 0);
}

/// Without the mana for {1} more, blight is the only alternative, and it is taken without
/// asking; with neither, the spell is not offered.
#[test]
fn no_spare_mana_blights_without_asking() {
    let mut g = game(1);
    let large = g.give(g.me, LARGE.name, Zone::Battlefield);
    let spell = cast(&mut g, DRAW.name);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!((minus_ones(&g, large), untapped_lands(&g)), (2, 0));

    let mut g = game(1);
    let spell = g.give(g.me, DRAW.name, Zone::Hand);
    assert!(!g.offers_cast(spell));
}

/// All the counters go on the one creature chosen (CR 701.68a: "a creature"), and a creature
/// the counters kill may be chosen: the 1/1 dies once the spell is cast.
#[test]
fn the_counters_go_on_one_creature_which_need_not_survive() {
    let mut g = game(1);
    let small = g.give(g.me, SMALL.name, Zone::Battlefield);
    let large = g.give(g.me, LARGE.name, Zone::Battlefield);
    let spell = cast(&mut g, DRAW.name);
    let d = g.decide();
    assert_eq!(
        (d.kind, d.prompt.purpose, d.len()),
        (DecisionKind::ChooseObject, Purpose::Blight, 2)
    );
    g.pick_object(small);
    assert_eq!(g.s.object(spell).zone(), Zone::Stack);
    assert_eq!(minus_ones(&g, large), 0);
    g.pass_both();
    g.decide();
    assert_eq!(in_graveyard(&g, SMALL.name), 1);
}

/// +1/+1 and -1/-1 counters on one permanent are removed in pairs (see CR 704.5q): three
/// +1/+1 counters and two -1/-1 counters leave one +1/+1 counter.
#[test]
fn plus_one_and_minus_one_counters_cancel() {
    let mut g = game(1);
    let large = g.give(g.me, LARGE.name, Zone::Battlefield);
    g.s.board()
        .set_counters(large, CounterKind::PlusOne, 3)
        .unwrap();
    cast(&mut g, DRAW.name);
    g.decide();
    assert_eq!(
        (
            u32::from(g.s.counters_of(large, CounterKind::PlusOne)),
            minus_ones(&g, large)
        ),
        (1, 0)
    );
}

/// The counters are a cost, paid as the spell is cast: a spell countered still leaves them.
#[test]
fn a_countered_spell_leaves_the_counters() {
    let mut g = game(1);
    let large = g.give(g.me, LARGE.name, Zone::Battlefield);
    g.give(g.them, LAND.name, Zone::Battlefield);
    let counter = g.give(g.them, COUNTER.name, Zone::Hand);
    // Its caster would only pass with their own spell alone on the stack, so the opponent
    // is asked next.
    let spell = cast(&mut g, DRAW.name);
    assert_eq!(g.decide().player, g.them);
    g.pick(Opt::Cast {
        slot: counter,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    });
    g.pass_both();
    g.decide();
    assert_eq!(g.s.object(spell).zone(), Zone::Graveyard);
    assert_eq!(minus_ones(&g, large), 2);
}

/// "Blight 1." as an instruction: the only creature gets the counter without a question.
#[test]
fn blight_as_an_instruction_puts_the_counter_on_a_creature() {
    let mut g = game(1);
    let large = g.give(g.me, LARGE.name, Zone::Battlefield);
    cast(&mut g, BLIGHT.name);
    g.pass_both();
    assert_eq!(minus_ones(&g, large), 1);
}

/// A choice of costs in an activation cost: "{T} or {3}". Untapped with no mana, the tap is
/// paid; tapped with three lands, the {3}.
#[test]
fn an_activation_pays_its_choice_of_costs() {
    let mut g = game(0);
    let forager = g.give(g.me, FORAGER.name, Zone::Battlefield);
    let activate = Opt::Activate {
        slot: forager,
        ability: crate::facade::card::ObjectAbility::Own(crate::facade::card::AbilityIx::new(0)),
    };
    g.pick(activate);
    assert!(g.s.object(forager).is_tapped());

    let mut g = game(3);
    let forager = g.give(g.me, FORAGER.name, Zone::Battlefield);
    g.s.board().set_tapped(forager, true);
    g.pick(Opt::Activate {
        slot: forager,
        ability: crate::facade::card::ObjectAbility::Own(crate::facade::card::AbilityIx::new(0)),
    });
    assert_eq!(untapped_lands(&g), 0);
}
