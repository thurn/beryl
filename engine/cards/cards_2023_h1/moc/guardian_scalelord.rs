// Generated from the card store by `just card header`: notes go below the end marker.
//! Guardian Scalelord {4}{W}
//! Creature — Dragon, 3/4
//!
//! Backup 1 (When this creature enters, put a +1/+1 counter on target creature. If that's another
//! creature, it gains the following abilities until end of turn.)
//! Flying
//! Whenever this creature attacks, return target nonland permanent card with mana value X or less
//! from your graveyard to the battlefield, where X is this creature's power.
// End of the generated card header.

use crate::prelude::*;

/// "Target nonland permanent card with mana value X or less from your graveyard", X being the
/// power of the creature the trigger is on, which is the backup target when it is granted.
const RETURNED: TargetSpec = TargetSpec::graveyard_card(Filter::All(&[
    Filter::Types(Types::NONLAND_PERMANENT),
    Filter::ManaValueAtMostPower,
    yours(),
]));

/// Printed below backup, so backup grants it ([`backup!`]'s grants index `Face::grants`).
const ATTACK: Ability = whenever_attacks(&return_to_battlefield(target())).target(&RETURNED);

pub static CARD: CardDef = Printed::GuardianScalelord
    .keywords(Keywords::FLYING)
    .abilities(&[
        backup!(
            1,
            &[
                Modification::AddKeywords(Keywords::FLYING),
                Modification::grant(0)
            ]
        ),
        ATTACK,
    ])
    .grants(&[ATTACK])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SCALELORD: &str = Card::GuardianScalelord;
    const IMAGE: &str = Card::PhantasmalImage;
    const PLAINS: &str = Card::Plains;
    /// A green 2/2 of mana value 2 to receive the backup.
    const BEAR: &str = Prop::GreenCreature;
    /// A creature card of mana value 2 for the attack trigger to return.
    const SMALL: &str = Prop::Vanilla;
    /// A creature card of mana value 4, above the power of Guardian Scalelord itself.
    const BIG: &str = Prop::Shielded;

    pub const SCENARIOS: &[Scenario] = &[
        // The Bear is 4/4 with its counter and the backup's, Guardian Scalelord 3/4, so the
        // mana value 4 card returns only if X is the Bear's power. The grant ends with the
        // turn: on the next one the second such card stays in the graveyard.
        Scenario::new(
            "Backup gives another creature the attack trigger, reading that creature's power",
        )
        .hand(P0, &[SCALELORD])
        .permanents(
            P0,
            &[Permanent::new(BEAR).counters(CounterKind::PlusOne, 1)],
        )
        .battlefield(P0, &[PLAINS; 5])
        .graveyard(P0, &[BIG, BIG])
        .actions(&[
            ME.casts(SCALELORD),
            Resolve,
            ME.targets(BEAR),
            Resolve,
            ME.counters(BEAR, CounterKind::PlusOne, 2),
            ME.pt(BEAR, 4, 4),
            ME.pt(SCALELORD, 3, 4),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(BEAR),
            Resolve,
            ME.controls(BIG, 1),
            ME.has(Zone::Graveyard, BIG, 1),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(BEAR),
            ME.done_attacking(),
            stack(0),
            ME.has(Zone::Graveyard, BIG, 1),
            ME.counters(BEAR, CounterKind::PlusOne, 2),
        ]),
        // Guardian Scalelord keeps its own abilities after granting them.
        Scenario::new("The creature with backup keeps its own attack trigger")
            .hand(P0, &[SCALELORD])
            .battlefield(P0, &[BEAR, PLAINS, PLAINS, PLAINS, PLAINS, PLAINS])
            .graveyard(P0, &[SMALL])
            .actions(&[
                ME.casts(SCALELORD),
                Resolve,
                ME.targets(BEAR),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SCALELORD),
                ME.done_attacking(),
                Resolve,
                ME.controls(SMALL, 1),
            ]),
        // As its own target it gets the counter and nothing else: a second copy of the attack
        // trigger would return both cards.
        Scenario::new("Backup on itself gives only the counter")
            .hand(P0, &[SCALELORD])
            .battlefield(P0, &[PLAINS; 5])
            .graveyard(P0, &[SMALL, SMALL])
            .actions(&[
                ME.casts(SCALELORD),
                Resolve,
                Resolve,
                ME.counters(SCALELORD, CounterKind::PlusOne, 1),
                ME.pt(SCALELORD, 4, 5),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SCALELORD),
                Resolve,
                stack(0),
                ME.controls(SMALL, 1),
                ME.has(Zone::Graveyard, SMALL, 1),
            ]),
        // The copy's backup grants the copy's printed abilities, in the printed order, and
        // none of the ability Phantasmal Image gives it, which would sacrifice the Bear.
        Scenario::new("A copy of Guardian Scalelord grants the printed abilities")
            .interaction(&[IMAGE])
            .hand(P0, &[IMAGE])
            .battlefield(P0, &[SCALELORD, BEAR, Card::Island, Card::Island])
            .graveyard(P0, &[SMALL])
            .actions(&[
                ME.casts(IMAGE),
                Resolve,
                ME.picks_up_to(SCALELORD),
                ME.targets(BEAR),
                Resolve,
                ME.pt(BEAR, 3, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(BEAR),
                ME.done_attacking(),
                Resolve,
                ME.controls(SMALL, 1),
                ME.controls(BEAR, 1),
            ]),
    ];
}
