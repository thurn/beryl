// Generated from the card store by `just card header`: notes go below the end marker.
//! Hexing Squelcher {1}{R}
//! Creature — Goblin Sorcerer, 2/2
//!
//! This spell can't be countered.
//! Ward—Pay 2 life.
//! Spells you control can't be countered.
//! Other creatures you control have "Ward—Pay 2 life."
// End of the generated card header.

use crate::prelude::*;

/// "This spell can't be countered."
static CANT_BE_COUNTERED: RuleChange = RuleChange {
    players: Players::EachPlayer,
    what: Governed::Counter(Objects::This),
    when: When::Never,
};

/// "Spells you control can't be countered."
static SPELLS_CANT_BE_COUNTERED: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Counter(Objects::All {
        zone: Zone::Stack,
        filter: Filter::Any,
    }),
    when: When::Never,
};

/// "Ward—Pay 2 life."
const fn ward_pay_2_life() -> Ability {
    Ability::ward(Cost::part(&CostPart::Life(2)))
}

pub static CARD: CardDef = Printed::HexingSquelcher
    .abilities(&[
        Ability::rule_change(&CANT_BE_COUNTERED),
        ward_pay_2_life(),
        Ability::rule_change(&SPELLS_CANT_BE_COUNTERED),
        Ability::static_ability(&LayerSpec {
            affected: Objects::Other(&permanents(creature_you_control())),
            condition: None,
            modifications: &[Modification::grant(0)],
        }),
    ])
    .grants(&[ward_pay_2_life()])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SQUELCHER: &str = Card::HexingSquelcher;

    /// The opponent holds a bounce spell and three Islands on their own turn, facing the
    /// Squelcher and a vanilla creature.
    const fn facing(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SQUELCHER, Prop::Vanilla])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
    }

    pub const SCENARIOS: &[Scenario] = &[
        facing("Paying 2 life to Hexing Squelcher's ward lets the removal resolve")
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(SQUELCHER),
                stack(2),
                Resolve,
                THEM.yes(),
                THEM.life(18),
                stack(1),
                Resolve,
                ME.has(Zone::Hand, SQUELCHER, 1),
            ]),
        facing("Declining to pay life to Hexing Squelcher's ward counters the removal")
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(SQUELCHER),
                stack(2),
                Resolve,
                THEM.no(),
                THEM.life(20),
                stack(0),
                THEM.has(Zone::Graveyard, Prop::Removal, 1),
                ME.controls(SQUELCHER, 1),
            ]),
        facing("Hexing Squelcher gives another creature ward that costs 2 life")
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                stack(2),
                Resolve,
                THEM.yes(),
                THEM.life(18),
                stack(1),
                Resolve,
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
        facing("Hexing Squelcher gives another creature ward that counters on a decline")
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                stack(2),
                Resolve,
                THEM.no(),
                stack(0),
                ME.controls(Prop::Vanilla, 1),
            ]),
        // CR 118.3: a player can't pay more life than they have, so the ward trigger is not
        // asked and the spell is countered.
        facing("An opponent at 1 life cannot pay Hexing Squelcher's ward")
            .life(P1, 1)
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(SQUELCHER),
                stack(2),
                Resolve,
                stack(0),
                THEM.life(1),
                ME.controls(SQUELCHER, 1),
            ]),
        Scenario::new("Counterspell cannot counter Hexing Squelcher")
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .hand(P0, &[SQUELCHER])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(SQUELCHER),
                THEM.casts(Prop::Instant),
                Resolve,
                ME.controls(SQUELCHER, 1),
                THEM.has(Zone::Graveyard, Prop::Instant, 1),
            ]),
        // The ruling that a counterspell's other effects still happen is covered by the
        // rule's own tests: Counterspell has no additional effect.
        Scenario::new("Hexing Squelcher protects its controller's other spells from Counterspell")
            .battlefield(P0, &[SQUELCHER, Card::Plains])
            .hand(P0, &[Prop::Artifact])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(Prop::Artifact),
                THEM.casts(Prop::Instant),
                Resolve,
                ME.controls(Prop::Artifact, 1),
            ]),
        Scenario::new("Hexing Squelcher counters an opponent's planeswalker ability unless 2 life is paid")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SQUELCHER])
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                THEM.activates(Prop::Planeswalker, 2),
                stack(2),
                Resolve,
                THEM.no(),
                stack(0),
                ME.controls(SQUELCHER, 1),
            ]),
        Scenario::new("Hexing Squelcher's granted ward counters an opponent's planeswalker ability")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SQUELCHER, Prop::Vanilla])
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                THEM.activates(Prop::Planeswalker, 2),
                THEM.targets(Prop::Vanilla),
                stack(2),
                Resolve,
                THEM.no(),
                stack(0),
                ME.controls(Prop::Vanilla, 1),
            ]),
        // The grant is for the Squelcher's controller's creatures only.
        Scenario::new("Hexing Squelcher gives no ward to the opponent's creatures")
            .battlefield(P0, &[SQUELCHER, Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Prop::Removal])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Removal),
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                ME.life(20),
            ]),
        // The grant is for creatures: an Equipment its controller owns has no ward.
        Scenario::new("Hexing Squelcher gives no ward to a noncreature permanent")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SQUELCHER, Prop::Equipment])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Equipment),
                ME.has(Zone::Hand, Prop::Equipment, 1),
                THEM.life(20),
            ]),
    ];
}
