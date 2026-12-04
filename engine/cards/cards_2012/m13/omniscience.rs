// Generated from the card store by `just card header`: notes go below the end marker.
//! Omniscience {7}{U}{U}{U}
//! Enchantment
//!
//! You may cast spells from your hand without paying their mana costs.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Omniscience
    .abilities(&[Ability::rule_change(&RuleChange::cast_without_paying(
        Players::You,
        Filter::Any,
        Some(Zone::Hand),
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    /// P0 controls Omniscience and has no mana, with a creature and a noncreature spell in hand.
    const FREE: Scenario = Scenario::setup()
        .battlefield(P0, &[Card::Omniscience])
        .hand(P0, &[Prop::Flier, Prop::UntargetedSpell]);

    /// P0 casts `card` for the free way Omniscience gives.
    const fn free(card: &'static str) -> Action {
        Action::Cast {
            player: P0,
            card,
            face: FaceIx::FRONT,
            costs: Castings::FREE,
        }
    }

    pub const SCENARIOS: &[Scenario] = &[
        FREE.titled("Omniscience casts a creature spell from hand for free")
            .actions(&[free(Prop::Flier), Resolve, ME.controls(Prop::Flier, 1)]),
        FREE.titled("Omniscience casts a noncreature spell from hand for free")
            .actions(&[
                free(Prop::UntargetedSpell),
                Resolve,
                ME.has(Zone::Graveyard, Prop::UntargetedSpell, 1),
            ]),
        // "You": the opponent gets no free cast. With P0's Flier on the stack and no mana, P1
        // has nothing to cast though a flash creature is in P1's hand, so P1 is not asked and
        // the Flier resolves, leaving P0 with priority again.
        FREE.titled("Omniscience gives the opponent no free cast")
            .hand(P1, &[Prop::FlashCreature])
            .actions(&[
                free(Prop::Flier),
                ME.passes(),
                ME.deciding(DecisionKind::Priority, 2),
                ME.controls(Prop::Flier, 1),
            ]),
        // "From your hand": Lurrus lets P0 cast a cheap permanent spell from the graveyard,
        // which costs mana, so with no mana it can't be cast, and Omniscience doesn't make it
        // free. P0 has nothing to do, so the game goes on to P1's turn without asking P0.
        Scenario::new("Omniscience doesn't free a spell cast from the graveyard")
            .interaction(&[Card::LurrusOfTheDreamDen])
            .battlefield(P0, &[Card::Omniscience])
            .permanents(P0, &[Permanent::new(Card::LurrusOfTheDreamDen).sick()])
            .graveyard(P0, &[Prop::Vanilla])
            .actions(&[THEM.deciding(DecisionKind::Priority, 2)]),
        // The free way is an alternative cost: the spell can still be cast by paying its mana
        // cost, and then it taps the lands.
        FREE.titled("Omniscience leaves the paid way open")
            .battlefield(P0, &[Card::Plains, Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Prop::Flier),
                Resolve,
                ME.controls(Prop::Flier, 1),
                ME.tapped(Card::Plains, 3),
            ]),
        // A free spell is still a spell that would cost less than three mana, so Trinisphere
        // makes it cost {3}.
        Scenario::new("Omniscience with Trinisphere: a free spell costs three")
            .interaction(&[Card::Trinisphere])
            .battlefield(
                P0,
                &[
                    Card::Omniscience,
                    Card::Trinisphere,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Prop::Flier])
            .actions(&[
                free(Prop::Flier),
                Resolve,
                ME.controls(Prop::Flier, 1),
                ME.tapped(Card::Plains, 3),
            ]),
        // Thalia's tax applies to the free spell: a noncreature spell costs {1}.
        Scenario::new("Omniscience with Thalia: a free noncreature spell costs one")
            .interaction(&[Card::ThaliaGuardianOfThraben])
            .battlefield(
                P0,
                &[
                    Card::Omniscience,
                    Card::ThaliaGuardianOfThraben,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Prop::Artifact])
            .actions(&[
                free(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                ME.tapped(Card::Plains, 1),
            ]),
        // Prismatic Ending reads the colors of mana spent to cast it, so paying could change
        // what it does. Cast free, no color is spent and it exiles a permanent of mana value 0.
        FREE.titled("Omniscience casts a spell that reads its mana spent for free")
            .interaction(&[Card::PrismaticEnding])
            .hand(P0, &[Card::PrismaticEnding])
            .battlefield(P1, &[Prop::ColorlessCreature])
            .actions(&[
                free(Card::PrismaticEnding),
                ME.targets(Prop::ColorlessCreature),
                Resolve,
                THEM.has(Zone::Exile, Prop::ColorlessCreature, 1),
            ]),
    ];
}
