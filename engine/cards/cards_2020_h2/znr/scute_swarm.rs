// Generated from the card store by `just card header`: notes go below the end marker.
//! Scute Swarm {2}{G}
//! Creature — Insect, 1/1
//!
//! Landfall — Whenever a land you control enters, create a 1/1 green Insect creature token. If you
//! control six or more lands, create a token that's a copy of this creature instead.
// End of the generated card header.

use crate::prelude::*;

pub static INSECT: CardDef = Token::InsectToken.card();

const LAND_YOU_CONTROL: Filter =
    Filter::All(&[Filter::Types(Types::LAND), Filter::Whose(&Players::You)]);
const YOUR_LANDS: Objects = permanents(LAND_YOU_CONTROL);
const SIX_OR_MORE_LANDS: Condition = Condition::Compare(
    Amount::Count(&YOUR_LANDS),
    Comparison::AtLeast,
    Amount::Fixed(6),
);

pub static CARD: CardDef = Printed::ScuteSwarm
    .abilities(&[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        beryl_card::Subject::A(LAND_YOU_CONTROL),
    ))
    .effect(&if_else(
        SIX_OR_MORE_LANDS,
        &create_copy(you(), Objects::This),
        &create_tokens(you(), &INSECT, 1),
    ))])
    .card()
    .creating(&[&INSECT]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::INSECT_TOKEN;

    const SWARM: &str = Card::ScuteSwarm;
    const OVERLORD: &str = Card::OverlordOfTheMistmoors;

    pub const SCENARIOS: &[Scenario] = &[
        // With fewer than six lands, Landfall creates one 1/1 green Insect token for its
        // controller and none for the opponent.
        Scenario::new("Scute Swarm creates one Insect token with fewer than six lands")
            .battlefield(P0, &[SWARM])
            .hand(P0, &[Card::Forest])
            .actions(&[
                ME.plays(Card::Forest),
                Resolve,
                ME.controls(INSECT_TOKEN, 1),
                ME.token_pt(INSECT_TOKEN, 1, 1),
                ME.colored(Zone::Battlefield, INSECT_TOKEN, Colors::GREEN),
                THEM.controls(INSECT_TOKEN, 0),
                ME.controls(SWARM, 1),
            ]),
        // Each player sees Scute Swarm's green Insect beside the Overlord's two white
        // flying Insects after landfall resolves.
        Scenario::new("Scute Swarm beside the Overlord's Insect tokens")
            .interaction(&[OVERLORD])
            .battlefield(
                P0,
                &[
                    SWARM,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[OVERLORD, Card::Forest])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: OVERLORD,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                Resolve,
                ME.plays(Card::Forest),
                Resolve,
                ME.controls(INSECT_TOKEN, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::Upkeep),
            ]),
    ];
}
