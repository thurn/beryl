// Generated from the card store by `just card header`: notes go below the end marker.
//! Duress {B}
//! Sorcery
//!
//! Target opponent reveals their hand. You choose a noncreature, nonland card from it. That player
//! discards that card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Duress
    .abilities(&[Ability::spell()
        .target(&TargetSpec::opponent())
        .effect(&sequence(&[
            reveal(hand_of(&target_player())),
            choose(
                you(),
                cards_in(
                    Zone::Hand,
                    &target_player(),
                    Filter::Not(&Filter::Types(Types::CREATURE.union(Types::LAND))),
                ),
                Prompt::new(Purpose::Choose).most(1),
            ),
            discard_cards(those()),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const fn duress(title: &'static str, hand: &'static [&'static str]) -> Scenario {
        Scenario::new(title)
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[Card::Duress])
            .hand(P1, hand)
    }

    const fn legal_choices(title: &'static str) -> Scenario {
        duress(
            title,
            &[
                Prop::Instant,
                Prop::Sorcery,
                Prop::Artifact,
                Card::RestInPeace,
                Prop::Planeswalker,
                Prop::Vanilla,
                Card::Forest,
            ],
        )
        .interaction(&[Card::RestInPeace])
    }

    const CAST: Action = ME.casts(Card::Duress);

    pub const SCENARIOS: &[Scenario] = &[
        legal_choices("Duress can choose an instant").actions(&[
            CAST,
            Resolve,
            ME.deciding(DecisionKind::ChooseObject, 5),
            ME.picks(Prop::Instant),
            THEM.has(Zone::Graveyard, Prop::Instant, 1),
            THEM.has(Zone::Hand, Prop::Vanilla, 1),
            THEM.has(Zone::Hand, Card::Forest, 1),
        ]),
        legal_choices("Duress can choose a sorcery").actions(&[
            CAST,
            Resolve,
            ME.picks(Prop::Sorcery),
            THEM.has(Zone::Graveyard, Prop::Sorcery, 1),
        ]),
        legal_choices("Duress can choose an artifact").actions(&[
            CAST,
            Resolve,
            ME.picks(Prop::Artifact),
            THEM.has(Zone::Graveyard, Prop::Artifact, 1),
        ]),
        legal_choices("Duress can choose an enchantment").actions(&[
            CAST,
            Resolve,
            ME.picks(Card::RestInPeace),
            THEM.has(Zone::Graveyard, Card::RestInPeace, 1),
        ]),
        legal_choices("Duress can choose a planeswalker").actions(&[
            CAST,
            Resolve,
            ME.picks(Prop::Planeswalker),
            THEM.has(Zone::Graveyard, Prop::Planeswalker, 1),
        ]),
        duress(
            "Duress leaves a hand of creatures and lands intact",
            &[Prop::Vanilla, Card::Forest],
        )
        .actions(&[
            ME.casts(Card::Duress),
            Resolve,
            THEM.has(Zone::Hand, Prop::Vanilla, 1),
            THEM.has(Zone::Hand, Card::Forest, 1),
            THEM.has_cards(Zone::Graveyard, 0),
            ME.has(Zone::Graveyard, Card::Duress, 1),
        ]),
    ];
}
