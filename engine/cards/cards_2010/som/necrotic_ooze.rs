// Generated from the card store by `just card header`: notes go below the end marker.
//! Necrotic Ooze {2}{B}{B}
//! Creature — Ooze, 4/3
//!
//! As long as this creature is on the battlefield, it has all activated abilities of all creature
//! cards in all graveyards.
// End of the generated card header.

use crate::prelude::*;

static LENT: Lent = Lent {
    from: LentFrom::Graveyards(Filter::Types(Types::CREATURE)),
    which: Lends::Activated,
};

static LEND_ABILITIES: LayerSpec = LayerSpec {
    affected: this(),
    condition: None,
    modifications: &[Modification::Lend(&LENT)],
};

pub static CARD: CardDef = Printed::NecroticOoze
    .abilities(&[Ability::static_ability(&LEND_ABILITIES)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const OOZE: &str = Card::NecroticOoze;

    pub const SCENARIOS: &[Scenario] = &[
        // [CR 707.2]: Copiable values include rules text. The Image copies the Ooze's
        // lending ability and applies it to itself.
        // [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
        Scenario::new("Phantasmal Image copying Necrotic Ooze lends abilities to itself")
            .interaction(&[Card::PhantasmalImage, Card::Griselbrand])
            .battlefield(P0, &[Card::Island, Card::Island])
            .battlefield(P1, &[OOZE])
            .hand(P0, &[Card::PhantasmalImage])
            .graveyard(P1, &[Card::Griselbrand])
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.casts(Card::PhantasmalImage),
                Resolve,
                ME.picks_up_to(OOZE),
                ME.activates_lent(OOZE, 1, 0),
                Resolve,
                ME.life(13),
                ME.has_cards(Zone::Hand, 7),
            ]),
        // [CR 113.2c]: A permanent's abilities include those given to it by effects.
        // The Ooze gets both activated abilities from the two graveyards.
        // [CR 113.2c]: https://yawgatog.com/resources/magic-rules/#R1132c
        Scenario::new("Necrotic Ooze has abilities from both graveyards")
            .interaction(&[Card::Griselbrand, Card::DrudgeSkeletons])
            .battlefield(P0, &[OOZE, Card::Swamp])
            .graveyard(P0, &[Card::DrudgeSkeletons])
            .graveyard(P1, &[Card::Griselbrand])
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.activates_lent(OOZE, 0, 0),
                Resolve,
                ME.activates_lent(OOZE, 0, 1),
                Resolve,
                ME.life(13),
                ME.has_cards(Zone::Hand, 7),
                ME.tapped(Card::Swamp, 1),
            ]),
        // [CR 613.8a]: An effect depends on another if the other removes the ability
        // that generates it. Humility removes the Ooze's lending ability first in either order.
        // [CR 613.8a]: https://yawgatog.com/resources/magic-rules/#R6138a
        Scenario::new("Humility before Necrotic Ooze removes its lending ability")
            .interaction(&[Card::Humility, Card::DrudgeSkeletons])
            .battlefield(P0, &[Card::Humility, OOZE, Card::Swamp])
            .graveyard(P1, &[Card::DrudgeSkeletons])
            .hand(P0, &[Card::Island])
            .actions(&[ME.pt(OOZE, 1, 1), ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Necrotic Ooze before Humility loses its lending ability")
            .interaction(&[Card::Humility, Card::DrudgeSkeletons])
            .battlefield(P0, &[OOZE, Card::Humility, Card::Swamp])
            .graveyard(P1, &[Card::DrudgeSkeletons])
            .hand(P0, &[Card::Island])
            .actions(&[ME.pt(OOZE, 1, 1), ME.deciding(DecisionKind::Priority, 2)]),
        // [CR 613.1f]: Ability-adding effects apply in layer 6. Once the creature card
        // leaves the graveyard, the Ooze no longer gets its ability.
        // [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
        Scenario::new("Bojuka Bog removes an opponent's creature card and its lent ability")
            .interaction(&[Card::BojukaBog, Card::Griselbrand])
            .battlefield(P0, &[OOZE])
            .graveyard(P1, &[Card::Griselbrand])
            .hand(P0, &[Card::BojukaBog, Card::Island])
            .actions(&[
                ME.plays(Card::BojukaBog),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Exile, Card::Griselbrand, 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        // The Ooze reads creature cards in both graveyards.
        Scenario::new("An opponent's Griselbrand lends its draw ability to Necrotic Ooze")
            .interaction(&[Card::Griselbrand])
            .battlefield(P0, &[OOZE])
            .graveyard(P1, &[Card::Griselbrand])
            .life(P0, 20)
            .library(P0, &[Card::Island; 8])
            .actions(&[
                ME.activates_lent(OOZE, 0, 0),
                Resolve,
                ME.life(13),
                ME.has_cards(Zone::Hand, 7),
            ]),
        Scenario::new("Necrotic Ooze gains activated abilities of creature cards in graveyards")
            .interaction(&[Card::LilianasShade])
            .battlefield(P0, &[OOZE, Card::Swamp])
            .graveyard(P1, &[Card::LilianasShade])
            .actions(&[ME.activates_lent(OOZE, 0, 0), Resolve, ME.pt(OOZE, 5, 4)]),
        Scenario::new(
            "Other creatures do not gain activated abilities of creature cards in graveyards",
        )
        .interaction(&[Card::LilianasShade])
        .battlefield(P0, &[OOZE, Prop::Vanilla, Card::Swamp])
        .graveyard(P1, &[Card::LilianasShade])
        .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
