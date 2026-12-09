//! A mana ability of a card in a hand, "Exile this card from your hand: Add {R}.": the card
//! pays for a spell and is exiled, adds mana at priority, never pays for its own cast, is kept
//! when the battlefield pays, and counts as mana for what the player could cast later.

use super::LAND;
use super::cast::{Game, ISLAND, cast};
use crate::facade::card::{
    Ability, CardDef, Cost, CostAction, CostPart, Face, ManaColor, ManaSet, Types,
};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::table::Capability;
use crate::facade::{CardTable, DecisionKind, GameTable, Opt, Payment, Profile};
use vellum_kernel::format::Format;

/// "Exile this card from your hand: Add {R}." on a {2}{R} creature.
static GUIDE: CardDef = vellum_card::definition::card(
    "Test Spirit Guide",
    &[Face {
        cost: vellum_card::mana("{2}{R}"),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::This(CostAction::Exile)]),
            ManaSet::one(ManaColor::Red),
        )
        .in_hand()],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// An instant of each cost the tests pay.
static RED: CardDef = vellum_card::definition::card(
    "Test Red",
    &[Face {
        cost: vellum_card::mana("{R}"),
        types: Types::INSTANT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static ONE: CardDef = vellum_card::definition::card(
    "Test One",
    &[Face {
        cost: vellum_card::mana("{1}"),
        types: Types::INSTANT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static WHITE: CardDef = vellum_card::definition::card(
    "Test White",
    &[Face {
        cost: vellum_card::mana("{W}"),
        types: Types::INSTANT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static BLUE_RED: CardDef = vellum_card::definition::card(
    "Test Blue Red",
    &[Face {
        cost: vellum_card::mana("{U}{R}"),
        types: Types::INSTANT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &ISLAND, &GUIDE, &RED, &ONE, &WHITE, &BLUE_RED]);

fn game(payment: Payment) -> Game {
    let deck = &[
        (20, LAND.name),
        (10, ISLAND.name),
        (4, GUIDE.name),
        (2, RED.name),
        (2, ONE.name),
        (1, WHITE.name),
        (1, BLUE_RED.name),
    ];
    Game::with(
        &CARDS,
        deck,
        Profile {
            payment,
            ..Profile::EXACT
        },
    )
}

/// Answers any payment decision the cast left open with its first plan, as a rollout does.
fn settle(g: &mut Game) {
    while g.current().kind != DecisionKind::Priority {
        g.choose(crate::facade::Choice(0));
    }
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

#[test]
fn sequence_reference_counts_mana_from_a_card_in_hand_once() {
    let mut g = game(Payment::Greedy);
    g.give(g.me, GUIDE.name, Zone::Hand);
    assert_eq!(
        crate::facade::reference::reference_sequences(&g.s, &g.t, g.me, vellum_card::mana("{R}")),
        Some(true)
    );
    assert_eq!(
        crate::facade::reference::reference_sequences(
            &g.s,
            &g.t,
            g.me,
            vellum_card::mana("{R}{R}")
        ),
        Some(false)
    );
}

#[test]
fn hand_mana_can_pay_the_price_of_a_mana_ability() {
    static SIGNET: CardDef = vellum_card::definition::card(
        "Test Signet",
        &[Face {
            types: Types::ARTIFACT,
            abilities: &[Ability::mana_of(
                Cost::of(vellum_card::mana("{1}"), &[CostPart::TAP]),
                &[
                    vellum_card::Term::one(ManaColor::White),
                    vellum_card::Term::one(ManaColor::Blue),
                ],
            )],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
    );
    static CARDS: CardTable = CardTable::new(&[&LAND, &GUIDE, &SIGNET]);
    let mut g = Game::with(
        &CARDS,
        &[(38, LAND.name), (1, GUIDE.name), (1, SIGNET.name)],
        Profile::EXACT,
    );
    g.give(g.me, GUIDE.name, Zone::Hand);
    g.give(g.me, SIGNET.name, Zone::Battlefield);
    crate::facade::continuous::layers::refresh(
        &mut g.s,
        &g.t,
        &mut crate::facade::replacement::event::Sink::off(),
    )
    .unwrap();
    assert_eq!(
        crate::facade::reference::reference_sequences(
            &g.s,
            &g.t,
            g.me,
            vellum_card::mana("{W}{U}")
        ),
        Some(true)
    );
}

#[test]
fn a_card_in_hand_pays_for_a_spell_and_is_exiled() {
    for payment in [Payment::Greedy, Payment::KeepMostPayable] {
        let mut g = game(payment);
        let guide = g.give(g.me, GUIDE.name, Zone::Hand);
        let red = g.give(g.me, RED.name, Zone::Hand);
        assert!(g.offers_cast(red), "{payment:?}");
        g.pick(cast(red));
        settle(&mut g);
        assert_eq!(zone(&g, red), Zone::Stack, "{payment:?}");
        assert_eq!(zone(&g, guide), Zone::Exile, "{payment:?}");
        assert_eq!(g.s.player(g.me).mana()[ManaColor::Red], 0, "{payment:?}");
    }
}

#[test]
fn a_manual_payment_offers_the_card_in_hand() {
    let mut g = game(Payment::Manual);
    let guide = g.give(g.me, GUIDE.name, Zone::Hand);
    let red = g.give(g.me, RED.name, Zone::Hand);
    g.pick(cast(red));
    let d = g.current();
    if d.kind != DecisionKind::Priority {
        g.pick(Opt::Mana {
            slot: guide,
            color: ManaColor::Red,
        });
    }
    settle(&mut g);
    assert_eq!(zone(&g, red), Zone::Stack);
    assert_eq!(zone(&g, guide), Zone::Exile);
}

#[test]
fn a_card_in_hand_adds_mana_with_the_stack_empty() {
    let mut g = game(Payment::Manual);
    let guide = g.give(g.me, GUIDE.name, Zone::Hand);
    // Something else to do, so that the player has a priority decision.
    g.give(g.me, LAND.name, Zone::Hand);
    assert!(g.s.stack().is_empty());
    g.pick(Opt::Mana {
        slot: guide,
        color: ManaColor::Red,
    });
    assert_eq!(zone(&g, guide), Zone::Exile);
    assert_eq!(g.s.player(g.me).mana()[ManaColor::Red], 1);
}

#[test]
fn a_card_in_hand_is_never_a_source_for_its_own_cast() {
    let mut g = game(Payment::Greedy);
    let guide = g.give(g.me, GUIDE.name, Zone::Hand);
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    // Two Plains and its own {R} would pay {2}{R}, but the card is on the stack by then.
    assert!(!g.offers_cast(guide));
    // A second copy pays the {R}. The two are interchangeable, so one of them is offered.
    let other = g.give(g.me, GUIDE.name, Zone::Hand);
    let (cast_one, kept) = if g.offers_cast(guide) {
        (guide, other)
    } else {
        (other, guide)
    };
    assert!(g.offers_cast(cast_one));
    g.pick(cast(cast_one));
    settle(&mut g);
    assert_eq!(zone(&g, cast_one), Zone::Stack);
    assert_eq!(zone(&g, kept), Zone::Exile);
}

#[test]
fn a_payment_the_battlefield_can_make_leaves_the_card_in_hand() {
    for payment in [Payment::Greedy, Payment::KeepMostPayable] {
        let mut g = game(payment);
        let guide = g.give(g.me, GUIDE.name, Zone::Hand);
        let land = g.give(g.me, LAND.name, Zone::Battlefield);
        let one = g.give(g.me, ONE.name, Zone::Hand);
        g.pick(cast(one));
        settle(&mut g);
        assert_eq!(zone(&g, one), Zone::Stack, "{payment:?}");
        assert_eq!(zone(&g, guide), Zone::Hand, "{payment:?}");
        assert!(g.s.object(land).is_tapped(), "{payment:?}");
    }
}

/// With a Plains and an Island to pay {1}, the human's payment taps the Plains when the card in
/// hand counts as {R} for later, which keeps {U}{R} castable. Without that {R}, it would tap the
/// Island to keep {W} castable.
#[test]
fn the_lookahead_counts_the_card_in_hand_as_mana_for_later() {
    for with_guide in [true, false] {
        let (plains, island) = pay_one_with_plains_and_island(with_guide);
        assert_eq!(plains, with_guide, "with the card in hand: {with_guide}");
        assert_eq!(island, !with_guide, "with the card in hand: {with_guide}");
    }
}

/// Pays {1} with a Plains and an Island on the battlefield, {W} and {U}{R} in hand and, if
/// `with_guide`, the card that makes {R} in hand. Returns whether the Plains and the Island
/// are tapped.
fn pay_one_with_plains_and_island(with_guide: bool) -> (bool, bool) {
    let mut g = game(Payment::KeepMostPayable);
    let guide = with_guide.then(|| g.give(g.me, GUIDE.name, Zone::Hand));
    let plains = g.give(g.me, LAND.name, Zone::Battlefield);
    let island = g.give(g.me, ISLAND.name, Zone::Battlefield);
    g.give(g.me, WHITE.name, Zone::Hand);
    g.give(g.me, BLUE_RED.name, Zone::Hand);
    let one = g.give(g.me, ONE.name, Zone::Hand);
    g.s.set_profile(Profile {
        payment: Payment::KeepMostPayable,
        taps_mana: Some(g.me),
        ..Profile::EXACT
    });
    g.pick(cast(one));
    settle(&mut g);
    assert_eq!(zone(&g, one), Zone::Stack);
    if let Some(guide) = guide {
        assert_eq!(zone(&g, guide), Zone::Hand);
    }
    (
        g.s.object(plains).is_tapped(),
        g.s.object(island).is_tapped(),
    )
}

/// Only a game with such a card looks in hands for mana.
#[test]
fn only_a_game_with_the_card_has_hand_mana() {
    static WITHOUT: CardTable = CardTable::new(&[&LAND, &RED]);
    let lands = &[(40, LAND.name)];
    let t = GameTable::new(Format::CONSTRUCTED, &WITHOUT, [lands, lands]).unwrap();
    assert!(!t.can(Capability::HandMana));
    assert!(game(Payment::Greedy).t.can(Capability::HandMana));
}
