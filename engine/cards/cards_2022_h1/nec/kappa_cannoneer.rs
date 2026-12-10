// Generated from the card store by `just card header`: notes go below the end marker.
//! Kappa Cannoneer {5}{U}
//! Artifact Creature — Turtle Warrior, 4/4
//!
//! Improvise (Your artifacts can help cast this spell. Each artifact you tap after you're done
//! activating mana abilities pays for {1}.)
//! Ward {4}
//! Whenever this creature or another artifact you control enters, put a +1/+1 counter on this
//! creature. It can't be blocked this turn.
// End of the generated card header.

use crate::prelude::*;

/// "Whenever this creature or another artifact you control enters"
static ENTERS: Trigger = Trigger::of(
    TriggerEvent::Enters,
    vellum_card::Subject::ThisOr(Filter::All(&[
        Filter::Types(Types::ARTIFACT),
        Filter::Whose(&Players::You),
    ])),
);

/// "It can't be blocked this turn."
static UNBLOCKABLE: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::BeBlocked(Objects::Those),
    when: When::AsUsual,
};

pub static CARD: CardDef = Printed::KappaCannoneer
    .keywords(Keywords::IMPROVISE)
    .abilities(&[
        Ability::ward(Cost::mana(mana("{4}"))),
        Ability::triggered(&ENTERS).effect(&sequence(&[
            add_counters(this(), CounterKind::PlusOne, 1),
            change_rule(&UNBLOCKABLE, Duration::EndOfTurn),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const KAPPA: &str = Card::KappaCannoneer;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Paying for one Kappa Cannoneer's ward but not the other's counters the spell",
        )
        .interaction(&[Card::FrostBreath])
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[KAPPA, KAPPA])
        .battlefield(P1, &[Card::Island; 7])
        .hand(P1, &[Card::FrostBreath])
        .actions(&[
            THEM.casts(Card::FrostBreath),
            THEM.target_count(2),
            ME.chooses(DecisionKind::TriggerOrder, KAPPA),
            stack(3),
            Resolve,
            THEM.yes(),
            stack(2),
            Resolve,
            stack(0),
            THEM.has(Zone::Graveyard, Card::FrostBreath, 1),
            ME.tapped(KAPPA, 0),
        ]),
        // Split second stops spells and abilities that aren't mana abilities, but ward's trigger
        // still goes on the stack and the opponent pays {4} with mana abilities.
        Scenario::new("Ward triggers for Krosan Grip despite split second and its {4} is paid")
            .interaction(&[Card::KrosanGrip])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[KAPPA])
            .battlefield(P1, &[Card::Forest; 7])
            .hand(P1, &[Card::KrosanGrip])
            .actions(&[
                THEM.casts(Card::KrosanGrip),
                stack(2),
                Resolve,
                THEM.yes(),
                stack(1),
                Resolve,
                ME.controls(KAPPA, 0),
            ]),
        Scenario::new("Kappa Cannoneer can't be blocked the turn an artifact enters")
            .battlefield(P0, &[KAPPA, Card::Plains])
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature])
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.casts(Prop::Equipment),
                stack(1),
                Resolve,
                stack(1),
                Resolve,
                ME.pt(KAPPA, 5, 5),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(KAPPA),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(15),
            ]),
        Scenario::new("Ward counters an opponent's planeswalker ability aimed at Kappa Cannoneer")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[KAPPA])
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                THEM.activates(Prop::Planeswalker, 2),
                stack(2),
                Resolve,
                stack(0),
                ME.controls(KAPPA, 1),
            ]),
        Scenario::new("An opposing spell aimed at another creature leaves ward idle")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[KAPPA, Prop::Vanilla])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                stack(1),
                Resolve,
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
    ];
}
