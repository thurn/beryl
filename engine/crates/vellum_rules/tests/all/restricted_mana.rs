//! Restricted mana of more than one unit, restricted mana that pays for activated abilities,
//! and the colorless and colored filters ([CR 106.6]): "Some spells or abilities that produce
//! mana restrict how that mana can be spent ... This doesn't affect the mana's type."
//!
//! [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066

use vellum_card::effect::build::{gain_life, you};
use vellum_card::{
    AbilityIx, ManaCost, ManaRestriction, ObjectAbility, Subtype, Words, Zone as CardZone,
};

use super::cast::{Game, cast};
use crate::facade::card::{
    Ability, CardDef, Colors, Cost, Face, FaceIx, Keywords, LayerSpec, ManaColor, ManaSet,
    Modification, Objects, Types,
};
use crate::facade::decision::DecisionKind;
use crate::facade::filter::{Evaluate, Filter};
use crate::facade::fixed::Full;
use crate::facade::ids::{Slot, SlotId};
use crate::facade::layout::{Large, Layout};
use crate::facade::mana::{self, Paying};
use crate::facade::state::Zone;
use crate::facade::{Bitboard, CardTable, Decklist, Opt, Profile};

const COLORLESS: u8 = 1 << 5;

const COLORLESS_ELDRAZI: Filter =
    Filter::All(&[Filter::Subtype(Subtype::Eldrazi), Filter::Colorless]);

/// "Spend this mana only to cast colorless Eldrazi spells or activate abilities of colorless
/// Eldrazi."
static ELDRAZI_ONLY: ManaRestriction = ManaRestriction {
    cast: COLORLESS_ELDRAZI,
    abilities: Some(&COLORLESS_ELDRAZI),
    of_chosen_type: false,
    rider: None,
};

const LAND: Face = Face {
    types: Types::LAND,
    ..Face::EMPTY
};

/// "{T}: Add {C}. {T}: Add {C}{C}. Spend this mana only to cast colorless Eldrazi spells or
/// activate abilities of colorless Eldrazi."
static TEMPLE: CardDef = vellum_card::card(
    "Test Temple",
    &[LAND.abilities(&[
        Ability::tap_for_mana(ManaSet {
            colors: COLORLESS,
            amount: 1,
        }),
        Ability::tap_for_mana(ManaSet {
            colors: COLORLESS,
            amount: 2,
        })
        .spent_only(&ELDRAZI_ONLY),
    ])],
);

/// The Temple's restricted ability alone, so that a payment can only tap for two restricted
/// mana.
static PAIR: CardDef = vellum_card::card(
    "Test Restricted Pair",
    &[LAND.abilities(&[Ability::tap_for_mana(ManaSet {
        colors: COLORLESS,
        amount: 2,
    })
    .spent_only(&ELDRAZI_ONLY)])],
);

/// A green Eldrazi with devoid, so colorless. "{2}: You gain 1 life." on the battlefield, and
/// the same from the graveyard.
static SPAWNER: CardDef = vellum_card::card(
    "Test Devoid Eldrazi",
    &[Face {
        types: Types::CREATURE,
        subtypes: vellum_card::SubtypeWords::new(vellum_card::Subtypes::of(&[Subtype::Eldrazi])),
        keywords: Keywords::DEVOID,
        colors: Colors::GREEN,
        cost: vellum_card::mana("{2}"),
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            Ability::activated(Cost::mana(vellum_card::mana("{2}"))).effect(&gain_life(you(), 1)),
            Ability::activated(Cost::mana(vellum_card::mana("{2}")))
                .effect(&gain_life(you(), 1))
                .in_graveyard(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A colorless Eldrazi costing {1}.
static SCION: CardDef = vellum_card::card(
    "Test Small Eldrazi",
    &[Face {
        types: Types::CREATURE,
        subtypes: vellum_card::SubtypeWords::new(vellum_card::Subtypes::of(&[Subtype::Eldrazi])),
        cost: vellum_card::mana("{1}"),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A colorless artifact creature that is no Eldrazi.
static CONSTRUCT: CardDef = vellum_card::card(
    "Test Construct",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        cost: vellum_card::mana("{2}"),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// "Artifacts are blue."
static PAINT: CardDef = vellum_card::card(
    "Test Blue Artifacts",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: CardZone::Battlefield,
                filter: Filter::Types(Types::ARTIFACT),
            },
            condition: None,
            modifications: &[Modification::AddColors(Colors::BLUE)],
        })])],
);

static CARDS: CardTable = CardTable::new(&[&TEMPLE, &PAIR, &SPAWNER, &SCION, &CONSTRUCT, &PAINT]);

const DECK: &Decklist = &[
    (6, "Test Temple"),
    (6, "Test Restricted Pair"),
    (4, "Test Devoid Eldrazi"),
    (4, "Test Small Eldrazi"),
    (4, "Test Construct"),
    (1, "Test Blue Artifacts"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn generic(n: u8) -> ManaCost {
    ManaCost::generic(n)
}

/// Whether `g.me` can pay `cost` for casting the card in `slot`, the layers brought up to date
/// first.
fn pays_casting(g: &mut Game, cost: ManaCost, slot: Slot) -> Result<bool, Full> {
    g.current();
    let paying = Paying::casting(&g.s, &g.t, slot, FaceIx::FRONT);
    mana::payable(&g.s, &g.t, g.me, cost, Bitboard::EMPTY, paying)
}

/// Takes the only payment plan, if the payment asks for one, back to priority.
fn finish_payment(g: &mut Game) {
    if g.current().kind == DecisionKind::PaymentPlan {
        g.pick(Opt::Plan(0));
    }
    assert_eq!(g.current().kind, DecisionKind::Priority);
}

fn activate(slot: Slot, index: u8) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::Own(AbilityIx::new(index)),
    }
}

/// A source of two restricted mana pays two of a colorless Eldrazi spell's cost, and none of
/// another spell's. The Temple's unrestricted {C} still pays one of anything.
#[test]
fn two_restricted_mana_pay_two_of_a_matching_spell_and_none_of_another() {
    let mut g = game();
    let pair = g.give(g.me, PAIR.name, Zone::Battlefield);
    let eldrazi = g.give(g.me, SPAWNER.name, Zone::Hand);
    let construct = g.give(g.me, CONSTRUCT.name, Zone::Hand);
    assert_eq!(pays_casting(&mut g, generic(2), eldrazi), Ok(true));
    assert_eq!(pays_casting(&mut g, generic(3), eldrazi), Ok(false));
    assert_eq!(pays_casting(&mut g, generic(1), construct), Ok(false));

    assert!(g.offers_cast(eldrazi));
    assert!(!g.offers_cast(construct));
    g.pick(cast(eldrazi));
    finish_payment(&mut g);
    assert_eq!(g.s.object(eldrazi).zone(), Zone::Stack);
    assert!(g.s.object(pair).is_tapped());
    assert!(g.s.player(g.me).remembered_mana().is_empty());
    assert_eq!(g.s.player(g.me).mana().amounts(), [0; 6]);

    let mut g = game();
    g.give(g.me, TEMPLE.name, Zone::Battlefield);
    let eldrazi = g.give(g.me, SPAWNER.name, Zone::Hand);
    let construct = g.give(g.me, CONSTRUCT.name, Zone::Hand);
    assert_eq!(pays_casting(&mut g, generic(2), eldrazi), Ok(true));
    assert_eq!(pays_casting(&mut g, generic(2), construct), Ok(false));
    assert_eq!(pays_casting(&mut g, generic(1), construct), Ok(true));
}

/// A payment that spends one of the two restricted mana leaves the other floating, and it
/// keeps its restriction (CR 106.6).
#[test]
fn the_unspent_unit_floats_with_its_restriction() {
    let mut g = game();
    let pair = g.give(g.me, PAIR.name, Zone::Battlefield);
    let scion = g.give(g.me, SCION.name, Zone::Hand);
    let eldrazi = g.give(g.me, SPAWNER.name, Zone::Hand);
    let construct = g.give(g.me, CONSTRUCT.name, Zone::Hand);
    g.pick(cast(scion));
    finish_payment(&mut g);
    assert_eq!(g.s.object(scion).zone(), Zone::Stack);
    assert!(g.s.object(pair).is_tapped());
    assert_eq!(
        g.s.player(g.me).mana().amounts(),
        [0; 6],
        "none unrestricted"
    );
    let floating = g.s.player(g.me).remembered_mana();
    assert_eq!(floating.len(), 1);
    assert_eq!(floating[0].color, ManaColor::Colorless);
    assert_eq!(
        g.t.restriction_id(&ELDRAZI_ONLY),
        Some(floating[0].restriction)
    );
    assert_eq!(pays_casting(&mut g, generic(1), eldrazi), Ok(true));
    assert_eq!(pays_casting(&mut g, generic(1), construct), Ok(false));
}

/// Restricted mana pays for an activated ability of a colorless Eldrazi on the battlefield,
/// and not for one of an Eldrazi card in a graveyard, which is no permanent.
#[test]
fn restricted_mana_pays_for_an_ability_of_a_matching_permanent_only() {
    let mut g = game();
    let pair = g.give(g.me, PAIR.name, Zone::Battlefield);
    let eldrazi = g.give(g.me, SPAWNER.name, Zone::Battlefield);
    let life = g.s.player(g.me).life();
    let d = g.current();
    assert!(super::cast::index_of(&d, activate(eldrazi, 0)).is_some());
    g.pick(activate(eldrazi, 0));
    finish_payment(&mut g);
    assert!(g.s.object(pair).is_tapped());
    assert!(g.s.player(g.me).remembered_mana().is_empty());
    g.pass_both();
    assert_eq!(g.s.player(g.me).life(), life + 1);

    let mut g = game();
    g.give(g.me, PAIR.name, Zone::Battlefield);
    let buried = g.give(g.me, SPAWNER.name, Zone::Graveyard);
    let d = g.current();
    assert!(super::cast::index_of(&d, activate(buried, 1)).is_none());
    let paying = Paying::activating(&g.s, &g.t, buried);
    assert_eq!(
        mana::payable(&g.s, &g.t, g.me, generic(2), Bitboard::EMPTY, paying),
        Ok(false)
    );
    // Unrestricted mana pays for it.
    g.s.add_mana(g.me, None, ManaColor::Colorless, 2).unwrap();
    let d = g.current();
    assert!(super::cast::index_of(&d, activate(buried, 1)).is_some());
}

/// A card with devoid is colorless, and a colorless card an effect makes blue is colored.
#[test]
fn colorless_reads_colors_after_devoid_and_color_effects() {
    let passes =
        |g: &Game, filter: Filter, slot: Slot| filter.matches(&g.s, &g.t, slot, g.me, &Words::NONE);
    let mut g = game();
    let devoid = g.give(g.me, SPAWNER.name, Zone::Battlefield);
    let in_hand = g.give(g.me, SPAWNER.name, Zone::Hand);
    let construct = g.give(g.me, CONSTRUCT.name, Zone::Battlefield);
    g.current();
    for slot in [devoid, in_hand, construct] {
        assert!(passes(&g, Filter::Colorless, slot));
        assert!(!passes(&g, Filter::Colored, slot));
    }
    g.give(g.me, PAINT.name, Zone::Battlefield);
    g.current();
    assert!(!passes(&g, Filter::Colorless, construct));
    assert!(passes(&g, Filter::Colored, construct));
    assert!(passes(&g, Filter::Colorless, devoid));
}

/// A [`Small`](crate::facade::layout::Small) payment holds four sources of restricted mana: a fifth
/// is [`Full`], and the game goes on in [`Large`], where the five pay.
#[test]
fn a_fifth_restricted_source_is_full_in_small_and_pays_in_large() {
    let mut g = game();
    let eldrazi = g.give(g.me, SPAWNER.name, Zone::Hand);
    for _ in 0..4 {
        g.give(g.me, PAIR.name, Zone::Battlefield);
    }
    assert_eq!(pays_casting(&mut g, generic(8), eldrazi), Ok(true));
    g.give(g.me, PAIR.name, Zone::Battlefield);
    assert_eq!(
        pays_casting(&mut g, generic(10), eldrazi),
        Err(Full::here())
    );

    let large = g.s.widen();
    let slot: <Large as Layout>::Slot = SlotId::to(eldrazi).unwrap();
    let paying = Paying::casting(&large, &g.t, slot, FaceIx::FRONT);
    let none = Bitboard::EMPTY;
    assert_eq!(
        mana::payable(&large, &g.t, g.me, generic(10), none, paying),
        Ok(true)
    );
    assert_eq!(
        mana::payable(&large, &g.t, g.me, generic(11), none, paying),
        Ok(false)
    );
}
