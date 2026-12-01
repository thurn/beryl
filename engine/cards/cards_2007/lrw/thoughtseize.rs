// Generated from the card store by `just card header`: notes go below the end marker.
//! Thoughtseize {B}
//! Sorcery
//!
//! Target player reveals their hand. You choose a nonland card from it. That player discards that
//! card. You lose 2 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Thoughtseize
    .abilities(&[Ability::spell()
        .target(&TargetSpec::player())
        .effect(&sequence(&[
            reveal(hand_of(&target_player())),
            choose(
                you(),
                cards_in(Zone::Hand, &target_player(), nonland()),
                Prompt::new(Purpose::Choose).most(1),
            ),
            discard_cards(those()),
            lose_life(you(), 2),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Thoughtseize makes Megrim damage the discarding player")
            .interaction(&[Card::Megrim])
            .battlefield(P0, &[Card::Swamp, Card::Megrim])
            .hand(P0, &[Card::Thoughtseize])
            .hand(P1, &[Prop::Artifact])
            .actions(&[
                ME.casts(Card::Thoughtseize),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                THEM.life(18),
                ME.life(18),
            ]),
        Scenario::new("Thoughtseize chooses from an opponent's hand")
            .hand(P0, &[Card::Thoughtseize])
            .battlefield(P0, &[Card::Swamp])
            .hand(P1, &[Card::Island, Prop::Artifact, Prop::Vanilla])
            .actions(&[
                ME.casts(Card::Thoughtseize),
                ME.targets_player(THEM),
                Resolve,
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Prop::Artifact),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
                THEM.has(Zone::Hand, Card::Island, 2),
                ME.life(18),
            ]),
        Scenario::new("An opponent casts Thoughtseize")
            .hand(P0, &[Card::Island, Prop::Artifact, Prop::Vanilla])
            .hand(P1, &[Card::Thoughtseize])
            .battlefield(P1, &[Card::Swamp])
            .actions(&[
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Card::Thoughtseize),
                THEM.targets_player(ME),
                Resolve,
                THEM.picks(Prop::Artifact),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
                THEM.life(18),
            ]),
        Scenario::new("Thoughtseize can target its caster")
            .hand(
                P0,
                &[
                    Card::Thoughtseize,
                    Card::Island,
                    Prop::Artifact,
                    Prop::Vanilla,
                ],
            )
            .battlefield(P0, &[Card::Swamp])
            .actions(&[
                ME.casts(Card::Thoughtseize),
                ME.targets_player(ME),
                Resolve,
                ME.picks(Prop::Artifact),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
                ME.life(18),
            ]),
        Scenario::new("Thoughtseize loses life when the hand has only lands")
            .hand(P0, &[Card::Thoughtseize])
            .battlefield(P0, &[Card::Swamp])
            .hand(P1, &[Card::Island])
            .actions(&[
                ME.casts(Card::Thoughtseize),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Hand, Card::Island, 1),
                ME.life(18),
            ]),
    ];
}
