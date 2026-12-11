// Generated from the card store by `just card header`: notes go below the end marker.
//! Eldrazi Obligator {2}{R}
//! Creature — Eldrazi, 3/1
//!
//! Devoid (This card has no color.)
//! When you cast this spell, you may pay {1}{C}. If you do, gain control of target creature until
//! end of turn, untap that creature, and it gains haste until end of turn. ({C} represents
//! colorless mana.)
//! Haste
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EldraziObligator
    .keywords(Keywords::DEVOID.union(Keywords::HASTE))
    .abilities(&[Ability::triggered(&Trigger::CAST)
        .on_the_stack()
        .target(&TargetSpec::creature())
        .effect(&sequence(&[
            may_pay(you(), mana("{1}{C}")),
            if_then(
                if_you_do(),
                &sequence(&[
                    modify(target(), &[Modification::Control], Duration::EndOfTurn),
                    Effect::Untap(target()),
                    modify(
                        target(),
                        &[Modification::AddKeywords(Keywords::HASTE)],
                        Duration::EndOfTurn,
                    ),
                ]),
            ),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPELL: &str = Card::EldraziObligator;
    const CREATURE: &str = Prop::GreenCreature;

    const TAPPED_CREATURE: &[Permanent] = &[Permanent::new(CREATURE).tapped()];

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .hand(P0, &[SPELL])
            .permanents(P1, TAPPED_CREATURE)
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup("Paying for Obligator untaps the creature and lets it attack that turn")
            .interaction(&[Card::StripMine])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                ],
            )
            .actions(&[
                ME.casts(SPELL),
                Resolve,
                ME.yes(),
                ME.controls(CREATURE, 1),
                ME.tapped(CREATURE, 0),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(CREATURE),
                ME.done_attacking(),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(18),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.controls(CREATURE, 1),
            ]),
        setup("Declining Obligator's payment leaves the target tapped")
            .interaction(&[Card::StripMine])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                ],
            )
            .actions(&[
                ME.casts(SPELL),
                Resolve,
                ME.no(),
                Resolve,
                THEM.controls(CREATURE, 1),
                THEM.tapped(CREATURE, 1),
            ]),
        setup("Obligator leaves the target alone when colorless mana is unavailable")
            .battlefield(P0, &[Card::Mountain; 5])
            .actions(&[
                ME.casts(SPELL),
                Resolve,
                Resolve,
                THEM.controls(CREATURE, 1),
                THEM.tapped(CREATURE, 1),
            ]),
        // The exact stops still ask for the target of a trigger whose cost can't be paid; the
        // smart stops answer it for the player (the session's `pointless_targets` tests).
        Scenario::new("Obligator's unpayable trigger takes a target and does nothing")
            .hand(P0, &[SPELL])
            .battlefield(P0, &[Card::Mountain; 5])
            .permanents(
                P1,
                &[
                    Permanent::new(CREATURE).tapped(),
                    Permanent::new(Prop::Vanilla).tapped(),
                ],
            )
            .actions(&[
                ME.casts(SPELL),
                ME.targets(Prop::Vanilla),
                Resolve,
                Resolve,
                THEM.controls(Prop::Vanilla, 1),
                THEM.tapped(Prop::Vanilla, 1),
                THEM.controls(CREATURE, 1),
            ]),
        setup("Obligator's cast trigger survives a counterspell")
            .interaction(&[Card::StripMine])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                ],
            )
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(SPELL),
                ME.passes(),
                THEM.casts(Prop::Instant),
                Resolve,
                ME.has(Zone::Graveyard, SPELL, 1),
                Resolve,
                ME.yes(),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.controls(CREATURE, 1),
            ]),
    ];
}
