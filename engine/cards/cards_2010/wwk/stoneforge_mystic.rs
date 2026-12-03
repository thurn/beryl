// Generated from the card store by `just card header`: notes go below the end marker.
//! Stoneforge Mystic {1}{W}
//! Creature — Kor Artificer, 1/2
//!
//! When this creature enters, you may search your library for an Equipment card, reveal it, put it
//! into your hand, then shuffle.
//! {1}{W}, {T}: You may put an Equipment card from your hand onto the battlefield.
// End of the generated card header.

use crate::prelude::*;

const EQUIPMENT: Filter = Filter::Subtype(Subtype::Equipment);

pub static CARD: CardDef = Printed::StoneforgeMystic
    .abilities(&[
        when_enters(&may(you(), &search(you(), EQUIPMENT, Found::RevealToHand))),
        Ability::activated(Cost::of(mana("{1}{W}"), &[CostPart::TAP])).effect(&sequence(&[
            may_choose_hidden(
                you(),
                cards_in(Zone::Hand, &you(), EQUIPMENT),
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
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    use crate::tokens::PHYREXIAN_GERM_TOKEN;

    const MYSTIC: &str = Card::StoneforgeMystic;

    /// Skullclamp and Leonin Scimitar are Equipment; Oust and the lands are not.
    const LIBRARY: &[&str] = &[
        Card::Island,
        Card::Skullclamp,
        Card::Oust,
        Card::LeoninScimitar,
        Card::Plains,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Stoneforge Mystic searches for an Equipment")
            .interaction(&[Card::Skullclamp])
            .hand(P0, &[MYSTIC])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .library(P0, LIBRARY)
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(MYSTIC),
                Resolve,
                Resolve,
                ME.yes(),
                // Done, Skullclamp and the Scimitar, not Oust or the lands.
                ME.deciding(DecisionKind::ChooseUpTo, 3),
                ME.picks_up_to(Card::Skullclamp),
                ME.has(Zone::Hand, Card::Skullclamp, 1),
                ME.has_cards(Zone::Library, 4),
            ]),
        Scenario::new("Stoneforge Mystic declines to search")
            .interaction(&[Card::Skullclamp])
            .hand(P0, &[MYSTIC])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .library(P0, LIBRARY)
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(MYSTIC),
                Resolve,
                Resolve,
                ME.no(),
                ME.has_cards(Zone::Hand, 0),
                ME.has_cards(Zone::Library, 5),
            ]),
        Scenario::new("Stoneforge Mystic puts an Equipment from hand onto the battlefield")
            .interaction(&[Card::Skullclamp])
            .hand(P0, &[Card::Skullclamp, Card::LeoninScimitar, Card::Oust])
            .hand(P1, &[Card::LeoninScimitar])
            .battlefield(P0, &[MYSTIC, Card::Plains, Card::Plains])
            .actions(&[
                ME.activates(MYSTIC, 1),
                Resolve,
                ME.picks_up_to(Card::Skullclamp),
                ME.controls(Card::Skullclamp, 1),
                ME.has_cards(Zone::Hand, 2),
                // Only the Mystic's controller puts an Equipment onto the battlefield.
                THEM.controls(Card::LeoninScimitar, 0),
                THEM.has(Zone::Hand, Card::LeoninScimitar, 1),
            ]),
        Scenario::new("Stoneforge Mystic may put no Equipment onto the battlefield")
            .interaction(&[Card::Skullclamp])
            .hand(P0, &[Card::Skullclamp])
            .battlefield(P0, &[MYSTIC, Card::Plains, Card::Plains])
            .actions(&[
                ME.activates(MYSTIC, 1),
                Resolve,
                ME.done_picking(),
                ME.controls(Card::Skullclamp, 0),
                ME.has(Zone::Hand, Card::Skullclamp, 1),
            ]),
        // Skullclamp's +1/-1 on the Germ with Batterskull's +4/+4 makes a 5/3. When Batterskull
        // goes back to its owner's hand the Germ is a 1/-1 and dies, which draws two.
        Scenario::new("Stoneforge Mystic puts Batterskull and Skullclamp on the Germ keep it alive until Batterskull leaves")
            .interaction(&[Card::Batterskull, Card::Skullclamp])
            .hand(P0, &[Card::Batterskull])
            .battlefield(
                P0,
                &[
                    MYSTIC,
                    Card::Skullclamp,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.activates(MYSTIC, 1),
                Resolve,
                ME.picks_up_to(Card::Batterskull),
                Resolve,
                ME.controls(Card::Batterskull, 1),
                ME.token_pt(PHYREXIAN_GERM_TOKEN, 4, 4),
                ME.activates(Card::Skullclamp, 2),
                ME.targets(PHYREXIAN_GERM_TOKEN),
                Resolve,
                ME.token_pt(PHYREXIAN_GERM_TOKEN, 5, 3),
                ME.activates(Card::Batterskull, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Batterskull, 1),
                ME.controls(PHYREXIAN_GERM_TOKEN, 0),
                Resolve,
                ME.has_cards(Zone::Hand, 3),
            ]),
    ];
}
