// Generated from the card store by `just card header`: notes go below the end marker.
//! Murktide Regent {5}{U}{U}
//! Creature — Dragon, 3/3
//!
//! Delve (Each card you exile from your graveyard while casting this spell pays for {1}.)
//! Flying
//! This creature enters with a +1/+1 counter on it for each instant and sorcery card exiled with
//! it.
//! Whenever an instant or sorcery card leaves your graveyard, put a +1/+1 counter on this creature.
// End of the generated card header.

use crate::prelude::*;

/// The instant and sorcery cards exiled with it. As it enters, those are the cards delve exiled
/// to pay for the spell that became it.
const DELVED_SPELLS: Amount = Amount::Count(&Objects::Matching(
    &Objects::ExiledWithThis,
    instant_or_sorcery(),
));

pub static CARD: CardDef = Printed::MurktideRegent
    .keywords(Keywords::DELVE.union(Keywords::FLYING))
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::PlusOne,
            &DELVED_SPELLS,
        )),
        Ability::triggered(&Trigger::leaves_graveyard(
            Players::You,
            instant_or_sorcery(),
        ))
        .effect(&add_counters(this(), CounterKind::PlusOne, 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const REGENT: &str = Card::MurktideRegent;

    pub const SCENARIOS: &[Scenario] = &[
        // Five cards pay {5} and the two Islands pay {U}{U}. Three of the five are instants
        // or sorceries, so it enters with three +1/+1 counters. Its trigger does not see the
        // cards delve exiles, because it is on the stack, not the battlefield, as they leave.
        Scenario::new("Murktide Regent delves two lands, two instants and a sorcery")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[REGENT])
            .graveyard(
                P0,
                &[
                    Card::Island,
                    Prop::Instant,
                    Prop::Sorcery,
                    Prop::Instant,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(REGENT),
                ME.has_cards(Zone::Graveyard, 0),
                ME.has_cards(Zone::Exile, 5),
                Resolve,
                ME.controls(REGENT, 1),
                ME.counters(REGENT, CounterKind::PlusOne, 3),
                ME.pt(REGENT, 6, 6),
            ]),
        // The player chooses the cards delve exiles, from the bottom of the graveyard up: an
        // Island, the sorcery, a second Island, the instant and the top Island. The spell's
        // cost is paid by the delve chooser before any land taps.
        Scenario::new("Murktide Regent delves the cards its caster picks")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[REGENT])
            .graveyard(
                P0,
                &[
                    Card::Island,
                    Prop::Instant,
                    Card::Island,
                    Prop::Sorcery,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(REGENT),
                ME.picks_up_to(Card::Island),
                ME.picks_up_to(Prop::Sorcery),
                ME.picks_up_to(Card::Island),
                ME.picks_up_to(Prop::Instant),
                // Only the top Island is left above the instant, so the engine takes it
                // without asking.
                ME.has_cards(Zone::Exile, 5),
                ME.has_cards(Zone::Graveyard, 1),
                Resolve,
                ME.counters(REGENT, CounterKind::PlusOne, 2),
                ME.pt(REGENT, 5, 5),
            ]),
        // Delve pays only the generic part of {5}{U}{U}, so five of the seven Islands are
        // exiled and two stay. None of them is an instant or a sorcery, so it enters with no
        // counters.
        Scenario::new("Murktide Regent delves only five of seven lands")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[REGENT])
            .graveyard(P0, &[Card::Island; 7])
            .actions(&[
                ME.casts(REGENT),
                ME.has(Zone::Exile, Card::Island, 5),
                ME.has(Zone::Graveyard, Card::Island, 2),
                Resolve,
                ME.counters(REGENT, CounterKind::PlusOne, 0),
                ME.pt(REGENT, 3, 3),
            ]),
        // The sorcery shuffles every graveyard into its owner's library. Of the cards that
        // leave, the instant and the sorcery from P0's graveyard each add a counter. The
        // Island is neither, and the opponent's instant leaves another graveyard.
        Scenario::new("Murktide Regent grows as instants and sorceries leave your graveyard")
            .battlefield(P0, &[REGENT, Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Prop::UntargetedSpell])
            .graveyard(P0, &[Prop::Instant, Prop::Sorcery, Card::Island])
            .graveyard(P1, &[Prop::Instant])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.casts(Prop::UntargetedSpell),
                Resolve,
                Resolve,
                Resolve,
                ME.counters(REGENT, CounterKind::PlusOne, 2),
                ME.pt(REGENT, 5, 5),
            ]),
        // Tormod's Crypt exiles its controller's own graveyard: the instant and the sorcery
        // each trigger the Regent as they leave, and the land and the Crypt do not.
        Scenario::new("Murktide Regent grows for each instant and sorcery Tormod's Crypt exiles")
            .interaction(&[Card::TormodsCrypt])
            .battlefield(P0, &[REGENT, Card::TormodsCrypt])
            .graveyard(P0, &[Prop::Instant, Prop::Sorcery, Card::Island])
            .actions(&[
                ME.activates(Card::TormodsCrypt, 0),
                ME.targets_player(ME),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, REGENT),
                Resolve,
                Resolve,
                ME.counters(REGENT, CounterKind::PlusOne, 2),
                ME.pt(REGENT, 5, 5),
            ]),
    ];
}
