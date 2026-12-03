// Generated from the card store by `just card header`: notes go below the end marker.
//! Devourer of Destiny {5}{C}{C}
//! Creature — Eldrazi, 6/6
//!
//! You may reveal this card from your opening hand. If you do, at the beginning of your first
//! upkeep, look at the top four cards of your library. You may put one of those cards back on top
//! of your library. Exile the rest.
//! When you cast this spell, exile target permanent that's one or more colors.
// End of the generated card header.

use crate::prelude::*;

static FIRST_UPKEEP: Trigger = Trigger::step(TurnStep::Upkeep, Players::You).next();

pub static CARD: CardDef = Printed::DevourerOfDestiny
    .abilities(&[
        Ability::opening_hand(&OpeningHand {
            only_if: None,
            action: &sequence(&[reveal(this()), delay(1)]),
        }),
        Ability::triggered(&FIRST_UPKEEP).effect(&dig_up_to_top(
            you(),
            Amount::Fixed(4),
            Taken::None,
            1,
            LibraryRest::Exile,
        )),
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .target(&TargetSpec::permanent(Filter::Colored))
            .effect(&exile(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const DEVOURER: &str = Card::DevourerOfDestiny;
    const ISLAND: &str = Card::Island;

    /// The opening hand, then the cards the upkeep look sees, top first.
    const LIBRARY: &[&str] = &[
        DEVOURER,
        ISLAND,
        ISLAND,
        ISLAND,
        ISLAND,
        ISLAND,
        ISLAND,
        Prop::Flier,
        Prop::Vanilla,
        Prop::Instant,
        Prop::Artifact,
        ISLAND,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Devourer of Destiny revealed on the play puts one of four back and exiles the rest",
        )
        .pregame(P0)
        .library(P0, LIBRARY)
        .library(P1, &[ISLAND; 12])
        .actions(&[
            Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
            Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
            ME.picks_up_to(DEVOURER),
            ME.has(Zone::Hand, DEVOURER, 1),
            advance_to(1, TurnStep::Upkeep),
            Resolve,
            ME.yes(),
            ME.picks(Prop::Vanilla),
            ME.has(Zone::Library, Prop::Vanilla, 1),
            ME.has(Zone::Exile, Prop::Flier, 1),
            ME.has(Zone::Exile, Prop::Instant, 1),
            ME.has(Zone::Exile, Prop::Artifact, 1),
            ME.has_cards(Zone::Library, 2),
        ]),
        Scenario::new("Devourer of Destiny revealed on the draw looks at its owner's first upkeep")
            .pregame(P1)
            .library(P0, LIBRARY)
            .library(P1, &[ISLAND; 12])
            .actions(&[
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.picks_up_to(DEVOURER),
                advance_to(1, TurnStep::End),
                ME.has_cards(Zone::Library, 5),
                ME.has(Zone::Exile, Prop::Flier, 0),
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                ME.no(),
                ME.has_cards(Zone::Library, 0),
                ME.has(Zone::Exile, Prop::Flier, 1),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                ME.has(Zone::Exile, Prop::Instant, 1),
                ME.has(Zone::Exile, Prop::Artifact, 1),
            ]),
        Scenario::new("Devourer of Destiny can stay hidden in the opening hand")
            .pregame(P0)
            .library(P0, LIBRARY)
            .library(P1, &[ISLAND; 12])
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.done_picking(),
                advance_to(1, TurnStep::PrecombatMain),
                ME.has_cards(Zone::Library, 5),
                ME.has(Zone::Exile, Prop::Flier, 0),
            ]),
        Scenario::new("Devourer of Destiny revealed by the second player looks at turn 2")
            .pregame(P0)
            .library(P0, &[ISLAND; 12])
            .library(P1, LIBRARY)
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                THEM.picks_up_to(DEVOURER),
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                THEM.yes(),
                THEM.picks(Prop::Artifact),
                THEM.has(Zone::Hand, Prop::Artifact, 1),
                THEM.has(Zone::Exile, Prop::Flier, 1),
            ]),
        // The trigger is "when you cast this spell", so it happens once, when Devourer is cast,
        // and not again for the opponent's spell cast in response while Devourer is on the stack.
        Scenario::new(
            "Devourer of Destiny's cast trigger happens once, not for a spell cast in response",
        )
        .interaction(&[Card::StripMine])
        .hand(P0, &[DEVOURER])
        .battlefield(
            P0,
            &[
                Card::StripMine,
                Card::StripMine,
                ISLAND,
                ISLAND,
                ISLAND,
                ISLAND,
                ISLAND,
            ],
        )
        .battlefield(P1, &[ISLAND, ISLAND, Prop::Vanilla, Prop::Vanilla])
        .hand(P1, &[Card::Counterspell])
        .actions(&[
            ME.casts(DEVOURER),
            Resolve,
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
            ME.passes(),
            THEM.casts(Card::Counterspell),
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
            THEM.controls(Prop::Vanilla, 1),
            ME.has(Zone::Graveyard, DEVOURER, 1),
        ]),
        // Two Devourers revealed: each puts its own trigger on the stack at the first upkeep, and
        // each looks at four cards. The first puts the Vanilla back and exiles the Flier, Instant and
        // Artifact; the second then sees the Vanilla, the Sorcery, the Green creature and the Flash
        // creature, keeps the Green creature and exiles the rest.
        Scenario::new("two Devourers of Destiny revealed look at four cards twice")
            .pregame(P0)
            .library(
                P0,
                &[
                    DEVOURER,
                    DEVOURER,
                    ISLAND,
                    ISLAND,
                    ISLAND,
                    ISLAND,
                    ISLAND,
                    Prop::Flier,
                    Prop::Vanilla,
                    Prop::Instant,
                    Prop::Artifact,
                    Prop::Sorcery,
                    Prop::GreenCreature,
                    Prop::FlashCreature,
                    Prop::ColorlessCreature,
                    ISLAND,
                ],
            )
            .library(P1, &[ISLAND; 12])
            .actions(&[
                Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
                Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
                ME.picks_up_to(DEVOURER),
                ME.picks_up_to(DEVOURER),
                advance_to(1, TurnStep::Upkeep),
                stack(2),
                Resolve,
                ME.yes(),
                ME.picks(Prop::Vanilla),
                Resolve,
                ME.yes(),
                ME.picks(Prop::GreenCreature),
                ME.has(Zone::Exile, Prop::Flier, 1),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                ME.has(Zone::Exile, Prop::Instant, 1),
                ME.has(Zone::Exile, Prop::Artifact, 1),
                ME.has(Zone::Exile, Prop::Sorcery, 1),
                ME.has(Zone::Exile, Prop::FlashCreature, 1),
                ME.library_top(&[Prop::GreenCreature, Prop::ColorlessCreature]),
            ]),
    ];
}
