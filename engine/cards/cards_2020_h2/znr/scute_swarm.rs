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
        // CR 707.9a makes the Image's copy exceptions part of its copiable values. Its
        // landfall token keeps the Illusion subtype after the Image is sacrificed.
        Scenario::new("A Scute Swarm copied by Phantasmal Image creates an Illusion")
            .interaction(&[Card::PhantasmalImage, Card::LightningBolt])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Forest, Card::Forest, Card::Forest])
            .battlefield(P1, &[SWARM, Card::Mountain])
            .hand(P0, &[Card::PhantasmalImage, Card::Forest])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.casts(Card::PhantasmalImage),
                Resolve,
                ME.picks_up_to(SWARM),
                ME.plays(Card::Forest),
                THEM.casts(Card::LightningBolt),
                THEM.targets(SWARM),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.has(Zone::Graveyard, Card::PhantasmalImage, 1),
                ME.controls(SWARM, 1),
                ME.has_subtype(SWARM, Subtype::Illusion, true),
                ME.token_pt(SWARM, 1, 1),
                ME.tapped(Card::Island, 2),
                THEM.tapped(Card::Mountain, 1),
            ]),
        // CR 608.2h uses the object's last known information after it leaves its zone.
        Scenario::new("A Scute Swarm that left is still copied")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[SWARM, Card::Forest, Card::Forest, Card::Forest, Card::Forest, Card::Forest])
            .battlefield(P1, &[Card::Mountain])
            .hand(P0, &[Card::Forest])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.plays(Card::Forest),
                THEM.casts(Card::LightningBolt),
                THEM.targets(SWARM),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.has(Zone::Graveyard, SWARM, 1),
                ME.controls(SWARM, 1),
                THEM.tapped(Card::Mountain, 1),
            ]),
        // CR 608.2h evaluates the instruction when each ability resolves, so the second
        // trigger sees five lands after Strip Mine destroys one between the resolutions.
        Scenario::new("Two Scute Swarms count lands separately as their triggers resolve")
            .interaction(&[Card::StripMine])
            .battlefield(P0, &[SWARM, SWARM, Card::Forest, Card::Forest, Card::Forest, Card::Forest, Card::Forest])
            .battlefield(P1, &[Card::StripMine])
            .hand(P0, &[Card::Forest])
            .actions(&[
                ME.plays(Card::Forest),
                Resolve,
                ME.controls(SWARM, 3),
                ME.passes(),
                THEM.activates(Card::StripMine, 1),
                THEM.targets(Card::Forest),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                THEM.has(Zone::Graveyard, Card::StripMine, 1),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.controls(INSECT_TOKEN, 1),
                ME.controls(SWARM, 3),
            ]),
        // CR 707.2 copies the original's copiable values, including its landfall ability.
        // Both the original and the copy therefore trigger when the next land enters.
        Scenario::new("A Scute Swarm copy triggers on the next land")
            .battlefield(P0, &[SWARM, Card::Forest, Card::Forest, Card::Forest, Card::Forest, Card::Forest])
            .hand(P0, &[Card::Forest, Card::Forest])
            .library(P0, &[Card::Forest; 10])
            .library(P1, &[Card::Forest; 10])
            .actions(&[
                ME.plays(Card::Forest),
                Resolve,
                ME.controls(SWARM, 2),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.plays(Card::Forest),
                ME.chooses(DecisionKind::TriggerOrder, SWARM),
                Resolve,
                Resolve,
                ME.controls(SWARM, 4),
            ]),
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
        // Landfall copies an Image that sacrificed itself in response to the trigger.
        // P1's Mother of Runes protects the original Swarm from Lightning Bolt.
        // After landfall, P0's Mother makes the token sacrifice itself by targeting it.
        Scenario::new("Scute Swarm landfall copies a departed Image's exceptions")
            .interaction(&[
                Card::PhantasmalImage,
                Card::LightningBolt,
                Card::MotherOfRunes,
            ])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::MotherOfRunes,
                ],
            )
            .hand(P0, &[Card::PhantasmalImage, Card::Forest])
            .battlefield(P1, &[SWARM, Card::MotherOfRunes, Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                ME.casts(Card::PhantasmalImage),
                Resolve,
                ME.picks_up_to(SWARM),
                ME.passes(),
                THEM.activates(Card::MotherOfRunes, 0),
                THEM.targets(SWARM),
                Resolve,
                THEM.chooses_color(Colors::RED),
                ME.plays(Card::Forest),
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(SWARM),
                Resolve,
                ME.has(Zone::Graveyard, Card::PhantasmalImage, 1),
                Resolve,
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.controls(SWARM, 1),
                ME.token_pt(SWARM, 1, 1),
                ME.has_subtype(SWARM, Subtype::Insect, true),
                ME.has_subtype(SWARM, Subtype::Illusion, true),
                ME.activates(Card::MotherOfRunes, 0),
                ME.targets(SWARM),
                Resolve,
                ME.controls(SWARM, 0),
                THEM.controls(SWARM, 1),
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
