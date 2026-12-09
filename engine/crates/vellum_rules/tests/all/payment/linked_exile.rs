//! Payment and standalone activations of a source whose mana comes from linked exile.

use super::{Game, tapped};
use crate::cast::cast;
use crate::facade::bitboard::Bitboard;
use crate::facade::ids::Slot;
use crate::facade::mana::{self, Paying};
use crate::facade::replacement::event::Sink;
use crate::facade::{CardTable, Opt, Profile, reference};
use vellum_card::definition::Shape;
use vellum_card::effect::build::{exile_linked, exiled_with_this, hand_of, return_to_hand, you};
use vellum_card::phrases::when_enters;
use vellum_card::{
    Ability, AbilityIx, CardDef, Colors, Cost, Face, ManaColor, ManaCost, ObjectAbility, Term,
    Types, Zone,
};

static SOURCE: CardDef = CardDef {
    name: "Test Linked Mana",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            when_enters(&exile_linked(hand_of(&you()))),
            Ability::mana_of(Cost::TAP, &[Term::colors_of_exiled_with_this()]),
            Ability::activated(Cost::NONE).effect(&return_to_hand(exiled_with_this())),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static TWO_COLORS: CardDef = CardDef {
    name: "Test Red Green Card",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        colors: Colors(Colors::RED.0 | Colors::GREEN.0),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BLUE_CARD: CardDef = CardDef {
    name: "Test Blue Card",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::SORCERY,
        colors: Colors::BLUE,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static NO_COLORS: CardDef = CardDef {
    name: "Test Colorless Card",
    shape: Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

fn enters(cards: &[&CardDef]) -> (Game, Slot) {
    static CARDS: CardTable = CardTable::new(&[&SOURCE, &TWO_COLORS, &NO_COLORS, &BLUE_CARD]);
    let deck = &[
        (4, SOURCE.name),
        (4, TWO_COLORS.name),
        (28, NO_COLORS.name),
        (4, BLUE_CARD.name),
    ];
    let mut g = Game::with(&CARDS, deck, Profile::EXACT);
    let source = g.give(g.me, SOURCE.name, Zone::Hand);
    for card in cards {
        g.give(g.me, card.name, Zone::Hand);
    }

    g.pick(cast(source));
    g.pass_both();
    assert_eq!(g.s.object(source).zone(), Zone::Battlefield);
    assert_colors(&g, &[]);
    g.pass_both();
    assert_eq!(g.s.in_zone(Zone::Exile).count() as usize, cards.len());
    (g, source)
}

fn assert_colors(g: &Game, colors: &[ManaColor]) {
    reference::check_references(&g.s, &g.t).unwrap();
    for color in ManaColor::ALL {
        let mut symbols = [0; 6];
        symbols[color.index()] = 1;
        let cost = ManaCost::new(0, symbols);
        let expected = colors.contains(&color);
        assert_eq!(
            reference::reference_sequences(&g.s, &g.t, g.me, cost),
            Some(expected)
        );
        let plans = mana::plans(
            &g.s,
            &g.t,
            &mut Sink::off(),
            g.me,
            cost,
            Bitboard::EMPTY,
            false,
            Paying::NOTHING,
        )
        .unwrap();
        assert_eq!(!plans.is_empty(), expected, "{color:?}");
    }
}

#[test]
fn linked_exile_pays_only_with_colors_of_the_exiled_card() {
    let (mut g, source) = enters(&[&TWO_COLORS]);
    assert_colors(&g, &[ManaColor::Red, ManaColor::Green]);
    assert_eq!(
        mana::mana_contribution(&g.s, &g.t, g.me, source),
        Some((1, false))
    );

    for color in [ManaColor::Red, ManaColor::Green] {
        let mut symbols = [0; 6];
        symbols[color.index()] = 1;
        let cost = ManaCost::new(0, symbols);
        let option = Opt::Mana {
            slot: source,
            color,
        };
        let options =
            mana::manual_options(&g.s, &g.t, g.me, cost, Bitboard::EMPTY, Paying::NOTHING).unwrap();
        assert!(options.as_slice().contains(&option));

        let plans = mana::plans(
            &g.s,
            &g.t,
            &mut Sink::off(),
            g.me,
            cost,
            Bitboard::EMPTY,
            false,
            Paying::NOTHING,
        )
        .unwrap();
        let mut paid = g.s;
        mana::pay(
            &mut paid,
            &g.t,
            &mut Sink::off(),
            g.me,
            cost,
            Bitboard::EMPTY,
            plans.only().unwrap(),
            Paying::NOTHING,
        )
        .unwrap();
        assert!(paid.object(source).is_tapped());
        assert_eq!(paid.player(g.me).mana().amounts(), [0; 6]);
    }

    g.s.set_profile(Profile {
        taps_mana: Some(g.me),
        full_control: Some(g.me),
        ..Profile::EXACT
    });
    g.pick(Opt::Activate {
        slot: source,
        ability: ObjectAbility::Own(AbilityIx::new(1)),
    });
    assert!(tapped(&g, source));
    let choice = g.current();
    assert_eq!(choice.len(), 2);
    g.pick(Opt::Number(4));
    assert_eq!(g.s.player(g.me).mana().amounts(), [0, 0, 0, 0, 1, 0]);
}

#[test]
fn linked_exile_combines_the_colors_of_multiple_cards() {
    let (g, _) = enters(&[&TWO_COLORS, &BLUE_CARD]);
    assert_colors(&g, &[ManaColor::Blue, ManaColor::Red, ManaColor::Green]);
    assert_eq!(
        reference::reference_sequences(&g.s, &g.t, g.me, ManaCost::new(0, [0, 0, 0, 1, 1, 0])),
        Some(false),
    );
}

#[test]
fn linked_exile_with_no_colored_cards_is_no_mana_source() {
    for exiled in [&[][..], &[&NO_COLORS][..]] {
        let (g, source) = enters(exiled);
        assert_colors(&g, &[]);
        assert_eq!(mana::mana_contribution(&g.s, &g.t, g.me, source), None);
        assert_eq!(
            reference::reference_sequences(&g.s, &g.t, g.me, ManaCost::generic(1)),
            Some(false)
        );
    }
}

#[test]
fn linked_exile_stops_producing_mana_when_the_card_leaves_exile() {
    let (mut g, source) = enters(&[&TWO_COLORS]);
    let exiled = g.s.in_zone(Zone::Exile).sole().unwrap();
    assert_colors(&g, &[ManaColor::Red, ManaColor::Green]);
    g.pick(Opt::Activate {
        slot: source,
        ability: ObjectAbility::Own(AbilityIx::new(2)),
    });
    g.pass_both();
    assert_eq!(g.s.object(exiled).zone(), Zone::Hand);
    assert_colors(&g, &[]);
    assert_eq!(mana::mana_contribution(&g.s, &g.t, g.me, source), None);
}

#[test]
fn linked_exile_mana_renders_as_card_text() {
    assert_eq!(
        vellum_card::render::render_ability(&SOURCE.faces[0].abilities[1]),
        "{T}: Add one mana of any of the exiled card's colors."
    );
}
