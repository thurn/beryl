// Generated from the card store by `just card header`: notes go below the end marker.
//! Voice of Victory {1}{W}
//! Creature — Human Bard, 1/3
//!
//! Mobilize 2 (Whenever this creature attacks, create two tapped and attacking 1/1 red Warrior
//! creature tokens. Sacrifice them at the beginning of the next end step.)
//! Your opponents can't cast spells during your turn.
// End of the generated card header.

use crate::prelude::*;

pub static WARRIOR: CardDef = Token::WarriorToken.card();

static OPPONENTS_CANT_CAST: RuleChange = RuleChange {
    players: Players::EachOpponent,
    what: Governed::CastSpells(Filter::Any),
    when: When::Never,
};

pub static CARD: CardDef = Printed::VoiceOfVictory
    .abilities(&[
        Ability::mobilize(&sequence(&Ability::mobilize_steps(2, 2, &WARRIOR))),
        Ability::rule_change(&OPPONENTS_CANT_CAST).only_if(&Condition::TurnOf(Players::You)),
        Ability::mobilize_sacrifice(),
    ])
    .card()
    .creating(&[&WARRIOR]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use super::WARRIOR;
    use crate::prelude::*;

    const VOICE: &str = Card::VoiceOfVictory;
    const TOKEN: &str = WARRIOR.name;
    const MOTHER: &str = Card::MotherOfRunes;
    const SWORDS: &str = Card::SwordsToPlowshares;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Voice of Victory makes two attacking Warriors for one combat")
            .battlefield(P0, &[VOICE])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VOICE),
                Resolve,
                ME.attacking(TOKEN, 2),
                ME.tapped(TOKEN, 2),
                advance_to(1, TurnStep::PostcombatMain),
                ME.controls(TOKEN, 2),
                THEM.life(17),
                advance_to(1, TurnStep::End),
                ME.controls(TOKEN, 2),
                Resolve,
                ME.controls(TOKEN, 0),
            ]),
        Scenario::new("The two Warriors can attack different defenders")
            .battlefield(P0, &[VOICE])
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VOICE),
                ME.answers(DecisionKind::AttackTarget, Pick::DefendingPlayer),
                ME.answers(DecisionKind::AttackTarget, Pick::DefendingPlayer),
                ME.chooses(DecisionKind::AttackTarget, Prop::Planeswalker),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(18),
                THEM.has_loyalty(Prop::Planeswalker, 2),
            ]),
        Scenario::new("Opponents can cast spells on their own turn")
            .battlefield(P0, &[VOICE])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Prop::Removal),
                Resolve,
                ME.has(Zone::Hand, VOICE, 1),
            ]),
        Scenario::new("Removing Voice of Victory lifts its casting restriction immediately")
            .interaction(&[MOTHER, SWORDS])
            .battlefield(P0, &[VOICE, Card::Plains])
            .battlefield(P1, &[Card::Plains, MOTHER])
            .hand(P0, &[SWORDS])
            .hand(P1, &[Prop::Regeneration])
            .actions(&[
                ME.casts(SWORDS),
                ME.targets(VOICE),
                // Mother of Runes gives the opponent a legal action at this priority.
                Action::assert(Assertion::CastAvailable {
                    player: P1,
                    zone: Zone::Hand,
                    card: Prop::Regeneration,
                    available: false,
                }),
                THEM.activates(MOTHER, 0),
                THEM.chooses_color(Colors::RED),
                Resolve,
                ME.has(Zone::Exile, VOICE, 1),
                ME.passes(),
                THEM.casts(Prop::Regeneration),
                THEM.has(Zone::Graveyard, Prop::Regeneration, 1),
            ]),
    ];
}
