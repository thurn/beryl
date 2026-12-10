// Generated from the card store by `just card header`: notes go below the end marker.
//! Gemstone Mine
//! Land
//!
//! This land enters with three mining counters on it.
//! {T}, Remove a mining counter from this land: Add one mana of any color. If there are no mining
//! counters on this land, sacrifice it.
// End of the generated card header.

use crate::prelude::*;

static NO_MINING_COUNTERS: Condition = Condition::Compare(
    Amount::Counters(Objects::This, CounterKind::Mining),
    Comparison::AtMost,
    Amount::Fixed(0),
);

pub static CARD: CardDef = Printed::GemstoneMine
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Mining,
            &Amount::Fixed(3),
        )),
        Ability::mana_then(
            Cost::of_parts(&[CostPart::TAP, CostPart::remove(CounterKind::Mining)]),
            &sequence(&[
                add_mana(you(), ManaSet::any_color(1)),
                if_then(NO_MINING_COUNTERS, &sacrifice(Objects::This)),
            ]),
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MINE: &str = Card::GemstoneMine;

    const THREE: &[Permanent] = &[Permanent::new(MINE).counters(CounterKind::Mining, 3)];
    const ONE: &[Permanent] = &[Permanent::new(MINE).counters(CounterKind::Mining, 1)];

    /// Whether the player can cast the flier from their hand.
    const fn can_cast_flier(available: bool) -> Action {
        Action::assert(Assertion::CastAvailable {
            player: P0,
            zone: Zone::Hand,
            card: Prop::Flier,
            available,
        })
    }

    pub const SCENARIOS: &[Scenario] = &[
        // Plains and Island leave one {W} of the flier's {1}{W}{W} to the Mine.
        Scenario::new("Gemstone Mine pays a white symbol and loses a mining counter")
            .permanents(P0, THREE)
            .battlefield(P0, &[Card::Plains, Card::Island])
            .hand(P0, &[Prop::Flier])
            .actions(&[
                ME.casts(Prop::Flier),
                ME.tapped(MINE, 1),
                ME.counters(MINE, CounterKind::Mining, 2),
                Resolve,
                ME.controls(Prop::Flier, 1),
                ME.controls(MINE, 1),
            ]),
        Scenario::new("Gemstone Mine is sacrificed when its last mining counter is removed")
            .permanents(P0, ONE)
            .battlefield(P0, &[Card::Plains, Card::Island])
            .hand(P0, &[Prop::Flier])
            .actions(&[
                ME.casts(Prop::Flier),
                ME.controls(MINE, 0),
                Resolve,
                ME.controls(Prop::Flier, 1),
            ]),
        // With no mining counter its cost can't be paid, and it is not sacrificed. The Swamp in
        // hand gives the player priority, as a land to play.
        Scenario::new("Gemstone Mine with no mining counters makes no mana and stays")
            .battlefield(P0, &[MINE, Card::Plains, Card::Island])
            .hand(P0, &[Prop::Flier, Card::Swamp])
            .actions(&[can_cast_flier(false), ME.controls(MINE, 1)]),
        Scenario::new("Gemstone Mine enters with three mining counters")
            .hand(P0, &[MINE])
            .actions(&[ME.plays(MINE), ME.counters(MINE, CounterKind::Mining, 3)]),
    ];
}
