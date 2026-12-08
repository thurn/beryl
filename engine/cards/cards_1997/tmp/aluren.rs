// Generated from the card store by `just card header`: notes go below the end marker.
//! Aluren {2}{G}{G}
//! Enchantment
//!
//! Any player may cast creature spells with mana value 3 or less without paying their mana costs
//! and as though they had flash.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Aluren
    .abilities(&[Ability::rule_change(
        &RuleChange::cast_without_paying_as_instant(
            Players::EachPlayer,
            Filter::All(&[creature(), Filter::ManaValueAtMost(3)]),
            None,
        ),
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ALUREN: Scenario = Scenario::setup().battlefield(P0, &[Card::Aluren]);

    const fn free(player: Player, card: &'static str) -> Action {
        Action::Cast {
            player: player.seat(),
            card,
            face: FaceIx::FRONT,
            costs: Castings::FREE,
        }
    }

    pub const SCENARIOS: &[Scenario] = &[
        ALUREN
            .titled("Aluren lets its controller cast a three-mana creature on the opponent's turn")
            .at(2, P1, TurnStep::Upkeep)
            .hand(P0, &[Prop::Flier])
            .actions(&[free(ME, Prop::Flier), ME.controls(Prop::Flier, 1)]),
        ALUREN
            .titled("Aluren lets its opponent cast a creature on the controller's turn")
            .at(1, P0, TurnStep::Upkeep)
            .hand(P1, &[Prop::Vanilla])
            .actions(&[free(THEM, Prop::Vanilla), THEM.controls(Prop::Vanilla, 1)]),
        ALUREN
            .titled("Only Aluren's free cost permits casting the creature during upkeep")
            .interaction(&[Card::RagavanNimblePilferer])
            .at(2, P1, TurnStep::Upkeep)
            .battlefield(P0, &[Card::Aluren, Card::Mountain, Card::Mountain])
            .hand(P0, &[Card::RagavanNimblePilferer])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                free(ME, Card::RagavanNimblePilferer),
                ME.controls(Card::RagavanNimblePilferer, 1),
                ME.tapped(Card::Mountain, 0),
                advance_to(2, TurnStep::End),
                ME.controls(Card::RagavanNimblePilferer, 1),
            ]),
        ALUREN
            .titled("Aluren leaves ordinary paid casting available")
            .battlefield(P0, &[Card::Aluren, Card::Island, Card::Island])
            .hand(P0, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.tapped(Card::Island, 2),
            ]),
        ALUREN
            .titled("Aluren leaves a reduced four-mana creature and a sorcery in hand")
            .interaction(&[Card::HelmOfAwakening])
            .battlefield(P0, &[Card::Aluren, Card::HelmOfAwakening])
            .hand(P0, &[Card::HillGiant, Prop::Vanilla, Prop::UntargetedSpell])
            .actions(&[
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Hand,
                    card: Card::HillGiant,
                    available: false,
                }),
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Hand,
                    card: Prop::UntargetedSpell,
                    available: false,
                }),
                free(ME, Prop::Vanilla),
                Resolve,
                ME.has_cards(Zone::Hand, 2),
            ]),
        ALUREN
            .titled("A creature cast for free with Aluren keeps its mana value")
            .interaction(&[Card::SpellSnare])
            .hand(P0, &[Prop::Vanilla])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::SpellSnare])
            .actions(&[
                free(ME, Prop::Vanilla),
                THEM.casts(Card::SpellSnare),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                stack(0),
            ]),
        ALUREN
            .titled("Aluren waives the cost of a creature Lurrus lets you cast from a graveyard")
            .interaction(&[Card::LurrusOfTheDreamDen])
            .permanents(P0, &[Permanent::new(Card::LurrusOfTheDreamDen).sick()])
            .graveyard(P0, &[Prop::Vanilla])
            .actions(&[
                free(ME, Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        ALUREN
            .titled("Aluren casts an X creature with X equal to zero")
            .interaction(&[Card::EndlessOne])
            .battlefield(P0, &[Card::Aluren, Card::Island, Card::Island])
            .hand(P0, &[Card::EndlessOne])
            .actions(&[
                free(ME, Card::EndlessOne),
                Resolve,
                ME.has(Zone::Graveyard, Card::EndlessOne, 1),
                ME.tapped(Card::Island, 0),
            ]),
    ];
}
