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
