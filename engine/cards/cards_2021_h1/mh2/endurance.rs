// Generated from the card store by `just card header`: notes go below the end marker.
//! Endurance {1}{G}{G}
//! Creature — Elemental Incarnation, 3/4
//!
//! Flash
//! Reach
//! When this creature enters, up to one target player puts all the cards from their graveyard on
//! the bottom of their library in a random order.
//! Evoke—Exile a green card from your hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Endurance
    .keywords(Keywords::FLASH.union(Keywords::REACH))
    .abilities(&[
        when_enters(&put_into_library(
            graveyard_of(&target_player()),
            LibraryPosition::BottomRandom,
        ))
        .target(&TargetSpec::player().optional()),
        Ability::evoke(),
    ])
    .casting(&[CastingOption::Evoke {
        cost: ManaCost::NONE,
        parts: &[CostPart::exile(
            1,
            Zone::Hand,
            Filter::Colors(Colors::GREEN),
        )],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ENDURANCE: &str = Card::Endurance;
    const EVOKE: Action = Action::Cast {
        player: P0,
        card: ENDURANCE,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Endurance flashes in and blocks a flier")
            .at(1, P0, TurnStep::PostcombatMain)
            .battlefield(P0, &[Card::Forest; 3])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[ENDURANCE])
            .graveyard(P0, &[Card::Forest])
            .graveyard(P1, &[Card::Plains, Prop::Vanilla])
            .library(P1, &[Card::Plains, Card::Island])
            .actions(&[
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                ME.passes(),
                THEM.attacks_with(Prop::Flier),
                ME.casts(ENDURANCE),
                Resolve,
                ME.target_count(1),
                ME.targets_player(THEM),
                Resolve,
                THEM.has_cards(Zone::Graveyard, 0),
                THEM.library_top(&[Card::Island]),
                THEM.has(Zone::Library, Card::Plains, 1),
                THEM.has(Zone::Library, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                THEM.passes(),
                ME.chooses(DecisionKind::Blocker, ENDURANCE),
                advance_to(2, TurnStep::PostcombatMain),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
                ME.pt(ENDURANCE, 3, 4),
                ME.life(20),
            ]),
        Scenario::new("Evoked Endurance can tuck its controller's graveyard before sacrifice")
            .interaction(&[Card::Stifle])
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[ENDURANCE, Prop::GreenCreature, Card::Stifle])
            .graveyard(P0, &[Card::Forest])
            .graveyard(P1, &[Card::Plains])
            .actions(&[
                EVOKE,
                ME.has(Zone::Exile, Prop::GreenCreature, 1),
                Resolve,
                Action::order_trigger(P0, ENDURANCE, 1),
                ME.target_count(1),
                ME.targets_player(ME),
                Resolve,
                ME.library_top(&[Card::Island, Card::Forest]),
                THEM.has(Zone::Graveyard, Card::Plains, 1),
                ME.controls(ENDURANCE, 1),
                ME.casts(Card::Stifle),
                Resolve,
                ME.controls(ENDURANCE, 1),
            ]),
        Scenario::new("Another creature entering does not trigger Endurance's evoke sacrifice")
            .battlefield(P0, &[Card::Swamp; 3])
            .hand(P0, &[ENDURANCE, Prop::GreenCreature, Prop::FlashCreature])
            .actions(&[
                EVOKE,
                Resolve,
                Action::order_trigger(P0, ENDURANCE, 1),
                ME.target_count(0),
                ME.casts(Prop::FlashCreature),
                Resolve,
                stack(2),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, ENDURANCE, 1),
            ]),
        Scenario::new("Endurance can choose zero targets")
            .battlefield(P0, &[Card::Forest; 3])
            .hand(P0, &[ENDURANCE])
            .graveyard(P0, &[Card::Forest])
            .graveyard(P1, &[Card::Plains])
            .actions(&[
                ME.casts(ENDURANCE),
                Resolve,
                ME.target_count(0),
                Resolve,
                ME.has(Zone::Graveyard, Card::Forest, 1),
                THEM.has(Zone::Graveyard, Card::Plains, 1),
            ]),
        Scenario::new("Endurance can target a player with an empty graveyard")
            .hand(P0, &[ENDURANCE, Prop::GreenCreature])
            .actions(&[
                EVOKE,
                Resolve,
                Action::order_trigger(P0, ENDURANCE, 1),
                ME.target_count(1),
                ME.targets_player(THEM),
                Resolve,
                THEM.library_top(&[Card::Island]),
                Resolve,
                ME.has(Zone::Graveyard, ENDURANCE, 1),
            ]),
    ];
}
