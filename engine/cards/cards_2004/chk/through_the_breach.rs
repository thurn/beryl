// Generated from the card store by `just card header`: notes go below the end marker.
//! Through the Breach {4}{R}
//! Instant — Arcane
//!
//! You may put a creature card from your hand onto the battlefield. That creature gains haste.
//! Sacrifice that creature at the beginning of the next end step.
//! Splice onto Arcane {2}{R}{R} (As you cast an Arcane spell, you may reveal this card from your
//! hand and pay its splice cost. If you do, add this card's effects to that spell.)
// End of the generated card header.

use crate::prelude::*;

/// The spells Through the Breach splices onto.
static ARCANE: Filter = Filter::SubtypeWord(vellum_card::SubtypeWord::new(Subtype::Arcane));

/// The creature is put onto the battlefield only if its controller chooses one, and the sacrifice
/// is a delayed trigger that carries the creature, as Sneak Attack's does. The delayed trigger is
/// the face's own ability even when this text is spliced onto another spell.
pub static CARD: CardDef = Printed::ThroughTheBreach
    .abilities(&[
        Ability::spell().effect(&sequence(&[
            may_choose_hidden(
                you(),
                cards_in(Zone::Hand, &you(), Filter::Types(Types::CREATURE)),
                Prompt::new(Purpose::Look)
                    .most(1)
                    .places(Place::Battlefield, Place::None),
            ),
            put_onto_battlefield(&PutOnto {
                objects: those(),
                under: None,
                tapped: false,
                linked: false,
                attacking: None,
                counters: None,
            }),
            modify(
                those(),
                &[Modification::AddKeywords(Keywords::HASTE)],
                Duration::Indefinite,
            ),
            delay_with(2, those()),
        ])),
        Ability::splice_onto(&ARCANE, mana("{2}{R}{R}")),
        Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
            .effect(&sacrifice(carried_objects_you_control())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BREACH: &str = Card::ThroughTheBreach;
    const RAY: &str = Card::GlacialRay;
    const CREATURE: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Through the Breach puts a creature in, with haste, sacrificed at the end step",
        )
        .battlefield(P0, &[Card::Mountain; 5])
        .hand(P0, &[BREACH, CREATURE, Prop::Instant])
        .actions(&[
            ME.casts(BREACH),
            Resolve,
            ME.picks_up_to(CREATURE),
            ME.controls(CREATURE, 1),
            ME.has(Zone::Hand, Prop::Instant, 1),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(CREATURE),
            advance_to(1, TurnStep::End),
            Resolve,
            ME.has(Zone::Graveyard, CREATURE, 1),
            ME.controls(CREATURE, 0),
        ]),
        Scenario::new("Through the Breach lets only its caster put a creature in")
            .battlefield(P0, &[Card::Mountain; 5])
            .hand(P0, &[BREACH, CREATURE])
            .hand(P1, &[Prop::GreenCreature])
            .actions(&[
                ME.casts(BREACH),
                Resolve,
                ME.picks_up_to(CREATURE),
                THEM.controls(Prop::GreenCreature, 0),
                THEM.has(Zone::Hand, Prop::GreenCreature, 1),
            ]),
        Scenario::new("Through the Breach may put no creature onto the battlefield")
            .battlefield(P0, &[Card::Mountain; 5])
            .hand(P0, &[BREACH, CREATURE])
            .actions(&[
                ME.casts(BREACH),
                Resolve,
                ME.done_picking(),
                ME.controls(CREATURE, 0),
                ME.has(Zone::Hand, CREATURE, 1),
            ]),
        Scenario::new("Through the Breach cast on the opponent's turn sacrifices at that end step")
            .battlefield(P0, &[Card::Mountain; 5])
            .hand(P0, &[BREACH, CREATURE])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                ME.casts(BREACH),
                Resolve,
                ME.picks_up_to(CREATURE),
                ME.controls(CREATURE, 1),
                advance_to(2, TurnStep::End),
                Resolve,
                ME.has(Zone::Graveyard, CREATURE, 1),
            ]),
        Scenario::new("Through the Breach spliced onto Glacial Ray puts a creature in")
            .interaction(&[RAY])
            .battlefield(P0, &[Card::Mountain; 8])
            .hand(P0, &[BREACH, RAY, CREATURE])
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[
                ME.casts(RAY),
                ME.picks_up_to(BREACH),
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.picks_up_to(CREATURE),
                ME.controls(CREATURE, 1),
                ME.has(Zone::Hand, BREACH, 1),
                THEM.controls(Prop::GreenCreature, 0),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has(Zone::Graveyard, CREATURE, 1),
            ]),
    ];
}
