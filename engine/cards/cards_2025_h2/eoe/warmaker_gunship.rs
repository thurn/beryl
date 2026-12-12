// Generated from the card store by `just card header`: notes go below the end marker.
//! Warmaker Gunship {2}{R}
//! Artifact — Spacecraft, 4/3
//!
//! When this Spacecraft enters, it deals damage equal to the number of artifacts you control to
//! target creature an opponent controls.
//! Station (Tap another creature you control: Put charge counters equal to its power on this
//! Spacecraft. Station only as a sorcery. It's an artifact creature at 6+.)
//! 6+ | Flying
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WarmakerGunship
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS)
            .target(&TargetSpec::one(
                TargetKind::Permanent,
                Filter::All(&[
                    Filter::Types(Types::CREATURE),
                    Filter::Whose(&Players::EachOpponent),
                ]),
            ))
            .effect(&Effect::DealDamage {
                to: Recipients::Permanents(target()),
                amount: Amount::Count(&permanents(Filter::All(&[
                    Filter::Types(Types::ARTIFACT),
                    yours(),
                ]))),
            }),
        Ability::station(),
        Ability::static_ability(&LayerSpec::stationed::<6>(&[
            Modification::AddTypes(Types::CREATURE),
            Modification::SetBasePt(&Amount::Fixed(4), &Amount::Fixed(3)),
            Modification::AddKeywords(Keywords::FLYING),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GUNSHIP: &str = Card::WarmakerGunship;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 722.2a: below six charge counters it is an artifact and no creature; at six it is
        // also a 4/3 creature with flying, which a creature without flying can't block.
        Scenario::new("Warmaker Gunship stationed twice by 3-power creatures is a 4/3 flier")
            .battlefield(P0, &[GUNSHIP, Prop::Flier, Prop::Flier])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.activates(GUNSHIP, 1),
                Resolve,
                ME.counters(GUNSHIP, CounterKind::Charge, 3),
                ME.creature(GUNSHIP, false),
                ME.activates(GUNSHIP, 1),
                Resolve,
                ME.counters(GUNSHIP, CounterKind::Charge, 6),
                ME.creature(GUNSHIP, true),
                ME.pt(GUNSHIP, 4, 3),
                ME.pt(Prop::Flier, 3, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GUNSHIP),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(16),
            ]),
        // A stationed Gunship is still an artifact: the second one's enters ability counts
        // both, so its 2 damage destroys a 2/2.
        Scenario::new("A stationed Warmaker Gunship is an artifact the next one counts")
            .permanents(
                P0,
                &[Permanent::new(GUNSHIP).counters(CounterKind::Charge, 6)],
            )
            .battlefield(P0, &[Card::Mountain, Card::Mountain, Card::Mountain])
            .hand(P0, &[GUNSHIP])
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[
                ME.casts(GUNSHIP),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
    ];
}
