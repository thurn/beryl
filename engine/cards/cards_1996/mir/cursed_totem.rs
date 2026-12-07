// Generated from the card store by `just card header`: notes go below the end marker.
//! Cursed Totem {2}
//! Artifact
//!
//! Activated abilities of creatures can't be activated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CursedTotem
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::EachPlayer,
        what: Governed::ActivateAbilities {
            sources: AbilitySources::Matching(Filter::Types(Types::CREATURE)),
            mana_abilities: true,
        },
        when: When::Never,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TOTEM: &str = Card::CursedTotem;
    const MOTHER: &str = Card::MotherOfRunes;
    const MYR: &str = Card::GoldMyr;
    const CRYPT: &str = Card::ManaCrypt;

    /// P0 holds Cursed Totem and an Island to play, with two Islands to cast it with and
    /// `others` on the battlefield. The Island keeps P0's priority a decision once nothing else
    /// can be done: a player who could only pass isn't asked.
    const fn totem(name: &'static str, others: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, others)
            .hand(P0, &[TOTEM, Card::Island, Prop::Equipment])
    }

    pub const SCENARIOS: &[Scenario] = &[
        // Each player is stopped: neither Mother of Runes can be activated.
        totem(
            "a creature's ability can't be activated",
            &[Card::Island, Card::Island, MOTHER],
        )
        .interaction(&[MOTHER])
        .battlefield(P1, &[MOTHER])
        .library(P0, &[Card::Island, Card::Island])
        .library(P1, &[Card::Island, Card::Island])
        .actions(&[
            ME.casts(TOTEM),
            ME.tapped(Card::Island, 2),
            Resolve,
            ME.deciding(DecisionKind::Priority, 2),
            ME.passes(),
            ME.done_attacking(),
            // P1, having drawn an Island, may pass or play it, and no more.
            advance_to(2, TurnStep::PrecombatMain),
            THEM.deciding(DecisionKind::Priority, 2),
        ]),
        // The fourth ruling: a creature's mana ability is stopped too. Gold Myr alone could pay
        // for the Equipment, which P0 can't cast.
        totem(
            "a creature's mana ability can't be activated",
            &[Card::Island, Card::Island, MYR],
        )
        .interaction(&[MYR])
        .actions(&[
            ME.casts(TOTEM),
            ME.tapped(Card::Island, 2),
            Resolve,
            ME.deciding(DecisionKind::Priority, 2),
            ME.tapped(MYR, 0),
        ]),
        // An artifact that is no creature still makes mana: Mana Crypt pays for the Equipment.
        totem(
            "a noncreature artifact's mana ability can still be activated",
            &[Card::Island, Card::Island, CRYPT],
        )
        .interaction(&[CRYPT])
        .actions(&[
            ME.casts(TOTEM),
            ME.tapped(Card::Island, 2),
            Resolve,
            ME.casts(Prop::Equipment),
            ME.tapped(CRYPT, 1),
            Resolve,
            ME.controls(Prop::Equipment, 1),
        ]),
        // The fifth ruling: a Vehicle can crew while it is a noncreature artifact.
        // After it becomes a creature, the newly cast creature could crew it again
        // if Cursed Totem were absent.
        Scenario::new("a Vehicle crews once and not again once it is a creature")
            .interaction(&[Card::SmugglersCopter])
            .battlefield(
                P0,
                &[
                    TOTEM,
                    Card::SmugglersCopter,
                    Prop::Flier,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[Card::Island, Prop::Vanilla])
            .actions(&[
                ME.activates(Card::SmugglersCopter, 2),
                Resolve,
                ME.creature(Card::SmugglersCopter, true),
                ME.tapped(Prop::Flier, 1),
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.tapped(Prop::Vanilla, 0),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}
