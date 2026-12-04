// Generated from the card store by `just card header`: notes go below the end marker.
//! Nethergoyf {B}
//! Creature — Lhurgoyf, */1+*
//!
//! Nethergoyf's power is equal to the number of card types among cards in your graveyard and its
//! toughness is equal to that number plus 1.
//! Escape—{2}{B}, Exile any number of other cards from your graveyard with four or more card types
//! among them. (You may cast this card from your graveyard for its escape cost.)
// End of the generated card header.

use crate::prelude::*;

const CARD_TYPES: Amount = Amount::CardTypesAmong(&Objects::InZoneOf {
    zone: Zone::Graveyard,
    players: &Players::You,
    filter: Filter::Any,
});

/// The characteristic-defining ability applies in every zone ([CR 604.3]), so in a graveyard
/// Nethergoyf counts its own card type.
///
/// [CR 604.3]: https://yawgatog.com/resources/magic-rules/#R6043
pub static CARD: CardDef = Printed::Nethergoyf
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::SetPt(
                &CARD_TYPES,
                &Amount::Plus(1, &CARD_TYPES),
            )],
        }),
        Ability::escape(),
    ])
    .casting(&[CastingOption::Escape {
        cost: mana("{2}{B}"),
        parts: &[CostPart::exile_other_with_card_types(
            4,
            Zone::Graveyard,
            Filter::Any,
        )],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GOYF: &str = Card::Nethergoyf;
    /// Casting from the graveyard: its casting option 0 is the escape.
    const ESCAPE: Action = Action::Cast {
        player: P0,
        card: GOYF,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // Land, instant, sorcery and artifact are four card types, exactly what the escape
        // cost asks for, so all four cards are exiled. Nethergoyf then counts an empty
        // graveyard: 0/1.
        Scenario::new("Nethergoyf escapes with four card types in the graveyard")
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp])
            .graveyard(
                P0,
                &[
                    GOYF,
                    Card::Island,
                    Prop::Instant,
                    Prop::Sorcery,
                    Prop::Artifact,
                ],
            )
            .actions(&[
                ESCAPE,
                Resolve,
                ME.controls(GOYF, 1),
                ME.has_cards(Zone::Graveyard, 0),
                ME.has_cards(Zone::Exile, 4),
                ME.pt(GOYF, 0, 1),
            ]),
        // A fifth card type is not needed: once the first pick is made, four cards are exiled
        // and the fifth stays in the graveyard.
        Scenario::new("Nethergoyf escapes with five card types and exiles only four")
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp])
            .graveyard(
                P0,
                &[
                    GOYF,
                    Card::Island,
                    Prop::Instant,
                    Prop::Sorcery,
                    Prop::Artifact,
                    Prop::Flier,
                ],
            )
            .actions(&[
                ESCAPE,
                ME.picks_up_to(Prop::Artifact),
                Resolve,
                ME.controls(GOYF, 1),
                ME.has_cards(Zone::Graveyard, 1),
                ME.has_cards(Zone::Exile, 4),
            ]),
        // Three card types besides Nethergoyf are not enough, so it cannot escape and the only
        // things to do are to pass and to play the Island. It is 4/5 where it lies, counting its own creature type with
        // the three others and not the opponent's artifact.
        Scenario::new("Nethergoyf cannot escape with three card types")
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp])
            .graveyard(P0, &[GOYF, Card::Island, Prop::Instant, Prop::Sorcery])
            .graveyard(P1, &[Prop::Artifact])
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.pt_in(Zone::Graveyard, GOYF, 4, 5),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // Cast from the hand, it is on the stack with its characteristic-defining ability
        // counting its owner's graveyard and not the opponent's.
        Scenario::new("Nethergoyf on the stack counts only its owner's graveyard")
            .hand(P0, &[GOYF])
            .battlefield(P0, &[Card::Swamp])
            .graveyard(P0, &[Prop::Instant])
            .graveyard(P1, &[Prop::Sorcery])
            .actions(&[ME.casts(GOYF), ME.pt_in(Zone::Stack, GOYF, 1, 2), Resolve]),
        // Nethergoyf counts the instant of its controller's graveyard only. Tarmogoyf counts
        // every graveyard: the instant, the sorcery and the creature.
        Scenario::new("Nethergoyf and Tarmogoyf each count their own graveyards")
            .interaction(&[Card::Tarmogoyf])
            .battlefield(P0, &[GOYF, Card::Tarmogoyf])
            .graveyard(P0, &[Prop::Instant])
            .graveyard(P1, &[Prop::Sorcery, Prop::Flier])
            .actions(&[ME.pt(GOYF, 1, 2), ME.pt(Card::Tarmogoyf, 3, 4)]),
    ];
}
