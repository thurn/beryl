// Generated from the card store by `just card header`: notes go below the end marker.
//! Chrome Mox {0}
//! Artifact
//!
//! Imprint — When this artifact enters, you may exile a nonartifact, nonland card from your hand.
//! {T}: Add one mana of any of the exiled card's colors.
// End of the generated card header.

use crate::prelude::*;

static IMPRINTABLE: Filter = Filter::All(&[
    Filter::Not(&Filter::Types(Types::ARTIFACT)),
    Filter::Not(&Filter::Types(Types::LAND)),
]);

pub static CARD: CardDef = Printed::ChromeMox
    .abilities(&[
        when_enters(&sequence(&[
            may_choose(
                you(),
                cards_in(Zone::Hand, &you(), IMPRINTABLE),
                Prompt::new(Purpose::Look)
                    .most(1)
                    .places(Place::Exile, Place::None),
            ),
            exile_linked(those()),
        ]))
        .imprint(),
        Ability::mana_of(Cost::TAP, &[Term::colors_of_exiled_with_this()]),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOX: &str = Card::ChromeMox;
    const COLORLESS: &str = Card::EldraziDevastator;
    const EMPTY_POOL: Action = Action::assert(Assertion::ManaPool {
        player: P0,
        amounts: [0; 6],
    });

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Chrome Mox imprints Fire and Ice and adds blue or red")
            .interaction(&[Card::FireIce])
            .hand(P0, &[MOX, Card::FireIce])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                Resolve,
                ME.yes(),
                ME.has(Zone::Exile, Card::FireIce, 1),
                ME.activates(MOX, 1),
                ME.chooses_color(Colors::BLUE),
                ME.mana(ManaColor::Blue, 1),
            ]),
        Scenario::new("Chrome Mox sees the color Painter adds to its exiled card")
            .interaction(&[Card::PaintersServant])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .hand(P0, &[MOX, Card::PaintersServant, Card::Counterspell])
            .actions(&[
                ME.casts(Card::PaintersServant),
                Resolve,
                ME.chooses_color(Colors::RED),
                ME.casts(MOX),
                Resolve,
                Resolve,
                ME.yes(),
                ME.has(Zone::Exile, Card::Counterspell, 1),
                ME.activates(MOX, 1),
                ME.chooses_color(Colors::RED),
                ME.mana(ManaColor::Red, 1),
            ]),
        Scenario::new("Chrome Mox imprints a two-color card and chooses a color")
            .hand(
                P0,
                &[
                    MOX,
                    Prop::GreenWhiteCreature,
                    Prop::Vanilla,
                    Prop::Artifact,
                    Card::Island,
                ],
            )
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Prop::GreenWhiteCreature),
                ME.has(Zone::Exile, Prop::GreenWhiteCreature, 1),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                ME.has(Zone::Hand, Prop::Artifact, 1),
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.has(Zone::Hand, Prop::Instant, 1),
                ME.activates(MOX, 1),
                ME.chooses_color(Colors::GREEN),
                ME.mana(ManaColor::Green, 1),
                ME.mana(ManaColor::White, 0),
                ME.tapped(MOX, 1),
            ]),
        Scenario::new("Chrome Mox makes no mana from a colorless exiled card")
            .interaction(&[COLORLESS])
            .hand(P0, &[MOX, COLORLESS, Card::Island])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                Resolve,
                ME.yes(),
                ME.has(Zone::Exile, COLORLESS, 1),
                ME.activates(MOX, 1),
                EMPTY_POOL,
                ME.tapped(MOX, 1),
            ]),
        Scenario::new("Chrome Mox can decline imprint")
            .hand(P0, &[MOX, Prop::Instant, Card::Island])
            .actions(&[
                ME.casts(MOX),
                Resolve,
                Resolve,
                ME.no(),
                ME.has(Zone::Hand, Prop::Instant, 1),
                ME.activates(MOX, 1),
                EMPTY_POOL,
                ME.tapped(MOX, 1),
            ]),
        Scenario::new("Chrome Mox's controller chooses on the opponent's turn")
            .interaction(&[Card::Flickerwisp])
            .at(1, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[MOX])
            .hand(P0, &[Prop::Vanilla, Prop::Instant])
            .battlefield(P1, &[Card::Plains; 3])
            .hand(P1, &[Card::Flickerwisp])
            .actions(&[
                THEM.casts(Card::Flickerwisp),
                Resolve,
                THEM.targets(MOX),
                Resolve,
                advance_to(1, TurnStep::End),
                Resolve,
                Resolve,
                ME.yes(),
                ME.picks(Prop::Vanilla),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
            ]),
        Scenario::new("A copy of Chrome Mox imprints and reads its own card")
            .interaction(&[Card::CleverImpersonator])
            .battlefield(P0, &[Card::Island; 4])
            .hand(P0, &[Card::CleverImpersonator, Card::Counterspell])
            .battlefield(P1, &[MOX])
            .actions(&[
                ME.casts(Card::CleverImpersonator),
                Resolve,
                ME.picks_up_to(MOX),
                Resolve,
                ME.yes(),
                ME.has(Zone::Exile, Card::Counterspell, 1),
                ME.activates(MOX, 1),
                ME.mana(ManaColor::Blue, 1),
            ]),
        Scenario::new("Chrome Mox and its copy each produce only their own imprinted color")
            .interaction(&[Card::CleverImpersonator, Card::LightningBolt])
            .at(1, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island; 4])
            .hand(P0, &[Card::CleverImpersonator])
            .library(P0, &[Card::Counterspell])
            .hand(P1, &[MOX, Card::LightningBolt])
            .actions(&[
                THEM.casts(MOX),
                Resolve,
                Resolve,
                THEM.yes(),
                THEM.has(Zone::Exile, Card::LightningBolt, 1),
                advance_to(2, TurnStep::PrecombatMain),
                ME.casts(Card::CleverImpersonator),
                Resolve,
                ME.picks_up_to(MOX),
                Resolve,
                ME.yes(),
                ME.has(Zone::Exile, Card::Counterspell, 1),
                ME.activates(MOX, 1),
                ME.mana(ManaColor::Blue, 1),
                ME.mana(ManaColor::Red, 0),
                advance_to(3, TurnStep::PrecombatMain),
                THEM.plays(Card::Island),
                THEM.activates(MOX, 1),
                THEM.mana(ManaColor::Red, 1),
                THEM.mana(ManaColor::Blue, 0),
            ]),
    ];
}
