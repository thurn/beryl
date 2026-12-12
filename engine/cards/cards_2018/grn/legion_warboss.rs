// Generated from the card store by `just card header`: notes go below the end marker.
//! Legion Warboss {2}{R}
//! Creature — Goblin Soldier, 2/2
//!
//! Mentor (Whenever this creature attacks, put a +1/+1 counter on target attacking creature with
//! lesser power.)
//! At the beginning of combat on your turn, create a 1/1 red Goblin creature token. That token
//! gains haste until end of turn and attacks this combat if able.
// End of the generated card header.

use crate::prelude::*;

static GOBLIN: CardDef = Token::GoblinToken.card();

static MUST_ATTACK: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::MustAttack(Objects::Those),
    when: When::AsUsual,
};

static MAKE_GOBLIN: Effect = sequence(&[
    create_tokens(you(), &GOBLIN, 1),
    Effect::Modify {
        objects: Objects::Those,
        modifications: &[Modification::AddKeywords(Keywords::HASTE)],
        duration: Duration::EndOfTurn,
    },
    Effect::ChangeRule {
        rule: &MUST_ATTACK,
        duration: Duration::EndOfTurn,
    },
]);

pub static CARD: CardDef = Printed::LegionWarboss
    .abilities(&[
        Ability::mentor(),
        Ability::triggered(&Trigger::step(TurnStep::BeginningOfCombat, Players::You))
            .effect(&MAKE_GOBLIN),
    ])
    .card()
    .creating(&[&GOBLIN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WARBOSS: &str = Card::LegionWarboss;
    const GOBLIN: &str = "Goblin Token";

    pub const SCENARIOS: &[Scenario] = &[
        // The Goblin has haste and must attack, and Warboss's mentor puts a counter on it
        // because its power (1) is less than Warboss's (2).
        Scenario::new("Legion Warboss's Goblin attacks and is mentored")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[WARBOSS])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                Resolve,
                ME.controls(GOBLIN, 1),
                ME.passes(),
                ME.attacks_with(WARBOSS),
                Resolve,
                ME.attacking(GOBLIN, 1),
                ME.token_pt(GOBLIN, 2, 2),
            ]),
        // Mentor needs a target with less power: a creature of equal power is not one, so only
        // the Goblin gets the counter.
        Scenario::new("Legion Warboss's mentor cannot target a creature of equal power")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[WARBOSS, Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                Resolve,
                ME.passes(),
                ME.attacks_with(WARBOSS),
                ME.attacks_with(Prop::Vanilla),
                Resolve,
                ME.token_pt(GOBLIN, 2, 2),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
    ];
}
