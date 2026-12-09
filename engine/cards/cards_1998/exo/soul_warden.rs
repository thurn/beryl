// Generated from the card store by `just card header`: notes go below the end marker.
//! Soul Warden {W}
//! Creature — Human Cleric, 1/1
//!
//! Whenever another creature enters, you gain 1 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SoulWarden
    .abilities(&[Ability::triggered(&Trigger::of(
        TriggerEvent::Enters,
        vellum_card::Subject::Another(creature()),
    ))
    .effect(&gain_life(you(), 1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WARDEN: &str = Card::SoulWarden;
    const DRAGON: &str = Card::WorldgorgerDragon;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 603.2 triggers separately on the token entering and dying. The Warden's
        // life gain resolves before Damn destroys the token and triggers Blood Artist.
        Scenario::new("Soul Warden and Blood Artist see a token enter and die")
            .interaction(&[Card::BloodArtist, Card::StaffOfTheStoryteller, Card::Damn])
            .battlefield(
                P0,
                &[
                    WARDEN,
                    Card::BloodArtist,
                    Card::Plains,
                    Card::Plains,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                ],
            )
            .hand(P0, &[Card::StaffOfTheStoryteller, Card::Damn])
            .actions(&[
                ME.casts(Card::StaffOfTheStoryteller),
                Resolve,
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, WARDEN),
                Resolve,
                Resolve,
                ME.life(21),
                ME.controls("Spirit Token", 1),
                ME.casts(Card::Damn),
                ME.targets("Spirit Token"),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                ME.life(22),
                THEM.life(19),
                ME.controls("Spirit Token", 0),
            ]),
        Scenario::new("Soul Warden ignores its own entry and a land entering")
            .hand(P0, &[WARDEN, Card::Plains])
            .battlefield(P0, &[Card::Plains])
            .actions(&[
                ME.casts(WARDEN),
                Resolve,
                ME.controls(WARDEN, 1),
                stack(0),
                ME.plays(Card::Plains),
                stack(0),
                ME.life(20),
            ]),
        Scenario::new("Soul Warden sees an opponent's creature enter")
            .at(1, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[WARDEN])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                Resolve,
                stack(1),
                Resolve,
                ME.life(21),
                THEM.life(20),
            ]),
        Scenario::new("Soul Warden sees three creatures returning alongside it")
            .interaction(&[DRAGON, Card::GetLost])
            .hand(P0, &[DRAGON])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Prop::Vanilla,
                    Prop::Flier,
                    Prop::Vanilla,
                    WARDEN,
                ],
            )
            .hand(P1, &[Card::GetLost, Card::GetLost])
            .battlefield(P1, &[Card::Plains; 4])
            .actions(&[
                ME.casts(DRAGON),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, DRAGON),
                Resolve,
                Resolve,
                ME.life(21),
                ME.has(Zone::Exile, WARDEN, 1),
                ME.passes(),
                THEM.casts(Card::GetLost),
                Resolve,
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, WARDEN),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.controls(WARDEN, 1),
                ME.controls(Prop::Vanilla, 2),
                ME.controls(Prop::Flier, 1),
                ME.life(24),
            ]),
    ];
}
