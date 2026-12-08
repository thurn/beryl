// Generated from the card store by `just card header`: notes go below the end marker.
//! Hogaak, Arisen Necropolis {5}{B/G}{B/G}
//! Legendary Creature — Avatar, 8/8
//!
//! You can't spend mana to cast this spell.
//! Convoke, delve (Each creature you tap while casting this spell pays for {1} or one mana of that
//! creature's color. Each card you exile from your graveyard pays for {1}.)
//! You may cast this card from your graveyard.
//! Trample
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::HogaakArisenNecropolis
    .keywords(
        Keywords::CONVOKE
            .union(Keywords::DELVE)
            .union(Keywords::TRAMPLE),
    )
    .abilities(&[
        Ability::cant_spend_mana(),
        Ability::cast_self_from(Zone::Graveyard),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HOGAAK: &str = Card::HogaakArisenNecropolis;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Supplier mills Hogaak and feeds a graveyard cast with Dryad Arbor")
            .interaction(&[Card::StitchersSupplier, Card::Moonshadow, Card::DryadArbor])
            .permanents(
                P0,
                &[
                    Permanent::new(Card::Moonshadow)
                        .counters(CounterKind::MinusOne, 6)
                        .tapped(),
                    Permanent::new(Card::Swamp),
                ],
            )
            .hand(P0, &[Card::StitchersSupplier, Card::DryadArbor])
            .graveyard(P0, &[Card::Island; 3])
            .library(P1, &[Card::Island; 3])
            .library(
                P0,
                &[
                    HOGAAK,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(Card::StitchersSupplier),
                Resolve,
                Resolve,
                Resolve,
                ME.counters(Card::Moonshadow, CounterKind::MinusOne, 5),
                ME.has(Zone::Graveyard, HOGAAK, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.plays(Card::DryadArbor),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::Moonshadow),
                ME.done_attacking(),
                advance_to(3, TurnStep::PostcombatMain),
                ME.casts(HOGAAK),
                ME.chooses(DecisionKind::ManaPayment, Card::DryadArbor),
                ME.tapped(Card::StitchersSupplier, 1),
                ME.tapped(Card::DryadArbor, 1),
                ME.has_cards(Zone::Exile, 5),
                Resolve,
                ME.controls(HOGAAK, 1),
                advance_to(3, TurnStep::End),
            ]),
        Scenario::new("Hogaak delves and convokes green creatures from hand")
            .battlefield(P0, &[Prop::GreenCreature; 2])
            .graveyard(P0, &[Card::Swamp; 5])
            .hand(P0, &[HOGAAK])
            .actions(&[
                ME.casts(HOGAAK),
                ME.tapped(Prop::GreenCreature, 2),
                ME.has(Zone::Exile, Card::Swamp, 5),
                Resolve,
                ME.controls(HOGAAK, 1),
            ]),
        Scenario::new("Omniscience lets Hogaak be cast without paying mana")
            .interaction(&[Card::Omniscience])
            .battlefield(P0, &[Card::Omniscience])
            .hand(P0, &[HOGAAK])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: HOGAAK,
                    face: FaceIx::FRONT,
                    costs: Castings::FREE,
                },
                Resolve,
                ME.controls(HOGAAK, 1),
            ]),
        Scenario::new("Hogaak convokes black creatures and obeys the legend rule")
            .interaction(&[Card::BloodArtist])
            .permanents(
                P0,
                &[
                    Permanent::new(HOGAAK).tapped(),
                    Permanent::new(Card::BloodArtist),
                    Permanent::new(Card::BloodArtist),
                ],
            )
            .graveyard(P0, &[Card::Swamp; 5])
            .hand(P0, &[HOGAAK])
            .actions(&[
                ME.casts(HOGAAK),
                ME.tapped(Card::BloodArtist, 2),
                Resolve,
                ME.picks(HOGAAK),
                ME.controls(HOGAAK, 1),
                ME.has(Zone::Graveyard, HOGAAK, 1),
            ]),
        Scenario::new("Mana alone cannot cast Hogaak")
            .battlefield(P0, &[Card::Swamp; 7])
            .hand(P0, &[HOGAAK])
            .actions(&[
                THEM.deciding(DecisionKind::Priority, 2),
                ME.has(Zone::Hand, HOGAAK, 1),
            ]),
        Scenario::new("Thalia does not tax Hogaak because it is a creature spell")
            .interaction(&[Card::ThaliaGuardianOfThraben])
            .battlefield(P0, &[Prop::GreenCreature; 2])
            .battlefield(P1, &[Card::ThaliaGuardianOfThraben])
            .graveyard(P0, &[Card::Swamp; 5])
            .hand(P0, &[HOGAAK])
            .actions(&[ME.casts(HOGAAK), Resolve, ME.controls(HOGAAK, 1)]),
    ];
}
