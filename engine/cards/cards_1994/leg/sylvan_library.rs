// Generated from the card store by `just card header`: notes go below the end marker.
//! Sylvan Library {1}{G}
//! Enchantment
//!
//! At the beginning of your draw step, you may draw two additional cards. If you do, choose two
//! cards in your hand drawn this turn. For each of those cards, pay 4 life or put the card on top
//! of your library.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SylvanLibrary
    .abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::Draw, Players::You)).effect(&sequence(&[
            may(you(), &draw(you(), 2)),
            if_then(
                Condition::Did,
                &sequence(&[
                    choose_cards_among(you(), Objects::DrawnThisTurn(&Players::You), 2),
                    for_each_object(
                        those(),
                        &unless(
                            &put_into_library(Objects::Each, LibraryPosition::Top),
                            you(),
                            Cost::part(&CostPart::Life(4)),
                        ),
                    ),
                ]),
            ),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LIBRARY: &str = Card::SylvanLibrary;

    pub const SCENARIOS: &[Scenario] = &[
        // The turn's draw and two more make three cards drawn this turn. Two of them are
        // chosen, the Plains drawn for the turn is not, and each chosen card is asked about
        // on its own: one goes back on top for free and the other stays for 4 life.
        Scenario::new("Sylvan Library: one card back, one kept for 4 life")
            .battlefield(P0, &[LIBRARY])
            .library(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Forest,
                    Card::Swamp,
                    Card::Mountain,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 3),
                ME.picks(Card::Island),
                ME.picks(Card::Forest),
                ME.no(),
                ME.yes(),
                ME.life(16),
                ME.has_cards(Zone::Hand, 2),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has_cards(Zone::Library, 3),
            ]),
        // Both chosen cards are kept: 8 life for the two.
        Scenario::new("Sylvan Library: both cards kept for 8 life")
            .battlefield(P0, &[LIBRARY])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest, Card::Swamp])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 3),
                ME.picks(Card::Island),
                ME.picks(Card::Forest),
                ME.yes(),
                ME.yes(),
                ME.life(12),
                ME.has_cards(Zone::Hand, 3),
                ME.library_top(&[Card::Swamp]),
            ]),
        Scenario::new("Sylvan Library: declined")
            .battlefield(P0, &[LIBRARY])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.no(),
                ME.has_cards(Zone::Hand, 1),
                ME.life(20),
            ]),
        // Brainstorm in the upkeep draws Plains, Swamp and Forest, and puts back Swamp and
        // Forest. The draw step then draws Swamp and the ability two more, so four cards drawn
        // this turn are in hand, including Plains, which Brainstorm drew. It is chosen and put
        // back on top.
        Scenario::new("Sylvan Library can put back a card Brainstorm drew in the upkeep")
            .interaction(&[Card::Brainstorm])
            .at(3, P0, TurnStep::Upkeep)
            .battlefield(P0, &[LIBRARY, Card::Island])
            .hand(P0, &[Card::Brainstorm])
            .library(
                P0,
                &[
                    Card::Plains,
                    Card::Swamp,
                    Card::Forest,
                    Card::Mountain,
                    Card::Island,
                    Card::Island,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.picks(Card::Swamp),
                ME.picks(Card::Forest),
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 4),
                ME.picks(Card::Plains),
                ME.picks(Card::Mountain),
                ME.no(),
                ME.no(),
                ME.life(20),
                ME.has(Zone::Hand, Card::Plains, 0),
                ME.has(Zone::Hand, Card::Mountain, 0),
                ME.has_cards(Zone::Hand, 2),
            ]),
        // Notion Thief replaces both extra draws, so its controller draws two cards and the
        // library's controller has drawn only the card of the draw step. The ability still
        // goes on: that one card is chosen, and here its controller pays 4 life to keep it.
        Scenario::new("Sylvan Library under Notion Thief replaces both extra draws")
            .interaction(&[Card::NotionThief])
            .at(3, P0, TurnStep::Upkeep)
            .battlefield(P0, &[LIBRARY])
            .battlefield(P1, &[Card::NotionThief])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest])
            .library(P1, &[Card::Swamp, Card::Mountain, Card::Island])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.yes(),
                ME.life(16),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has_cards(Zone::Hand, 1),
                THEM.has_cards(Zone::Hand, 2),
                ME.library_top(&[Card::Island]),
            ]),
        // The same, but its controller puts the one card back on top instead of paying. A land
        // in hand gives P0 a play, so the game stops there and not at P1's turn.
        Scenario::new("Sylvan Library under Notion Thief puts back the one card drawn")
            .interaction(&[Card::NotionThief])
            .at(3, P0, TurnStep::Upkeep)
            .battlefield(P0, &[LIBRARY])
            .battlefield(P1, &[Card::NotionThief])
            .hand(P0, &[Card::Forest])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest])
            .library(P1, &[Card::Swamp, Card::Mountain, Card::Island])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.no(),
                ME.life(20),
                ME.has_cards(Zone::Hand, 1),
                ME.has(Zone::Hand, Card::Plains, 0),
                THEM.has_cards(Zone::Hand, 2),
                ME.library_top(&[Card::Plains]),
            ]),
        // Narset lets an opponent draw once a turn, and the draw step's draw is that one, so
        // the ability's controller can't choose to draw two more.
        Scenario::new("Sylvan Library can't draw extra cards under Narset")
            .interaction(&[Card::NarsetParterOfVeils])
            .battlefield(P0, &[LIBRARY])
            .battlefield(P1, &[Card::NarsetParterOfVeils])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                stack(0),
                ME.has_cards(Zone::Hand, 1),
                ME.has_cards(Zone::Library, 2),
                ME.life(20),
            ]),
        // Two Sylvan Libraries resolve one after the other: the second ability draws after the
        // first has put its cards back, so each chooses among three cards, not five.
        Scenario::new("two Sylvan Libraries resolve in sequence")
            .battlefield(P0, &[LIBRARY, LIBRARY])
            .library(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Forest,
                    Card::Swamp,
                    Card::Mountain,
                    Card::Plains,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 3),
                ME.picks(Card::Island),
                ME.picks(Card::Forest),
                ME.no(),
                ME.no(),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 3),
                ME.picks(Card::Island),
                ME.picks(Card::Forest),
                ME.no(),
                ME.no(),
                ME.has_cards(Zone::Hand, 1),
                ME.has(Zone::Hand, Card::Plains, 1),
            ]),
    ];
}
