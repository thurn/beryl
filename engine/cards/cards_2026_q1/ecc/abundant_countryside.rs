// Generated from the card store by `just card header`: notes go below the end marker.
//! Abundant Countryside
//! Land
//!
//! {T}: Add {C}.
//! {T}: Add one mana of any color. Spend this mana only to cast a creature spell.
//! {6}, {T}: Create a 1/1 colorless Shapeshifter creature token with changeling. (It's every
//! creature type.)
// End of the generated card header.

use crate::prelude::*;

static CREATURE_SPELLS: ManaRestriction = ManaRestriction {
    cast: creature(),
    abilities: None,
    of_chosen_type: false,
    rider: None,
};

static SHAPESHIFTER: CardDef = Token::ShapeshifterToken
    .keywords(Keywords::CHANGELING)
    .card();

pub static CARD: CardDef = Printed::AbundantCountryside
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::tap_for_mana(ManaSet::any_color(1)).spent_only(&CREATURE_SPELLS),
        Ability::activated(Cost::of(ManaCost::generic(6), &[CostPart::TAP]))
            .effect(&create_tokens(you(), &SHAPESHIFTER, 1)),
    ])
    .card()
    .creating(&[&SHAPESHIFTER]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const COUNTRYSIDE: &str = Card::AbundantCountryside;
    const TOKEN: &str = "Shapeshifter Token";
    const TOKEN_MANA: &[&str] = &[
        COUNTRYSIDE,
        Card::Plains,
        Card::Plains,
        Card::Plains,
        Card::Plains,
        Card::Plains,
        Card::Plains,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Abundant Countryside produces unrestricted colorless mana")
            .battlefield(P0, &[COUNTRYSIDE])
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                ME.tapped(COUNTRYSIDE, 1),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("Abundant Countryside can pay a creature spell's blue cost")
            .battlefield(P0, &[COUNTRYSIDE, Card::Plains])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Vanilla),
                ME.tapped(COUNTRYSIDE, 1),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Abundant Countryside can supply the second white mana for a creature")
            .battlefield(P0, &[COUNTRYSIDE, Card::Plains, Card::Island])
            .hand(P0, &[Prop::Flier])
            .actions(&[
                ME.casts(Prop::Flier),
                ME.tapped(COUNTRYSIDE, 1),
                Resolve,
                ME.controls(Prop::Flier, 1),
            ]),
        // The Islands can cast the Elk while leaving the land's token ability untapped.
        // The strict runner evaluates that payment alongside payments that tap the land.
        Scenario::new("A creature payment can leave Abundant Countryside untapped")
            .battlefield(P0, &[COUNTRYSIDE, Card::Island, Card::Island])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Abundant Countryside cannot pay a noncreature spell's white cost")
            .battlefield(P0, &[COUNTRYSIDE])
            .hand(P0, &[Prop::Artifact, Card::Plains])
            .actions(&[
                // The main phase offers playing the Plains or passing.
                ME.deciding(DecisionKind::Priority, 2),
                ME.has(Zone::Hand, Prop::Artifact, 1),
            ]),
        Scenario::new("Abundant Countryside creates a colorless 1/1 with every creature type")
            .battlefield(P0, TOKEN_MANA)
            .actions(&[
                ME.activates(COUNTRYSIDE, 2),
                ME.tapped(COUNTRYSIDE, 1),
                ME.tapped(Card::Plains, 6),
                Resolve,
                ME.token_pt(TOKEN, 1, 1),
                ME.colored(Zone::Battlefield, TOKEN, Colors::NONE),
                ME.has_subtype(TOKEN, Subtype::Eldrazi, true),
                ME.has_subtype(TOKEN, Subtype::Merfolk, true),
                ME.has_subtype(TOKEN, Subtype::Shapeshifter, true),
            ]),
        Scenario::new("Abundant Countryside's token keeps its types under Dress Down")
            .interaction(&[Card::DressDown])
            .battlefield(P0, TOKEN_MANA)
            .battlefield(P1, &[Card::DressDown])
            .actions(&[
                ME.activates(COUNTRYSIDE, 2),
                Resolve,
                ME.has_subtype(TOKEN, Subtype::Eldrazi, true),
                ME.has_subtype(TOKEN, Subtype::Merfolk, true),
            ]),
    ];
}
