// Generated from the card store by `just card header`: notes go below the end marker.
//! Kaito, Bane of Nightmares {2}{U}{B}
//! Legendary Planeswalker — Kaito, loyalty 4
//!
//! Ninjutsu {1}{U}{B} ({1}{U}{B}, Return an unblocked attacker you control to hand: Put this card
//! onto the battlefield from your hand tapped and attacking.)
//! During your turn, as long as Kaito has one or more loyalty counters on him, he's a 3/4 Ninja
//! creature and has hexproof.
//! +1: You get an emblem with "Ninjas you control get +1/+1."
//! 0: Surveil 2. Then draw a card for each opponent who lost life this turn.
//! −2: Tap target creature. Put two stun counters on it.
// End of the generated card header.

use crate::prelude::*;

/// While the condition holds Kaito is a creature and not a planeswalker, so damage dealt to him
/// is marked and removes no loyalty. His loyalty abilities can still be activated, because
/// [CR 606.3] speaks of a permanent. His supertype stays, and `SetTypes` drops his Kaito subtype.
///
/// [CR 606.3]: https://yawgatog.com/resources/magic-rules/#R6063
pub static CARD: CardDef = Printed::KaitoBaneOfNightmares
    .abilities(&[
        Ability::ninjutsu(mana("{1}{U}{B}")),
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::All(&[
                Condition::TurnOf(you()),
                Condition::Compare(
                    Amount::Counters(this(), CounterKind::Loyalty),
                    Comparison::AtLeast,
                    Amount::Fixed(1),
                ),
            ])),
            modifications: &[
                Modification::SetTypes(Types::CREATURE),
                Modification::AddSubtype(Subtype::Ninja),
                Modification::SetBasePt(&Amount::Fixed(3), &Amount::Fixed(4)),
                Modification::AddKeywords(Keywords::HEXPROOF),
            ],
        }),
        Ability::loyalty(1).effect(&get_emblem(you(), &EMBLEM)),
        Ability::loyalty(0).effect(&sequence(&[
            surveil(you(), 2),
            Effect::Draw {
                player: you(),
                count: Amount::PlayersWho(
                    Players::EachOpponent,
                    &Condition::LostLifeThisTurn(Players::You),
                ),
            },
        ])),
        Ability::loyalty(-2)
            .target(&TargetSpec::creature())
            .effect(&sequence(&[
                Effect::Tap(target()),
                add_counters(target(), CounterKind::Stun, 2),
            ])),
    ])
    .card()
    .creating(&[&EMBLEM]);

pub static EMBLEM: CardDef = card(
    "Kaito, Bane of Nightmares Emblem",
    &[Face::EMPTY.abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(Filter::All(&[
            Filter::Subtype(Subtype::Ninja),
            Filter::Whose(&Players::You),
        ])),
        condition: None,
        modifications: &[Modification::ModifyPt(1, 1)],
    })])],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const KAITO: &str = Card::KaitoBaneOfNightmares;

    /// Kaito with `loyalty` loyalty counters.
    const fn kaito(loyalty: u8) -> Permanent {
        Permanent::new(KAITO).counters(CounterKind::Loyalty, loyalty)
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The ninjutsu cost is {1}{U}{B} and returning the unblocked attacker. Kaito enters tapped
        // and attacking the player the returned creature attacked, and deals his 3 damage.
        Scenario::new("ninjutsu returns the unblocked attacker and Kaito attacks in its place")
            .hand(P0, &[KAITO])
            .battlefield(
                P0,
                &[Prop::Vanilla, Card::Island, Card::Island, Card::Swamp],
            )
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                THEM.answers(DecisionKind::Blocker, Pick::Done),
                ME.activates(KAITO, 0),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                ME.controls(KAITO, 1),
                ME.tapped(KAITO, 1),
                ME.tapped(Card::Island, 2),
                ME.tapped(Card::Swamp, 1),
                ME.creature(KAITO, true),
                ME.has_loyalty(KAITO, 4),
                ME.pt(KAITO, 3, 4),
                THEM.life(17),
            ]),
        // Only an unblocked attacker pays the cost: of three attackers, the blocked one is not
        // offered, and the one picked goes back to hand while the other two stay in combat.
        Scenario::new("ninjutsu offers the two unblocked attackers and not the blocked one")
            .hand(P0, &[KAITO])
            .battlefield(
                P0,
                &[
                    Prop::Vanilla,
                    Prop::GreenCreature,
                    Prop::ColorlessCreature,
                    Card::Island,
                    Card::Island,
                    Card::Swamp,
                ],
            )
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Prop::GreenCreature),
                ME.attacks_with(Prop::ColorlessCreature),
                THEM.chooses(DecisionKind::Blocker, Prop::Flier),
                THEM.chooses(DecisionKind::BlockTarget, Prop::ColorlessCreature),
                ME.activates(KAITO, 0),
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Prop::GreenCreature),
                Resolve,
                ME.has(Zone::Hand, Prop::GreenCreature, 1),
                ME.attacking(KAITO, 1),
                ME.attacking(Prop::Vanilla, 1),
                ME.attacking(Prop::ColorlessCreature, 1),
            ]),
        // Kaito attacks what the returned creature attacked, here a planeswalker, and his 3
        // damage removes its 3 loyalty, not the player's life.
        Scenario::new("ninjutsu attacks the planeswalker the returned creature attacked")
            .hand(P0, &[KAITO])
            .battlefield(
                P0,
                &[Prop::Vanilla, Card::Island, Card::Island, Card::Swamp],
            )
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.chooses(DecisionKind::AttackTarget, Prop::Planeswalker),
                ME.activates(KAITO, 0),
                Resolve,
                ME.attacking(KAITO, 1),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(20),
                THEM.controls(Prop::Planeswalker, 0),
            ]),
        // During his controller's turn, with a loyalty counter, Kaito is a 3/4 Ninja creature;
        // on the opponent's turn he is a planeswalker.
        Scenario::new("is a 3/4 Ninja creature only during his controller's turn")
            .permanents(P0, &[kaito(4)])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.creature(KAITO, true),
                ME.has_subtype(KAITO, Subtype::Ninja, true),
                ME.pt(KAITO, 3, 4),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::PrecombatMain),
                ME.creature(KAITO, false),
                ME.has_subtype(KAITO, Subtype::Ninja, false),
            ]),
        // The emblem gives the Ninjas of its controller +1/+1, and not those of the opponent.
        Scenario::new("+1 gets an emblem that makes your Ninjas 4/5")
            .permanents(P0, &[kaito(4)])
            .permanents(P1, &[kaito(4)])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.activates(KAITO, 2), // +1
                Resolve,
                ME.has_loyalty(KAITO, 5),
                ME.pt(KAITO, 4, 5),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.pt(KAITO, 3, 4),
            ]),
        // Surveil 2 first, then a card for the opponent who lost life to the Bolt.
        Scenario::new("0 draws a card when an opponent lost life this turn")
            .interaction(&[Card::LightningBolt])
            .permanents(P0, &[kaito(4)])
            .battlefield(P0, &[Card::Mountain])
            .hand(P0, &[Card::LightningBolt])
            .library(P0, &[Card::Mountain, Card::Plains, Card::Island])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                ME.activates(KAITO, 3), // 0
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.done_picking(),
                ME.has(Zone::Graveyard, Card::Mountain, 1),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has_cards(Zone::Hand, 1),
            ]),
        // Only the opponent's life matters, not the player's own.
        Scenario::new("0 draws no card when only its controller lost life")
            .interaction(&[Card::LightningBolt])
            .permanents(P0, &[kaito(4)])
            .battlefield(P0, &[Card::Mountain])
            .hand(P0, &[Card::LightningBolt])
            .library(P0, &[Card::Mountain, Card::Plains, Card::Island])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.casts(Card::LightningBolt),
                ME.targets_player(ME),
                Resolve,
                ME.life(17),
                ME.activates(KAITO, 3), // 0
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.done_picking(),
                ME.has_cards(Zone::Hand, 0),
            ]),
        // −2 taps the creature and its two stun counters keep it tapped, and its controller's next untap step removes one.
        Scenario::new("−2 taps a creature and stuns it for an untap step")
            .permanents(P0, &[kaito(4)])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.activates(KAITO, 4), // −2
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has_loyalty(KAITO, 2),
                THEM.tapped(Prop::Vanilla, 1),
                THEM.counters(Prop::Vanilla, CounterKind::Stun, 2),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                THEM.tapped(Prop::Vanilla, 1),
                THEM.counters(Prop::Vanilla, CounterKind::Stun, 1),
            ]),
        // Hexproof applies on his controller's turn, so the opponent's Bolt may choose only
        // the two players.
        Scenario::new("is hexproof on his controller's turn")
            .interaction(&[Card::LightningBolt])
            .permanents(P0, &[kaito(4)])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.deciding(DecisionKind::Target, 2),
                THEM.targets_player(ME),
                Resolve,
                ME.life(17),
                ME.has_loyalty(KAITO, 4),
            ]),
        // On the opponent's turn he is a planeswalker without hexproof: Bolt targets him and
        // removes three of his four loyalty counters.
        Scenario::new("on the opponent's turn is hit by Lightning Bolt and loses loyalty")
            .interaction(&[Card::LightningBolt])
            .permanents(P0, &[kaito(4)])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::LightningBolt),
                THEM.targets(KAITO),
                Resolve,
                ME.has_loyalty(KAITO, 1),
            ]),
        // Orcish Bowmasters' 1 damage made the opponent lose life, so the 0 draws one card.
        Scenario::new("0 draws a card after Orcish Bowmasters dealt 1 damage to the opponent")
            .interaction(&[Card::OrcishBowmasters])
            .permanents(P0, &[kaito(4)])
            .battlefield(P0, &[Card::Swamp, Card::Swamp])
            .hand(P0, &[Card::OrcishBowmasters])
            .library(P0, &[Card::Mountain, Card::Plains, Card::Island])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.casts(Card::OrcishBowmasters),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.activates(KAITO, 3), // 0
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.done_picking(),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has_cards(Zone::Hand, 1),
            ]),
    ];
}
