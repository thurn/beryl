// Generated from the card store by `just card header`: notes go below the end marker.
//! Talon Gates of Madara
//! Land — Gate
//!
//! When this land enters, up to one target creature phases out.
//! {T}: Add {C}.
//! {1}, {T}: Add one mana of any color.
//! {4}: Put this card from your hand onto the battlefield.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TalonGatesOfMadara
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS)
            .target(&TargetSpec::up_to_one(TargetKind::Permanent, creature()))
            .effect(&phase_out(target())),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::mana(
            Cost::of(mana("{1}"), &[CostPart::TAP]),
            ManaSet::any_color(1),
        ),
        Ability::activated(Cost::mana(mana("{4}")))
            .in_hand()
            .effect(&put_onto_battlefield(&PutOnto {
                objects: this(),
                under: None,
                tapped: false,
                linked: false,
                attacking: None,
                counters: None,
            })),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GATES: &str = Card::TalonGatesOfMadara;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Putting the Gates onto the battlefield from hand stops an attacker")
            .at(2, P1, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[Card::Plains; 4])
            .hand(P0, &[GATES, Card::Forest])
            .hand(P1, &[Prop::FlashCreature])
            .permanents(
                P1,
                &[
                    Permanent::new(Prop::GreenCreature).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Card::Swamp),
                    Permanent::new(Card::Swamp),
                    Permanent::new(Card::Swamp),
                ],
            )
            .actions(&[
                THEM.passes(),
                ME.passes(),
                THEM.attacks_with(Prop::GreenCreature),
                THEM.passes(),
                ME.activates(GATES, 3),
                Resolve,
                ME.target_count(1),
                Resolve,
                ME.controls(GATES, 1),
                THEM.controls(Prop::GreenCreature, 0),
                THEM.attacking(Prop::GreenCreature, 0),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
                advance_to(3, TurnStep::PrecombatMain),
                THEM.controls(Prop::GreenCreature, 0),
                ME.plays(Card::Forest),
                advance_to(4, TurnStep::Upkeep),
                THEM.controls(Prop::GreenCreature, 1),
                THEM.tapped(Prop::GreenCreature, 0),
                THEM.counters(Prop::GreenCreature, CounterKind::PlusOne, 1),
            ]),
        Scenario::new("The hand ability leaves the normal land play available")
            .battlefield(P0, &[Card::Plains; 4])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[GATES, Card::Forest])
            .actions(&[
                ME.activates(GATES, 3),
                Resolve,
                ME.target_count(0),
                Resolve,
                ME.controls(GATES, 1),
                ME.tapped(GATES, 0),
                ME.tapped(Card::Plains, 4),
                THEM.controls(Prop::Vanilla, 1),
                ME.plays(Card::Forest),
                ME.controls(Card::Forest, 1),
            ]),
        Scenario::new("Discarding the Gates in response leaves it in the graveyard")
            .interaction(&[Card::LionsEyeDiamond])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::LionsEyeDiamond,
                ],
            )
            .hand(P0, &[GATES])
            .actions(&[
                ME.activates(GATES, 3),
                ME.activates(Card::LionsEyeDiamond, 0),
                ME.chooses_color(Colors::BLUE),
                Resolve,
                ME.has(Zone::Graveyard, GATES, 1),
                ME.controls(GATES, 0),
                stack(0),
            ]),
        Scenario::new("An Aura and an Equipment phase out and back in with the creature")
            .interaction(&[Card::HolyStrength])
            .battlefield(
                P0,
                &[Card::Plains, Card::Plains, Prop::Equipment, Prop::Vanilla],
            )
            .hand(P0, &[Card::HolyStrength, GATES])
            .actions(&[
                ME.casts(Card::HolyStrength),
                Resolve,
                ME.activates(Prop::Equipment, 1),
                Resolve,
                ME.pt(Prop::Vanilla, 4, 4),
                ME.plays(GATES),
                ME.target_count(1),
                Resolve,
                ME.controls(Prop::Vanilla, 0),
                ME.controls(Card::HolyStrength, 0),
                ME.controls(Prop::Equipment, 0),
                advance_to(2, TurnStep::Upkeep),
                ME.controls(Prop::Vanilla, 0),
                advance_to(3, TurnStep::Upkeep),
                ME.controls(Card::HolyStrength, 1),
                ME.controls(Prop::Equipment, 1),
                ME.pt(Prop::Vanilla, 4, 4),
            ]),
        Scenario::new("Phasing Thought-Knot Seer triggers neither of its abilities")
            .interaction(&[Card::ThoughtKnotSeer])
            .battlefield(P1, &[Card::ThoughtKnotSeer])
            .hand(P0, &[GATES, Prop::Vanilla])
            .actions(&[
                ME.plays(GATES),
                ME.target_count(1),
                Resolve,
                stack(0),
                ME.has_cards(Zone::Hand, 1),
                ME.has_cards(Zone::Library, 1),
                THEM.controls(Card::ThoughtKnotSeer, 0),
                advance_to(2, TurnStep::Upkeep),
                THEM.controls(Card::ThoughtKnotSeer, 1),
                stack(0),
                ME.has_cards(Zone::Hand, 1),
            ]),
        Scenario::new("Painter's Servant remembers its color when it phases back in")
            .interaction(&[Card::PaintersServant])
            .battlefield(P0, &[Card::Plains; 2])
            .battlefield(P1, &[Card::Island])
            .hand(P0, &[Card::PaintersServant, GATES])
            .actions(&[
                ME.casts(Card::PaintersServant),
                Resolve,
                ME.chooses_color(Colors::RED),
                THEM.colored(Zone::Battlefield, Card::Island, Colors::RED),
                ME.plays(GATES),
                ME.target_count(1),
                Resolve,
                THEM.colored(Zone::Battlefield, Card::Island, Colors::NONE),
                advance_to(3, TurnStep::Upkeep),
                THEM.colored(Zone::Battlefield, Card::Island, Colors::RED),
            ]),
        Scenario::new("The Gates can pay a generic cost by itself")
            .battlefield(P0, &[GATES])
            .hand(P0, &[Prop::Equipment])
            .actions(&[
                ME.activates(GATES, 1),
                ME.mana(ManaColor::Colorless, 1),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 1),
                ME.tapped(GATES, 1),
            ]),
        Scenario::new("The Gates can filter mana to pay a green cost")
            .battlefield(P0, &[GATES, Card::Plains, Card::Plains])
            .hand(P0, &[Prop::GreenCreature])
            .actions(&[
                ME.activates(GATES, 2),
                ME.chooses_color(Colors::GREEN),
                ME.mana(ManaColor::Green, 1),
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(GATES, 1),
                ME.tapped(Card::Plains, 2),
            ]),
        Scenario::new("The Gates can filter blue mana into white")
            .battlefield(P0, &[GATES, Card::Island])
            .hand(P0, &[Prop::Artifact])
            .actions(&[
                ME.activates(GATES, 2),
                ME.chooses_color(Colors::WHITE),
                ME.mana(ManaColor::White, 1),
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
            ]),
    ];
}
