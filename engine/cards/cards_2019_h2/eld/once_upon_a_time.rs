// Generated from the card store by `just card header`: notes go below the end marker.
//! Once Upon a Time {1}{G}
//! Instant
//!
//! If this spell is the first spell you've cast this game, you may cast it without paying its mana
//! cost.
//! Look at the top five cards of your library. You may reveal a creature or land card from among them
//! and put it into your hand. Put the rest on the bottom of your library in a random order.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::OnceUponATime
    .abilities(&[Ability::spell().effect(&dig(
        you(),
        5,
        Taken::MayReveal(Filter::Types(Types::CREATURE.union(Types::LAND))),
        LibraryOrder::Random,
    ))])
    .casting(&[CastingOption::alternative_if(
        &Condition::Compare(
            Amount::SpellsCastThisGame(you()),
            Comparison::Equal,
            Amount::Fixed(0),
        ),
        ManaCost::NONE,
        &[],
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const STORY: &str = Card::OnceUponATime;
    const FREE: Action = Action::Cast {
        player: P0,
        card: STORY,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };
    const LIBRARY: &[&str] = &[
        Prop::GreenCreature,
        Prop::Instant,
        Prop::Instant,
        Prop::Instant,
        Card::Forest,
        Card::Mountain,
    ];

    const fn first_spell(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(1, P0, TurnStep::Upkeep)
            .hand(P0, &[STORY])
            .library(P0, LIBRARY)
    }

    pub const SCENARIOS: &[Scenario] = &[
        first_spell("The free first spell takes a creature before a land can be played").actions(
            &[
                FREE,
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Prop::GreenCreature),
                ME.has(Zone::Hand, Prop::GreenCreature, 1),
                ME.has_cards(Zone::Library, 5),
                ME.library_top(&[Card::Mountain]),
            ],
        ),
        first_spell("Once Upon a Time can take a land").actions(&[
            FREE,
            Resolve,
            ME.yes(),
            ME.picks(Card::Forest),
            ME.has(Zone::Hand, Card::Forest, 1),
            ME.has_cards(Zone::Library, 5),
        ]),
        first_spell("Declining puts all five cards on the bottom").actions(&[
            FREE,
            Resolve,
            ME.no(),
            ME.has_cards(Zone::Hand, 0),
            ME.has_cards(Zone::Library, 6),
            ME.library_top(&[Card::Mountain]),
        ]),
        Scenario::new("A spell cast on an earlier turn prevents the free cast")
            .hand(P0, &[Prop::Equipment, STORY])
            .battlefield(P0, &[Card::Forest; 2])
            .library(P0, LIBRARY)
            .actions(&[
                ME.casts(Prop::Equipment),
                Resolve,
                advance_to(3, TurnStep::Upkeep),
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(STORY),
                ME.tapped(Card::Forest, 2),
                Resolve,
                ME.no(),
                ME.has(Zone::Graveyard, STORY, 1),
            ]),
        first_spell("A second copy costs two mana")
            .hand(P0, &[STORY, STORY])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .actions(&[
                FREE,
                Resolve,
                ME.no(),
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(STORY),
                ME.tapped(Card::Forest, 2),
                Resolve,
                ME.no(),
                ME.has(Zone::Graveyard, STORY, 2),
            ]),
    ];
}
