// Generated from the card store by `just card header`: notes go below the end marker.
//! Dragon's Rage Channeler {R}
//! Creature — Human Shaman, 1/1
//!
//! Whenever you cast a noncreature spell, surveil 1. (Look at the top card of your library. You may
//! put that card into your graveyard.)
//! Delirium — As long as there are four or more card types among cards in your graveyard, this
//! creature gets +2/+2, has flying, and attacks each combat if able.
// End of the generated card header.

use crate::prelude::*;

const DELIRIUM: Condition = Condition::Compare(
    Amount::CardTypesAmong(&graveyard_of(&Players::You)),
    Comparison::AtLeast,
    Amount::Fixed(4),
);

pub static CARD: CardDef = Printed::DragonsRageChanneler
    .abilities(&[
        Ability::triggered(&Trigger::casts(Players::You, noncreature())).effect(&surveil(you(), 1)),
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(DELIRIUM),
            modifications: &[
                Modification::ModifyPt(2, 2),
                Modification::AddKeywords(Keywords::FLYING),
            ],
        }),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::MustAttack(Objects::This),
            when: When::AsUsual,
        })
        .only_if(&DELIRIUM),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CHANNELER: &str = Card::DragonsRageChanneler;
    const THREE_TYPES: &[&str] = &[Prop::Sorcery, Prop::Instant, Prop::Vanilla];
    const FOUR_TYPES: &[&str] = &[Prop::Sorcery, Prop::Instant, Prop::Vanilla, Card::Plains];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Tormod's Crypt removes delirium before blockers")
            .interaction(&[Card::TormodsCrypt])
            .battlefield(P0, &[CHANNELER])
            .battlefield(P1, &[Card::TormodsCrypt, Prop::Flier])
            .graveyard(P0, FOUR_TYPES)
            .actions(&[
                ME.pt(CHANNELER, 3, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                THEM.activates(Card::TormodsCrypt, 0),
                THEM.targets_player(ME),
                ME.pt(CHANNELER, 1, 1),
            ]),
        Scenario::new("Channeler need not pay Propaganda to attack")
            .interaction(&[Card::Propaganda])
            .battlefield(P0, &[CHANNELER, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Propaganda])
            .graveyard(P0, FOUR_TYPES)
            .actions(&[
                ME.pt(CHANNELER, 3, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(1, TurnStep::PostcombatMain),
                ME.tapped(Card::Island, 0),
                THEM.life(20),
            ]),
        Scenario::new("Rest in Peace exiles the card surveilled by Channeler")
            .interaction(&[Card::RestInPeace])
            .battlefield(P0, &[CHANNELER, Card::Plains])
            .battlefield(P1, &[Card::RestInPeace])
            .hand(P0, &[Prop::Equipment, Card::Plains])
            .library(P0, &[Card::Mountain, Card::Plains])
            .actions(&[
                ME.casts(Prop::Equipment),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.has(Zone::Exile, Card::Mountain, 1),
                ME.has(Zone::Graveyard, Card::Mountain, 0),
            ]),
        Scenario::new("Surveilling a fourth card type turns on delirium")
            .battlefield(P0, &[CHANNELER, Card::Plains])
            .hand(P0, &[Prop::Equipment, Card::Plains])
            .graveyard(P0, THREE_TYPES)
            .library(P0, &[Card::Mountain, Card::Plains])
            .actions(&[
                ME.pt(CHANNELER, 1, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.has(Zone::Graveyard, Card::Mountain, 1),
                ME.library_top(&[Card::Plains]),
                ME.pt(CHANNELER, 3, 3),
            ]),
        Scenario::new("Surveil can keep the top card with delirium already on")
            .battlefield(P0, &[CHANNELER, Card::Plains])
            .battlefield(P1, &[Card::Island])
            .hand(P0, &[Prop::Equipment, Card::Plains])
            .graveyard(P0, FOUR_TYPES)
            .library(P0, &[Card::Mountain, Card::Plains])
            .library(P1, &[])
            .actions(&[
                ME.pt(CHANNELER, 3, 3),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.done_picking(),
                ME.library_top(&[Card::Mountain, Card::Plains]),
                ME.pt(CHANNELER, 3, 3),
            ]),
        Scenario::new("A creature spell does not trigger surveil")
            .battlefield(P0, &[CHANNELER, Card::Island, Card::Island])
            .hand(P0, &[Prop::Vanilla, Card::Island])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("An opponent's noncreature spell does not trigger surveil")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[CHANNELER])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Equipment, Card::Plains])
            .actions(&[
                THEM.casts(Prop::Equipment),
                Resolve,
                THEM.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("Card types in the opponent's graveyard do not turn on delirium")
            .battlefield(P0, &[CHANNELER, Prop::Vanilla])
            .graveyard(P0, THREE_TYPES)
            .graveyard(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                ME.pt(CHANNELER, 1, 1),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(20),
            ]),
        Scenario::new("With delirium Channeler must attack and can fly over ground blockers")
            .battlefield(P0, &[CHANNELER, Prop::Vanilla])
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .graveyard(P0, FOUR_TYPES)
            .actions(&[
                ME.pt(CHANNELER, 3, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.deciding(DecisionKind::Attacker, 2),
                ME.attacks_with(CHANNELER),
                ME.done_attacking(),
                THEM.deciding(DecisionKind::Blocker, 2),
                THEM.chooses(DecisionKind::Blocker, Prop::Flier),
                advance_to(1, TurnStep::EndOfCombat),
                ME.has(Zone::Graveyard, CHANNELER, 1),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
        Scenario::new("Losing delirium makes marked damage lethal")
            .interaction(&[Card::FireIce, Card::TormodsCrypt])
            .battlefield(P0, &[Card::Mountain, Card::Mountain, Card::TormodsCrypt])
            .hand(P0, &[Card::FireIce, Card::Mountain])
            .battlefield(P1, &[CHANNELER])
            .graveyard(P1, FOUR_TYPES)
            .actions(&[
                ME.casts(Card::FireIce),
                ME.target_count(1),
                ME.targets(CHANNELER),
                Resolve,
                THEM.pt(CHANNELER, 3, 3),
                ME.activates(Card::TormodsCrypt, 0),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Graveyard, CHANNELER, 1),
            ]),
    ];
}
