// Generated from the card store by `just card header`: notes go below the end marker.
//! Chord of Calling {X}{G}{G}{G}
//! Instant
//!
//! Convoke (Your creatures can help cast this spell. Each creature you tap while casting this spell
//! pays for {1} or one mana of that creature's color.)
//! Search your library for a creature card with mana value X or less, put it onto the battlefield,
//! then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ChordOfCalling
    .keywords(Keywords::CONVOKE)
    .abilities(&[Ability::spell().effect(&search(
        you(),
        Filter::All(&[Filter::Types(Types::CREATURE), Filter::ManaValueAtMostX]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CHORD: &str = Card::ChordOfCalling;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.51a requires an untapped creature. The three attackers do
        // not untap on the opponent's turn, so they cannot pay for Chord.
        Scenario::new("creatures that attacked stay tapped on the opponent's turn")
            .interaction(&[Card::ManaTithe])
            .battlefield(
                P0,
                &[
                    Card::Forest,
                    Card::Forest,
                    Card::Plains,
                    Prop::GreenCreature,
                    Prop::GreenCreature,
                    Prop::GreenCreature,
                ],
            )
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[CHORD, Card::ManaTithe])
            .hand(P1, &[Prop::UntargetedSpell])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenCreature),
                ME.attacks_with(Prop::GreenCreature),
                ME.attacks_with(Prop::GreenCreature),
                ME.tapped(Prop::GreenCreature, 3),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Prop::UntargetedSpell),
                ME.deciding(DecisionKind::Priority, 2),
                ME.tapped(Prop::GreenCreature, 3),
                ME.has(Zone::Hand, CHORD, 1),
                ME.casts(Card::ManaTithe),
                THEM.has(Zone::Graveyard, Prop::UntargetedSpell, 1),
            ]),
        // CR 702.51a permits tapping an untapped creature for convoke.
        // CR 506.4b says tapping an attacker does not remove it from combat.
        Scenario::new("an attacking creature with vigilance can convoke and deal damage")
            .interaction(&[Card::BrunaTheFadingLight])
            .battlefield(
                P0,
                &[
                    Card::BrunaTheFadingLight,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[CHORD])
            .library(P0, &[Prop::ColorlessCreature, Card::Forest])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::BrunaTheFadingLight),
                ME.casts(CHORD),
                ME.x(1),
                ME.tapped(Card::BrunaTheFadingLight, 1),
                Resolve,
                ME.picks_up_to(Prop::ColorlessCreature),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(15),
            ]),
        // CR 702.51a applies convoke while casting the spell. Mana Tithe's
        // payment is asked during resolution, so the fourth creature cannot pay it.
        Scenario::new("Mana Tithe cannot be paid by convoking another creature")
            .interaction(&[Card::ManaTithe])
            .battlefield(P0, &[Prop::GreenCreature; 4])
            .battlefield(P1, &[Card::Plains])
            .hand(P0, &[CHORD])
            .hand(P1, &[Card::ManaTithe])
            .library(P0, &[Prop::ColorlessCreature, Card::Forest])
            .actions(&[
                ME.casts(CHORD),
                ME.x(0),
                ME.tapped(Prop::GreenCreature, 3),
                THEM.casts(Card::ManaTithe),
                ME.has(Zone::Graveyard, CHORD, 1),
                ME.tapped(Prop::GreenCreature, 3),
                ME.controls(Prop::ColorlessCreature, 0),
            ]),
        // CR 601.2f applies Trinisphere after other increases and reductions.
        // X = 0 costs {G}{G}{G}, already three mana, so it adds nothing.
        Scenario::new("X zero under Trinisphere costs three green mana")
            .interaction(&[Card::Trinisphere])
            .battlefield(
                P0,
                &[Card::Trinisphere, Card::Forest, Card::Forest, Card::Forest],
            )
            .hand(P0, &[CHORD])
            .library(P0, &[Prop::ColorlessCreature, Card::Forest])
            .actions(&[
                ME.casts(CHORD),
                ME.tapped(Card::Forest, 3),
                Resolve,
                ME.picks_up_to(Prop::ColorlessCreature),
                ME.controls(Prop::ColorlessCreature, 1),
            ]),
        // X is 1. Gold Myr could tap for {W} to pay the generic mana or tap for convoke, and
        // either pays it, so the player is asked; tapped for convoke, it makes no mana. The
        // three Forests pay {G}{G}{G}. Two Ornithopters qualify and one is found.
        Scenario::new("a mana creature convokes rather than tapping for mana")
            .interaction(&[Card::GoldMyr])
            .battlefield(
                P0,
                &[Card::Forest, Card::Forest, Card::Forest, Card::GoldMyr],
            )
            .hand(P0, &[CHORD])
            .library(
                P0,
                &[
                    Prop::ColorlessCreature,
                    Prop::GreenCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .actions(&[
                ME.casts(CHORD),
                ME.x(1),
                ME.deciding(DecisionKind::ManaPayment, 2),
                ME.chooses(DecisionKind::ManaPayment, Card::GoldMyr),
                ME.tapped(Card::GoldMyr, 1),
                ME.tapped(Card::Forest, 3),
                ME.mana(ManaColor::White, 0),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 2),
                ME.picks_up_to(Prop::ColorlessCreature),
                ME.controls(Prop::ColorlessCreature, 1),
                ME.has(Zone::Library, Prop::ColorlessCreature, 1),
                ME.has(Zone::Library, Prop::GreenCreature, 1),
            ]),
    ];
}
