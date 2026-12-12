// Generated from the card store by `just card header`: notes go below the end marker.
//! Kraul Harpooner {1}{G}
//! Creature — Insect Warrior, 3/2
//!
//! Reach
//! Undergrowth — When this creature enters, choose up to one target creature you don't control with
//! flying. This creature gets +X/+0 until end of turn, where X is the number of creature cards in
//! your graveyard, then you may have this creature fight that creature.
// End of the generated card header.

use crate::prelude::*;

/// X is the number of creature cards in the graveyard as the ability resolves, so the
/// amount is read when the effect begins.
const CREATURE_CARDS_IN_GRAVEYARD: Amount =
    Amount::Count(&cards_in(Zone::Graveyard, &Players::You, creature()));

pub static CARD: CardDef = Printed::KraulHarpooner
    .keywords(Keywords::REACH)
    .abilities(&[when_enters(&sequence(&[
        modify(
            Objects::This,
            &[Modification::ModifyPtBy(
                &CREATURE_CARDS_IN_GRAVEYARD,
                &Amount::Fixed(0),
            )],
            Duration::EndOfTurn,
        ),
        Effect::May {
            player: Players::You,
            effect: &fight(Objects::This, target()),
        },
    ]))
    .undergrowth()
    .target(&TargetSpec::up_to_one(
        TargetKind::Permanent,
        Filter::All(&[
            creature(),
            Filter::Not(&yours()),
            Filter::Keywords(Keywords::FLYING),
        ]),
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HARPOONER: &str = Card::KraulHarpooner;

    pub const SCENARIOS: &[Scenario] = &[
        // Two creature cards in the graveyard make it a 5/2 that fights and kills the 3/1 flier,
        // and the flier's 3 damage kills it too.
        Scenario::new("Kraul Harpooner counts its graveyard and fights a flier")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest; 2])
            .hand(P0, &[HARPOONER])
            .graveyard(P0, &[Prop::Vanilla; 2])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(HARPOONER),
                Resolve,
                ME.target_count(1),
                ME.yes(),
                THEM.has(Zone::Battlefield, Prop::Flier, 0),
                ME.has(Zone::Graveyard, HARPOONER, 1),
            ]),
        // Declining leaves both creatures undamaged; the bonus lasts through this turn only.
        Scenario::new("Kraul Harpooner declines the fight and the bonus ends with the turn")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest; 2])
            .hand(P0, &[HARPOONER])
            .graveyard(P0, &[Prop::Vanilla; 2])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(HARPOONER),
                Resolve,
                ME.target_count(1),
                ME.no(),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.pt(HARPOONER, 5, 2),
                THEM.has(Zone::Battlefield, Prop::Flier, 1),
                advance_to(2, TurnStep::Upkeep),
                ME.pt(HARPOONER, 3, 2),
            ]),
        // With no target chosen the ability still gives +X/+0, and no fight is offered.
        Scenario::new("Kraul Harpooner with no target still gets +X/+0")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest; 2])
            .hand(P0, &[HARPOONER])
            .graveyard(P0, &[Prop::Vanilla; 2])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(HARPOONER),
                Resolve,
                ME.target_count(0),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.pt(HARPOONER, 5, 2),
                THEM.has(Zone::Battlefield, Prop::Flier, 1),
            ]),
    ];
}
