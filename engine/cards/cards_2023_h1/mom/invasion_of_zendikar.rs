// Generated from the card store by `just card header`: notes go below the end marker.
//! Invasion of Zendikar {3}{G}
//! Battle — Siege, defense 3
//!
//! (As a Siege enters, choose an opponent to protect it. You and others can attack it. When it's
//! defeated, exile it, then cast it transformed.)
//! When this Siege enters, search your library for up to two basic land cards, put them onto the
//! battlefield tapped, then shuffle.
//!
//! Awakened Skyclave
//! Creature — Elemental, 4/4
//!
//! Vigilance, haste
//! As long as this creature is on the battlefield, it's a land in addition to its other types.
//! {T}: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = card_with_shape(
    Card::InvasionOfZendikar,
    PrintedShape::InvasionOfZendikar,
    &[
        Printed::InvasionOfZendikar.abilities(&[
            Ability::siege(),
            when_enters(&Effect::Search {
                player: Players::You,
                filter: Filter::All(&[Filter::Supertypes(Supertypes::BASIC), land()]),
                count: Amount::Fixed(2),
                found: Found::OntoBattlefieldTapped,
            }),
        ]),
        Printed::AwakenedSkyclave
            .keywords(Keywords::VIGILANCE.union(Keywords::HASTE))
            .abilities(&[
                Ability::static_ability(&LayerSpec {
                    affected: this(),
                    condition: Some(Condition::OnBattlefield(this())),
                    modifications: &[Modification::AddTypes(Types::LAND)],
                }),
                Ability::mana(Cost::TAP, ManaSet::any_color(1)),
            ]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::INSECT_TOKEN;

    const SIEGE: &str = Card::InvasionOfZendikar;
    const SKYCLAVE: &str = "Awakened Skyclave";
    const BOLT: &str = Card::LightningBolt;

    /// Its controller's 3/3 ready to attack it, in their first main phase.
    const fn attacked(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[SIEGE, Prop::GreenWhiteCreature])
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("it enters with three defense counters and fetches two basic lands tapped")
            .battlefield(
                P0,
                &[Card::Forest, Card::Forest, Card::Forest, Card::Forest],
            )
            .hand(P0, &[SIEGE])
            .library(
                P0,
                &[Card::Plains, Card::Island, Card::Swamp, Prop::NonbasicLand],
            )
            .actions(&[
                ME.casts(SIEGE),
                Resolve,
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.picks_up_to(Card::Island),
                ME.controls(SIEGE, 1),
                ME.counters(SIEGE, CounterKind::Defense, 3),
                ME.controls(Card::Plains, 1),
                ME.tapped(Card::Plains, 1),
                ME.controls(Card::Island, 1),
                ME.tapped(Card::Island, 1),
                ME.has(Zone::Library, Prop::NonbasicLand, 1),
                ME.has(Zone::Library, Card::Swamp, 1),
            ]),
        attacked("its controller defeats it and casts its back face for free").actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Prop::GreenWhiteCreature),
            ME.chooses(DecisionKind::AttackTarget, SIEGE),
            ME.chooses(DecisionKind::CastOffer, SIEGE),
            Resolve,
            ME.controls(SKYCLAVE, 1),
            ME.pt(SKYCLAVE, 4, 4),
            ME.creature(SKYCLAVE, true),
            ME.has(Zone::Exile, SIEGE, 0),
            THEM.life(20),
        ]),
        Scenario::new("its back face has haste and taps for mana of any color")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[SIEGE, Prop::GreenWhiteCreature, Card::Plains])
            .hand(P0, &[Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenWhiteCreature),
                ME.chooses(DecisionKind::AttackTarget, SIEGE),
                ME.chooses(DecisionKind::CastOffer, SIEGE),
                Resolve,
                advance_to(1, TurnStep::PostcombatMain),
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(SKYCLAVE, 1),
            ]),
        attacked("its controller may decline the cast, and the card stays in exile").actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Prop::GreenWhiteCreature),
            ME.chooses(DecisionKind::AttackTarget, SIEGE),
            ME.answers(DecisionKind::CastOffer, Pick::Pass),
            ME.has(Zone::Exile, SIEGE, 1),
            ME.controls(SKYCLAVE, 0),
        ]),
        attacked("its protector blocks the attacker, and its defense stays")
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenWhiteCreature),
                ME.chooses(DecisionKind::AttackTarget, SIEGE),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenCreature),
                advance_to(1, TurnStep::EndOfCombat),
                ME.counters(SIEGE, CounterKind::Defense, 3),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
        Scenario::new("its back face enters as a land, so landfall triggers")
            .interaction(&[Card::ScuteSwarm])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[SIEGE, Prop::GreenWhiteCreature, Card::ScuteSwarm])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenWhiteCreature),
                ME.chooses(DecisionKind::AttackTarget, SIEGE),
                ME.done_attacking(),
                ME.chooses(DecisionKind::CastOffer, SIEGE),
                Resolve,
                Resolve,
                ME.controls(SKYCLAVE, 1),
                ME.controls(INSECT_TOKEN, 1),
            ]),
        Scenario::new("with no defense counters it goes to the graveyard and is not cast")
            .permanents(
                P0,
                &[Permanent::new(SIEGE).counters(CounterKind::Defense, 0)],
            )
            .battlefield(P0, &[Card::Forest])
            .actions(&[
                ME.has(Zone::Graveyard, SIEGE, 1),
                ME.has(Zone::Exile, SIEGE, 0),
                ME.controls(SKYCLAVE, 0),
            ]),
        Scenario::new("burn removes its defense counters")
            .interaction(&[BOLT])
            .battlefield(P0, &[SIEGE])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets(SIEGE),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, SIEGE),
                Resolve,
                ME.controls(SKYCLAVE, 1),
            ]),
    ];
}
