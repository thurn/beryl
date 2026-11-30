// Generated from the card store by `just card header`: notes go below the end marker.
//! Uro, Titan of Nature's Wrath {1}{G}{U}
//! Legendary Creature — Elder Giant, 6/6
//!
//! When Uro enters, sacrifice it unless it escaped.
//! Whenever Uro enters or attacks, you gain 3 life and draw a card, then you may put a land card
//! from your hand onto the battlefield.
//! Escape—{G}{G}{U}{U}, Exile five other cards from your graveyard. (You may cast this card from
//! your graveyard for its escape cost.)
// End of the generated card header.

use crate::prelude::*;

const EFFECT: Effect = sequence(&[
    gain_life(you(), 3),
    draw(you(), 1),
    may_choose(
        you(),
        cards_in(Zone::Hand, &you(), Filter::Types(Types::LAND)),
        Prompt::new(Purpose::Look)
            .most(1)
            .places(Place::Battlefield, Place::None),
    ),
    put_onto_battlefield(&PutOnto {
        objects: those(),
        under: None,
        tapped: false,
        linked: false,
    }),
]);

pub static CARD: CardDef = Printed::UroTitanOfNaturesWrath
    .abilities(&[
        when_enters(&if_then(
            Condition::Not(&Condition::Paid(CastingKind::Escape)),
            &sacrifice(this()),
        )),
        when_enters(&EFFECT),
        whenever_attacks(&EFFECT).in_paragraph_before(),
        Ability::escape(),
    ])
    .casting(&[CastingOption::Escape {
        cost: mana("{G}{G}{U}{U}"),
        parts: &[CostPart::exile_other(5, Zone::Graveyard, Filter::Any)],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    const URO: &str = Card::UroTitanOfNaturesWrath;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Uro cast from hand gains life and is sacrificed")
            .hand(P0, &[URO, Card::Plains])
            .battlefield(P0, &[Card::Forest, Card::Island, Card::Island])
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.casts(URO),
                Resolve,
                Action::order_trigger(P0, URO, 0),
                Resolve,
                ME.yes(),
                ME.picks(Card::Plains),
                Resolve,
                ME.life(23),
                ME.has(Zone::Graveyard, URO, 1),
                ME.controls(Card::Plains, 1),
            ]),
        Scenario::new("Uro escapes by exiling five of six cards")
            .graveyard(
                P0,
                &[
                    URO,
                    Card::Plains,
                    Card::Island,
                    Prop::Instant,
                    Prop::Sorcery,
                    Prop::Artifact,
                    Prop::Vanilla,
                ],
            )
            .battlefield(
                P0,
                &[Card::Forest, Card::Forest, Card::Island, Card::Island],
            )
            .library(P0, &[Card::Plains, Card::Island])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: URO,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.picks(Prop::Artifact),
                Resolve,
                Action::order_trigger(P0, URO, 0),
                Resolve,
                ME.yes(),
                Resolve,
                ME.life(23),
                ME.controls(URO, 1),
                ME.has_cards(Zone::Exile, 5),
            ]),
    ];
}
