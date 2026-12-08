// Generated from the card store by `just card header`: notes go below the end marker.
//! Fire Magic {R}
//! Instant
//!
//! Tiered (Choose one additional cost.)
//! • Fire — {0} — Fire Magic deals 1 damage to each creature.
//! • Fira — {2} — Fire Magic deals 2 damage to each creature.
//! • Firaga — {5} — Fire Magic deals 3 damage to each creature.
// End of the generated card header.

use crate::prelude::*;

const fn damage(amount: u8) -> Effect {
    Effect::DealDamage {
        to: Recipients::Permanents(permanents(Filter::Types(Types::CREATURE))),
        amount: Amount::Fixed(amount),
    }
}

pub static CARD: CardDef = Printed::FireMagic
    .abilities(&[Ability::modal(&Modal::tiered(&[
        Mode::new(&damage(1), &[]).costed(ManaCost::NONE, Some("Fire")),
        Mode::new(&damage(2), &[]).costed(mana("{2}"), Some("Fira")),
        Mode::new(&damage(3), &[]).costed(mana("{5}"), Some("Firaga")),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPELL: &str = Card::FireMagic;
    const MOUNTAIN: &str = Card::Mountain;
    const ISLAND: &str = Card::Island;
    const ONE: &str = Prop::Vanilla;
    const TWO: &str = Prop::GreenCreature;
    const THREE: &str = Prop::GreenWhiteCreature;
    const CHALICE: &str = Card::ChaliceOfTheVoid;
    const OMNISCIENCE: &str = Card::Omniscience;
    const FORK: &str = Card::Fork;

    const fn mode(n: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n: n as u64 })
    }

    const FREE: Action = Action::Cast {
        player: P0,
        card: SPELL,
        face: FaceIx::FRONT,
        costs: Castings::FREE,
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Fire is the only tier with one Mountain")
            .hand(P0, &[SPELL])
            .battlefield(P0, &[MOUNTAIN, ONE])
            .battlefield(P1, &[ONE, TWO])
            .actions(&[
                ME.casts(SPELL),
                Resolve,
                ME.controls(ONE, 0),
                THEM.controls(ONE, 0),
                THEM.controls(TWO, 1),
                ME.tapped(MOUNTAIN, 1),
            ]),
        Scenario::new("Fira costs three mana and deals two to each creature")
            .hand(P0, &[SPELL])
            .battlefield(P0, &[MOUNTAIN, ISLAND, ISLAND])
            .battlefield(P1, &[TWO, THREE])
            .actions(&[
                ME.casts(SPELL),
                ME.deciding(DecisionKind::Mode, 2),
                mode(1),
                Resolve,
                THEM.controls(TWO, 0),
                THEM.controls(THREE, 1),
                ME.tapped(MOUNTAIN, 1),
                ME.tapped(ISLAND, 2),
            ]),
        Scenario::new("Firaga costs six mana and deals three to each creature")
            .hand(P0, &[SPELL])
            .battlefield(P0, &[MOUNTAIN, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND])
            .battlefield(P1, &[THREE])
            .actions(&[
                ME.casts(SPELL),
                ME.deciding(DecisionKind::Mode, 3),
                mode(2),
                Resolve,
                THEM.controls(THREE, 0),
                ME.tapped(MOUNTAIN, 1),
                ME.tapped(ISLAND, 5),
            ]),
        Scenario::new("Chalice at one counters Firaga")
            .interaction(&[CHALICE])
            .hand(P0, &[CHALICE, SPELL])
            .battlefield(
                P0,
                &[
                    MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, ISLAND, ISLAND,
                ],
            )
            .battlefield(P1, &[THREE])
            .actions(&[
                ME.casts(CHALICE),
                ME.x(1),
                Resolve,
                ME.counters(CHALICE, CounterKind::Charge, 1),
                ME.casts(SPELL),
                mode(2),
                Resolve,
                ME.has(Zone::Graveyard, SPELL, 1),
                THEM.controls(THREE, 1),
            ]),
        Scenario::new("Omniscience offers only Fire without mana")
            .interaction(&[OMNISCIENCE])
            .hand(P0, &[SPELL])
            .battlefield(P0, &[OMNISCIENCE])
            .battlefield(P1, &[ONE, TWO])
            .actions(&[FREE, Resolve, THEM.controls(ONE, 0), THEM.controls(TWO, 1)]),
        Scenario::new("Omniscience leaves Fira's two mana cost")
            .interaction(&[OMNISCIENCE])
            .hand(P0, &[SPELL])
            .battlefield(P0, &[OMNISCIENCE, ISLAND, ISLAND])
            .battlefield(P1, &[TWO, THREE])
            .actions(&[
                FREE,
                ME.deciding(DecisionKind::Mode, 2),
                mode(1),
                Resolve,
                THEM.controls(TWO, 0),
                THEM.controls(THREE, 1),
                ME.tapped(ISLAND, 2),
            ]),
        Scenario::new("Omniscience leaves Firaga's five mana cost")
            .interaction(&[OMNISCIENCE])
            .hand(P0, &[SPELL])
            .battlefield(P0, &[OMNISCIENCE, ISLAND, ISLAND, ISLAND, ISLAND, ISLAND])
            .battlefield(P1, &[THREE])
            .actions(&[
                FREE,
                ME.deciding(DecisionKind::Mode, 3),
                mode(2),
                Resolve,
                THEM.controls(THREE, 0),
                ME.tapped(ISLAND, 5),
            ]),
        Scenario::new("Fork copies Firaga without choosing or paying for a tier")
            .interaction(&[FORK])
            .hand(P0, &[SPELL, Prop::Instant])
            .battlefield(
                P0,
                &[
                    MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, MOUNTAIN, ISLAND, ISLAND,
                ],
            )
            .hand(P1, &[FORK])
            .battlefield(P1, &[MOUNTAIN, MOUNTAIN, THREE])
            .actions(&[
                ME.casts(SPELL),
                mode(2),
                ME.passes(),
                THEM.casts(FORK),
                Resolve,
                stack(2),
                Resolve,
                THEM.controls(THREE, 0),
                stack(1),
                Resolve,
            ]),
    ];
}
