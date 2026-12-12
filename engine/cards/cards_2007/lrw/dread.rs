// Generated from the card store by `just card header`: notes go below the end marker.
//! Dread {3}{B}{B}{B}
//! Creature — Elemental Incarnation, 6/6
//!
//! Fear (This creature can't be blocked except by artifact creatures and/or black creatures.)
//! Whenever a creature deals damage to you, destroy it.
//! When Dread is put into a graveyard from anywhere, shuffle it into its owner's library.
// End of the generated card header.

use crate::prelude::*;

/// "Whenever a creature deals damage to you, destroy it."
static DAMAGE_TO_YOU: Trigger = Trigger::deals_damage_to(
    vellum_card::Subject::A(Filter::Types(Types::CREATURE)),
    Players::You,
    false,
);

pub static CARD: CardDef = Printed::Dread
    .keywords(Keywords::FEAR)
    .abilities(&[
        Ability::triggered(&DAMAGE_TO_YOU).effect(&destroy(Objects::TriggeredOn)),
        Ability::triggered(&Trigger::put_into_graveyard(Players::EachPlayer, None))
            .in_graveyard()
            .effect(&shuffle_into(owner_of(Objects::This), Objects::This)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const DREAD: &str = Card::Dread;

    /// P1 controls a Dread that is tapped, so that it can't block, and has 20 life.
    const DEFENDING: Scenario = Scenario::setup()
        .permanents(P1, &[Permanent::new(DREAD).tapped()])
        .battlefield(P0, &[Prop::Vanilla]);

    pub const SCENARIOS: &[Scenario] = &[
        // An unblocked creature deals combat damage to Dread's controller and is destroyed.
        DEFENDING
            .titled("An unblocked attacker that damages Dread's controller is destroyed")
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                THEM.life(18),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        // Destroy lets a regeneration shield work (Regeneration::Allowed): the attacker is
        // tapped and removed from combat instead of dying.
        Scenario::new("An attacker with a regeneration shield survives Dread's destroy")
            .interaction(&[])
            .permanents(P1, &[Permanent::new(DREAD).tapped()])
            .battlefield(P0, &[Prop::Vanilla, Card::Plains])
            .hand(P0, &[Prop::Regeneration])
            .actions(&[
                ME.casts(Prop::Regeneration),
                ME.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 0),
            ]),
        // Noncombat damage from a creature counts: Orcish Bowmasters' enters trigger deals 1.
        Scenario::new("A creature's noncombat damage to Dread's controller destroys it")
            .interaction(&[Card::OrcishBowmasters])
            .battlefield(P1, &[DREAD])
            .hand(P0, &[Card::OrcishBowmasters])
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .actions(&[
                ME.casts(Card::OrcishBowmasters),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                stack(1),
                Resolve,
                ME.has(Zone::Graveyard, Card::OrcishBowmasters, 1),
            ]),
        // A spell isn't a creature, so Lightning Bolt's damage triggers nothing.
        Scenario::new("A noncreature source's damage to Dread's controller triggers nothing")
            .interaction(&[Card::LightningBolt])
            .battlefield(P1, &[DREAD])
            .hand(P0, &[Card::LightningBolt])
            .battlefield(P0, &[Card::Mountain, Prop::Vanilla])
            .actions(&[
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                stack(0),
                ME.controls(Prop::Vanilla, 1),
            ]),
        // Damage to a planeswalker isn't damage to its controller.
        Scenario::new("A creature's damage to Dread's controller's planeswalker triggers nothing")
            .interaction(&[Card::OrcishBowmasters])
            .battlefield(P1, &[DREAD, Prop::Planeswalker])
            .hand(P0, &[Card::OrcishBowmasters])
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .actions(&[
                ME.casts(Card::OrcishBowmasters),
                Resolve,
                ME.targets(Prop::Planeswalker),
                Resolve,
                THEM.life(20),
                stack(0),
                ME.has(Zone::Battlefield, Card::OrcishBowmasters, 1),
            ]),
        // Dread blocks and dies in the same damage step as a second attacker's damage to its
        // controller: the destroy trigger still happens, and Dread is shuffled away.
        Scenario::new("Dread dying in the combat damage step still destroys the attacker")
            .interaction(&[Card::CrawWurm])
            .battlefield(P1, &[DREAD])
            .battlefield(P0, &[Prop::Vanilla, Card::CrawWurm])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Card::CrawWurm),
                THEM.chooses(DecisionKind::Blocker, DREAD),
                THEM.chooses(DecisionKind::BlockTarget, Card::CrawWurm),
                THEM.chooses(DecisionKind::TriggerOrder, DREAD),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, DREAD, 0),
            ]),
        // The shuffle trigger works from any zone: Mind Twist discards Dread from its owner's
        // hand and it goes back into the library.
        Scenario::new("Dread discarded is shuffled into its owner's library")
            .interaction(&[Card::MindTwist])
            .hand(P0, &[Card::MindTwist])
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .hand(P1, &[DREAD])
            .library(P1, &[Card::Island])
            .actions(&[
                ME.casts(Card::MindTwist),
                ME.x(1),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, DREAD, 0),
                THEM.has(Zone::Hand, DREAD, 0),
                THEM.has(Zone::Library, DREAD, 1),
            ]),
        Scenario::new("Dread destroyed is shuffled into its owner's library")
            .interaction(&[Card::GetLost])
            .battlefield(P1, &[DREAD])
            .hand(P0, &[Card::GetLost])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.casts(Card::GetLost),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, DREAD, 0),
                THEM.has(Zone::Library, DREAD, 1),
            ]),
        // The trigger resolves after the card has moved, so it does nothing to it. Tormod's
        // Crypt exiles the graveyard in response.
        Scenario::new("Dread exiled from the graveyard before the trigger resolves stays exiled")
            .interaction(&[Card::GetLost, Card::TormodsCrypt])
            .battlefield(P1, &[DREAD])
            .hand(P0, &[Card::GetLost])
            .battlefield(P0, &[Card::Plains, Card::Plains, Card::TormodsCrypt])
            .actions(&[
                ME.casts(Card::GetLost),
                Resolve,
                ME.activates(Card::TormodsCrypt, 0),
                ME.targets_player(THEM),
                Resolve,
                THEM.has(Zone::Exile, DREAD, 1),
                THEM.has(Zone::Library, DREAD, 0),
            ]),
        // The card goes into its owner's library, not its controller's: P0 steals Dread with
        // Eldrazi Obligator and destroys it.
        Scenario::new("Dread under another player's control is shuffled into its owner's library")
            .interaction(&[Card::EldraziObligator, Card::StripMine, Card::GetLost])
            .battlefield(P1, &[DREAD])
            .hand(P0, &[Card::EldraziObligator, Card::GetLost])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .actions(&[
                ME.casts(Card::EldraziObligator),
                Resolve,
                ME.yes(),
                ME.controls(DREAD, 1),
                Resolve,
                ME.casts(Card::GetLost),
                ME.targets(DREAD),
                Resolve,
                Resolve,
                ME.has(Zone::Library, DREAD, 0),
                THEM.has(Zone::Library, DREAD, 1),
            ]),
        // Fear: only artifact creatures and black creatures block Dread.
        Scenario::new("Balduvian Bears can't block Dread but an artifact creature can")
            .interaction(&[Card::BalduvianBears])
            .battlefield(P0, &[DREAD])
            .battlefield(P1, &[Card::BalduvianBears, Card::Ornithopter])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(DREAD),
                THEM.deciding(DecisionKind::Blocker, 2),
                THEM.chooses(DecisionKind::Blocker, Card::Ornithopter),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(20),
            ]),
    ];
}
