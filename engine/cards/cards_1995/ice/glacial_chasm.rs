// Generated from the card store by `just card header`: notes go below the end marker.
//! Glacial Chasm
//! Land
//!
//! Cumulative upkeep—Pay 2 life. (At the beginning of your upkeep, put an age counter on this
//! permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)
//! When this land enters, sacrifice a land.
//! Creatures you control can't attack.
//! Prevent all damage that would be dealt to you.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GlacialChasm
    .abilities(&[
        Ability::cumulative_upkeep(Cost::of_parts(&[CostPart::Life(2)])),
        when_enters(&sacrifice_chosen(
            Players::You,
            Filter::Types(Types::LAND),
            1,
        )),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Attack {
                attackers: permanents(creature_you_control()),
                unless_defender_controls: None,
            },
            when: When::Never,
        }),
        Ability::replacing(&Replacement::prevents_damage_to(Players::You)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CHASM: &str = Card::GlacialChasm;
    const GIANT: &str = Card::HillGiant;
    const BOLT: &str = Card::LightningBolt;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("with another land, entering sacrifices the land chosen")
            .battlefield(P0, &[Card::Island, Card::Plains])
            .hand(P0, &[CHASM])
            .actions(&[
                ME.plays(CHASM),
                Resolve,
                ME.picks(Card::Island),
                ME.controls(Card::Island, 0),
                ME.controls(Card::Plains, 1),
                ME.controls(CHASM, 1),
            ]),
        Scenario::new("with no other land, entering sacrifices itself")
            .hand(P0, &[CHASM])
            .actions(&[
                ME.plays(CHASM),
                Resolve,
                ME.controls(CHASM, 0),
                ME.has(Zone::Graveyard, CHASM, 1),
            ]),
        Scenario::new("the first upkeep costs 2 life and the second costs 4")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[CHASM, Card::Island])
            .library(P0, &[Card::Island; 8])
            .library(P1, &[Card::Island; 8])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.yes(),
                ME.life(18),
                ME.controls(CHASM, 1),
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                ME.yes(),
                ME.life(14),
                ME.controls(CHASM, 1),
            ]),
        Scenario::new("declining the upkeep sacrifices it")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[CHASM, Card::Island])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.no(),
                ME.life(20),
                ME.has(Zone::Graveyard, CHASM, 1),
                ME.controls(Card::Island, 1),
            ]),
        Scenario::new("damage to its controller is prevented")
            .interaction(&[BOLT, GIANT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[CHASM, Card::Island])
            .battlefield(P1, &[GIANT, Card::Mountain])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                Resolve,
                ME.life(20),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(GIANT),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
            ]),
        Scenario::new("its controller's creatures can't attack")
            .interaction(&[GIANT])
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[CHASM, Card::Island, GIANT])
            .actions(&[
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.yes(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.attacking(GIANT, 0),
                advance_to(3, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
        // The Stage copies the land without entering, so the enters trigger never happens and
        // no land is sacrificed. The copy is a new Glacial Chasm with no age counters: its
        // first upkeep costs 2 life.
        Scenario::new("Thespian's Stage as a copy of Glacial Chasm sacrifices no land")
            .interaction(&[Card::ThespiansStage])
            .battlefield(P0, &[Card::ThespiansStage, Card::Island, Card::Island])
            .battlefield(P1, &[CHASM])
            .library(P0, &[Card::Island; 4])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.activates(Card::ThespiansStage, 1),
                ME.targets(CHASM),
                Resolve,
                ME.controls(Card::Island, 2),
                // The opponent's own Glacial Chasm asks first, on their upkeep.
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                THEM.yes(),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.yes(),
                ME.life(18),
            ]),
        // Preventing damage does not stop the life loss that Tendrils of Agony causes.
        Scenario::new("Glacial Chasm does not prevent Tendrils of Agony's life loss")
            .interaction(&[Card::TendrilsOfAgony])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[CHASM, Card::Island])
            .battlefield(P1, &[Card::Swamp; 4])
            .hand(P1, &[Card::TendrilsOfAgony])
            .actions(&[
                THEM.casts(Card::TendrilsOfAgony),
                THEM.targets_player(ME),
                stack(2),
                Resolve,
                Resolve,
                ME.life(18),
                THEM.life(22),
            ]),
    ];
}
