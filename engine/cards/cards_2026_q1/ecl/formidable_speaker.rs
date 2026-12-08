// Generated from the card store by `just card header`: notes go below the end marker.
//! Formidable Speaker {2}{G}
//! Creature — Elf Druid, 2/4
//!
//! When this creature enters, you may discard a card. If you do, search your library for a creature
//! card, reveal it, put it into your hand, then shuffle.
//! {1}, {T}: Untap another target permanent.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FormidableSpeaker
    .abilities(&[
        when_enters(&sequence(&[
            may(you(), &discard(you(), 1)),
            if_then(
                Condition::Did,
                &search(you(), creature(), Found::RevealToHand),
            ),
        ])),
        Ability::activated(Cost::of(ManaCost::generic(1), &[CostPart::TAP]))
            .target(&TargetSpec::permanent(Filter::Any).other())
            .effect(&Effect::Untap(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPEAKER: &str = Card::FormidableSpeaker;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Formidable Speaker discards a card to find a creature")
            .battlefield(P0, &[Card::Forest; 3])
            .hand(P0, &[SPEAKER, Card::Island, Card::Plains])
            .library(P0, &[Prop::Vanilla, Prop::GreenCreature, Card::Mountain])
            .actions(&[
                ME.casts(SPEAKER),
                Resolve,
                Resolve,
                ME.yes(),
                ME.picks(Card::Island),
                ME.picks_up_to(Prop::Vanilla),
                ME.has(Zone::Graveyard, Card::Island, 1),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                ME.has(Zone::Library, Prop::GreenCreature, 1),
            ]),
        Scenario::new("Formidable Speaker can keep its card and skip the search")
            .battlefield(P0, &[Card::Forest; 3])
            .hand(P0, &[SPEAKER, Card::Island])
            .library(P0, &[Prop::Vanilla])
            .actions(&[
                ME.casts(SPEAKER),
                Resolve,
                Resolve,
                ME.no(),
                ME.has(Zone::Hand, Card::Island, 1),
                ME.has(Zone::Library, Prop::Vanilla, 1),
            ]),
        Scenario::new("Formidable Speaker skips the discard with an empty hand")
            .battlefield(P0, &[Card::Forest; 3])
            .hand(P0, &[SPEAKER])
            .library(P0, &[Prop::Vanilla])
            .actions(&[
                ME.casts(SPEAKER),
                Resolve,
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                ME.library_top(&[Prop::Vanilla]),
            ]),
        Scenario::new("Formidable Speaker untaps another land")
            .permanents(
                P0,
                &[
                    Permanent::new(SPEAKER),
                    Permanent::new(Card::Forest).tapped(),
                    Permanent::new(Card::Island),
                ],
            )
            .actions(&[
                ME.activates(SPEAKER, 1),
                ME.deciding(DecisionKind::Target, 2),
                ME.targets(Card::Forest),
                Resolve,
                ME.tapped(SPEAKER, 1),
                ME.tapped(Card::Forest, 0),
            ]),
        Scenario::new("Formidable Speaker can untap an opposing creature")
            .battlefield(P0, &[SPEAKER, Card::Forest])
            .permanents(P1, &[Permanent::new(Prop::GreenCreature).tapped()])
            .actions(&[
                ME.activates(SPEAKER, 1),
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.tapped(SPEAKER, 1),
                THEM.tapped(Prop::GreenCreature, 0),
            ]),
    ];
}
