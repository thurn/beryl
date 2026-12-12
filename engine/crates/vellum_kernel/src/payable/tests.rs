use vellum_card::{
    Amount, Cost, CounterKind, Effect, Face, Filter, ManaColor, ManaCost, ManaSet, Objects,
    Players, Types,
};

use super::*;
use crate::format::Format;
use crate::table::{CardTable, GameTable, TableError};

const CREATURE: Filter = Filter::Types(Types::CREATURE);

const fn activated(cost: Cost) -> Ability {
    Ability::activated(cost)
}

static FILLER: CardDef = CardDef {
    name: "Filler",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// Every part of an activation cost the engine pays, and each cost a spell is cast with.
static PAID: CardDef = CardDef {
    name: "Paid",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[
            activated(Cost::of(
                ManaCost::generic(2),
                &[
                    CostPart::TAP,
                    CostPart::SACRIFICE,
                    CostPart::remove(CounterKind::Story),
                    CostPart::waterbend(2),
                ],
            )),
            activated(Cost::loyalty(-2)),
            Ability::cycling(ManaCost::generic(1)),
            Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        ],
        grants: &[Ability::crew(3)],
        additional_cost: &[CostPart::exile(2, Zone::Graveyard, Filter::Any)],
        casting: &[vellum_card::CastingOption::Evoke {
            cost: ManaCost::NONE,
            parts: &[CostPart::exile(1, Zone::Hand, CREATURE)],
        }],
        ..Face::EMPTY
    }],
    tokens: &[],
};
const SACRIFICE_A_CREATURE: CostPart = CostPart::sacrifice(CREATURE);
static ALTAR: CardDef = CardDef {
    name: "Altar",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[activated(Cost::of_parts(&[SACRIFICE_A_CREATURE]))],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static MAKER: CardDef = CardDef {
    name: "Maker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[],
    tokens: &[&ALTAR],
};
static RITE: CardDef = CardDef {
    name: "Rite",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        additional_cost: &[SACRIFICE_A_CREATURE],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static BLOODLETTER: CardDef = CardDef {
    name: "Bloodletter",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[activated(Cost::of_parts(&[CostPart::This(
            CostAction::Exile,
        )]))],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static FORAGER: CardDef = CardDef {
    name: "Forager",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[activated(Cost::of_parts(&[CostPart::OneOf(&[
            Cost::TAP,
            Cost::mana(ManaCost::generic(3)),
        ])]))],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static TWICE_BENT: CardDef = CardDef {
    name: "Twice Bent",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[activated(Cost::of(
            ManaCost::generic(2),
            &[CostPart::waterbend(1), CostPart::waterbend(1)],
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static FILTER_LAND: CardDef = CardDef {
    name: "Filter Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of(ManaCost::generic(1), &[CostPart::TAP]),
            ManaSet::one(ManaColor::Blue),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "{T}: Add {W}{U}.": two terms, which no payment adds yet.
static KAROO: CardDef = CardDef {
    name: "Karoo",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana_of(
            Cost::TAP,
            &[
                vellum_card::Term::one(ManaColor::White),
                vellum_card::Term::one(ManaColor::Blue),
            ],
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// Its effect reads the creature its crew cost tapped, which the engine does not keep.
static REMEMBERER: CardDef = CardDef {
    name: "Rememberer",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::crew(1).effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Power(Objects::Paid(CostAction::Tap)),
        })],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Sacrifice a creature: Add {C}.": an outlet mana ability.
static OUTLET: CardDef = CardDef {
    name: "Outlet",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of(ManaCost::NONE, &[SACRIFICE_A_CREATURE]),
            ManaSet::one(ManaColor::Colorless),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "{T}, Tap an untapped creature you control: Add one mana of any color."
static TAP_OUTLET: CardDef = CardDef {
    name: "Tap Outlet",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of(
                ManaCost::NONE,
                &[
                    CostPart::TAP,
                    CostPart::Chosen(
                        CostAction::Tap,
                        Chosen {
                            zone: Zone::Battlefield,
                            filter: CREATURE,
                            measure: Measure::Count(1),
                            other: false,
                        },
                    ),
                ],
            ),
            ManaSet::any_color(1),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "{1}, Sacrifice a creature: Add {C}.": an outlet with a mana cost, not supported yet.
static PRICED_OUTLET: CardDef = CardDef {
    name: "Priced Outlet",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of(ManaCost::generic(1), &[SACRIFICE_A_CREATURE]),
            ManaSet::one(ManaColor::Colorless),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// Delve and convoke on one face.
static DELVING_CONVOKER: CardDef = CardDef {
    name: "Delving Convoker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        keywords: vellum_card::Keywords::DELVE.union(vellum_card::Keywords::CONVOKE),
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// Convoke with a hybrid symbol, {G/W}.
static HYBRID_CONVOKER: CardDef = CardDef {
    name: "Hybrid Convoker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        keywords: vellum_card::Keywords::CONVOKE,
        cost: vellum_card::mana("{G/W}"),
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// Improvise with a hybrid symbol, which an artifact never pays.
static HYBRID_IMPROVISER: CardDef = CardDef {
    name: "Hybrid Improviser",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        keywords: vellum_card::Keywords::IMPROVISE,
        cost: vellum_card::mana("{1}{G/W}"),
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Exile this card from your hand: Add {R}." beside the same cost on the battlefield,
/// which no code pays.
static HAND_MANA: CardDef = CardDef {
    name: "Hand Mana",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(EXILE_THIS, ManaSet::one(ManaColor::Red)).in_hand()],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static FIELD_EXILER: CardDef = CardDef {
    name: "Field Exiler",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(EXILE_THIS, ManaSet::one(ManaColor::Red))],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Remove a charge counter from this artifact: Add one mana of any color."
static PRISM: CardDef = CardDef {
    name: "Prism",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::remove(CounterKind::Charge)]),
            ManaSet::any_color(1),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "{T}, Remove a mining counter from this land: Add one mana of any color."
static MINE: CardDef = CardDef {
    name: "Mine",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::TAP, CostPart::remove(CounterKind::Mining)]),
            ManaSet::any_color(1),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "{1}, Remove a charge counter from this artifact: Add {C}{C}.": a counter with a mana
/// price, which no payment pays yet.
static PRICED_PRISM: CardDef = CardDef {
    name: "Priced Prism",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        abilities: &[Ability::mana(
            Cost::of(
                ManaCost::generic(1),
                &[CostPart::remove(CounterKind::Charge)],
            ),
            ManaSet::of(ManaColor::Colorless, 2),
        )],
        ..Face::EMPTY
    }],
    tokens: &[],
};
const EXILE_THIS: Cost = Cost::of_parts(&[CostPart::This(CostAction::Exile)]);
static CARDS: CardTable = CardTable::new(&[
    &FILLER,
    &HAND_MANA,
    &FIELD_EXILER,
    &PRISM,
    &MINE,
    &PRICED_PRISM,
    &PAID,
    &ALTAR,
    &MAKER,
    &RITE,
    &BLOODLETTER,
    &FORAGER,
    &TWICE_BENT,
    &FILTER_LAND,
    &KAROO,
    &OUTLET,
    &TAP_OUTLET,
    &PRICED_OUTLET,
    &REMEMBERER,
    &DELVING_CONVOKER,
    &HYBRID_CONVOKER,
    &HYBRID_IMPROVISER,
]);

fn table(card: &'static str) -> Result<GameTable, TableError> {
    GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [&[(4, "Filler")], &[(1, card)]],
    )
}

#[test]
fn a_table_holds_every_cost_the_engine_pays() {
    assert!(table("Paid").is_ok());
    assert!(table("Rite").is_ok());
    assert!(table("Altar").is_ok());
    assert!(table("Maker").is_ok());
    assert!(table("Filter Land").is_ok());
    assert!(table("Karoo").is_ok());
    assert!(table("Outlet").is_ok());
    assert!(table("Tap Outlet").is_ok());
    assert!(table("Hybrid Improviser").is_ok());
    assert!(table("Hand Mana").is_ok());
    assert!(table("Prism").is_ok());
    assert!(table("Mine").is_ok());
}

#[test]
fn a_table_accepts_hybrid_convoke_and_convoke_with_delve() {
    for card in ["Delving Convoker", "Hybrid Convoker"] {
        assert!(table(card).is_ok(), "{card}");
    }
}

/// A part no code pays would be skipped as its spell is cast or its ability activated:
/// the table is not built, whether the card is in a deck or is a token a deck's card
/// makes, and whether the part is an ability's or a spell's.
#[test]
fn a_table_refuses_a_cost_the_engine_cannot_pay() {
    let refused = |card, unpayable| Some(TableError::Cost { card, unpayable });
    assert_eq!(
        table("Bloodletter").err(),
        refused(
            "Bloodletter",
            Unpayable::Part(CostPart::This(CostAction::Exile))
        )
    );
    // A choice of costs is paid: "{T} or {3}".
    assert!(table("Forager").is_ok());
    assert_eq!(
        table("Twice Bent").err(),
        refused("Twice Bent", Unpayable::Part(CostPart::waterbend(1)))
    );
    assert_eq!(
        table("Priced Outlet").err(),
        refused("Priced Outlet", Unpayable::ManaAbility)
    );
    assert_eq!(
        table("Field Exiler").err(),
        refused("Field Exiler", Unpayable::ManaAbility)
    );
    assert_eq!(
        table("Priced Prism").err(),
        refused("Priced Prism", Unpayable::ManaAbility)
    );
}

/// Spells and abilities share some cost parts and each supports some of its own.
#[test]
fn a_spell_and_an_ability_each_pay_their_own_parts() {
    let spell = |part: &CostPart| supports(part, CostContext::Spell);
    let activation = |part: &CostPart| supports(part, CostContext::Activation);
    let exile = CostPart::exile(1, Zone::Hand, Filter::Any);
    assert!(spell(&exile) && !activation(&exile));
    for part in [CostPart::TAP, CostPart::crew(2), CostPart::Loyalty(1)] {
        assert!(activation(&part) && !spell(&part));
    }
    // Ninjutsu's parts are an ability's, and a returned creature can pay a spell's cost too.
    for part in [
        CostPart::Life(1),
        CostPart::discard(Filter::Any),
        CostPart::exile(3, Zone::Graveyard, Filter::Any),
        CostPart::return_to_hand(Filter::Unblocked),
        SACRIFICE_A_CREATURE,
    ] {
        assert!(activation(&part) && spell(&part));
    }
    // These steps can exile cards from a player's hand or graveyard.
    assert!(!activation(&CostPart::This(CostAction::Exile)));
    assert!(activation(&CostPart::This(CostAction::Reveal)));
    assert!(!spell(&CostPart::exile(1, Zone::Battlefield, Filter::Any)));
}

#[test]
fn a_table_refuses_an_effect_that_names_what_a_cost_took() {
    let refused = TableError::Cost {
        card: "Rememberer",
        unpayable: Unpayable::Named,
    };
    assert_eq!(table("Rememberer").err(), Some(refused));
}
