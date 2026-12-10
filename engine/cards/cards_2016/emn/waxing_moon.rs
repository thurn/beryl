// Generated from the card store by `just card header`: notes go below the end marker.
//! Waxing Moon {1}{G}
//! Instant
//!
//! Transform up to one target Werewolf you control. Creatures you control gain trample until end of
//! turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WaxingMoon
    .abilities(&[Ability::spell()
        .target(
            &TargetSpec::permanent(Filter::All(&[
                Filter::Subtype(Subtype::Werewolf),
                Filter::Whose(&Players::You),
            ]))
            .optional(),
        )
        .effect(&sequence(&[
            transform(target()),
            modify(
                permanents(creature_you_control()),
                &[Modification::AddKeywords(Keywords::TRAMPLE)],
                Duration::EndOfTurn,
            ),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use vellum_scenario_types::PermanentState;

    const MOON: &str = Card::WaxingMoon;
    const CAPTIVE: &str = Card::UlvenwaldCaptive;

    /// The keywords of P0's Grizzly Bears, a green 2/2 Bear.
    const fn bears(keywords: Keywords) -> Action {
        Action::assert(Assertion::PermanentState {
            object: SnapshotRef {
                zone: Zone::Battlefield,
                player: P0,
                name: Some(Prop::GreenCreature),
                index: 0,
            },
            state: PermanentState {
                colors: Colors::GREEN,
                types: Types::CREATURE,
                subtypes: Subtypes::of(&[Subtype::Bear]),
                all_creature_types: false,
                keywords,
                damage: 0,
                attached_to: None,
                enchanted_player: None,
                pt: Some((2, 2)),
            },
        })
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("it transforms a Werewolf you control")
            .interaction(&[CAPTIVE])
            .battlefield(P0, &[CAPTIVE, Card::Forest, Card::Forest])
            .hand(P0, &[MOON])
            .actions(&[
                ME.casts(MOON),
                ME.target_count(1),
                Resolve,
                ME.controls("Ulvenwald Abomination", 1),
            ]),
        Scenario::new("with no target, creatures gain trample until end of turn")
            .at(1, P0, TurnStep::End)
            .battlefield(P0, &[Prop::GreenCreature, Card::Forest, Card::Forest])
            .hand(P0, &[MOON])
            .library(P0, &[Card::Island; 4])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.casts(MOON),
                Resolve,
                bears(Keywords::TRAMPLE),
                advance_to(2, TurnStep::Upkeep),
                bears(Keywords::NONE),
            ]),
    ];
}
