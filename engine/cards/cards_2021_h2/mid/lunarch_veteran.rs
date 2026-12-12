// Generated from the card store by `just card header`: notes go below the end marker.
//! Lunarch Veteran {W}
//! Creature — Human Cleric, 1/1
//!
//! Whenever another creature you control enters, you gain 1 life.
//! Disturb {1}{W} (You may cast this card from your graveyard transformed for its disturb cost.)
//!
//! Luminous Phantom
//! Creature — Spirit Cleric, 1/1
//!
//! Flying
//! Whenever another creature you control leaves the battlefield, you gain 1 life.
//! If Luminous Phantom would be put into a graveyard from anywhere, exile it instead.
// End of the generated card header.

use crate::prelude::*;

/// "If Luminous Phantom would be put into a graveyard from anywhere, exile it instead." This is
/// the face's own replacement, which a spell cast with disturb keeps while it is on the stack.
static EXILE_INSTEAD: Replacement = Replacement::put_into(
    &Filter::Named("Luminous Phantom"),
    Zone::Graveyard,
    Zone::Exile,
);

pub static CARD: CardDef = card_with_shape(
    Card::LunarchVeteran,
    PrintedShape::LunarchVeteran,
    &[
        Printed::LunarchVeteran
            .abilities(&[Ability::triggered(&Trigger::of(
                TriggerEvent::Enters,
                vellum_card::Subject::Another(creature_you_control()),
            ))
            .effect(&gain_life(you(), 1))])
            .casting(&[CastingOption::Disturb(mana("{1}{W}"))]),
        Printed::LuminousPhantom
            .keywords(Keywords::FLYING)
            .abilities(&[
                Ability::triggered(&Trigger::of(
                    TriggerEvent::Leaves,
                    vellum_card::Subject::Another(creature_you_control()),
                ))
                .effect(&gain_life(you(), 1)),
                Ability::replacing(&EXILE_INSTEAD),
            ])
            .casting(&[CastingOption::Disturb(mana("{1}{W}"))]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VETERAN: &str = Card::LunarchVeteran;

    /// Cast from the graveyard with disturb, the first option the face lists.
    const DISTURB: Action = Action::Cast {
        player: P0,
        card: VETERAN,
        face: FaceIx::BACK,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Lunarch Veteran gains 1 life when another creature enters")
            .battlefield(P0, &[VETERAN, Card::Island, Card::Island])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[ME.casts(Prop::Vanilla), Resolve, Resolve, ME.life(21)]),
        Scenario::new("Disturb casts Luminous Phantom from the graveyard with flying")
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .graveyard(P0, &[VETERAN])
            .actions(&[
                DISTURB,
                Resolve,
                ME.controls(Card::LuminousPhantom, 1),
                ME.pt(Card::LuminousPhantom, 1, 1),
                ME.controls(VETERAN, 0),
            ]),
        Scenario::new("Luminous Phantom that dies is exiled")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .graveyard(P0, &[VETERAN])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                DISTURB,
                Resolve,
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(Card::LuminousPhantom),
                ME.has(Zone::Exile, VETERAN, 1),
                ME.has_cards(Zone::Graveyard, 0),
            ]),
        Scenario::new("Luminous Phantom gains 1 life when another creature you control leaves")
            .battlefield(P0, &[Card::Plains, Card::Plains, Prop::Vanilla])
            .graveyard(P0, &[VETERAN])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                DISTURB,
                Resolve,
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                Resolve,
                ME.life(21),
                THEM.life(20),
            ]),
        Scenario::new("Luminous Phantom countered is exiled")
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .graveyard(P0, &[VETERAN])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::Counterspell])
            .actions(&[
                DISTURB,
                THEM.casts(Card::Counterspell),
                ME.has(Zone::Exile, VETERAN, 1),
                ME.has_cards(Zone::Graveyard, 0),
            ]),
    ];
}
