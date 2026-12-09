// Generated from the card store by `just card header`: notes go below the end marker.
//! Tamiyo, Inquisitive Student {U}
//! Legendary Creature — Moonfolk Wizard, 0/3
//!
//! Flying
//! Whenever Tamiyo attacks, investigate. (Create a Clue token. It's an artifact with "{2},
//! Sacrifice this token: Draw a card.")
//! When you draw your third card in a turn, exile Tamiyo, then return her to the battlefield
//! transformed under her owner's control.
//!
//! Tamiyo, Seasoned Scholar
//! Legendary Planeswalker — Tamiyo, loyalty 2
//!
//! +2: Until your next turn, whenever a creature attacks you or a planeswalker you control, it gets
//! -1/-0 until end of turn.
//! −3: Return target instant or sorcery card from your graveyard to your hand. If it's a green
//! card, add one mana of any color.
//! −7: Draw cards equal to half the number of cards in your library, rounded up. You get an emblem
//! with "You have no maximum hand size."
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::investigate;
use vellum_card::Subject;

/// Tamiyo, Seasoned Scholar's emblem: "You have no maximum hand size."
pub static EMBLEM: CardDef = card(
    "Tamiyo, Seasoned Scholar Emblem",
    &[Face::EMPTY.abilities(&[Ability::rule_change(&RuleChange {
        players: Players::You,
        what: Governed::Player(PlayerRules::NO_MAXIMUM_HAND_SIZE),
        when: When::AsUsual,
    })])],
);

pub static CARD: CardDef = card_with_shape(
    Card::TamiyoInquisitiveStudent,
    PrintedShape::TamiyoInquisitiveStudent,
    &[
        Printed::TamiyoInquisitiveStudent
            .keywords(Keywords::FLYING)
            .abilities(&[
                whenever_attacks(&investigate()),
                Ability::triggered(&Trigger::draws_nth(Players::You, 3))
                    .effect(&sequence(&[exile(this()), return_transformed(those())])),
            ]),
        Printed::TamiyoSeasonedScholar.abilities(&[
            // +2
            Ability::loyalty(2).effect(&grant_trigger(3)),
            // −3
            Ability::loyalty(-3)
                .target(&TargetSpec::graveyard_card(Filter::All(&[
                    instant_or_sorcery(),
                    yours(),
                ])))
                .effect(&sequence(&[
                    return_to_hand(target()),
                    if_then(
                        Condition::Is(those(), Filter::Colors(Colors::GREEN)),
                        &add_mana_in_any_combination(Players::You, Amount::Fixed(1)),
                    ),
                ])),
            // −7
            Ability::loyalty(-7).effect(&sequence(&[
                Effect::Draw {
                    player: Players::You,
                    count: Amount::Half {
                        of: &Amount::Count(&cards_in(Zone::Library, &Players::You, Filter::Any)),
                        round_up: true,
                    },
                },
                get_emblem(you(), &EMBLEM),
            ])),
            Ability::triggered(
                &Trigger::of(
                    TriggerEvent::Attacks,
                    Subject::AttackingYouOrYourPlaneswalkers,
                )
                .until(Duration::UntilYourNextTurn),
            )
            .effect(&modify(
                that_card(),
                &[Modification::ModifyPt(-1, 0)],
                Duration::EndOfTurn,
            )),
        ]),
    ],
)
.creating(&[&EMBLEM, &crate::tokens::CLUE]);
#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::CLUE_TOKEN;

    const STUDENT: &str = Card::TamiyoInquisitiveStudent;
    /// The back face's name, which the transformed permanent has.
    const SCHOLAR: &str = "Tamiyo, Seasoned Scholar";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("attacking makes a Clue, and {2} and a sacrifice draw a card")
            .battlefield(P0, &[STUDENT, Card::Island, Card::Island])
            .library(P0, &[Card::Plains, Card::Island])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(STUDENT),
                Resolve,
                ME.controls(CLUE_TOKEN, 1),
                ME.activates(CLUE_TOKEN, 0),
                Resolve,
                ME.controls(CLUE_TOKEN, 0),
                ME.has_cards(Zone::Hand, 1),
            ]),
        Scenario::new("the third card drawn in a turn turns her into a planeswalker")
            .interaction(&[Card::Brainstorm])
            .battlefield(P0, &[STUDENT, Card::Island])
            .hand(P0, &[Card::Brainstorm])
            .library(
                P0,
                &[Card::Plains, Card::Plains, Card::Plains, Card::Island],
            )
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                Resolve,
                ME.creature(SCHOLAR, false),
                ME.has_loyalty(SCHOLAR, 2),
            ]),
        Scenario::new(
            "+2 shrinks creatures that attack her controller until her controller's next turn",
        )
        .permanents(
            P0,
            &[Permanent::new(STUDENT)
                .transformed()
                .counters(CounterKind::Loyalty, 2)],
        )
        .battlefield(P0, &[Prop::Vanilla])
        .battlefield(P1, &[Prop::Vanilla])
        .library(P0, &[Card::Island, Card::Island])
        .library(P1, &[Card::Island, Card::Island, Card::Island])
        .actions(&[
            ME.activates(SCHOLAR, 0), // +2
            ME.has_loyalty(SCHOLAR, 4),
            // Only creatures that attack her controller shrink: the controller's own do not.
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Prop::Vanilla),
            THEM.answers(DecisionKind::Blocker, Pick::Done),
            advance_to(1, TurnStep::CombatDamage),
            THEM.life(18),
            advance_to(2, TurnStep::BeginningOfCombat),
            THEM.passes(),
            THEM.attacks_with(Prop::Vanilla),
            THEM.chooses(DecisionKind::AttackTarget, SCHOLAR),
            // The trigger waits for priority, then -1/-0 leaves 1 of its 2 damage.
            advance_to(2, TurnStep::CombatDamage),
            ME.has_loyalty(SCHOLAR, 3),
            // The -1/-0 lasts until end of turn only.
            advance_to(3, TurnStep::PrecombatMain),
            THEM.pt(Prop::Vanilla, 2, 1),
            // Her controller's next turn has begun, so a later attack is at full strength.
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.answers(DecisionKind::Attacker, Pick::Done),
            advance_to(4, TurnStep::BeginningOfCombat),
            THEM.passes(),
            THEM.attacks_with(Prop::Vanilla),
            THEM.answers(DecisionKind::AttackTarget, Pick::DefendingPlayer),
            ME.answers(DecisionKind::Blocker, Pick::Done),
            advance_to(4, TurnStep::CombatDamage),
            ME.life(18),
        ]),
        Scenario::new("−3 returns an instant or sorcery card, and a green one adds mana")
            .interaction(&[Card::LifeFromTheLoam])
            .permanents(
                P0,
                &[Permanent::new(STUDENT)
                    .transformed()
                    .counters(CounterKind::Loyalty, 3)],
            )
            .battlefield(P0, &[Card::Island])
            .graveyard(P0, &[Card::LifeFromTheLoam])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(SCHOLAR, 1), // −3
                ME.chooses_color(Colors::GREEN),
                ME.has(Zone::Hand, Card::LifeFromTheLoam, 1),
                // The {G} is the only green source, so casting the card back needs it.
                ME.casts(Card::LifeFromTheLoam),
                ME.tapped(Card::Island, 1),
            ]),
        Scenario::new("−3 returns a card that is not green without adding mana")
            .interaction(&[Card::LightningBolt])
            .permanents(
                P0,
                &[Permanent::new(STUDENT)
                    .transformed()
                    .counters(CounterKind::Loyalty, 3)],
            )
            .graveyard(P0, &[Card::LightningBolt])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(SCHOLAR, 1), // −3
                ME.has(Zone::Hand, Card::LightningBolt, 1),
                ME.mana(ManaColor::Green, 0),
            ]),
        Scenario::new("−7 draws half the library rounded up and removes the maximum hand size")
            .permanents(
                P0,
                &[Permanent::new(STUDENT)
                    .transformed()
                    .counters(CounterKind::Loyalty, 7)],
            )
            .library(P0, &[Card::Island; 15])
            .hand(P0, &[Card::Island; 3])
            .hand(P1, &[Card::Island; 9])
            .actions(&[
                ME.activates(SCHOLAR, 2), // −7
                Resolve,
                ME.has_cards(Zone::Hand, 11),
                ME.has_cards(Zone::Library, 7),
                advance_to(2, TurnStep::Upkeep),
                ME.has_cards(Zone::Hand, 11),
                // Only her controller has no maximum: the opponent discards down to seven.
                advance_to(3, TurnStep::Upkeep),
                THEM.has_cards(Zone::Hand, 7),
            ]),
        // The draw step's card is the first. Brainstorm draws the second, third and fourth, and
        // she turns over for the third only: a fourth draw does not turn her again.
        Scenario::new("Brainstorm after the draw step transforms her once, for the third card")
            .interaction(&[Card::Brainstorm])
            .battlefield(P0, &[STUDENT, Card::Island])
            .hand(P0, &[Card::Brainstorm])
            .library(P0, &[Card::Plains; 6])
            .library(P1, &[Card::Island; 6])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Draw),
                ME.casts(Card::Brainstorm),
                Resolve,
                Resolve,
                ME.creature(SCHOLAR, false),
                ME.has_loyalty(SCHOLAR, 2),
            ]),
    ];
}
