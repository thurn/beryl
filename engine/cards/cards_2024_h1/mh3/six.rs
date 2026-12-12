// Generated from the card store by `just card header`: notes go below the end marker.
//! Six {2}{G}
//! Legendary Creature — Treefolk, 2/4
//!
//! Reach
//! Whenever Six attacks, mill three cards. You may put a land card from among them into your hand.
//! During your turn, nonland permanent cards in your graveyard have retrace. (You may cast
//! permanent cards from your graveyard by discarding a land card in addition to paying their other
//! costs.)
// End of the generated card header.

use crate::prelude::*;

/// "Whenever Six attacks, mill three cards. You may put a land card from among them into your
/// hand." The cards milled are the outcome of the mill, so the land is chosen from those.
static MILL_THEN_TAKE_LAND: Effect = sequence(&[
    mill(you(), 3),
    may_choose(
        you(),
        Objects::Matching(&those(), Filter::Types(Types::LAND)),
        Prompt::new(Purpose::Choose).most(1),
    ),
    return_to_hand(those()),
]);

/// "During your turn, nonland permanent cards in your graveyard have retrace."
static GRANT_RETRACE: LayerSpec = LayerSpec {
    affected: Objects::Everywhere(Filter::All(&[
        Filter::Types(Types::NONLAND_PERMANENT),
        yours(),
        Filter::InZone(Zone::Graveyard),
    ])),
    condition: Some(Condition::TurnOf(Players::You)),
    modifications: &[Modification::GrantRetrace],
};

pub static CARD: CardDef = Printed::Six
    .keywords(Keywords::REACH)
    .abilities(&[
        whenever_attacks(&MILL_THEN_TAKE_LAND),
        Ability::static_ability(&GRANT_RETRACE),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SIX: &str = Card::Six;
    const BEARS: &str = Card::GrizzlyBears;

    /// Grizzly Bears cast from the graveyard with the retrace Six grants, discarding a land.
    const RETRACE_BEARS: Action = Action::Cast {
        player: P0,
        card: BEARS,
        face: FaceIx::FRONT,
        costs: Castings::NONE.with_retrace(),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Six attacking mills three cards and takes a land from among them")
            .permanents(P0, &[Permanent::new(SIX)])
            .library(
                P0,
                &[Card::Forest, Card::Island, Prop::Vanilla, Prop::Vanilla],
            )
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SIX),
                Resolve,
                ME.yes(),
                ME.picks(Card::Forest),
                ME.has(Zone::Hand, Card::Forest, 1),
                ME.has_cards(Zone::Graveyard, 2),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
        Scenario::new("During your turn a nonland permanent card in the graveyard is retraced")
            .battlefield(P0, &[SIX, Card::Forest, Card::Forest])
            .graveyard(P0, &[BEARS])
            .hand(P0, &[Card::Forest])
            .actions(&[
                RETRACE_BEARS,
                Resolve,
                ME.controls(BEARS, 1),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.has_cards(Zone::Hand, 0),
            ]),
        Scenario::new(
            "A retraced spell that is countered returns to the graveyard and can be retraced again",
        )
        .battlefield(
            P0,
            &[SIX, Card::Forest, Card::Forest, Card::Forest, Card::Forest],
        )
        .graveyard(P0, &[BEARS])
        .hand(P0, &[Card::Forest, Card::Forest])
        .battlefield(P1, &[Card::Island, Card::Island])
        .hand(P1, &[Prop::Instant])
        .actions(&[
            RETRACE_BEARS,
            THEM.casts(Prop::Instant),
            ME.has(Zone::Graveyard, BEARS, 1),
            RETRACE_BEARS,
            Resolve,
            ME.controls(BEARS, 1),
            ME.has(Zone::Graveyard, Card::Forest, 2),
        ]),
        Scenario::new("Six grants no retrace on the opponent's turn")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[SIX, Card::Forest, Card::Forest, Card::Island, Card::Island],
            )
            .graveyard(P0, &[BEARS])
            .hand(P0, &[Card::Forest, Prop::Instant])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Graveyard,
                    card: BEARS,
                    available: false,
                }),
            ]),
        Scenario::new("A land card in the graveyard cannot be cast with Six's retrace")
            .battlefield(P0, &[SIX, Card::Forest])
            .graveyard(P0, &[Card::Forest])
            .hand(P0, &[Card::Forest])
            .actions(&[Action::assert(Assertion::CastAvailable {
                player: P0,
                zone: Zone::Graveyard,
                card: Card::Forest,
                available: false,
            })]),
        Scenario::new("Retrace needs a land card in hand to discard")
            .battlefield(
                P0,
                &[SIX, Card::Forest, Card::Forest, Card::Island, Card::Island],
            )
            .graveyard(P0, &[BEARS])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[Action::assert(Assertion::CastAvailable {
                player: P0,
                zone: Zone::Graveyard,
                card: BEARS,
                available: false,
            })]),
    ];
}
