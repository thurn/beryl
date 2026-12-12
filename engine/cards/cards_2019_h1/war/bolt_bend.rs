// Generated from the card store by `just card header`: notes go below the end marker.
//! Bolt Bend {3}{R}
//! Instant
//!
//! This spell costs {3} less to cast if you control a creature with power 4 or greater.
//! Change the target of target spell or ability with a single target.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BoltBend
    .abilities(&[
        Ability::rule_change(&RuleChange::spell_costs(
            Players::You,
            Filter::Any,
            SpellCost::Less(3),
        ))
        .on_the_stack()
        .only_if(&exists(&permanents(Filter::All(&[
            Filter::All(&[Filter::Types(Types::CREATURE), Filter::PowerAtLeast(4)]),
            Filter::Whose(&Players::You),
        ])))),
        Ability::spell()
            .target(&TargetSpec::spell_or_ability().with_a_single_target())
            .effect(&Effect::OnStack(StackEffect::ChangeTargets {
                of: target(),
                how: TargetChange::ChangeTheTarget,
            })),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BEND: &str = Card::BoltBend;
    const BOLT: &str = Card::LightningBolt;
    const CRYPT: &str = Card::TormodsCrypt;
    const FROST: &str = Card::FrostBreath;
    const DJINN: &str = Card::MahamotiDjinn;

    pub const SCENARIOS: &[Scenario] = &[
        // An opponent's activated ability with one target: Tormod's Crypt aimed at its
        // activator's opponent is changed to aim at its own controller's graveyard.
        Scenario::new("Bolt Bend changes the target of an opponent's activated ability")
            .interaction(&[CRYPT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[Card::Mountain, Card::Island, Card::Island, Card::Island],
            )
            .hand(P0, &[BEND])
            .graveyard(P0, &[Prop::Vanilla])
            .battlefield(P1, &[CRYPT])
            .graveyard(P1, &[Prop::Flier])
            .actions(&[
                THEM.activates(CRYPT, 0),
                THEM.targets_player(ME),
                ME.casts(BEND),
                Resolve,
                THEM.has(Zone::Exile, Prop::Flier, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        // The cost falls by {3} with a creature of power 4 or greater: one Mountain pays.
        Scenario::new("Bolt Bend costs {3} less with a creature of power 4 or greater")
            .interaction(&[BOLT, DJINN])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Mountain, DJINN])
            .hand(P0, &[BEND])
            .battlefield(P1, &[Card::Mountain, Prop::GreenCreature])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets(DJINN),
                ME.casts(BEND),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
                ME.controls(DJINN, 1),
            ]),
        // Without such a creature, one Mountain can't pay {3}{R}: the spell costs full price.
        Scenario::new("Bolt Bend costs full price without a creature of power 4 or greater")
            .interaction(&[BOLT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[Card::Mountain, Card::Island, Card::Island, Card::Island],
            )
            .hand(P0, &[BEND])
            .battlefield(P1, &[Card::Mountain, Prop::GreenCreature])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                ME.casts(BEND),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.life(20),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
        // The ruling: a spell with two targets isn't a legal target. Frost Breath names both
        // creatures, so the Lightning Bolt is the only spell Bolt Bend can aim at, and the
        // cast needs no choice of target.
        Scenario::new("Bolt Bend can't target a spell with two targets")
            .interaction(&[BOLT, FROST])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::Mountain,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::Vanilla,
                ],
            )
            .hand(P0, &[BEND, BOLT])
            .battlefield(
                P1,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::GreenCreature,
                ],
            )
            .hand(P1, &[FROST])
            .actions(&[
                ME.casts(BOLT),
                ME.targets(Prop::GreenCreature),
                ME.passes(),
                THEM.casts(FROST),
                THEM.target_count(2),
                THEM.targets(Prop::Vanilla),
                ME.casts(BEND),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                THEM.life(17),
                THEM.controls(Prop::GreenCreature, 1),
            ]),
    ];
}
